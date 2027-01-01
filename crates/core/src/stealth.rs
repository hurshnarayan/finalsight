/// GNOME desktop display server kind detected at runtime.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GnomeSessionKind {
    Wayland,
    X11,
}

impl GnomeSessionKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wayland => "wayland",
            Self::X11 => "x11",
        }
    }

    pub const fn title(self) -> &'static str {
        match self {
            Self::Wayland => "GNOME Wayland",
            Self::X11 => "GNOME X11",
        }
    }
}

/// Active capture stream kind reported by the extension / portal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptureKind {
    None,
    Monitor,
    Window,
    Unknown,
}

impl CaptureKind {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" => Self::None,
            "monitor" => Self::Monitor,
            "window" => Self::Window,
            _ => Self::Unknown,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Monitor => "monitor",
            Self::Window => "window",
            Self::Unknown => "unknown",
        }
    }
}

/// Active compositor stealth posture on GNOME.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StealthLayer {
    Layer3PatchedMutter,
    Layer1And2,
    Layer2Only,
    Layer1Only,
    Visible,
}

impl StealthLayer {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "layer3" => Self::Layer3PatchedMutter,
            "layer1+layer2" => Self::Layer1And2,
            "layer2" => Self::Layer2Only,
            "layer1" => Self::Layer1Only,
            _ => Self::Visible,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Layer3PatchedMutter => "layer3",
            Self::Layer1And2 => "layer1+layer2",
            Self::Layer2Only => "layer2",
            Self::Layer1Only => "layer1",
            Self::Visible => "none",
        }
    }
}

/// Snapshot of the layered GNOME stealth pipeline (`Layer 1`, `Layer 2`, `Layer 3`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GnomeStealthState {
    pub session: GnomeSessionKind,
    pub extension_running: bool,
    pub auto_hide_enabled: bool,
    pub layer2_active: bool,
    pub layer3_effective: bool,
    pub capture_kind: CaptureKind,
    pub hidden: bool,
    pub peeking: bool,
    pub repair_hint: Option<String>,
}

impl GnomeStealthState {
    pub const fn active_layer(&self) -> StealthLayer {
        if matches!(self.session, GnomeSessionKind::Wayland) && self.layer3_effective {
            StealthLayer::Layer3PatchedMutter
        } else if !self.extension_running {
            StealthLayer::Visible
        } else if matches!(self.session, GnomeSessionKind::Wayland) && self.layer2_active {
            if self.auto_hide_enabled {
                StealthLayer::Layer1And2
            } else {
                StealthLayer::Layer2Only
            }
        } else if self.auto_hide_enabled {
            StealthLayer::Layer1Only
        } else {
            StealthLayer::Visible
        }
    }

    pub const fn needs_extension_fix(&self) -> bool {
        !self.extension_running
    }

    /// Concise plain-English status shown in Settings -> Privacy.
    pub fn privacy_summary(&self) -> String {
        if !self.extension_running {
            return if self.session == GnomeSessionKind::Wayland && self.layer3_effective {
                "Hidden (patched Mutter L3) · Extension off (turn on for L1+L2)".into()
            } else {
                "Extension off — visible to shares and screenshots!".into()
            };
        }
        if self.hidden {
            return "Hidden now during active share (peek hotkey resumes briefly)".into();
        }
        match self.active_layer() {
            StealthLayer::Layer3PatchedMutter => {
                "Hidden (patched Mutter · L3) · Screenshots hidden (L2)".into()
            }
            StealthLayer::Layer1And2 => {
                "Auto-hide on monitor share (L1) · Screenshots/area hidden (L2)".into()
            }
            StealthLayer::Layer2Only => {
                "Screenshots/area hidden (L2) · Monitor share visible (auto-hide off)".into()
            }
            StealthLayer::Layer1Only => {
                "X11 session · Auto-hide on share only (L1; no L2/L3 invisibility)".into()
            }
            StealthLayer::Visible => "Visible to captures · Enable extension & Auto-hide".into(),
        }
    }

    /// Multi-line report printed by `finalsight --check`.
    pub fn check_lines(&self) -> Vec<String> {
        let mut out = vec![format!("session: {}", self.session.title())];
        let ext_word = if self.extension_running {
            "running"
        } else {
            "OFF (stealth layers 1 & 2 unavailable)"
        };
        out.push(format!("stealth extension: {ext_word}"));
        out.push(format!(
            "stealth layer: {} ({})",
            self.active_layer().as_str(),
            self.privacy_summary()
        ));
        out.push(format!(
            "stealth state: capture={}, hidden={}, peeking={}, layer2={}, layer3={}",
            self.capture_kind.as_str(),
            self.hidden,
            self.peeking,
            self.layer2_active && self.session == GnomeSessionKind::Wayland,
            self.layer3_effective && self.session == GnomeSessionKind::Wayland,
        ));
        if self.session == GnomeSessionKind::X11 {
            out.push(
                "stealth x11 notice: GNOME X11 skips Layers 2 and 3; Layer 1 auto-hide remains active when the extension runs."
                    .into(),
            );
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_selection_and_honest_reporting_cover_wayland_x11_and_missing_extension() {
        let wayland_stock = GnomeStealthState {
            session: GnomeSessionKind::Wayland,
            extension_running: true,
            auto_hide_enabled: true,
            layer2_active: true,
            layer3_effective: false,
            capture_kind: CaptureKind::None,
            hidden: false,
            peeking: false,
            repair_hint: None,
        };
        assert_eq!(wayland_stock.active_layer(), StealthLayer::Layer1And2);
        assert!(!wayland_stock.needs_extension_fix());

        let wayland_l3 = GnomeStealthState {
            layer3_effective: true,
            ..wayland_stock.clone()
        };
        assert_eq!(wayland_l3.active_layer(), StealthLayer::Layer3PatchedMutter);

        let x11 = GnomeStealthState {
            session: GnomeSessionKind::X11,
            extension_running: true,
            auto_hide_enabled: true,
            layer2_active: false,
            layer3_effective: true, // Ignored on X11.
            capture_kind: CaptureKind::None,
            hidden: false,
            peeking: false,
            repair_hint: None,
        };
        assert_eq!(x11.active_layer(), StealthLayer::Layer1Only);
        let lines = x11.check_lines().join("\n");
        assert!(lines.contains("GNOME X11"));
        assert!(lines.contains("skips Layers 2 and 3"));

        let missing_ext = GnomeStealthState {
            extension_running: false,
            layer2_active: false,
            ..wayland_stock
        };
        assert_eq!(missing_ext.active_layer(), StealthLayer::Visible);
        assert!(missing_ext.needs_extension_fix());
        assert!(missing_ext.privacy_summary().contains("Extension off"));
    }
}
