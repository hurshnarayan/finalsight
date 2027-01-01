use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{addr_of_mut, null_mut, NonNull};

use finalsight_core::{CaptureKind, GnomeSessionKind, GnomeStealthState};

const CURSOR_SERVICE: &CStr = c"io.github.hurshnarayan.Finalsight.Cursor";
const CURSOR_PATH: &CStr = c"/io/github/hurshnarayan/Finalsight/Cursor";
const STEALTH_IFACE: &CStr = c"io.github.hurshnarayan.Finalsight.Stealth";

const MUTTER_EXCLUSION_SERVICE: &CStr = c"org.gnome.Mutter.CaptureExclusion";
const MUTTER_EXCLUSION_PATH: &CStr = c"/org/gnome/Mutter/CaptureExclusion";
const DBUS_PROPS_IFACE: &CStr = c"org.freedesktop.DBus.Properties";

const EXTENSION_UUID: &str = "finalsight-cursor@hurshnarayan.github.io";
const CALL_NO_AUTO_START: c_int = 1;

struct BusConn(NonNull<c_void>);

impl BusConn {
    fn session() -> Option<Self> {
        // SAFETY: 2 is G_BUS_TYPE_SESSION. Optional parameters are null.
        let raw = unsafe { g_bus_get_sync(2, null_mut(), null_mut()) };
        NonNull::new(raw).map(Self)
    }

    fn unique_name(&self) -> Option<String> {
        // SAFETY: `self.0` is an active GDBusConnection; returned pointer is owned by the connection.
        let ptr = unsafe { g_dbus_connection_get_unique_name(self.0.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        // SAFETY: Valid NUL-terminated UTF-8 C string from GIO.
        unsafe { CStr::from_ptr(ptr) }
            .to_str()
            .ok()
            .map(str::to_owned)
    }

    fn call_sync(
        &self,
        bus_name: &CStr,
        path: &CStr,
        iface: &CStr,
        method: &CStr,
        params: *mut c_void,
        reply_type: *const c_char,
        timeout_ms: c_int,
    ) -> Option<NonNull<c_void>> {
        // SAFETY: Connection and CStr parameters are valid and live through the synchronous call.
        let reply = unsafe {
            g_dbus_connection_call_sync(
                self.0.as_ptr(),
                bus_name.as_ptr(),
                path.as_ptr(),
                iface.as_ptr(),
                method.as_ptr(),
                params,
                reply_type,
                CALL_NO_AUTO_START,
                timeout_ms,
                null_mut(),
                null_mut(),
            )
        };
        NonNull::new(reply)
    }
}

impl Drop for BusConn {
    fn drop(&mut self) {
        // SAFETY: Owned GObject reference acquired from g_bus_get_sync.
        unsafe { g_object_unref(self.0.as_ptr()) };
    }
}

/// Optional Layer 3 capture exclusion connection (`org.gnome.Mutter.CaptureExclusion`).
/// Held alive for the process lifetime when patched Mutter confirms `Effective == true`.
pub struct Layer3Exclusion {
    _conn: Option<BusConn>,
    effective: bool,
}

impl Layer3Exclusion {
    pub fn probe(session: GnomeSessionKind) -> Self {
        if session != GnomeSessionKind::Wayland {
            return Self {
                _conn: None,
                effective: false,
            };
        }
        let Some(conn) = BusConn::session() else {
            return Self {
                _conn: None,
                effective: false,
            };
        };
        let Some(call_reply) = conn.call_sync(
            MUTTER_EXCLUSION_SERVICE,
            MUTTER_EXCLUSION_PATH,
            MUTTER_EXCLUSION_SERVICE,
            c"ExcludeClient",
            null_mut(),
            c"()".as_ptr(),
            350,
        ) else {
            return Self {
                _conn: None,
                effective: false,
            };
        };
        // SAFETY: Owned GVariant tuple returned from ExcludeClient.
        unsafe { g_variant_unref(call_reply.as_ptr()) };

        // SAFETY: Valid C string format and owned string pointers for Properties.Get('(ss)').
        let args = unsafe {
            g_variant_new(
                c"(ss)".as_ptr(),
                MUTTER_EXCLUSION_SERVICE.as_ptr(),
                c"Effective".as_ptr(),
            )
        };
        let effective = if !args.is_null() {
            if let Some(prop_reply) = conn.call_sync(
                MUTTER_EXCLUSION_SERVICE,
                MUTTER_EXCLUSION_PATH,
                DBUS_PROPS_IFACE,
                c"Get",
                args,
                c"(v)".as_ptr(),
                350,
            ) {
                let mut boxed: *mut c_void = null_mut();
                // SAFETY: GLib validated reply signature is `(v)`.
                unsafe {
                    g_variant_get(prop_reply.as_ptr(), c"(v)".as_ptr(), addr_of_mut!(boxed));
                }
                let result = if !boxed.is_null() {
                    // SAFETY: `boxed` is a valid GVariant owned by `g_variant_get`.
                    let is_bool = unsafe { g_variant_is_of_type(boxed, c"b".as_ptr()) } != 0;
                    let val = if is_bool {
                        // SAFETY: Type verified to be `b`.
                        unsafe { g_variant_get_boolean(boxed) != 0 }
                    } else {
                        false
                    };
                    // SAFETY: Release inner boxed GVariant.
                    unsafe { g_variant_unref(boxed) };
                    val
                } else {
                    false
                };
                // SAFETY: Release outer reply GVariant.
                unsafe { g_variant_unref(prop_reply.as_ptr()) };
                result
            } else {
                false
            }
        } else {
            false
        };

        Self {
            _conn: effective.then_some(conn),
            effective,
        }
    }

    pub const fn is_effective(&self) -> bool {
        self.effective
    }
}

/// D-Bus client for the GNOME Shell Finalsight Cursor & Stealth extension (`Layers 1 & 2`).
pub struct GnomeStealthClient {
    conn: BusConn,
    sender: String,
    session: GnomeSessionKind,
}

impl GnomeStealthClient {
    pub fn connect(session: GnomeSessionKind) -> Option<Self> {
        let conn = BusConn::session()?;
        let sender = conn.unique_name()?;
        Some(Self {
            conn,
            sender,
            session,
        })
    }

    pub fn register_client(&self, wm_class: &str, enable_layer2: bool) -> bool {
        let Ok(c_sender) = CString::new(self.sender.as_str()) else {
            return false;
        };
        let Ok(c_class) = CString::new(wm_class) else {
            return false;
        };
        let l2: c_int = i32::from(enable_layer2 && self.session == GnomeSessionKind::Wayland);
        // SAFETY: Valid C strings matching `(ssb)` signature.
        let params =
            unsafe { g_variant_new(c"(ssb)".as_ptr(), c_sender.as_ptr(), c_class.as_ptr(), l2) };
        if params.is_null() {
            return false;
        }
        let Some(reply) = self.conn.call_sync(
            CURSOR_SERVICE,
            CURSOR_PATH,
            STEALTH_IFACE,
            c"RegisterClient",
            params,
            c"(b)".as_ptr(),
            350,
        ) else {
            return false;
        };
        let mut ok: c_int = 0;
        // SAFETY: Reply signature `(b)` validated by GIO.
        unsafe {
            g_variant_get(reply.as_ptr(), c"(b)".as_ptr(), addr_of_mut!(ok));
            g_variant_unref(reply.as_ptr());
        }
        ok != 0
    }

    pub fn set_auto_hide(&self, enabled: bool) {
        // SAFETY: `(b)` takes one gboolean (`c_int`).
        let params = unsafe { g_variant_new(c"(b)".as_ptr(), c_int::from(enabled)) };
        if let Some(reply) = self.conn.call_sync(
            CURSOR_SERVICE,
            CURSOR_PATH,
            STEALTH_IFACE,
            c"SetAutoHide",
            params,
            c"()".as_ptr(),
            250,
        ) {
            // SAFETY: Release empty tuple reply.
            unsafe { g_variant_unref(reply.as_ptr()) };
        }
    }

    pub fn set_layer3_active(&self, active: bool) {
        // SAFETY: `(b)` takes one gboolean (`c_int`).
        let params = unsafe { g_variant_new(c"(b)".as_ptr(), c_int::from(active)) };
        if let Some(reply) = self.conn.call_sync(
            CURSOR_SERVICE,
            CURSOR_PATH,
            STEALTH_IFACE,
            c"SetLayer3Active",
            params,
            c"()".as_ptr(),
            250,
        ) {
            // SAFETY: Release empty tuple reply.
            unsafe { g_variant_unref(reply.as_ptr()) };
        }
    }

    pub fn set_capture_kind_hint(&self, kind: CaptureKind) {
        let Ok(c_kind) = CString::new(kind.as_str()) else {
            return;
        };
        // SAFETY: `(s)` takes one NUL-terminated C string.
        let params = unsafe { g_variant_new(c"(s)".as_ptr(), c_kind.as_ptr()) };
        if let Some(reply) = self.conn.call_sync(
            CURSOR_SERVICE,
            CURSOR_PATH,
            STEALTH_IFACE,
            c"SetCaptureKindHint",
            params,
            c"()".as_ptr(),
            250,
        ) {
            // SAFETY: Release empty tuple reply.
            unsafe { g_variant_unref(reply.as_ptr()) };
        }
    }

    pub fn peek(&self, seconds: u32) -> Option<bool> {
        // SAFETY: `(u)` takes one guint32 (`c_uint`).
        let params = unsafe { g_variant_new(c"(u)".as_ptr(), seconds as c_uint) };
        let reply = self.conn.call_sync(
            CURSOR_SERVICE,
            CURSOR_PATH,
            STEALTH_IFACE,
            c"Peek",
            params,
            c"(b)".as_ptr(),
            350,
        )?;
        let mut peeking: c_int = 0;
        // SAFETY: `(b)` validated by GIO.
        unsafe {
            g_variant_get(reply.as_ptr(), c"(b)".as_ptr(), addr_of_mut!(peeking));
            g_variant_unref(reply.as_ptr());
        }
        Some(peeking != 0)
    }

    pub fn query_state(
        &self,
        auto_hide_enabled: bool,
        layer3_effective: bool,
        repair_hint: Option<String>,
    ) -> GnomeStealthState {
        let Some(reply) = self.conn.call_sync(
            CURSOR_SERVICE,
            CURSOR_PATH,
            STEALTH_IFACE,
            c"GetState",
            null_mut(),
            c"(bssbsbb)".as_ptr(),
            300,
        ) else {
            return GnomeStealthState {
                session: self.session,
                extension_running: false,
                auto_hide_enabled,
                layer2_active: false,
                layer3_effective: layer3_effective && self.session == GnomeSessionKind::Wayland,
                capture_kind: CaptureKind::None,
                hidden: false,
                peeking: false,
                repair_hint,
            };
        };

        let mut running: c_int = 0;
        let mut session_ptr: *mut c_char = null_mut();
        let mut kind_ptr: *mut c_char = null_mut();
        let mut hidden: c_int = 0;
        let mut _layer_ptr: *mut c_char = null_mut();
        let mut peeking: c_int = 0;
        let mut layer2_active: c_int = 0;

        // SAFETY: Reply signature `(bssbsbb)` was validated by GIO before unboxing.
        unsafe {
            g_variant_get(
                reply.as_ptr(),
                c"(bssbsbb)".as_ptr(),
                addr_of_mut!(running),
                addr_of_mut!(session_ptr),
                addr_of_mut!(kind_ptr),
                addr_of_mut!(hidden),
                addr_of_mut!(_layer_ptr),
                addr_of_mut!(peeking),
                addr_of_mut!(layer2_active),
            );
        }

        let session = if !session_ptr.is_null() {
            // SAFETY: Allocated NUL-terminated string from g_variant_get.
            let s = unsafe { CStr::from_ptr(session_ptr) }
                .to_str()
                .unwrap_or("wayland");
            if s.eq_ignore_ascii_case("x11") {
                GnomeSessionKind::X11
            } else {
                GnomeSessionKind::Wayland
            }
        } else {
            self.session
        };
        let capture_kind = if !kind_ptr.is_null() {
            // SAFETY: Allocated NUL-terminated string from g_variant_get.
            let s = unsafe { CStr::from_ptr(kind_ptr) }
                .to_str()
                .unwrap_or("unknown");
            CaptureKind::parse(s)
        } else {
            CaptureKind::Unknown
        };

        // SAFETY: Strings extracted by `g_variant_get` (`s` format) must be freed with `g_free`.
        unsafe {
            if !session_ptr.is_null() {
                g_free(session_ptr.cast());
            }
            if !kind_ptr.is_null() {
                g_free(kind_ptr.cast());
            }
            if !_layer_ptr.is_null() {
                g_free(_layer_ptr.cast());
            }
            g_variant_unref(reply.as_ptr());
        }

        GnomeStealthState {
            session,
            extension_running: running != 0,
            auto_hide_enabled,
            layer2_active: layer2_active != 0 && session == GnomeSessionKind::Wayland,
            layer3_effective: layer3_effective && session == GnomeSessionKind::Wayland,
            capture_kind,
            hidden: hidden != 0,
            peeking: peeking != 0,
            repair_hint,
        }
    }
}

/// Enable (and if needed install to `~/.local/share/gnome-shell/extensions/`) the bundled extension.
/// Returns `Ok(true)` if the D-Bus service is live afterward, `Ok(false)` if a GNOME re-login is needed.
pub fn repair_gnome_extension(allow_user_override: bool) -> Result<bool, String> {
    if BusConn::session()
        .and_then(|conn| {
            conn.call_sync(
                CURSOR_SERVICE,
                CURSOR_PATH,
                STEALTH_IFACE,
                c"GetState",
                null_mut(),
                c"(bssbsbb)".as_ptr(),
                200,
            )
            .map(|r| unsafe { g_variant_unref(r.as_ptr()) })
        })
        .is_some()
    {
        return Ok(true);
    }

    if allow_user_override {
        let _ = Command::new("/usr/bin/gsettings")
            .args(["set", "org.gnome.shell", "disable-user-extensions", "false"])
            .stderr(Stdio::null())
            .status();
    }

    let system_dir = Path::new("/usr/share/gnome-shell/extensions").join(EXTENSION_UUID);
    let user_dir = user_extension_dir().join(EXTENSION_UUID);
    let mut installed_fresh = false;
    if !system_dir.join("extension.js").is_file() && !user_dir.join("extension.js").is_file() {
        if let Some(src_dir) = find_bundled_extension_dir() {
            fs::create_dir_all(&user_dir)
                .map_err(|e| format!("Could not create {}: {e}", user_dir.display()))?;
            for name in ["extension.js", "metadata.json"] {
                fs::copy(src_dir.join(name), user_dir.join(name))
                    .map_err(|e| format!("Could not copy {name} to {}: {e}", user_dir.display()))?;
            }
            installed_fresh = true;
        }
    }

    let _ = Command::new("/usr/bin/gnome-extensions")
        .args(["enable", EXTENSION_UUID])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();

    let enabled = Command::new("/usr/bin/gdbus")
        .args([
            "call",
            "--session",
            "--timeout",
            "2",
            "--dest",
            "org.gnome.Shell.Extensions",
            "--object-path",
            "/org/gnome/Shell/Extensions",
            "--method",
            "org.gnome.Shell.Extensions.EnableExtension",
            EXTENSION_UUID,
        ])
        .stderr(Stdio::null())
        .output();

    if let Ok(out) = enabled {
        if out.status.success() && out.stdout.trim_ascii() == b"(true,)" {
            let ready = Command::new("/usr/bin/gdbus")
                .args([
                    "wait",
                    "--session",
                    "--timeout",
                    "2",
                    "io.github.hurshnarayan.Finalsight.Cursor",
                ])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            if ready.is_ok_and(|s| s.success()) {
                return Ok(true);
            }
        }
    }

    if installed_fresh {
        Err("Extension copied to ~/.local/share/gnome-shell/extensions; log out and back in once so GNOME loads it.".into())
    } else {
        Err("Enable 'Finalsight Cursor & Stealth' in GNOME Extensions (or log out and back in once after install).".into())
    }
}

fn user_extension_dir() -> PathBuf {
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(data_home).join("gnome-shell/extensions")
    } else if let Some(home) = std::env::var_os("HOME") {
        PathBuf::from(home).join(".local/share/gnome-shell/extensions")
    } else {
        PathBuf::from(".local/share/gnome-shell/extensions")
    }
}

fn find_bundled_extension_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().take(5) {
            candidates.push(
                ancestor
                    .join("integrations/gnome-shell")
                    .join(EXTENSION_UUID),
            );
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("integrations/gnome-shell").join(EXTENSION_UUID));
    }
    candidates
        .into_iter()
        .find(|dir| dir.join("extension.js").is_file() && dir.join("metadata.json").is_file())
}

#[link(name = "gio-2.0")]
extern "C" {
    fn g_bus_get_sync(
        bus_type: c_int,
        cancellable: *mut c_void,
        error: *mut *mut c_void,
    ) -> *mut c_void;
    fn g_dbus_connection_get_unique_name(connection: *mut c_void) -> *const c_char;
    fn g_dbus_connection_call_sync(
        connection: *mut c_void,
        bus_name: *const c_char,
        object_path: *const c_char,
        interface: *const c_char,
        method: *const c_char,
        parameters: *mut c_void,
        reply_type: *const c_char,
        flags: c_int,
        timeout_ms: c_int,
        cancellable: *mut c_void,
        error: *mut *mut c_void,
    ) -> *mut c_void;
}

#[link(name = "gobject-2.0")]
extern "C" {
    fn g_object_unref(object: *mut c_void);
}

#[link(name = "glib-2.0")]
extern "C" {
    fn g_variant_new(format: *const c_char, ...) -> *mut c_void;
    fn g_variant_get(value: *mut c_void, format: *const c_char, ...);
    fn g_variant_is_of_type(value: *mut c_void, type_string: *const c_char) -> c_int;
    fn g_variant_get_boolean(value: *mut c_void) -> c_int;
    fn g_variant_unref(value: *mut c_void);
    fn g_free(mem: *mut c_void);
}
