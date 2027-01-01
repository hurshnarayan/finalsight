use std::collections::BTreeMap;

use finalsight_capture_wayland::PortalShortcut;
use finalsight_core::{GnomeShortcuts, Hotkeys};

pub(super) fn bindings(keys: &Hotkeys) -> Vec<PortalShortcut> {
    [
        ("capture", "Capture shot", &keys.capture),
        ("send", "Send manually", &keys.send),
        ("preview", "Preview shots", &keys.preview),
        ("drop-last", "Drop last shot", &keys.drop_last),
        ("hide", "Hide / show", &keys.hide),
        (
            "click-through",
            "Toggle click-through",
            &keys.toggle_click_through,
        ),
        ("copy", "Copy code", &keys.copy),
        ("reset", "Start over", &keys.new_session),
        ("nav-left", "Navigate left", &keys.vim_left),
        ("nav-down", "Navigate down", &keys.vim_down),
        ("nav-up", "Navigate up", &keys.vim_up),
        ("nav-right", "Navigate right", &keys.vim_right),
        ("quit", "Quit Finalsight", &keys.quit),
        (
            "opacity-toggle",
            "Toggle transparency",
            &keys.toggle_opacity,
        ),
        ("opacity-dec", "Decrease opacity", &keys.opacity_dec),
        ("opacity-inc", "Increase opacity", &keys.opacity_inc),
        ("peek", "Peek during share", &keys.peek),
    ]
    .into_iter()
    .map(|(id, label, key)| PortalShortcut {
        id,
        label,
        preferred_trigger: trigger(key).unwrap_or_default(),
    })
    .collect()
}

pub(super) fn display(
    keys: &Hotkeys,
    status: &'static str,
    actual: Option<&BTreeMap<String, String>>,
) -> GnomeShortcuts {
    let rows = bindings(keys)
        .into_iter()
        .map(|shortcut| {
            let key = match actual {
                Some(active) => active
                    .get(shortcut.id)
                    .map(|key| display_trigger(key.strip_prefix("Press ").unwrap_or(key)))
                    .unwrap_or_else(|| "Unassigned".into()),
                None if shortcut.preferred_trigger.is_empty() => "Unassigned".into(),
                None => display_trigger(&shortcut.preferred_trigger),
            };
            (shortcut.label, key)
        })
        .collect();
    GnomeShortcuts { status, rows }
}

fn trigger(config: &str) -> Option<String> {
    let (modifiers, key) = config.rsplit_once('+')?;
    let mut trigger = String::new();
    for modifier in modifiers.split('+') {
        trigger.push_str(match modifier.trim().to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "CTRL+",
            "shift" => "SHIFT+",
            "alt" | "option" => "ALT+",
            "super" | "cmd" | "command" => "LOGO+",
            _ => return None,
        });
    }
    let key = key.trim().to_ascii_lowercase();
    trigger.push_str(match key.as_str() {
        "space" => "space",
        "enter" | "return" => "Return",
        "backspace" => "BackSpace",
        "delete" => "Delete",
        "tab" => "Tab",
        "escape" | "esc" => "Escape",
        "left" => "Left",
        "right" => "Right",
        "down" => "Down",
        "up" => "Up",
        "minus" | "-" => "minus",
        "equal" | "equals" | "=" | "plus" => "equal",
        "leftbracket" | "lbracket" | "[" => "bracketleft",
        "rightbracket" | "rbracket" | "]" => "bracketright",
        key if key.len() == 1 && key.as_bytes()[0].is_ascii_alphanumeric() => key,
        _ => return None,
    });
    Some(trigger)
}

fn display_trigger(trigger: &str) -> String {
    let mut label = trigger.to_owned();
    for (needle, replacement) in [
        ("<Control>", "Ctrl+"),
        ("<control>", "Ctrl+"),
        ("<Ctrl>", "Ctrl+"),
        ("<ctrl>", "Ctrl+"),
        ("<Primary>", "Ctrl+"),
        ("<primary>", "Ctrl+"),
        ("<Shift>", "Shift+"),
        ("<shift>", "Shift+"),
        ("<Alt>", "Alt+"),
        ("<alt>", "Alt+"),
        ("<Super>", "Super+"),
        ("<super>", "Super+"),
        ("CTRL+", "Ctrl+"),
        ("SHIFT+", "Shift+"),
        ("ALT+", "Alt+"),
        ("LOGO+", "Super+"),
    ] {
        label = label.replace(needle, replacement);
    }
    if let Some((modifiers, key)) = label.rsplit_once('+') {
        let key = match key {
            "Return" => "Enter".into(),
            "space" => "Space".into(),
            "BackSpace" => "Backspace".into(),
            "minus" => "-".into(),
            "equal" => "=".into(),
            key if key.len() == 1 => key.to_ascii_uppercase(),
            key => key.to_owned(),
        };
        label = format!("{modifiers}+{key}");
    }
    label
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hide_uses_alt_and_lists_the_compositors_assigned_key() {
        let keys = Hotkeys::default();
        assert_eq!(trigger(&keys.hide).as_deref(), Some("SHIFT+ALT+x"));
        let suggested = display(&keys, "", None);
        assert_eq!(suggested.rows[4], ("Hide / show", "Shift+Alt+X".into()));
        let actual = BTreeMap::from([
            ("hide".into(), "Press <Shift><Super>z".into()),
            ("capture".into(), "Press <ctrl><shift>space".into()),
        ]);
        let assigned = display(&keys, "", Some(&actual));
        assert_eq!(assigned.rows[4], ("Hide / show", "Shift+Super+Z".into()));
        assert_eq!(
            assigned.rows[0],
            ("Capture shot", "Ctrl+Shift+Space".into())
        );
        assert_eq!(assigned.rows[1].1, "Unassigned");
        assert_eq!(
            trigger(&keys.opacity_dec).as_deref(),
            Some("CTRL+SHIFT+minus")
        );
        assert_eq!(
            trigger(&keys.opacity_inc).as_deref(),
            Some("CTRL+SHIFT+equal")
        );
    }
}
