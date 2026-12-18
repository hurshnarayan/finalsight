use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut, NonNull};

use image::ImageFormat;
use lens_core::{Capture, Error, MonitorId, Rect, Result, RgbaImage};

use crate::{executable, read_frame};

const PORTAL: &CStr = c"org.freedesktop.portal.Desktop";
const DESKTOP: &CStr = c"/org/freedesktop/portal/desktop";
const SCREENCAST: &CStr = c"org.freedesktop.portal.ScreenCast";
const FD_FOR_CHILD: c_int = 3;
type Ptr = *mut c_void;

pub struct PortalProbe {
    bus: Bus,
    gst: PathBuf,
    timeout: PathBuf,
}

pub struct PortalCapture {
    session: Session,
    node: u32,
    gst: PathBuf,
    timeout: PathBuf,
}

impl PortalCapture {
    /// Check the portal and codecs without requesting permission or starting capture.
    pub fn probe() -> Result<PortalProbe> {
        let gst = executable("gst-launch-1.0")?;
        let inspect = executable("gst-inspect-1.0")?;
        let timeout = executable("timeout")?;
        for plugin in ["pipewiresrc", "pngenc"] {
            let found = Command::new(&timeout)
                .args(["--kill-after=1s", "4s"])
                .arg(&inspect)
                .args(["--exists", plugin])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|status| status.success());
            if !found {
                return Err(Error::new(format!(
                    "GNOME capture needs the GStreamer {plugin} plugin"
                )));
            }
        }
        let bus = Bus::connect()?;
        let types = bus.call(
            DESKTOP,
            c"org.freedesktop.DBus.Properties",
            c"Get",
            "('org.freedesktop.portal.ScreenCast', 'AvailableSourceTypes')",
            c"(v)",
        )?;
        if types.child(0)?.unbox()?.uint()? & 3 == 0 {
            return Err(Error::new(
                "The ScreenCast portal exposes no monitor or window sources",
            ));
        }
        Ok(PortalProbe { bus, gst, timeout })
    }
}

impl PortalProbe {
    /// Prompt once before browser use. A capture hotkey never opens a permission dialog.
    pub fn authorize(self) -> Result<PortalCapture> {
        let Self { bus, gst, timeout } = self;
        let created = bus.request(c"CreateSession", "create", |token| {
            format!("({{'handle_token': <'{token}'>, 'session_handle_token': <'lens_session'>}},)")
        })?;
        let handle = created.lookup(c"session_handle")?.string()?;
        if !handle.starts_with("/org/freedesktop/portal/desktop/session/")
            || !handle
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_'))
        {
            return Err(Error::new("The portal supplied an invalid session path"));
        }
        let session = Session {
            bus,
            path: CString::new(handle).map_err(portal_error)?,
        };
        session.bus.request(c"SelectSources", "select", |token| {
            format!("(objectpath '{}', {{'handle_token': <'{token}'>, 'types': <uint32 3>, 'multiple': <false>}})",
                session.path.to_string_lossy())
        })?;
        let started = session.bus.request(c"Start", "start", |token| {
            format!(
                "(objectpath '{}', '', {{'handle_token': <'{token}'>}})",
                session.path.to_string_lossy()
            )
        })?;
        let streams = started.lookup(c"streams")?;
        if !streams.is(c"a(ua{sv})") {
            return Err(Error::new("The portal supplied an invalid stream list"));
        }
        let node = streams.child(0)?.child(0)?.uint()?;
        Ok(PortalCapture {
            session,
            node,
            gst,
            timeout,
        })
    }
}

impl Capture for PortalCapture {
    fn grab(&self, _: MonitorId, _: Option<Rect>) -> Result<RgbaImage> {
        let remote = self.session.open_remote()?;
        let fd = remote.as_raw_fd();
        let mut command = Command::new(&self.timeout);
        command
            .args(["--kill-after=1s", "6s"])
            .arg(&self.gst)
            .args([
                "-q",
                "pipewiresrc",
                "fd=3",
                &format!("path={}", self.node),
                "num-buffers=1",
                "!",
                "videoconvert",
                "!",
                "pngenc",
                "snapshot=true",
                "!",
                "fdsink",
                "fd=1",
                "sync=false",
            ]);
        // SAFETY: The child-only hook uses async-signal-safe FD calls. The borrowed remote
        // stays open in this process until read_frame returns. No other FD loses CLOEXEC.
        unsafe {
            command.pre_exec(move || {
                let result = if fd == FD_FOR_CHILD {
                    fcntl(fd, 2, 0)
                } else {
                    dup2(fd, FD_FOR_CHILD)
                };
                if result < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
        }
        read_frame(command, ImageFormat::Png, "GNOME PipeWire")
    }
}

struct Session {
    bus: Bus,
    path: CString,
}

impl Session {
    fn open_remote(&self) -> Result<OwnedFd> {
        let params = Variant::parse(&format!(
            "(objectpath '{}', @a{{sv}} {{}})",
            self.path.to_string_lossy()
        ))?;
        let mut error = null_mut();
        let mut list = null_mut();
        // SAFETY: Arguments are live through the synchronous call. The reply and FD list
        // are returned with owned references. We open a fresh remote for each one-frame job.
        let reply = unsafe {
            g_dbus_connection_call_with_unix_fd_list_sync(
                self.bus.0.raw(),
                PORTAL.as_ptr(),
                DESKTOP.as_ptr(),
                SCREENCAST.as_ptr(),
                c"OpenPipeWireRemote".as_ptr(),
                params.raw(),
                c"(h)".as_ptr(),
                0,
                3000,
                null_mut(),
                &mut list,
                null_mut(),
                &mut error,
            )
        };
        let reply = Variant::returned(reply, error)?;
        let list = Object(
            NonNull::new(list)
                .ok_or_else(|| Error::new("The portal returned no PipeWire descriptor"))?,
        );
        let index = reply.child(0)?;
        let mut error = null_mut();
        // SAFETY: The D-Bus reply is typed (h); get returns a duplicated, owned descriptor.
        let fd = unsafe {
            g_unix_fd_list_get(list.raw(), g_variant_get_handle(index.raw()), &mut error)
        };
        if fd < 0 {
            return Err(gerror(error));
        }
        // SAFETY: The successful call returned a new descriptor and transferred ownership.
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.bus.call(
            &self.path,
            c"org.freedesktop.portal.Session",
            c"Close",
            "()",
            c"()",
        );
    }
}

struct Object(NonNull<c_void>);

impl Object {
    fn raw(&self) -> Ptr {
        self.0.as_ptr()
    }
}

impl Drop for Object {
    fn drop(&mut self) {
        // SAFETY: Object owns one GObject reference.
        unsafe { g_object_unref(self.raw()) };
    }
}

struct Bus(Object);

impl Bus {
    fn connect() -> Result<Self> {
        let mut error = null_mut();
        // SAFETY: The error out pointer is live and 2 selects the session bus.
        let connection = unsafe { g_bus_get_sync(2, null_mut(), &mut error) };
        Ok(Self(Object(
            NonNull::new(connection).ok_or_else(|| gerror(error))?,
        )))
    }

    fn call(
        &self,
        path: &CStr,
        interface: &CStr,
        method: &CStr,
        args: &str,
        reply_type: &CStr,
    ) -> Result<Variant> {
        let args = Variant::parse(args)?;
        let mut error = null_mut();
        // SAFETY: The connection, NUL-terminated arguments and variant outlive the synchronous call.
        let reply = unsafe {
            g_dbus_connection_call_sync(
                self.0.raw(),
                PORTAL.as_ptr(),
                path.as_ptr(),
                interface.as_ptr(),
                method.as_ptr(),
                args.raw(),
                reply_type.as_ptr(),
                0,
                3000,
                null_mut(),
                &mut error,
            )
        };
        Variant::returned(reply, error)
    }

    fn request(
        &self,
        method: &CStr,
        token: &str,
        args: impl FnOnce(&str) -> String,
    ) -> Result<Variant> {
        // SAFETY: The connection is registered with the session bus, so its unique name is live.
        let name = unsafe { CStr::from_ptr(g_dbus_connection_get_unique_name(self.0.raw())) }
            .to_string_lossy();
        let sender = name.trim_start_matches(':').replace('.', "_");
        let path = CString::new(format!(
            "/org/freedesktop/portal/desktop/request/{sender}/{token}"
        ))
        .map_err(portal_error)?;
        let mut state = Response::new()?;
        let data = std::ptr::addr_of_mut!(state).cast();
        // SAFETY: The callbacks run on this thread's GLib context. The subscription is
        // removed before state or path is dropped, including when the method fails.
        let subscription = unsafe {
            g_dbus_connection_signal_subscribe(
                self.0.raw(),
                PORTAL.as_ptr(),
                c"org.freedesktop.portal.Request".as_ptr(),
                c"Response".as_ptr(),
                path.as_ptr(),
                null(),
                0,
                received,
                data,
                None,
            )
        };
        let _subscription = Subscription {
            bus: self,
            id: subscription,
        };
        let actual = self
            .call(DESKTOP, SCREENCAST, method, &args(token), c"(o)")?
            .child(0)?
            .string()?;
        if actual.as_bytes() != path.as_bytes() {
            return Err(Error::new(
                "The ScreenCast portal returned an unexpected request path",
            ));
        }
        if state.reply.is_none() {
            // SAFETY: Both callbacks execute on the capture thread's GLib loop. The timeout
            // removes itself on expiry and is removed here when a portal reply arrives first.
            unsafe {
                let timer = g_timeout_add_seconds(120, expired, data);
                g_main_loop_run(state.loop_.as_ptr());
                if !state.timed_out {
                    g_source_remove(timer);
                }
            }
        }
        let reply = state
            .reply
            .take()
            .ok_or_else(|| Error::new("The GNOME share dialog timed out"))?;
        if !reply.is(c"(ua{sv})") {
            return Err(Error::new(
                "The ScreenCast portal returned an invalid response",
            ));
        }
        if reply.child(0)?.uint()? != 0 {
            return Err(Error::new("GNOME screen sharing was cancelled or denied"));
        }
        reply.child(1)
    }
}

struct Subscription<'a> {
    bus: &'a Bus,
    id: c_uint,
}
impl Drop for Subscription<'_> {
    fn drop(&mut self) {
        // SAFETY: The subscription was created on the current thread and the bus outlives it.
        unsafe { g_dbus_connection_signal_unsubscribe(self.bus.0.raw(), self.id) };
    }
}

struct Response {
    loop_: NonNull<c_void>,
    reply: Option<Variant>,
    timed_out: bool,
}

impl Response {
    fn new() -> Result<Self> {
        // SAFETY: A null context selects the default GLib context, driven only here.
        let loop_ = unsafe { g_main_loop_new(null_mut(), 0) };
        let loop_ = NonNull::new(loop_)
            .ok_or_else(|| Error::new("Could not create the portal event loop"))?;
        Ok(Self {
            loop_,
            reply: None,
            timed_out: false,
        })
    }
}

impl Drop for Response {
    fn drop(&mut self) {
        // SAFETY: Response owns one GMainLoop reference and its callbacks have been removed.
        unsafe { g_main_loop_unref(self.loop_.as_ptr()) };
    }
}

extern "C" fn received(
    _: Ptr,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    _: *const c_char,
    value: Ptr,
    data: Ptr,
) {
    // SAFETY: Bus::request keeps Response alive on this thread until unsubscribe. The
    // signal's borrowed variant is retained before we return to GLib.
    unsafe {
        let state = &mut *data.cast::<Response>();
        state.reply = NonNull::new(g_variant_ref(value)).map(Variant);
        g_main_loop_quit(state.loop_.as_ptr());
    }
}

extern "C" fn expired(data: Ptr) -> c_int {
    // SAFETY: Bus::request owns the timeout and keeps its state alive until removal.
    unsafe {
        let state = &mut *data.cast::<Response>();
        state.timed_out = true;
        g_main_loop_quit(state.loop_.as_ptr());
    }
    0
}

struct Variant(NonNull<c_void>);

impl Variant {
    fn raw(&self) -> Ptr {
        self.0.as_ptr()
    }

    fn returned(value: Ptr, error: *mut GError) -> Result<Self> {
        NonNull::new(value).map(Self).ok_or_else(|| gerror(error))
    }

    fn parse(text: &str) -> Result<Self> {
        let text = CString::new(text).map_err(portal_error)?;
        let mut error = null_mut();
        // SAFETY: The text is NUL-terminated, and successful parse returns an owned variant.
        let value =
            unsafe { g_variant_parse(null(), text.as_ptr(), null(), null_mut(), &mut error) };
        let value = Self::returned(value, error)?;
        // SAFETY: Sink a possible floating reference before handing it to D-Bus.
        unsafe { g_variant_take_ref(value.raw()) };
        Ok(value)
    }

    fn is(&self, signature: &CStr) -> bool {
        // SAFETY: The returned type string is borrowed from the live variant.
        unsafe { CStr::from_ptr(g_variant_get_type_string(self.raw())) == signature }
    }

    fn child(&self, index: usize) -> Result<Self> {
        // SAFETY: Callers only index known containers after validating the enclosing signature.
        let value = unsafe {
            if index < g_variant_n_children(self.raw()) {
                g_variant_get_child_value(self.raw(), index)
            } else {
                null_mut()
            }
        };
        NonNull::new(value)
            .map(Self)
            .ok_or_else(|| Error::new("The ScreenCast portal omitted a response field"))
    }

    fn lookup(&self, key: &CStr) -> Result<Self> {
        // SAFETY: This method is used on the response's verified a{sv} dictionary.
        let value = unsafe { g_variant_lookup_value(self.raw(), key.as_ptr(), null()) };
        NonNull::new(value)
            .map(Self)
            .ok_or_else(|| Error::new(format!("The portal omitted {}", key.to_string_lossy())))
    }

    fn unbox(&self) -> Result<Self> {
        if !self.is(c"v") {
            return Err(Error::new("The portal returned an invalid variant"));
        }
        // SAFETY: The validated variant has signature v and the result is owned.
        Self::returned(unsafe { g_variant_get_variant(self.raw()) }, null_mut())
    }

    fn uint(&self) -> Result<u32> {
        if !self.is(c"u") {
            return Err(Error::new("The portal returned an invalid integer"));
        }
        // SAFETY: The variant is a uint32.
        Ok(unsafe { g_variant_get_uint32(self.raw()) })
    }

    fn string(&self) -> Result<String> {
        if !self.is(c"s") && !self.is(c"o") {
            return Err(Error::new("The portal returned an invalid string"));
        }
        // SAFETY: The variant is a string or object path with a borrowed, NUL-terminated payload.
        Ok(
            unsafe { CStr::from_ptr(g_variant_get_string(self.raw(), null_mut())) }
                .to_string_lossy()
                .into_owned(),
        )
    }
}

impl Drop for Variant {
    fn drop(&mut self) {
        // SAFETY: Variant owns one GVariant reference.
        unsafe { g_variant_unref(self.raw()) };
    }
}

fn portal_error(error: impl std::fmt::Display) -> Error {
    Error::new(format!("GNOME ScreenCast portal: {error}"))
}

fn gerror(error: *mut GError) -> Error {
    if error.is_null() {
        return Error::new("GNOME ScreenCast portal failed");
    }
    // SAFETY: The caller transfers a GError with a valid C message. Free it after copying.
    unsafe {
        let detail = CStr::from_ptr((*error).message)
            .to_string_lossy()
            .into_owned();
        g_error_free(error);
        portal_error(detail)
    }
}

#[repr(C)]
struct GError {
    domain: c_uint,
    code: c_int,
    message: *mut c_char,
}

#[link(name = "gio-2.0")]
extern "C" {
    fn g_bus_get_sync(kind: c_int, cancellable: Ptr, error: *mut *mut GError) -> Ptr;
    fn g_dbus_connection_get_unique_name(connection: Ptr) -> *const c_char;
    fn g_dbus_connection_call_sync(
        connection: Ptr,
        service: *const c_char,
        path: *const c_char,
        interface: *const c_char,
        method: *const c_char,
        params: Ptr,
        reply_type: *const c_char,
        flags: c_int,
        timeout: c_int,
        cancellable: Ptr,
        error: *mut *mut GError,
    ) -> Ptr;
    fn g_dbus_connection_call_with_unix_fd_list_sync(
        connection: Ptr,
        service: *const c_char,
        path: *const c_char,
        interface: *const c_char,
        method: *const c_char,
        params: Ptr,
        reply_type: *const c_char,
        flags: c_int,
        timeout: c_int,
        list: Ptr,
        out_list: *mut Ptr,
        cancellable: Ptr,
        error: *mut *mut GError,
    ) -> Ptr;
    fn g_unix_fd_list_get(list: Ptr, index: c_int, error: *mut *mut GError) -> c_int;
    fn g_dbus_connection_signal_subscribe(
        connection: Ptr,
        sender: *const c_char,
        interface: *const c_char,
        member: *const c_char,
        path: *const c_char,
        arg0: *const c_char,
        flags: c_int,
        callback: extern "C" fn(
            Ptr,
            *const c_char,
            *const c_char,
            *const c_char,
            *const c_char,
            Ptr,
            Ptr,
        ),
        data: Ptr,
        cleanup: Option<extern "C" fn(Ptr)>,
    ) -> c_uint;
    fn g_dbus_connection_signal_unsubscribe(connection: Ptr, subscription: c_uint);
}

#[link(name = "gobject-2.0")]
extern "C" {
    fn g_object_unref(object: Ptr);
}

#[link(name = "glib-2.0")]
extern "C" {
    fn g_variant_parse(
        kind: *const c_char,
        text: *const c_char,
        limit: *const c_char,
        end: *mut *const c_char,
        error: *mut *mut GError,
    ) -> Ptr;
    fn g_variant_get_type_string(variant: Ptr) -> *const c_char;
    fn g_variant_take_ref(variant: Ptr) -> Ptr;
    fn g_variant_ref(variant: Ptr) -> Ptr;
    fn g_variant_unref(variant: Ptr);
    fn g_variant_n_children(variant: Ptr) -> usize;
    fn g_variant_get_child_value(variant: Ptr, index: usize) -> Ptr;
    fn g_variant_lookup_value(variant: Ptr, key: *const c_char, expected: *const c_char) -> Ptr;
    fn g_variant_get_variant(variant: Ptr) -> Ptr;
    fn g_variant_get_uint32(variant: Ptr) -> u32;
    fn g_variant_get_handle(variant: Ptr) -> c_int;
    fn g_variant_get_string(variant: Ptr, len: *mut usize) -> *const c_char;
    fn g_main_loop_new(context: Ptr, running: c_int) -> Ptr;
    fn g_main_loop_run(loop_: Ptr);
    fn g_main_loop_quit(loop_: Ptr);
    fn g_main_loop_unref(loop_: Ptr);
    fn g_timeout_add_seconds(
        seconds: c_uint,
        callback: extern "C" fn(Ptr) -> c_int,
        data: Ptr,
    ) -> c_uint;
    fn g_source_remove(source: c_uint) -> c_int;
    fn g_error_free(error: *mut GError);
}

extern "C" {
    fn dup2(old: c_int, new: c_int) -> c_int;
    fn fcntl(fd: c_int, operation: c_int, ...) -> c_int;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_window_source_and_stream_from_portal_variants() {
        let properties = Variant::parse("(<uint32 3>,)").unwrap();
        assert_eq!(
            properties
                .child(0)
                .unwrap()
                .unbox()
                .unwrap()
                .uint()
                .unwrap(),
            3
        );

        let reply = Variant::parse("(uint32 0, {'streams': <[(uint32 42, @a{sv} {})]>})").unwrap();
        assert!(reply.is(c"(ua{sv})"));
        let streams = reply.child(1).unwrap().lookup(c"streams").unwrap();
        assert!(streams.is(c"a(ua{sv})"));
        assert_eq!(
            streams.child(0).unwrap().child(0).unwrap().uint().unwrap(),
            42
        );
        assert!(streams.child(1).is_err());
    }
}
