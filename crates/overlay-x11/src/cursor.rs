use std::ffi::{c_char, c_int, c_void};
use std::ptr::{addr_of_mut, null_mut, NonNull};

const SERVICE: &std::ffi::CStr = c"io.github.hurshnarayan.Finalsight.Cursor";

/// Read positions from the Finalsight Cursor extension on the session bus.
pub struct GnomePointer(NonNull<c_void>);

impl GnomePointer {
    pub fn connect() -> Option<Self> {
        // SAFETY: 2 selects the session bus. The other arguments are optional.
        let connection = unsafe { g_bus_get_sync(2, null_mut(), null_mut()) };
        let pointer = Self(NonNull::new(connection)?);
        pointer.read(300)?;
        Some(pointer)
    }

    pub fn position(&self, screen: (u32, u32)) -> Option<(f32, f32)> {
        Some(self.read(24)?.in_xwayland(screen))
    }

    fn read(&self, timeout_ms: c_int) -> Option<StagePosition> {
        // SAFETY: The connection is owned for the lifetime of self. All strings
        // are NUL-terminated, and the unused optional arguments are null.
        let reply = unsafe {
            g_dbus_connection_call_sync(
                self.0.as_ptr(),
                SERVICE.as_ptr(),
                c"/io/github/hurshnarayan/Finalsight/Cursor".as_ptr(),
                SERVICE.as_ptr(),
                c"GetPosition".as_ptr(),
                null_mut(),
                c"(iiii)".as_ptr(),
                1, // G_DBUS_CALL_FLAGS_NO_AUTO_START
                timeout_ms,
                null_mut(),
                null_mut(),
            )
        };
        let reply = NonNull::new(reply)?;
        let (mut x, mut y, mut width, mut height) = (0i32, 0i32, 0i32, 0i32);
        // SAFETY: GIO validated the tuple signature before returning the owned
        // reply. Each variadic argument points to a live gint32 output.
        unsafe {
            g_variant_get(
                reply.as_ptr(),
                c"(iiii)".as_ptr(),
                addr_of_mut!(x),
                addr_of_mut!(y),
                addr_of_mut!(width),
                addr_of_mut!(height),
            );
            g_variant_unref(reply.as_ptr());
        }
        StagePosition::checked(x, y, width, height)
    }
}

struct StagePosition {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl StagePosition {
    fn checked(x: i32, y: i32, width: i32, height: i32) -> Option<Self> {
        ((0..width).contains(&x) && (0..height).contains(&y)).then_some(Self {
            x,
            y,
            width,
            height,
        })
    }

    fn in_xwayland(self, (width, height): (u32, u32)) -> (f32, f32) {
        // The XWayland root and logical GNOME stage can use different scales.
        (
            self.x as f32 * (width as f32 / self.width as f32),
            self.y as f32 * (height as f32 / self.height as f32),
        )
    }
}

impl Drop for GnomePointer {
    fn drop(&mut self) {
        // SAFETY: g_bus_get_sync returned one owned GObject reference.
        unsafe { g_object_unref(self.0.as_ptr()) };
    }
}

#[link(name = "gio-2.0")]
extern "C" {
    fn g_bus_get_sync(
        bus_type: c_int,
        cancellable: *mut c_void,
        error: *mut *mut c_void,
    ) -> *mut c_void;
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
    fn g_variant_get(value: *mut c_void, format: *const c_char, ...);
    fn g_variant_unref(value: *mut c_void);
}

#[cfg(test)]
mod tests {
    use super::StagePosition;

    #[test]
    fn maps_each_pointer_sample_to_the_xwayland_root() {
        let screen = (2560, 1600);
        for (sample, expected) in [((150, 315), (300.0, 630.0)), ((880, 515), (1760.0, 1030.0))] {
            let position = StagePosition::checked(sample.0, sample.1, 1280, 800).unwrap();
            assert_eq!(position.in_xwayland(screen), expected);
        }
        assert!(StagePosition::checked(1280, 0, 1280, 800).is_none());
        assert!(StagePosition::checked(0, 0, 1280, 0).is_none());
    }
}
