mod shortcuts;

pub use shortcuts::{PortalIdentity, PortalShortcut, PortalShortcutEvent, PortalShortcuts};

use std::cell::Cell;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut, NonNull};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use finalsight_core::{Capture, Error, MonitorId, Rect, Result, RgbaImage};
use image::ImageFormat;

use crate::{executable, read_frame};

const PORTAL: &CStr = c"org.freedesktop.portal.Desktop";
const DESKTOP: &CStr = c"/org/freedesktop/portal/desktop";
const SCREENCAST: &CStr = c"org.freedesktop.portal.ScreenCast";
const WINDOW_SOURCE: u32 = 2;
const FD_FOR_CHILD: c_int = 3;
type Ptr = *mut c_void;

pub struct PortalProbe {
    gst: PathBuf,
    timeout: PathBuf,
}

pub struct PortalCapture {
    session: Session,
    node: u32,
    includes_overlay: bool,
    gst: PathBuf,
    timeout: PathBuf,
}

impl PortalCapture {
    pub fn includes_overlay(&self) -> bool {
        self.includes_overlay
    }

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
        Ok(PortalProbe { gst, timeout })
    }
}

impl PortalProbe {
    /// Open a new source while the caller retains any existing authorized capture.
    pub fn authorize(&self) -> Result<PortalCapture> {
        let context = Context::new()?;
        context.with_default(|| PortalCapture::authorize(&context, self))
    }
}

impl PortalCapture {
    fn authorize(context: &Context, probe: &PortalProbe) -> Result<Self> {
        let session = Session::create(context, SCREENCAST)?;
        session.bus.request(context, SCREENCAST, c"SelectSources", |token| {
            format!("(objectpath '{}', {{'handle_token': <'{token}'>, 'types': <uint32 3>, 'multiple': <false>}})",
                session.path.to_string_lossy())
        })?;
        let started = session
            .bus
            .request(context, SCREENCAST, c"Start", |token| {
                format!(
                    "(objectpath '{}', '', {{'handle_token': <'{token}'>}})",
                    session.path.to_string_lossy()
                )
            })?;
        let streams = started.lookup(c"streams")?;
        if !streams.is(c"a(ua{sv})") {
            return Err(Error::new("The portal supplied an invalid stream list"));
        }
        let stream = streams.child(0)?;
        let node = stream.child(0)?.uint()?;
        let source_type = stream
            .child(1)?
            .lookup(c"source_type")
            .and_then(|value| value.uint());
        Ok(PortalCapture {
            session,
            node,
            includes_overlay: !matches!(source_type, Ok(WINDOW_SOURCE)),
            gst: probe.gst.clone(),
            timeout: probe.timeout.clone(),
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
    fn create(context: &Context, interface: &CStr) -> Result<Self> {
        let bus = Bus::connect()?;
        let created = bus.request(context, interface, c"CreateSession", |token| {
            format!(
                "({{'handle_token': <'{token}'>, 'session_handle_token': <'session_{token}'>}},)"
            )
        })?;
        let handle = created.lookup(c"session_handle")?.string()?;
        if !handle.starts_with("/org/freedesktop/portal/desktop/session/")
            || !handle
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'_'))
        {
            return Err(Error::new("The portal supplied an invalid session path"));
        }
        Ok(Self {
            bus,
            path: CString::new(handle).map_err(portal_error)?,
        })
    }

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
        context: &Context,
        interface: &CStr,
        method: &CStr,
        args: impl FnOnce(&str) -> String,
    ) -> Result<Variant> {
        static NEXT_REQUEST: AtomicU64 = AtomicU64::new(0);
        let token = format!(
            "finalsight_{}",
            NEXT_REQUEST.fetch_add(1, Ordering::Relaxed)
        );
        // SAFETY: The connection is registered with the session bus, so its unique name is live.
        let name = unsafe { CStr::from_ptr(g_dbus_connection_get_unique_name(self.0.raw())) }
            .to_string_lossy();
        let sender = name.trim_start_matches(':').replace('.', "_");
        let path = CString::new(format!(
            "/org/freedesktop/portal/desktop/request/{sender}/{token}"
        ))
        .map_err(portal_error)?;
        let reply = Cell::new(None::<Variant>);
        // SAFETY: reply stays on this thread until the subscription is removed. The context
        // dispatches only on this thread, and the signal callback writes through Cell.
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
                std::ptr::from_ref(&reply).cast_mut().cast(),
                None,
            )
        };
        let _subscription = Subscription {
            bus: self,
            id: subscription,
        };
        let actual = self
            .call(DESKTOP, interface, method, &args(&token), c"(o)")?
            .child(0)?
            .string()?;
        if actual.as_bytes() != path.as_bytes() {
            return Err(Error::new("The portal returned an unexpected request path"));
        }
        let timed_out = Cell::new(false);
        let _timeout = Timeout::attach(context, &timed_out)?;
        let reply = loop {
            if let Some(reply) = reply.take() {
                break reply;
            }
            if timed_out.get() || !context.iterate() {
                let _ = self.call(
                    &path,
                    c"org.freedesktop.portal.Request",
                    c"Close",
                    "()",
                    c"()",
                );
                return Err(Error::new(if timed_out.get() {
                    "The GNOME permission dialog timed out"
                } else {
                    "The portal request was closed"
                }));
            }
        };
        if !reply.is(c"(ua{sv})") {
            return Err(Error::new("The portal returned an invalid response"));
        }
        if reply.child(0)?.uint()? != 0 {
            let message = if interface == SCREENCAST {
                "GNOME screen sharing was cancelled or denied"
            } else {
                "GNOME shortcuts were cancelled or denied"
            };
            return Err(Error::new(message));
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

/// One GLib context per portal worker. Only its owning thread may dispatch.
struct Context {
    raw: NonNull<c_void>,
    stopped: AtomicBool,
}

// SAFETY: The GMainContext reference is thread-safe. Only the worker iterates it;
// the shortcut handle can set stopped and call GLib's thread-safe wakeup.
unsafe impl Send for Context {}
// SAFETY: See the single-dispatch-thread invariant on Send.
unsafe impl Sync for Context {}

impl Context {
    fn new() -> Result<Self> {
        // SAFETY: A successful call gives us an owned, private context.
        let raw = NonNull::new(unsafe { g_main_context_new() })
            .ok_or_else(|| Error::new("Could not create the portal event context"))?;
        Ok(Self {
            raw,
            stopped: AtomicBool::new(false),
        })
    }

    fn with_default<T>(&self, run: impl FnOnce() -> T) -> T {
        struct Reset<'a>(&'a Context);
        impl Drop for Reset<'_> {
            fn drop(&mut self) {
                // SAFETY: The same thread pops the context it pushed.
                unsafe { g_main_context_pop_thread_default(self.0.raw.as_ptr()) };
            }
        }
        // SAFETY: This context is driven only by the calling thread.
        unsafe { g_main_context_push_thread_default(self.raw.as_ptr()) };
        let _reset = Reset(self);
        run()
    }

    fn iterate(&self) -> bool {
        if self.stopped.load(Ordering::Acquire) {
            return false;
        }
        // SAFETY: The calling thread owns and drives this context.
        unsafe { g_main_context_iteration(self.raw.as_ptr(), 1) };
        !self.stopped.load(Ordering::Acquire)
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        // SAFETY: GLib allows another thread to wake a live context.
        unsafe { g_main_context_wakeup(self.raw.as_ptr()) };
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: Context owns one GMainContext reference.
        unsafe { g_main_context_unref(self.raw.as_ptr()) };
    }
}

struct Timeout<'a> {
    source: NonNull<c_void>,
    _expired: &'a Cell<bool>,
}

impl<'a> Timeout<'a> {
    fn attach(context: &Context, expired: &'a Cell<bool>) -> Result<Self> {
        // SAFETY: The source is attached only to this worker's context. Its callback
        // flag outlives the source, which is destroyed before this scope ends.
        unsafe {
            let source = NonNull::new(g_timeout_source_new_seconds(120))
                .ok_or_else(|| Error::new("Could not create the portal timeout"))?;
            g_source_set_callback(
                source.as_ptr(),
                expire,
                std::ptr::from_ref(expired).cast_mut().cast(),
                None,
            );
            g_source_attach(source.as_ptr(), context.raw.as_ptr());
            Ok(Self {
                source,
                _expired: expired,
            })
        }
    }
}

impl Drop for Timeout<'_> {
    fn drop(&mut self) {
        // SAFETY: The flag is still live. Destroy detaches the source before releasing it.
        unsafe {
            g_source_destroy(self.source.as_ptr());
            g_source_unref(self.source.as_ptr());
        }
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
    // SAFETY: Bus::request retains the callback cell until unsubscribe. The
    // signal's borrowed variant is retained before returning to GLib.
    unsafe {
        let reply = &*data.cast::<Cell<Option<Variant>>>();
        reply.set(NonNull::new(g_variant_ref(value)).map(Variant));
    }
}

extern "C" fn expire(data: Ptr) -> c_int {
    // SAFETY: Timeout keeps the callback cell alive until the source is removed.
    unsafe { &*data.cast::<Cell<bool>>() }.set(true);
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
            .ok_or_else(|| Error::new("The portal omitted a response field"))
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
    Error::new(format!("GNOME desktop portal: {error}"))
}

fn gerror(error: *mut GError) -> Error {
    if error.is_null() {
        return Error::new("GNOME desktop portal failed");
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
    fn g_main_context_new() -> Ptr;
    fn g_main_context_unref(context: Ptr);
    fn g_main_context_push_thread_default(context: Ptr);
    fn g_main_context_pop_thread_default(context: Ptr);
    fn g_main_context_iteration(context: Ptr, may_block: c_int) -> c_int;
    fn g_main_context_wakeup(context: Ptr);
    fn g_timeout_source_new_seconds(seconds: c_uint) -> Ptr;
    fn g_source_set_callback(
        source: Ptr,
        callback: extern "C" fn(Ptr) -> c_int,
        data: Ptr,
        cleanup: Option<extern "C" fn(Ptr)>,
    );
    fn g_source_attach(source: Ptr, context: Ptr) -> c_uint;
    fn g_source_destroy(source: Ptr);
    fn g_source_unref(source: Ptr);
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
