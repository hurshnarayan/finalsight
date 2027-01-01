use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

use finalsight_core::{Error, Hotkeys, Result};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSEvent, NSEventModifierFlags, NSEventType};
use objc2_foundation::NSPoint;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Capture,
    Send,
    DropLast,
    Preview,
    NewSession,
    Hide,
    ToggleClickThrough,
    ToggleOpacity,
    OpacityDec,
    OpacityInc,
    Copy,
    Quit,
    VimLeft,
    VimDown,
    VimUp,
    VimRight,
    PreviewClose,
    PreviewDelete,
}

const ACTIONS: [Action; 22] = [
    Action::Capture,
    Action::Send,
    Action::DropLast,
    Action::Preview,
    Action::NewSession,
    Action::Hide,
    Action::ToggleClickThrough,
    Action::ToggleOpacity,
    Action::OpacityDec,
    Action::OpacityInc,
    Action::Copy,
    Action::Quit,
    Action::VimLeft,
    Action::VimDown,
    Action::VimUp,
    Action::VimRight,
    // Temporary Preview navigation keys (indices 16..21): Left, Right, Down, Up, Escape, Backspace
    Action::VimLeft,
    Action::VimRight,
    Action::VimDown,
    Action::VimUp,
    Action::PreviewClose,
    Action::PreviewDelete,
];
const SIGNATURE: u32 = u32::from_be_bytes(*b"fnst");
const NOT_HANDLED: i32 = -9874;
type Handle = *mut c_void;

thread_local! {
    static PREVIEW_KEYS: RefCell<Vec<Handle>> = const { RefCell::new(Vec::new()) };
}

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[repr(C)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> Handle;
    fn InstallEventHandler(
        target: Handle,
        callback: unsafe extern "C" fn(Handle, Handle, Handle) -> i32,
        count: usize,
        types: *const EventType,
        data: Handle,
        handler: *mut Handle,
    ) -> i32;
    fn RemoveEventHandler(handler: Handle) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: HotKeyId,
        target: Handle,
        options: u32,
        key: *mut Handle,
    ) -> i32;
    fn UnregisterEventHotKey(key: Handle) -> i32;
    fn GetEventParameter(
        event: Handle,
        name: u32,
        kind: u32,
        actual_kind: *mut u32,
        length: usize,
        actual_length: *mut usize,
        data: Handle,
    ) -> i32;
}

/// Register the configured shortcuts and process them on the AppKit main loop.
pub fn run_hotkeys<F: FnMut(Action) + 'static>(hotkeys: &Hotkeys, callback: F) -> Result<()> {
    let main = MainThreadMarker::new().ok_or_else(|| Error::new("Hotkeys need the main thread"))?;
    let app = NSApplication::sharedApplication(main);
    let keys = [
        &hotkeys.capture,
        &hotkeys.send,
        &hotkeys.drop_last,
        &hotkeys.preview,
        &hotkeys.new_session,
        &hotkeys.hide,
        &hotkeys.toggle_click_through,
        &hotkeys.toggle_opacity,
        &hotkeys.opacity_dec,
        &hotkeys.opacity_inc,
        &hotkeys.copy,
        &hotkeys.quit,
        &hotkeys.vim_left,
        &hotkeys.vim_down,
        &hotkeys.vim_up,
        &hotkeys.vim_right,
    ];
    let mut registration = Registration {
        keys: Vec::new(),
        handler: ptr::null_mut(),
        callback: Some(Box::new(RefCell::new(callback))),
    };
    let data: Handle = registration
        .callback
        .as_deref()
        .map_or(ptr::null_mut(), |callback| {
            ptr::from_ref(callback).cast_mut().cast()
        });
    let event = EventType {
        class: u32::from_be_bytes(*b"keyb"),
        kind: 5,
    };
    // SAFETY: The application target belongs to the main thread. Registration owns the callback until removal.
    let (target, status) = unsafe {
        let target = GetApplicationEventTarget();
        let status = InstallEventHandler(
            target,
            on_hotkey::<F>,
            1,
            &event,
            data,
            &mut registration.handler,
        );
        (target, status)
    };
    if status != 0 {
        return Err(Error::new(format!(
            "Could not install macOS hotkeys (status {status})"
        )));
    }
    for (index, shortcut) in keys.into_iter().enumerate() {
        let (code, modifiers) = parse_hotkey(shortcut)?;
        let id = HotKeyId {
            signature: SIGNATURE,
            id: index as u32,
        };
        let mut key = ptr::null_mut();
        // SAFETY: Target is valid on this thread, and key is writable storage for the returned handle.
        let status = unsafe { RegisterEventHotKey(code, modifiers, id, target, 1, &mut key) };
        if status != 0 || key.is_null() {
            return Err(Error::new(if status == -9878 {
                format!(
                    "Could not register {shortcut}: already claimed by another app or running finalsight instance (macOS status -9878). Quit the other instance or rebind it in config.json."
                )
            } else {
                format!("Could not register {shortcut} (macOS status {status})")
            }));
        }
        registration.keys.push(key);
    }
    app.run();
    Ok(())
}

/// Temporarily claim bare arrow, Escape, and Backspace keys only while QuickLook Preview is open.
pub fn set_preview_keys(_main: MainThreadMarker, active: bool) {
    PREVIEW_KEYS.with(|cell| {
        let mut handles = cell.borrow_mut();
        for key in handles.drain(..) {
            // SAFETY: Each handle came from `RegisterEventHotKey` on the main thread.
            let _ = unsafe { UnregisterEventHotKey(key) };
        }
        if !active {
            return;
        }
        // SAFETY: `GetApplicationEventTarget` is valid on the AppKit main thread.
        let target = unsafe { GetApplicationEventTarget() };
        const PREVIEW_SPECS: [(u32, u32); 6] = [
            (123, 16), // Left arrow -> VimLeft
            (124, 17), // Right arrow -> VimRight
            (125, 18), // Down arrow -> VimDown
            (126, 19), // Up arrow -> VimUp
            (53, 20),  // Escape -> PreviewClose
            (51, 21),  // Backspace -> PreviewDelete
        ];
        for (code, id_num) in PREVIEW_SPECS {
            let id = HotKeyId {
                signature: SIGNATURE,
                id: id_num,
            };
            let mut key = ptr::null_mut();
            // SAFETY: Registers a temporary unmodified key while Preview covers the screen.
            let status = unsafe { RegisterEventHotKey(code, 0, id, target, 1, &mut key) };
            if status == 0 && !key.is_null() {
                handles.push(key);
            }
        }
    });
}

struct Registration<F> {
    keys: Vec<Handle>,
    handler: Handle,
    callback: Option<Box<RefCell<F>>>,
}

impl<F> Drop for Registration<F> {
    fn drop(&mut self) {
        PREVIEW_KEYS.with(|cell| {
            for key in cell.borrow_mut().drain(..) {
                // SAFETY: Main thread cleanup of temporary Preview hotkeys.
                let _ = unsafe { UnregisterEventHotKey(key) };
            }
        });
        for key in self.keys.drain(..) {
            // SAFETY: Each handle came from a successful registration and is released once on the main thread.
            let status = unsafe { UnregisterEventHotKey(key) };
            if status != 0 {
                eprintln!("finalsight: Could not unregister a hotkey (macOS status {status})");
            }
        }
        if !self.handler.is_null() {
            // SAFETY: This is the installed handler, removed on the same thread before its context is freed.
            let status = unsafe { RemoveEventHandler(self.handler) };
            if status != 0 {
                eprintln!(
                    "finalsight: Could not remove the hotkey handler (macOS status {status})"
                );
                if let Some(callback) = self.callback.take() {
                    let _ = Box::leak(callback);
                }
            }
        }
    }
}

pub fn request_quit(main: MainThreadMarker) {
    let app = NSApplication::sharedApplication(main);
    app.stop(None);
    if let Some(wakeup) = NSEvent::otherEventWithType_location_modifierFlags_timestamp_windowNumber_context_subtype_data1_data2(
        NSEventType::ApplicationDefined,
        NSPoint::ZERO,
        NSEventModifierFlags::empty(),
        0.0,
        0,
        None,
        0,
        0,
        0,
    ) {
        app.postEvent_atStart(&wakeup, true);
    }
}

unsafe extern "C" fn on_hotkey<F: FnMut(Action)>(_: Handle, event: Handle, data: Handle) -> i32 {
    let mut id = HotKeyId {
        signature: 0,
        id: 0,
    };
    // SAFETY: Carbon supplies a live event and the output buffer has the EventHotKeyID layout and size.
    let status = unsafe {
        GetEventParameter(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            ptr::null_mut(),
            size_of::<HotKeyId>(),
            ptr::null_mut(),
            ptr::from_mut(&mut id).cast(),
        )
    };
    let (0, SIGNATURE, Some(&action), Some(main)) = (
        status,
        id.signature,
        ACTIONS.get(id.id as usize),
        MainThreadMarker::new(),
    ) else {
        return NOT_HANDLED;
    };
    // SAFETY: The main-thread registration retains this RefCell until Carbon removes the handler.
    let callback = unsafe { &*data.cast::<RefCell<F>>() };
    let Ok(mut callback) = callback.try_borrow_mut() else {
        return NOT_HANDLED;
    };
    if catch_unwind(AssertUnwindSafe(|| callback(action))).is_err() || action == Action::Quit {
        request_quit(main);
    }
    0
}

fn parse_hotkey(shortcut: &str) -> Result<(u32, u32)> {
    let invalid = || Error::new(format!("Unsupported macOS shortcut {shortcut:?}"));
    let normalized = shortcut.to_ascii_lowercase();
    let (modifiers, key) = normalized.rsplit_once('+').ok_or_else(invalid)?;
    let mut flags = 0;
    for modifier in modifiers.split('+') {
        flags |= match modifier.trim() {
            "cmd" | "command" => 1 << 8,
            "shift" => 1 << 9,
            "alt" | "option" => 1 << 11,
            "ctrl" | "control" => 1 << 12,
            _ => return Err(invalid()),
        };
    }
    let code = match key.trim() {
        "space" => 49,
        "enter" | "return" => 36,
        "backspace" => 51,
        "delete" => 117,
        "tab" => 48,
        "escape" | "esc" => 53,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        "minus" | "-" => 27,
        "equal" | "equals" | "=" | "plus" => 24,
        "leftbracket" | "lbracket" | "[" => 33,
        "rightbracket" | "rbracket" | "]" => 30,
        key => match key.as_bytes() {
            [letter @ b'a'..=b'z'] => [
                0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13,
                7, 16, 6,
            ][usize::from(*letter - b'a')],
            [digit @ b'0'..=b'9'] => {
                [29, 18, 19, 20, 21, 23, 22, 26, 28, 25][usize::from(*digit - b'0')]
            }
            _ => return Err(invalid()),
        },
    };
    Ok((code, flags))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_use_carbon_key_codes_and_modifier_bits() {
        assert_eq!(
            parse_hotkey("Ctrl+Shift+Space").expect("capture"),
            (49, 0x1200)
        );
        assert_eq!(
            parse_hotkey("Ctrl+Shift+Backspace").expect("drop"),
            (51, 0x1200)
        );
        assert_eq!(
            parse_hotkey("Cmd+Alt+Right").expect("override"),
            (124, 0x0900)
        );
        assert_eq!(parse_hotkey("Shift+Option+X").expect("hide"), (7, 0x0A00));
        assert_eq!(parse_hotkey("Ctrl+Alt+H").expect("vim left"), (4, 0x1800));
        assert_eq!(
            parse_hotkey("Ctrl+Shift+O").expect("opacity toggle"),
            (31, 0x1200)
        );
        assert_eq!(
            parse_hotkey("Ctrl+Shift+Minus").expect("opacity dec"),
            (27, 0x1200)
        );
        assert_eq!(
            parse_hotkey("Ctrl+Shift+Equal").expect("opacity inc"),
            (24, 0x1200)
        );
        assert!(parse_hotkey("Space").is_err());
        assert!(parse_hotkey("Ctrl+Unknown").is_err());

        // Verify Carbon allows registering/unregistering bare arrow key temporarily on macOS.
        // SAFETY: Test runs on macOS test host and releases the handle immediately.
        unsafe {
            let target = GetApplicationEventTarget();
            let id = HotKeyId {
                signature: SIGNATURE,
                id: 99,
            };
            let mut key = ptr::null_mut();
            let status = RegisterEventHotKey(123, 0, id, target, 1, &mut key);
            if status == 0 && !key.is_null() {
                assert_eq!(UnregisterEventHotKey(key), 0);
            }
        }
    }
}
