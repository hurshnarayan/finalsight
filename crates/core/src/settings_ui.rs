//! Dedub/Hex-style Settings sidebar & cards plus Sizzie frosted Morph Menu overlay.

use cosmic_text::{Buffer, Color, Family, FontSystem, Shaping, SwashCache, Weight};
use tiny_skia::{
    Color as SkiaColor, GradientStop, LinearGradient, Paint, Point, SpreadMode, Stroke, Transform,
};

use crate::config::Hotkeys;
use crate::hud::{EAR_SIZE, EXPANDED_HEIGHT, EXPANDED_WIDTH};
use crate::icons::{draw_icon, Icon};
use crate::stealth::GnomeStealthState;
use crate::theme::{
    draw_buffer_glyphs, draw_hairline, draw_hex_glass_shell, fill_rounded_rect, rect_path,
    set_scaled_metrics, set_scaled_size, stroke_rounded_rect, ui_attrs, Canvas, HEX_GLASS_CHIP,
    HEX_GLASS_DIVIDER, INK_PRIMARY, INK_SECONDARY,
};
use crate::Rect;

const BX: i32 = EAR_SIZE as i32;
const BODY_W: i32 = EXPANDED_WIDTH as i32;
const BODY_H: i32 = EXPANDED_HEIGHT as i32;
const SIDEBAR_W: i32 = 200;

pub const SETTINGS_WIN_W: u32 = 820;
pub const SETTINGS_WIN_H: u32 = 560;
pub const FLOAT_MENU_MIN_TRAY_H: u32 = 32 + 206 + 12;

pub const FLOAT_BAR_COMPACT_W: i32 = 500;
pub const FLOAT_BAR_W: i32 = 660;
pub const FLOAT_BAR_H: i32 = 44;
pub const FLOAT_BAR_GAP: i32 = 10;
pub const FLOAT_SHOT_W: u32 = 122;
pub const FLOAT_SHOT_H: u32 = 74;
pub const FLOAT_SHOT_GAP: i32 = 10;
pub const FLOAT_SHOTS_ROW_H: i32 = FLOAT_SHOT_H as i32 + 14;
pub const FLOAT_TRAY_W: i32 = 760;

/// Layout frame geometry shared between notch cards and dynamic growing floating trays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PanelBox {
    pub bx: i32,
    pub by: i32,
    pub w: i32,
    pub h: i32,
    pub dock_y: i32,
    pub thumb_y: i32,
    pub footer_y: i32,
    pub show_cta: bool,
}

impl PanelBox {
    pub const fn notch_default() -> Self {
        Self {
            bx: BX,
            by: 0,
            w: BODY_W,
            h: BODY_H,
            dock_y: 396,
            thumb_y: 403,
            footer_y: 438,
            show_cta: false,
        }
    }

    pub fn floating(canvas_w: u32, canvas_h: u32) -> Self {
        let w = (canvas_w as i32).max(320);
        let h = (canvas_h as i32).max(320);
        Self {
            bx: 0,
            by: 0,
            w,
            h,
            dock_y: h - 72,
            thumb_y: h - 65,
            footer_y: h - 30,
            show_cta: false,
        }
    }

    pub fn floating_tray(bar_y: i32, canvas_w: u32, tray_h: u32) -> Self {
        let w = (canvas_w as i32).max(520);
        let by = bar_y + FLOAT_BAR_H + FLOAT_BAR_GAP;
        let h = (tray_h as i32).max(100);
        let footer_h = 40;
        Self {
            bx: 0,
            by,
            w,
            h,
            dock_y: by + h - footer_h - 4,
            thumb_y: 0,
            footer_y: by + h - footer_h + 8,
            show_cta: false,
        }
    }

    pub fn settings_window() -> Self {
        Self {
            bx: 0,
            by: 0,
            w: SETTINGS_WIN_W as i32,
            h: SETTINGS_WIN_H as i32,
            dock_y: SETTINGS_WIN_H as i32,
            thumb_y: 0,
            footer_y: SETTINGS_WIN_H as i32,
            show_cta: false,
        }
    }

    fn sidebar_w(self) -> i32 {
        if self.w >= 680 {
            SIDEBAR_W
        } else {
            152
        }
    }

    fn panel_x(self) -> i32 {
        self.bx + self.sidebar_w()
    }

    fn panel_y(self) -> i32 {
        self.by + 8
    }

    fn panel_w(self) -> i32 {
        (self.w - self.sidebar_w() - 8).max(240)
    }

    fn panel_h(self) -> i32 {
        (self.h - 16).max(240)
    }
}

// Strict monochrome Hex dark-glass tokens matching the floating bar.
const CARD_BG: [u8; 4] = [255, 255, 255, 10];
const CARD_BORDER: [u8; 4] = [255, 255, 255, 20];
const DIVIDER: [u8; 4] = HEX_GLASS_DIVIDER;
const SELECTION_BG: [u8; 4] = HEX_GLASS_CHIP;
const HOVER_BG: [u8; 4] = [255, 255, 255, 11];
const KEYCAP_BG: [u8; 4] = HEX_GLASS_CHIP;

/// Active view inside the expanded notch card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Solver,
    Settings,
}

/// Settings sidebar panes (adapted from Dedub/Hex `SettingsPane`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsPane {
    General,
    Appearance,
    Shortcuts,
    Privacy,
}

impl SettingsPane {
    pub const ALL: [Self; 4] = [
        Self::General,
        Self::Appearance,
        Self::Shortcuts,
        Self::Privacy,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::Shortcuts => "Shortcuts",
            Self::Privacy => "Privacy",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Self::General => Icon::Sliders,
            Self::Appearance => Icon::Sparkles,
            Self::Shortcuts => Icon::Keyboard,
            Self::Privacy => Icon::Shield,
        }
    }
}

/// Interactive targets inside the expanded notch card across Solver, Morph Menu, and Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelHit {
    // Top bar (Solver)
    CaptureShot,
    Copy,
    ToggleClickThrough,
    ToggleMenu,
    Collapse,
    Hide,
    // Bottom bar (Solver)
    NewSession,
    SendNow,
    CancelInference,
    OpenSettings,
    PreviewShot(usize),
    DeleteShot(usize),
    // Morph menu
    MenuMock,
    MenuWindowBounds,
    MenuCursorCue,
    MenuHoverNotch,
    MenuOpenSettings,
    MenuQuit,
    DismissMenu,
    // Settings sidebar & controls
    CloseSettings,
    SettingsTab(SettingsPane),
    ToggleWindowBounds,
    ToggleMock,
    ShotsDec,
    ShotsInc,
    FontDec,
    FontInc,
    OpacityDec,
    OpacityInc,
    ToggleOpacity,
    ToggleCursorCue,
    ToggleHoverNotch,
    ResetDefaults,
    ToggleLogToDisk,
    ToggleAutoHideOnCapture,
    FixExtension,
    PasteApiKey,
    ClearApiKey,
    SetProviderOpenAi,
    SetProviderGemini,
}

/// Snapshot of live settings rendered in the Settings view and Morph Menu.
#[derive(Clone, Debug)]
pub struct UiSettingsSnapshot {
    pub model: String,
    pub endpoint_host: String,
    pub api_key_status: String,
    pub has_manual_api_key: bool,
    pub capture_window_bounds: bool,
    pub max_shots: u8,
    pub mock: bool,
    pub font_size: f32,
    pub opacity: f32,
    pub log_to_disk: bool,
    pub auto_hide_on_capture: bool,
    pub cursor_cue_enabled: bool,
    pub hover_notch_enabled: bool,
    pub capture_capability: String,
    pub gnome_stealth: Option<GnomeStealthState>,
    pub gnome_shortcuts: Option<GnomeShortcuts>,
    pub hotkeys: Hotkeys,
}

#[derive(Clone, Debug)]
pub struct GnomeShortcuts {
    pub status: &'static str,
    pub rows: Vec<(&'static str, String)>,
}

pub struct TextPainter<'a> {
    pub font: &'a mut FontSystem,
    pub glyphs: &'a mut SwashCache,
    pub label: &'a mut Buffer,
    pub sans: Family<'static>,
    pub scale: f32,
}

impl<'a> TextPainter<'a> {
    pub fn draw(
        &mut self,
        frame: &mut Canvas,
        text: &str,
        size: f32,
        weight: Weight,
        area: Rect,
        color: Color,
    ) {
        set_scaled_metrics(self.label, self.font, size, size * 1.35, self.scale);
        set_scaled_size(
            self.label,
            self.font,
            area.width as f32,
            area.height as f32,
            self.scale,
        );
        let attrs = ui_attrs(self.font, self.sans, weight);
        self.label
            .set_text(self.font, text, &attrs, Shaping::Advanced);
        draw_buffer_glyphs(frame, self.label, self.font, self.glyphs, color, area);
    }

    pub fn draw_mono(
        &mut self,
        frame: &mut Canvas,
        text: &str,
        size: f32,
        area: Rect,
        color: Color,
    ) {
        set_scaled_metrics(self.label, self.font, size, size * 1.35, self.scale);
        set_scaled_size(
            self.label,
            self.font,
            area.width as f32,
            area.height as f32,
            self.scale,
        );
        let attrs = ui_attrs(self.font, Family::Monospace, Weight::MEDIUM);
        self.label
            .set_text(self.font, text, &attrs, Shaping::Advanced);
        draw_buffer_glyphs(frame, self.label, self.font, self.glyphs, color, area);
    }
}

/// Draw the Dedub/Hex-style Settings workspace inside the active panel bounds `pbox`.
#[allow(clippy::too_many_arguments)]
pub fn draw_settings_view_in(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    pbox: PanelBox,
    pane: SettingsPane,
    cfg: &UiSettingsSnapshot,
    opacity_u8: u8,
    hover: Option<(f32, f32)>,
    saved_flash: bool,
    feedback: Option<&str>,
) {
    let bx = pbox.bx;
    let body_w = pbox.w;
    let body_h = pbox.h;
    let side_w = pbox.sidebar_w();
    let panel_x = pbox.panel_x();
    let panel_y = pbox.panel_y();
    let panel_w = pbox.panel_w();
    let panel_h = pbox.panel_h();

    // Outer translucent Hex glass shell (zero traffic lights, zero OS title bar).
    draw_hex_glass_shell(
        frame,
        Rect {
            x: bx,
            y: pbox.by,
            width: body_w as u32,
            height: body_h as u32,
        },
        14.0,
        opacity_u8,
        None,
    );

    // Subtle monochrome app brand mark top-left (replaces macOS headlights & title bar).
    draw_icon(
        frame,
        Icon::Settings,
        (bx + 18) as f32,
        (pbox.by + 20) as f32,
        14.0,
        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 230],
    );
    tp.draw(
        frame,
        "finalsight",
        13.0,
        Weight::SEMIBOLD,
        Rect {
            x: bx + 38,
            y: pbox.by + 19,
            width: 80,
            height: 18,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );

    for (idx, item) in SettingsPane::ALL.iter().enumerate() {
        let rect = sidebar_tab_rect(pbox, idx);
        let selected = *item == pane;
        let hovered = contains(rect, hover);
        if selected {
            fill_rounded_rect(frame, rect, 7.0, SELECTION_BG);
        } else if hovered {
            fill_rounded_rect(frame, rect, 7.0, HOVER_BG);
        }
        let icon_color = if selected {
            [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 245]
        } else {
            [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 215]
        };
        draw_icon(
            frame,
            item.icon(),
            (rect.x + 10) as f32,
            (rect.y + 9) as f32,
            14.0,
            icon_color,
        );
        tp.draw(
            frame,
            item.title(),
            12.5,
            if selected {
                Weight::SEMIBOLD
            } else {
                Weight::MEDIUM
            },
            Rect {
                x: rect.x + 31,
                y: rect.y + 8,
                width: rect.width.saturating_sub(36),
                height: 18,
            },
            if selected {
                Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2])
            } else {
                Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2])
            },
        );
    }

    let quit_rect = settings_quit_rect(pbox);
    let quit_hov = contains(quit_rect, hover);
    if quit_hov {
        fill_rounded_rect(frame, quit_rect, 7.0, SELECTION_BG);
    }
    tp.draw(
        frame,
        "Quit finalsight",
        11.5,
        Weight::MEDIUM,
        Rect {
            x: quit_rect.x + 8,
            y: quit_rect.y + 5,
            width: quit_rect.width.saturating_sub(12),
            height: 16,
        },
        if quit_hov {
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2])
        } else {
            Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2])
        },
    );
    tp.draw(
        frame,
        concat!("Version ", env!("CARGO_PKG_VERSION")),
        10.5,
        Weight::MEDIUM,
        Rect {
            x: bx + 20,
            y: pbox.by + body_h - 30,
            width: (side_w - 28).max(80) as u32,
            height: 14,
        },
        Color::rgba(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 180),
    );

    // Raised recessed right content panel (`panel` in Hex `rune_ui.rs`).
    let panel_rect = Rect {
        x: panel_x,
        y: panel_y,
        width: panel_w as u32,
        height: panel_h as u32,
    };
    let panel_alpha = ((u16::from(opacity_u8) * 145) / 255) as u8;
    fill_rounded_rect(frame, panel_rect, 12.0, [10, 11, 14, panel_alpha]);
    stroke_rounded_rect(frame, panel_rect, 12.0, 0.5, [255, 255, 255, 22]);

    let pad_x = panel_x + 28;
    let content_w = (panel_w - 56).max(200) as u32;
    tp.draw(
        frame,
        pane.title(),
        16.5,
        Weight::SEMIBOLD,
        Rect {
            x: pad_x,
            y: panel_y + 18,
            width: 220,
            height: 24,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );

    if let Some(message) = feedback {
        tp.draw(
            frame,
            message,
            11.0,
            Weight::MEDIUM,
            Rect {
                x: pad_x + 110,
                y: panel_y + 22,
                width: content_w.saturating_sub(140),
                height: 18,
            },
            Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
        );
    } else if saved_flash {
        let badge = Rect {
            x: panel_x + panel_w - 114,
            y: panel_y + 17,
            width: 62,
            height: 22,
        };
        fill_rounded_rect(frame, badge, 7.0, HEX_GLASS_CHIP);
        draw_icon(
            frame,
            Icon::Check,
            (badge.x + 7) as f32,
            (badge.y + 5) as f32,
            11.0,
            [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 235],
        );
        tp.draw(
            frame,
            "Saved",
            10.5,
            Weight::MEDIUM,
            Rect {
                x: badge.x + 21,
                y: badge.y + 4,
                width: 38,
                height: 14,
            },
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
        );
    }

    // Minimal monochrome close cross in top-right panel corner.
    let close_rect = settings_close_rect(pbox);
    let close_hov = contains(close_rect, hover);
    if close_hov {
        fill_rounded_rect(frame, close_rect, 7.0, HEX_GLASS_CHIP);
    }
    draw_icon(
        frame,
        Icon::X,
        (close_rect.x + 7) as f32,
        (close_rect.y + 7) as f32,
        14.0,
        if close_hov {
            [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 245]
        } else {
            [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 220]
        },
    );

    draw_hairline(
        frame,
        panel_x as f32,
        (panel_y + 56) as f32,
        panel_w as f32,
        DIVIDER,
    );

    match pane {
        SettingsPane::General => draw_general_pane(frame, tp, cfg, pad_x, content_w, hover),
        SettingsPane::Appearance => draw_appearance_pane(frame, tp, cfg, pad_x, content_w, hover),
        SettingsPane::Shortcuts => draw_shortcuts_pane(frame, tp, cfg, pad_x, content_w),
        SettingsPane::Privacy => draw_privacy_pane(frame, tp, cfg, pad_x, content_w, hover),
    }
}

fn draw_general_pane(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    cfg: &UiSettingsSnapshot,
    x: i32,
    w: u32,
    hover: Option<(f32, f32)>,
) {
    let mut y = 84;
    draw_section_label(frame, tp, "Capture", x, y);
    y += 20;
    let card1 = Rect {
        x,
        y,
        width: w,
        height: 148,
    };
    draw_card(frame, card1);

    let source_row = Rect {
        x,
        y,
        width: w,
        height: 48,
    };
    if cfg.gnome_shortcuts.is_some() {
        if contains(source_row, hover) {
            fill_rounded_rect(frame, source_row, 7.0, HOVER_BG);
        }
        draw_fact_row(
            frame,
            tp,
            source_row,
            Icon::Maximize,
            "Capture source",
            "Choose window or display",
        );
        let choose = Rect {
            x: source_row.x + source_row.width as i32 - 82,
            y: source_row.y + 12,
            width: 68,
            height: 24,
        };
        let choose_bg = if contains(choose, hover) {
            [255, 255, 255, 28]
        } else {
            KEYCAP_BG
        };
        fill_rounded_rect(frame, choose, 7.0, choose_bg);
        stroke_rounded_rect(frame, choose, 7.0, 1.0, CARD_BORDER);
        tp.draw(
            frame,
            "Choose",
            11.0,
            Weight::MEDIUM,
            Rect {
                x: choose.x + 13,
                y: choose.y + 5,
                width: choose.width.saturating_sub(18),
                height: 15,
            },
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
        );
    } else {
        draw_toggle_row(
            frame,
            tp,
            source_row,
            Icon::Maximize,
            "Capture focused window",
            "Clip screenshot to active window bounds",
            cfg.capture_window_bounds,
            hover,
        );
    }
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 48) as f32,
        (w - 32) as f32,
        DIVIDER,
    );

    draw_stepper_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 49,
            width: w,
            height: 48,
        },
        Icon::Layers,
        "Shot buffer capacity",
        "Max screenshots held in memory",
        &format!("{}", cfg.max_shots),
        hover,
    );
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 97) as f32,
        (w - 32) as f32,
        DIVIDER,
    );

    draw_toggle_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 98,
            width: w,
            height: 48,
        },
        Icon::Zap,
        "Offline mock mode",
        "Stream canned reply without calling API",
        cfg.mock,
        hover,
    );

    y += 168;
    draw_section_label(frame, tp, "Inference", x, y);
    y += 20;
    let card2 = Rect {
        x,
        y,
        width: w,
        height: 182,
    };
    draw_card(frame, card2);
    draw_provider_row(
        frame,
        tp,
        Rect {
            x,
            y,
            width: w,
            height: 46,
        },
        &cfg.endpoint_host,
        hover,
    );
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 46) as f32,
        (w - 32) as f32,
        DIVIDER,
    );
    draw_fact_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 46,
            width: w,
            height: 45,
        },
        Icon::Sparkles,
        "Model",
        &cfg.model,
    );
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 91) as f32,
        (w - 32) as f32,
        DIVIDER,
    );
    draw_fact_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 91,
            width: w,
            height: 45,
        },
        Icon::Sliders,
        "Endpoint",
        &cfg.endpoint_host,
    );
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 136) as f32,
        (w - 32) as f32,
        DIVIDER,
    );
    draw_api_key_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 136,
            width: w,
            height: 46,
        },
        &cfg.api_key_status,
        cfg.has_manual_api_key,
        hover,
    );
}

fn draw_appearance_pane(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    cfg: &UiSettingsSnapshot,
    x: i32,
    w: u32,
    hover: Option<(f32, f32)>,
) {
    let mut y = 84;
    draw_section_label(frame, tp, "Glass & type", x, y);
    y += 20;
    draw_card(
        frame,
        Rect {
            x,
            y,
            width: w,
            height: if cfg.gnome_shortcuts.is_some() {
                196
            } else {
                245
            },
        },
    );

    draw_stepper_row(
        frame,
        tp,
        Rect {
            x,
            y,
            width: w,
            height: 48,
        },
        Icon::ScrollText,
        "Code & prose size",
        "Body font size in pixels",
        &format!("{:.0}px", cfg.font_size),
        hover,
    );
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 48) as f32,
        (w - 32) as f32,
        DIVIDER,
    );

    draw_stepper_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 49,
            width: w,
            height: 48,
        },
        Icon::Sparkles,
        "Glass opacity",
        "Stealth transparency over pages (5%–100%)",
        &format!("{:.0}%", cfg.opacity * 100.0),
        hover,
    );
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 97) as f32,
        (w - 32) as f32,
        DIVIDER,
    );

    draw_toggle_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 98,
            width: w,
            height: 48,
        },
        Icon::Droplet,
        "Transparent mode",
        "Quick-toggle 10% ghost glass",
        crate::is_ghost_opacity(cfg.opacity),
        hover,
    );
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 146) as f32,
        (w - 32) as f32,
        DIVIDER,
    );

    draw_toggle_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 147,
            width: w,
            height: 48,
        },
        Icon::MousePointer,
        "Cursor follower cue",
        "Show arrowhead + status pill near cursor",
        cfg.cursor_cue_enabled,
        hover,
    );
    if cfg.gnome_shortcuts.is_none() {
        draw_hairline(
            frame,
            (x + 16) as f32,
            (y + 195) as f32,
            (w - 32) as f32,
            DIVIDER,
        );

        draw_toggle_row(
            frame,
            tp,
            Rect {
                x,
                y: y + 196,
                width: w,
                height: 48,
            },
            Icon::Maximize,
            "Hover bar to open",
            "Pop open on pointer hover when collapsed",
            cfg.hover_notch_enabled,
            hover,
        );
    }

    let reset_row = appearance_reset_row_rect(x, w);
    draw_card(frame, reset_row);
    draw_action_button_row(
        frame,
        tp,
        reset_row,
        Icon::RotateCcw,
        "Appearance defaults",
        "Restore 14px font, 82% glass opacity, and cues",
        "Reset defaults",
        hover,
    );
}

fn draw_shortcuts_pane(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    cfg: &UiSettingsSnapshot,
    x: i32,
    w: u32,
) {
    let hk = &cfg.hotkeys;
    let y = 84;
    let header = cfg
        .gnome_shortcuts
        .as_ref()
        .map_or("Global hotkeys (config.json)", |shortcuts| shortcuts.status);
    draw_section_label(frame, tp, header, x, y);
    let list_y = y + 20;
    let vim_hint = format!(
        "{} / {} / {} / {}",
        hk.vim_left,
        hk.vim_down.rsplit('+').next().unwrap_or("J"),
        hk.vim_up.rsplit('+').next().unwrap_or("K"),
        hk.vim_right.rsplit('+').next().unwrap_or("L"),
    );
    let opacity_step_hint = format!(
        "{} / {}",
        hk.opacity_dec,
        hk.opacity_inc.rsplit('+').next().unwrap_or("Equal"),
    );
    let macos_items = [
        ("Capture shot", hk.capture.as_str()),
        ("Send manually", &hk.send),
        ("Preview shots", &hk.preview),
        ("Drop last shot", &hk.drop_last),
        ("Vim UI & preview", &vim_hint),
        ("Hide / show", &hk.hide),
        ("Toggle pass / scroll", &hk.toggle_click_through),
        ("Toggle transparency", &hk.toggle_opacity),
        ("Opacity - / +", &opacity_step_hint),
        ("Copy code", &hk.copy),
        ("New session", &hk.new_session),
        ("Quit Finalsight", &hk.quit),
    ];
    let gnome_items;
    let (items, row_h): (&[(&str, &str)], i32) = if let Some(shortcuts) = &cfg.gnome_shortcuts {
        gnome_items = shortcuts
            .rows
            .iter()
            .map(|(label, key)| (*label, key.as_str()))
            .collect::<Vec<_>>();
        (&gnome_items, 26)
    } else {
        (&macos_items, 33)
    };
    draw_card(
        frame,
        Rect {
            x,
            y: list_y,
            width: w,
            height: (items.len() as i32 * row_h) as u32,
        },
    );
    let compact = row_h <= 28;
    for (i, (label, keys)) in items.iter().enumerate() {
        let ry = list_y + i as i32 * row_h;
        if i > 0 {
            draw_hairline(frame, (x + 16) as f32, ry as f32, (w - 32) as f32, DIVIDER);
        }
        draw_icon(
            frame,
            Icon::Keyboard,
            (x + 16) as f32,
            (ry + if compact { 7 } else { 10 }) as f32,
            13.0,
            [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 210],
        );
        tp.draw(
            frame,
            label,
            11.5,
            Weight::MEDIUM,
            Rect {
                x: x + 38,
                y: ry + if compact { 6 } else { 9 },
                width: 170,
                height: 16,
            },
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
        );
        let key_w = (keys.chars().count() as u32 * 6 + 22).clamp(64, 220);
        let cap = Rect {
            x: x + w as i32 - 16 - key_w as i32,
            y: ry + if compact { 3 } else { 6 },
            width: key_w,
            height: if compact { 20 } else { 22 },
        };
        fill_rounded_rect(frame, cap, 6.0, KEYCAP_BG);
        tp.draw_mono(
            frame,
            keys,
            10.0,
            Rect {
                x: cap.x + 10,
                y: cap.y + if compact { 3 } else { 4 },
                width: key_w.saturating_sub(16),
                height: 14,
            },
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
        );
    }
}

fn draw_privacy_pane(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    cfg: &UiSettingsSnapshot,
    x: i32,
    w: u32,
    hover: Option<(f32, f32)>,
) {
    let mut y = 84;
    draw_section_label(frame, tp, "Stealth & data", x, y);
    y += 20;
    let is_gnome = cfg.gnome_stealth.is_some();
    draw_card(
        frame,
        Rect {
            x,
            y,
            width: w,
            height: if is_gnome { 245 } else { 148 },
        },
    );
    draw_fact_row(
        frame,
        tp,
        Rect {
            x,
            y,
            width: w,
            height: 48,
        },
        Icon::Camera,
        "Capture API",
        &cfg.capture_capability,
    );
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 48) as f32,
        (w - 32) as f32,
        DIVIDER,
    );
    if let Some(stealth) = &cfg.gnome_stealth {
        let status_row = Rect {
            x,
            y: y + 49,
            width: w,
            height: 48,
        };
        let summary = stealth.privacy_summary();
        let needs_fix = stealth.needs_extension_fix();
        draw_stealth_status_row(frame, tp, status_row, &summary, needs_fix, hover);
        draw_hairline(
            frame,
            (x + 16) as f32,
            (y + 97) as f32,
            (w - 32) as f32,
            DIVIDER,
        );
        let autohide_sub = format!(
            "Hide overlay & cursor on monitor share (Peek: {})",
            cfg.hotkeys.peek
        );
        draw_toggle_row(
            frame,
            tp,
            Rect {
                x,
                y: y + 98,
                width: w,
                height: 48,
            },
            Icon::Shield,
            "Auto-hide on share",
            &autohide_sub,
            cfg.auto_hide_on_capture,
            hover,
        );
        draw_hairline(
            frame,
            (x + 16) as f32,
            (y + 146) as f32,
            (w - 32) as f32,
            DIVIDER,
        );
        draw_fact_row(
            frame,
            tp,
            Rect {
                x,
                y: y + 147,
                width: w,
                height: 48,
            },
            Icon::Layers,
            "Alerts & focus",
            "In-bar toast only · Nonactivating overlay",
        );
        draw_hairline(
            frame,
            (x + 16) as f32,
            (y + 195) as f32,
            (w - 32) as f32,
            DIVIDER,
        );
        let session_note = if stealth.session == crate::GnomeSessionKind::X11 {
            "X11 session · Layers 2 & 3 disabled"
        } else if let Some(hint) = &stealth.repair_hint {
            hint.as_str()
        } else {
            "Share a single window or 2nd monitor to stay visible"
        };
        draw_fact_row(
            frame,
            tp,
            Rect {
                x,
                y: y + 196,
                width: w,
                height: 48,
            },
            Icon::Sliders,
            "GNOME notes",
            session_note,
        );
        return;
    }

    draw_fact_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 49,
            width: w,
            height: 48,
        },
        Icon::Shield,
        "Focus & sharing",
        "Nonactivating · sharingType = none",
    );
    if cfg.gnome_shortcuts.is_some() {
        return;
    }
    draw_hairline(
        frame,
        (x + 16) as f32,
        (y + 97) as f32,
        (w - 32) as f32,
        DIVIDER,
    );
    draw_toggle_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 98,
            width: w,
            height: 48,
        },
        Icon::RotateCcw,
        "Disk diagnostics",
        "Keep screenshots in memory regardless",
        cfg.log_to_disk,
        hover,
    );
}

/// Draw Sizzie's frosted-glass Morph Menu anchored above the bottom bar inside `pbox`.
pub fn draw_morph_menu_in(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    pbox: PanelBox,
    cfg: &UiSettingsSnapshot,
    reveal: f32,
    hover: Option<(f32, f32)>,
) {
    let reveal = reveal.clamp(0.0, 1.0);
    if reveal < 0.03 {
        return;
    }
    let menu = morph_menu_rect(pbox);
    let y_shift = ((1.0 - reveal) * -8.0).round() as i32;
    let card = Rect {
        x: menu.x,
        y: menu.y + y_shift,
        width: menu.width,
        height: menu.height,
    };

    let shadow_alpha = (125.0 * cfg.opacity.clamp(0.15, 1.0) * reveal).round() as u8;
    let card_alpha = (255.0 * cfg.opacity.clamp(0.18, 0.96) * reveal).round() as u8;
    // Soft backdrop shadow + smoked glass card + top edge rim light (Sizzie `.morph-menu-card`).
    fill_rounded_rect(
        frame,
        Rect {
            x: card.x - 2,
            y: card.y + 4,
            width: card.width + 4,
            height: card.height + 6,
        },
        16.0,
        [0, 0, 0, shadow_alpha],
    );
    fill_rounded_rect(frame, card, 14.0, [28, 33, 37, card_alpha]);
    if let (Some(path), Some(shader)) = (
        rect_path(card, 14.0),
        LinearGradient::new(
            Point::from_xy(0.0, card.y as f32),
            Point::from_xy(0.0, (card.y + card.height as i32) as f32),
            vec![
                GradientStop::new(
                    0.0,
                    SkiaColor::from_rgba8(255, 255, 255, (64.0 * reveal) as u8),
                ),
                GradientStop::new(
                    1.0,
                    SkiaColor::from_rgba8(255, 255, 255, (20.0 * reveal) as u8),
                ),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ),
    ) {
        let paint = Paint {
            shader,
            anti_alias: true,
            ..Paint::default()
        };
        frame.stroke_path(
            &path,
            &paint,
            &Stroke {
                width: 1.0,
                ..Stroke::default()
            },
        );
    }

    let gnome = cfg.gnome_shortcuts.is_some();
    let rows: [(&str, Option<&str>, bool, bool); 6] = [
        (
            "Mock mode",
            Some(if cfg.mock { "On" } else { "Off" }),
            cfg.mock,
            false,
        ),
        (
            if gnome {
                "Capture source"
            } else {
                "Window bounds"
            },
            Some(if gnome {
                "Portal"
            } else if cfg.capture_window_bounds {
                "Win"
            } else {
                "Full"
            }),
            !gnome && cfg.capture_window_bounds,
            false,
        ),
        ("Cursor cue", None, cfg.cursor_cue_enabled, false),
        (
            if gnome { "Hide overlay" } else { "Hover notch" },
            None,
            cfg.hover_notch_enabled,
            false,
        ),
        ("Settings…", None, false, false),
        (
            "Quit finalsight",
            Some(if gnome { "Ctrl+Shift+Q" } else { "⌃⇧Q" }),
            false,
            true,
        ),
    ];

    for (idx, (name, badge, active, danger)) in rows.iter().enumerate() {
        let r = morph_row_rect(pbox, idx, y_shift);
        if idx == 4 || idx == 5 {
            draw_hairline(
                frame,
                (r.x + 8) as f32,
                (r.y - 2) as f32,
                (r.width - 16) as f32,
                [255, 255, 255, (18.0 * reveal) as u8],
            );
        }
        if contains(r, hover) {
            fill_rounded_rect(frame, r, 8.0, [255, 255, 255, (22.0 * reveal) as u8]);
        }
        let fg = Color::rgba(
            INK_PRIMARY[0],
            INK_PRIMARY[1],
            INK_PRIMARY[2],
            (if *danger { 225.0 } else { 242.0 } * reveal) as u8,
        );
        tp.draw(
            frame,
            name,
            12.0,
            Weight::MEDIUM,
            Rect {
                x: r.x + 10,
                y: r.y + 7,
                width: 136,
                height: 16,
            },
            fg,
        );
        if let Some(badge) = badge {
            let badge_w = (badge.chars().count() as u32 * 6 + 6).clamp(30, 82);
            let badge_x = if *active || idx == 0 {
                r.x + r.width as i32 - 26 - badge_w as i32
            } else {
                r.x + r.width as i32 - 10 - badge_w as i32
            };
            tp.draw(
                frame,
                badge,
                10.5,
                Weight::MEDIUM,
                Rect {
                    x: badge_x,
                    y: r.y + 8,
                    width: badge_w,
                    height: 15,
                },
                Color::rgba(
                    INK_SECONDARY[0],
                    INK_SECONDARY[1],
                    INK_SECONDARY[2],
                    (200.0 * reveal) as u8,
                ),
            );
        }
        if *active {
            draw_icon(
                frame,
                Icon::Check,
                (r.x + r.width as i32 - 22) as f32,
                (r.y + 9) as f32,
                12.0,
                [
                    INK_PRIMARY[0],
                    INK_PRIMARY[1],
                    INK_PRIMARY[2],
                    (235.0 * reveal) as u8,
                ],
            );
        }
    }
}

/// Hit-test expanded card coordinates across Settings, Morph Menu, and Solver chrome.
pub fn hit_test(
    view_mode: ViewMode,
    pane: SettingsPane,
    menu_open: bool,
    x: f32,
    y: f32,
) -> Option<PanelHit> {
    hit_test_in(PanelBox::notch_default(), view_mode, pane, menu_open, x, y)
}

pub fn hit_test_in(
    pbox: PanelBox,
    view_mode: ViewMode,
    pane: SettingsPane,
    menu_open: bool,
    x: f32,
    y: f32,
) -> Option<PanelHit> {
    if menu_open {
        let menu = morph_menu_rect(pbox);
        if in_rect(menu, x, y) {
            let hits = [
                PanelHit::MenuMock,
                PanelHit::MenuWindowBounds,
                PanelHit::MenuCursorCue,
                PanelHit::MenuHoverNotch,
                PanelHit::MenuOpenSettings,
                PanelHit::MenuQuit,
            ];
            for (idx, hit) in hits.iter().enumerate() {
                if in_rect(morph_row_rect(pbox, idx, 0), x, y) {
                    return Some(*hit);
                }
            }
            return None;
        }
        return Some(PanelHit::DismissMenu);
    }

    match view_mode {
        ViewMode::Settings => {
            if in_rect(settings_close_rect(pbox), x, y) {
                return Some(PanelHit::CloseSettings);
            }
            if in_rect(settings_quit_rect(pbox), x, y) {
                return Some(PanelHit::MenuQuit);
            }
            for (idx, tab) in SettingsPane::ALL.iter().enumerate() {
                if in_rect(sidebar_tab_rect(pbox, idx), x, y) {
                    return Some(PanelHit::SettingsTab(*tab));
                }
            }
            let px = pbox.panel_x() + 28;
            let pw = (pbox.panel_w() - 56).max(200) as u32;
            match pane {
                SettingsPane::General => {
                    let y0 = 104;
                    if in_rect(
                        switch_rect(Rect {
                            x: px,
                            y: y0,
                            width: pw,
                            height: 48,
                        }),
                        x,
                        y,
                    ) || in_rect(
                        Rect {
                            x: px,
                            y: y0,
                            width: pw,
                            height: 48,
                        },
                        x,
                        y,
                    ) {
                        return Some(PanelHit::ToggleWindowBounds);
                    }
                    let row1 = Rect {
                        x: px,
                        y: y0 + 49,
                        width: pw,
                        height: 48,
                    };
                    if in_rect(stepper_dec_rect(row1), x, y) {
                        return Some(PanelHit::ShotsDec);
                    }
                    if in_rect(stepper_inc_rect(row1), x, y) {
                        return Some(PanelHit::ShotsInc);
                    }
                    if in_rect(
                        Rect {
                            x: px,
                            y: y0 + 98,
                            width: pw,
                            height: 48,
                        },
                        x,
                        y,
                    ) {
                        return Some(PanelHit::ToggleMock);
                    }
                    let provider_row = general_provider_row(px, pw);
                    if in_rect(provider_openai_rect(provider_row), x, y) {
                        return Some(PanelHit::SetProviderOpenAi);
                    }
                    if in_rect(provider_gemini_rect(provider_row), x, y) {
                        return Some(PanelHit::SetProviderGemini);
                    }
                    let api_row = general_api_key_row(px, pw);
                    if in_rect(paste_key_rect(api_row), x, y) {
                        return Some(PanelHit::PasteApiKey);
                    }
                    if in_rect(clear_key_rect(api_row), x, y) {
                        return Some(PanelHit::ClearApiKey);
                    }
                }
                SettingsPane::Appearance => {
                    let y0 = 104;
                    let r0 = Rect {
                        x: px,
                        y: y0,
                        width: pw,
                        height: 48,
                    };
                    if in_rect(stepper_dec_rect(r0), x, y) {
                        return Some(PanelHit::FontDec);
                    }
                    if in_rect(stepper_inc_rect(r0), x, y) {
                        return Some(PanelHit::FontInc);
                    }
                    let r1 = Rect {
                        x: px,
                        y: y0 + 49,
                        width: pw,
                        height: 48,
                    };
                    if in_rect(stepper_dec_rect(r1), x, y) {
                        return Some(PanelHit::OpacityDec);
                    }
                    if in_rect(stepper_inc_rect(r1), x, y) {
                        return Some(PanelHit::OpacityInc);
                    }
                    if in_rect(
                        Rect {
                            x: px,
                            y: y0 + 98,
                            width: pw,
                            height: 48,
                        },
                        x,
                        y,
                    ) {
                        return Some(PanelHit::ToggleOpacity);
                    }
                    if in_rect(
                        Rect {
                            x: px,
                            y: y0 + 147,
                            width: pw,
                            height: 48,
                        },
                        x,
                        y,
                    ) {
                        return Some(PanelHit::ToggleCursorCue);
                    }
                    if in_rect(
                        Rect {
                            x: px,
                            y: y0 + 196,
                            width: pw,
                            height: 48,
                        },
                        x,
                        y,
                    ) {
                        return Some(PanelHit::ToggleHoverNotch);
                    }
                    let reset_row = appearance_reset_row_rect(px, pw);
                    if in_rect(reset_defaults_button_rect(reset_row), x, y) {
                        return Some(PanelHit::ResetDefaults);
                    }
                }
                SettingsPane::Privacy => {
                    if in_rect(
                        Rect {
                            x: px,
                            y: 202,
                            width: pw,
                            height: 48,
                        },
                        x,
                        y,
                    ) {
                        return Some(PanelHit::ToggleLogToDisk);
                    }
                }
                SettingsPane::Shortcuts => {}
            }
            None
        }
        ViewMode::Solver => {
            for (hit, rect) in solver_header_buttons_in(pbox) {
                if in_rect(rect, x, y) {
                    return Some(hit);
                }
            }
            for (hit, rect) in solver_bottom_buttons_in(pbox) {
                if in_rect(rect, x, y) {
                    return Some(hit);
                }
            }
            None
        }
    }
}

pub fn solver_header_buttons_in(pbox: PanelBox) -> [(PanelHit, Rect); 3] {
    let right_edge = pbox.bx + pbox.w - 16;
    [
        (
            PanelHit::Collapse,
            Rect {
                x: right_edge - 182,
                y: 8,
                width: 26,
                height: 26,
            },
        ),
        (
            PanelHit::Copy,
            Rect {
                x: right_edge - 150,
                y: 8,
                width: 70,
                height: 26,
            },
        ),
        (
            PanelHit::SendNow,
            Rect {
                x: right_edge - 74,
                y: 8,
                width: 74,
                height: 26,
            },
        ),
    ]
}

/// Hit-test dynamic shot thumbnails and their per-shot delete badges in the bottom dock.
pub fn thumbnail_hit(x: f32, y: f32, shot_count: usize) -> Option<PanelHit> {
    thumbnail_hit_in(PanelBox::notch_default(), x, y, shot_count)
}

pub fn thumbnail_hit_in(pbox: PanelBox, x: f32, y: f32, shot_count: usize) -> Option<PanelHit> {
    let thumb_y = pbox.thumb_y;
    let thumb_w = 42;
    let thumb_h = 28;
    for index in 0..shot_count.min(10) {
        let tx = pbox.bx + 18 + index as i32 * (thumb_w + 6);
        let del = Rect {
            x: tx + 27,
            y: thumb_y - 1,
            width: 16,
            height: 15,
        };
        if in_rect(del, x, y) {
            return Some(PanelHit::DeleteShot(index));
        }
        let tile = Rect {
            x: tx,
            y: thumb_y,
            width: thumb_w as u32,
            height: thumb_h as u32,
        };
        if in_rect(tile, x, y) {
            return Some(PanelHit::PreviewShot(index));
        }
    }
    None
}

pub fn solver_bottom_buttons_in(pbox: PanelBox) -> [(PanelHit, Rect); 6] {
    let left_x = pbox.bx + 16;
    let right_edge = pbox.bx + pbox.w - 16;
    let mid_x = pbox.bx + pbox.w / 2;
    let y = pbox.footer_y;
    [
        (
            PanelHit::Hide,
            Rect {
                x: left_x,
                y,
                width: 24,
                height: 24,
            },
        ),
        (
            PanelHit::NewSession,
            Rect {
                x: mid_x - 62,
                y,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::ToggleClickThrough,
            Rect {
                x: mid_x - 32,
                y,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::ToggleMenu,
            Rect {
                x: mid_x - 2,
                y,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::OpenSettings,
            Rect {
                x: mid_x + 36,
                y,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::Copy,
            Rect {
                x: right_edge - 108,
                y,
                width: 108,
                height: 24,
            },
        ),
    ]
}

/// Whether the action pill (`Solve` / `Try again`) should render in the floating bar.
pub const fn floating_bar_shows_solve(
    shot_count: usize,
    processing: bool,
    has_answer: bool,
    failed: bool,
) -> bool {
    processing || (shot_count > 0 && (!has_answer || failed))
}

/// The action slot shown in the floating bar and used by its pointer hit test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FloatingBarAction {
    Hidden,
    Solve,
    Cancel,
}

impl FloatingBarAction {
    pub const fn for_activity(
        shot_count: usize,
        activity: crate::HudActivity,
        has_answer: bool,
    ) -> Self {
        if activity.is_inferring() {
            Self::Cancel
        } else if floating_bar_shows_solve(
            shot_count,
            false,
            has_answer,
            matches!(activity, crate::HudActivity::Error),
        ) {
            Self::Solve
        } else {
            Self::Hidden
        }
    }

    pub const fn visible(self) -> bool {
        !matches!(self, Self::Hidden)
    }
}

/// Floating bar bounds left-aligned with the dynamic tray below (`x = 0`).
pub fn floating_bar_rect_for(canvas_w: u32, bar_y: i32, show_solve: bool) -> Rect {
    let target = if show_solve {
        FLOAT_BAR_W
    } else {
        FLOAT_BAR_COMPACT_W
    };
    let w = target.min(canvas_w as i32);
    Rect {
        x: 0,
        y: bar_y,
        width: w as u32,
        height: FLOAT_BAR_H as u32,
    }
}

/// Floating bar bounds left-aligned with the dynamic tray below (`x = 0`).
pub fn floating_bar_rect(canvas_w: u32, bar_y: i32) -> Rect {
    floating_bar_rect_for(canvas_w, bar_y, true)
}

/// Clickable controls inside the floating bar (`Capture`, `Start over`, optional `Solve`/`Cancel`, `Settings`).
pub fn floating_bar_buttons_for_action(
    canvas_w: u32,
    bar_y: i32,
    action: FloatingBarAction,
) -> Vec<(PanelHit, Rect)> {
    let bar = floating_bar_rect_for(canvas_w, bar_y, action.visible());
    let x0 = bar.x;
    let y = bar.y + 6;
    let mut out = vec![
        (
            PanelHit::CaptureShot,
            Rect {
                x: x0 + 16,
                y,
                width: 252,
                height: 32,
            },
        ),
        (
            PanelHit::NewSession,
            Rect {
                x: x0 + 282,
                y,
                width: 152,
                height: 32,
            },
        ),
    ];
    if action.visible() {
        out.push((
            if action == FloatingBarAction::Cancel {
                PanelHit::CancelInference
            } else {
                PanelHit::SendNow
            },
            Rect {
                x: x0 + 448,
                y,
                width: 148,
                height: 32,
            },
        ));
    }
    out.push((
        PanelHit::OpenSettings,
        Rect {
            x: x0 + bar.width as i32 - 48,
            y: bar.y + 7,
            width: 32,
            height: 30,
        },
    ));
    out
}

/// Clickable controls inside the floating bar (`Capture`, `Start over`, optional `Solve`, `Settings`).
pub fn floating_bar_buttons_for(
    canvas_w: u32,
    bar_y: i32,
    show_solve: bool,
) -> Vec<(PanelHit, Rect)> {
    let action = if show_solve {
        FloatingBarAction::Solve
    } else {
        FloatingBarAction::Hidden
    };
    floating_bar_buttons_for_action(canvas_w, bar_y, action)
}

/// Clickable controls inside the full floating bar (`Capture`, `Start over`, `Solve`, `Settings`).
pub fn floating_bar_buttons(canvas_w: u32, bar_y: i32) -> [(PanelHit, Rect); 4] {
    let btns = floating_bar_buttons_for(canvas_w, bar_y, true);
    [btns[0], btns[1], btns[2], btns[3]]
}

/// Hit-test screenshot thumbnails stacked horizontally above the floating bar.
pub fn floating_above_thumb_hit(
    canvas_w: u32,
    x: f32,
    y: f32,
    shot_count: usize,
) -> Option<PanelHit> {
    if y < 0.0 || y > FLOAT_SHOT_H as f32 {
        return None;
    }
    let bar_x = floating_bar_rect(canvas_w, 0).x;
    let visible = shot_count.min(5);
    let start_index = shot_count.saturating_sub(visible);
    for slot in 0..visible {
        let index = start_index + slot;
        let tx = bar_x + slot as i32 * (FLOAT_SHOT_W as i32 + FLOAT_SHOT_GAP);
        let del = Rect {
            x: tx + FLOAT_SHOT_W as i32 - 20,
            y: 4,
            width: 16,
            height: 16,
        };
        if in_rect(del, x, y) {
            return Some(PanelHit::DeleteShot(index));
        }
        let tile = Rect {
            x: tx,
            y: 0,
            width: FLOAT_SHOT_W,
            height: FLOAT_SHOT_H,
        };
        if in_rect(tile, x, y) {
            return Some(PanelHit::PreviewShot(index));
        }
    }
    None
}

/// Minimal controls at the bottom of the growing answer tray below the floating bar.
pub fn floating_tray_buttons(pbox: PanelBox) -> Vec<(PanelHit, Rect)> {
    let y = pbox.footer_y;
    let right_edge = pbox.bx + pbox.w - 24;
    vec![
        (
            PanelHit::ToggleClickThrough,
            Rect {
                x: pbox.bx + 24,
                y,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::ToggleMenu,
            Rect {
                x: pbox.bx + 56,
                y,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::Hide,
            Rect {
                x: pbox.bx + 88,
                y,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::Copy,
            Rect {
                x: right_edge - 134,
                y,
                width: 134,
                height: 24,
            },
        ),
    ]
}

/// Hit-test unified floating bar, screenshots stacked above it, and dynamic tray below it.
#[allow(clippy::too_many_arguments)]
pub fn floating_hit_test_with_action(
    canvas_w: u32,
    bar_y: i32,
    tray: Option<PanelBox>,
    view_mode: ViewMode,
    pane: SettingsPane,
    menu_open: bool,
    x: f32,
    y: f32,
    shot_count: usize,
    action: FloatingBarAction,
) -> Option<PanelHit> {
    if menu_open {
        if let Some(pbox) = tray {
            return hit_test_in(pbox, view_mode, pane, true, x, y);
        }
    }
    if shot_count > 0 && bar_y > 0 {
        if let Some(hit) = floating_above_thumb_hit(canvas_w, x, y, shot_count) {
            return Some(hit);
        }
    }
    for (hit, rect) in floating_bar_buttons_for_action(canvas_w, bar_y, action) {
        if in_rect(rect, x, y) {
            return Some(hit);
        }
    }
    let pbox = tray?;
    if y < pbox.by as f32 {
        return None;
    }
    if view_mode == ViewMode::Settings {
        let local_box = PanelBox {
            bx: pbox.bx,
            by: 0,
            ..pbox
        };
        return hit_test_in(
            local_box,
            ViewMode::Settings,
            pane,
            false,
            x,
            y - pbox.by as f32,
        );
    }
    for (hit, rect) in floating_tray_buttons(pbox) {
        if in_rect(rect, x, y) {
            return Some(hit);
        }
    }
    None
}

/// Hit-test unified floating bar, screenshots stacked above it, and dynamic tray below it.
#[allow(clippy::too_many_arguments)]
pub fn floating_hit_test(
    canvas_w: u32,
    bar_y: i32,
    tray: Option<PanelBox>,
    view_mode: ViewMode,
    pane: SettingsPane,
    menu_open: bool,
    x: f32,
    y: f32,
    shot_count: usize,
    show_solve: bool,
) -> Option<PanelHit> {
    let action = if show_solve {
        FloatingBarAction::Solve
    } else {
        FloatingBarAction::Hidden
    };
    floating_hit_test_with_action(
        canvas_w, bar_y, tray, view_mode, pane, menu_open, x, y, shot_count, action,
    )
}

/// Hit-test the dedicated Hex-style floating Settings window (`820 x 560`).
pub fn settings_window_hit_test(pane: SettingsPane, x: f32, y: f32) -> Option<PanelHit> {
    settings_window_hit_test_for(pane, false, x, y)
}

/// Hit-test the Settings window with GNOME-specific Privacy controls enabled when `gnome` is true.
pub fn settings_window_hit_test_for(
    pane: SettingsPane,
    gnome: bool,
    x: f32,
    y: f32,
) -> Option<PanelHit> {
    let hit = hit_test_in(
        PanelBox::settings_window(),
        ViewMode::Settings,
        pane,
        false,
        x,
        y,
    );
    if gnome && pane == SettingsPane::Privacy {
        let pbox = PanelBox::settings_window();
        let px = pbox.panel_x() + 28;
        let pw = (pbox.panel_w() - 56).max(200) as u32;
        let status_row = Rect {
            x: px,
            y: 104 + 49,
            width: pw,
            height: 48,
        };
        if in_rect(privacy_fix_button_rect(status_row), x, y) {
            return Some(PanelHit::FixExtension);
        }
        if hit == Some(PanelHit::ToggleLogToDisk) {
            return Some(PanelHit::ToggleAutoHideOnCapture);
        }
    }
    hit
}

fn settings_close_rect(pbox: PanelBox) -> Rect {
    Rect {
        x: pbox.panel_x() + pbox.panel_w() - 42,
        y: pbox.panel_y() + 14,
        width: 28,
        height: 28,
    }
}

fn settings_quit_rect(pbox: PanelBox) -> Rect {
    Rect {
        x: pbox.bx + 12,
        y: pbox.by + pbox.h - 62,
        width: (pbox.sidebar_w() - 24).max(80) as u32,
        height: 26,
    }
}

fn sidebar_tab_rect(pbox: PanelBox, idx: usize) -> Rect {
    Rect {
        x: pbox.bx + 12,
        y: pbox.by + 58 + idx as i32 * 36,
        width: (pbox.sidebar_w() - 24).max(80) as u32,
        height: 32,
    }
}

fn morph_menu_rect(pbox: PanelBox) -> Rect {
    Rect {
        x: pbox.bx + pbox.w / 2 - 122,
        y: pbox.footer_y - 206,
        width: 244,
        height: 196,
    }
}

fn morph_row_rect(pbox: PanelBox, idx: usize, y_shift: i32) -> Rect {
    let menu = morph_menu_rect(pbox);
    let extra_gap = if idx >= 4 { 4 } else { 0 } + if idx >= 5 { 4 } else { 0 };
    Rect {
        x: menu.x + 6,
        y: menu.y + y_shift + 6 + idx as i32 * 29 + extra_gap,
        width: menu.width - 12,
        height: 27,
    }
}

fn draw_section_label(frame: &mut Canvas, tp: &mut TextPainter<'_>, text: &str, x: i32, y: i32) {
    tp.draw(
        frame,
        text,
        10.5,
        Weight::SEMIBOLD,
        Rect {
            x,
            y,
            width: 440,
            height: 15,
        },
        Color::rgb(143, 143, 153),
    );
}

fn draw_card(frame: &mut Canvas, rect: Rect) {
    fill_rounded_rect(frame, rect, 10.0, CARD_BG);
    stroke_rounded_rect(frame, rect, 10.0, 1.0, CARD_BORDER);
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    row: Rect,
    icon: Icon,
    title: &str,
    sub: &str,
    on: bool,
    hover: Option<(f32, f32)>,
) {
    if contains(row, hover) {
        fill_rounded_rect(
            frame,
            Rect {
                x: row.x + 4,
                y: row.y + 3,
                width: row.width - 8,
                height: row.height - 6,
            },
            7.0,
            HOVER_BG,
        );
    }
    draw_icon(
        frame,
        icon,
        (row.x + 16) as f32,
        (row.y + 10) as f32,
        14.0,
        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 215],
    );
    tp.draw(
        frame,
        title,
        12.5,
        Weight::MEDIUM,
        Rect {
            x: row.x + 40,
            y: row.y + 8,
            width: row.width.saturating_sub(96),
            height: 17,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );
    tp.draw(
        frame,
        sub,
        10.5,
        Weight::NORMAL,
        Rect {
            x: row.x + 40,
            y: row.y + 26,
            width: row.width.saturating_sub(96),
            height: 15,
        },
        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
    );
    let sw = switch_rect(row);
    let (track_rgba, knob_rgba) = if on {
        ([236, 239, 244, 228], [18, 19, 22, 245])
    } else {
        ([255, 255, 255, 34], [235, 238, 244, 225])
    };
    fill_rounded_rect(frame, sw, 10.0, track_rgba);
    let knob_x = if on {
        sw.x + sw.width as i32 - 18
    } else {
        sw.x + 2
    };
    fill_rounded_rect(
        frame,
        Rect {
            x: knob_x,
            y: sw.y + 2,
            width: 16,
            height: 16,
        },
        8.0,
        knob_rgba,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_stepper_row(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    row: Rect,
    icon: Icon,
    title: &str,
    sub: &str,
    value: &str,
    hover: Option<(f32, f32)>,
) {
    draw_icon(
        frame,
        icon,
        (row.x + 16) as f32,
        (row.y + 10) as f32,
        14.0,
        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 215],
    );
    tp.draw(
        frame,
        title,
        12.5,
        Weight::MEDIUM,
        Rect {
            x: row.x + 40,
            y: row.y + 8,
            width: row.width.saturating_sub(148),
            height: 17,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );
    tp.draw(
        frame,
        sub,
        10.5,
        Weight::NORMAL,
        Rect {
            x: row.x + 40,
            y: row.y + 26,
            width: row.width.saturating_sub(148),
            height: 15,
        },
        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
    );

    let pill = Rect {
        x: row.x + row.width as i32 - 104,
        y: row.y + 12,
        width: 90,
        height: 24,
    };
    fill_rounded_rect(frame, pill, 7.0, KEYCAP_BG);

    let dec = stepper_dec_rect(row);
    let inc = stepper_inc_rect(row);
    if contains(dec, hover) {
        fill_rounded_rect(frame, dec, 6.0, [255, 255, 255, 24]);
    }
    if contains(inc, hover) {
        fill_rounded_rect(frame, inc, 6.0, [255, 255, 255, 24]);
    }
    draw_icon(
        frame,
        Icon::Minus,
        (dec.x + 6) as f32,
        (dec.y + 6) as f32,
        11.0,
        [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 225],
    );
    draw_icon(
        frame,
        Icon::Plus,
        (inc.x + 6) as f32,
        (inc.y + 6) as f32,
        11.0,
        [INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2], 225],
    );
    tp.draw(
        frame,
        value,
        11.0,
        Weight::SEMIBOLD,
        Rect {
            x: pill.x + 25,
            y: pill.y + 5,
            width: 40,
            height: 15,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );
}

fn draw_fact_row(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    row: Rect,
    icon: Icon,
    key: &str,
    value: &str,
) {
    draw_icon(
        frame,
        icon,
        (row.x + 16) as f32,
        (row.y + 16) as f32,
        14.0,
        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 215],
    );
    tp.draw(
        frame,
        key,
        12.0,
        Weight::MEDIUM,
        Rect {
            x: row.x + 40,
            y: row.y + 15,
            width: 96,
            height: 16,
        },
        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
    );
    tp.draw(
        frame,
        value,
        11.5,
        Weight::MEDIUM,
        Rect {
            x: row.x + 140,
            y: row.y + 15,
            width: row.width.saturating_sub(156),
            height: 16,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );
}

fn general_provider_row(px: i32, pw: u32) -> Rect {
    Rect {
        x: px,
        y: 292,
        width: pw,
        height: 46,
    }
}

fn general_api_key_row(px: i32, pw: u32) -> Rect {
    Rect {
        x: px,
        y: 292 + 136,
        width: pw,
        height: 46,
    }
}

fn provider_openai_rect(row: Rect) -> Rect {
    Rect {
        x: row.x + row.width as i32 - 160,
        y: row.y + 11,
        width: 74,
        height: 24,
    }
}

fn provider_gemini_rect(row: Rect) -> Rect {
    Rect {
        x: row.x + row.width as i32 - 80,
        y: row.y + 11,
        width: 68,
        height: 24,
    }
}

fn draw_provider_row(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    row: Rect,
    endpoint_host: &str,
    hover: Option<(f32, f32)>,
) {
    draw_icon(
        frame,
        Icon::Settings,
        (row.x + 16) as f32,
        (row.y + 16) as f32,
        14.0,
        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 215],
    );
    tp.draw(
        frame,
        "Provider",
        12.0,
        Weight::MEDIUM,
        Rect {
            x: row.x + 40,
            y: row.y + 15,
            width: 90,
            height: 16,
        },
        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
    );
    draw_provider_pill(
        frame,
        tp,
        provider_openai_rect(row),
        "OpenAI",
        endpoint_host == "api.openai.com",
        hover,
    );
    draw_provider_pill(
        frame,
        tp,
        provider_gemini_rect(row),
        "Gemini",
        endpoint_host == "generativelanguage.googleapis.com",
        hover,
    );
}

fn draw_provider_pill(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    rect: Rect,
    label: &str,
    active: bool,
    hover: Option<(f32, f32)>,
) {
    let (bg, border) = match (active, contains(rect, hover)) {
        (true, true) => ([167, 139, 250, 80], [167, 139, 250, 160]),
        (true, false) => ([167, 139, 250, 56], [167, 139, 250, 120]),
        (false, true) => ([255, 255, 255, 28], CARD_BORDER),
        (false, false) => (KEYCAP_BG, CARD_BORDER),
    };
    fill_rounded_rect(frame, rect, 7.0, bg);
    stroke_rounded_rect(frame, rect, 7.0, 1.0, border);
    let inset = if label.len() > 5 { 13 } else { 14 };
    tp.draw(
        frame,
        label,
        11.0,
        Weight::MEDIUM,
        Rect {
            x: rect.x + inset,
            y: rect.y + 5,
            width: rect.width.saturating_sub(16),
            height: 15,
        },
        if active {
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2])
        } else {
            Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2])
        },
    );
}

fn privacy_fix_button_rect(row: Rect) -> Rect {
    Rect {
        x: row.x + row.width as i32 - 122,
        y: row.y + 11,
        width: 108,
        height: 26,
    }
}

fn draw_stealth_status_row(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    row: Rect,
    summary: &str,
    needs_fix: bool,
    hover: Option<(f32, f32)>,
) {
    let icon_color = if needs_fix {
        [232, 114, 118, 240]
    } else {
        [126, 212, 172, 235]
    };
    draw_icon(
        frame,
        if needs_fix {
            Icon::AlertCircle
        } else {
            Icon::Shield
        },
        (row.x + 16) as f32,
        (row.y + 16) as f32,
        14.0,
        icon_color,
    );
    tp.draw(
        frame,
        "Stealth",
        12.0,
        Weight::MEDIUM,
        Rect {
            x: row.x + 40,
            y: row.y + 15,
            width: 86,
            height: 16,
        },
        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
    );
    let text_right = if needs_fix {
        privacy_fix_button_rect(row).x - 8
    } else {
        row.x + row.width as i32 - 16
    };
    let text_w = (text_right - (row.x + 132)).max(60) as u32;
    tp.draw(
        frame,
        summary,
        11.0,
        Weight::MEDIUM,
        Rect {
            x: row.x + 132,
            y: row.y + 15,
            width: text_w,
            height: 16,
        },
        if needs_fix {
            Color::rgb(245, 138, 142)
        } else {
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2])
        },
    );
    if needs_fix {
        let btn = privacy_fix_button_rect(row);
        let bg = if contains(btn, hover) {
            [232, 114, 118, 86]
        } else {
            [232, 114, 118, 52]
        };
        fill_rounded_rect(frame, btn, 7.0, bg);
        stroke_rounded_rect(frame, btn, 7.0, 1.0, [232, 114, 118, 160]);
        tp.draw(
            frame,
            "Fix extension",
            11.0,
            Weight::SEMIBOLD,
            Rect {
                x: btn.x + 14,
                y: btn.y + 6,
                width: btn.width.saturating_sub(20),
                height: 15,
            },
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
        );
    }
}

fn paste_key_rect(row: Rect) -> Rect {
    Rect {
        x: row.x + row.width as i32 - 96,
        y: row.y + 11,
        width: 82,
        height: 24,
    }
}

fn clear_key_rect(row: Rect) -> Rect {
    Rect {
        x: row.x + row.width as i32 - 156,
        y: row.y + 11,
        width: 54,
        height: 24,
    }
}

fn draw_api_key_row(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    row: Rect,
    status: &str,
    has_manual: bool,
    hover: Option<(f32, f32)>,
) {
    draw_icon(
        frame,
        Icon::Shield,
        (row.x + 16) as f32,
        (row.y + 16) as f32,
        14.0,
        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 215],
    );
    tp.draw(
        frame,
        "API key",
        12.0,
        Weight::MEDIUM,
        Rect {
            x: row.x + 40,
            y: row.y + 15,
            width: 86,
            height: 16,
        },
        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
    );
    let buttons_left = if has_manual {
        clear_key_rect(row).x
    } else {
        paste_key_rect(row).x
    };
    let status_w = (buttons_left - (row.x + 140) - 8).max(40) as u32;
    tp.draw(
        frame,
        status,
        11.5,
        Weight::MEDIUM,
        Rect {
            x: row.x + 140,
            y: row.y + 15,
            width: status_w,
            height: 16,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );

    if has_manual {
        let clear = clear_key_rect(row);
        let clear_bg = if contains(clear, hover) {
            [255, 255, 255, 28]
        } else {
            KEYCAP_BG
        };
        fill_rounded_rect(frame, clear, 7.0, clear_bg);
        stroke_rounded_rect(frame, clear, 7.0, 1.0, CARD_BORDER);
        tp.draw(
            frame,
            "Clear",
            11.0,
            Weight::MEDIUM,
            Rect {
                x: clear.x + 11,
                y: clear.y + 5,
                width: clear.width.saturating_sub(16),
                height: 15,
            },
            Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
        );
    }

    let paste = paste_key_rect(row);
    let paste_bg = if contains(paste, hover) {
        [167, 139, 250, 62]
    } else {
        [167, 139, 250, 38]
    };
    fill_rounded_rect(frame, paste, 7.0, paste_bg);
    stroke_rounded_rect(frame, paste, 7.0, 1.0, [167, 139, 250, 96]);
    tp.draw(
        frame,
        "Paste key",
        11.0,
        Weight::SEMIBOLD,
        Rect {
            x: paste.x + 14,
            y: paste.y + 5,
            width: paste.width.saturating_sub(18),
            height: 15,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );
}

fn switch_rect(row: Rect) -> Rect {
    Rect {
        x: row.x + row.width as i32 - 48,
        y: row.y + 14,
        width: 34,
        height: 20,
    }
}

fn stepper_dec_rect(row: Rect) -> Rect {
    Rect {
        x: row.x + row.width as i32 - 103,
        y: row.y + 13,
        width: 24,
        height: 22,
    }
}

fn stepper_inc_rect(row: Rect) -> Rect {
    Rect {
        x: row.x + row.width as i32 - 39,
        y: row.y + 13,
        width: 24,
        height: 22,
    }
}

fn appearance_reset_row_rect(x: i32, w: u32) -> Rect {
    Rect {
        x,
        y: 363,
        width: w,
        height: 48,
    }
}

fn reset_defaults_button_rect(row: Rect) -> Rect {
    Rect {
        x: row.x + row.width as i32 - 122,
        y: row.y + 11,
        width: 108,
        height: 26,
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_action_button_row(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    row: Rect,
    icon: Icon,
    title: &str,
    sub: &str,
    button_label: &str,
    hover: Option<(f32, f32)>,
) {
    draw_icon(
        frame,
        icon,
        (row.x + 16) as f32,
        (row.y + 10) as f32,
        14.0,
        [INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2], 215],
    );
    tp.draw(
        frame,
        title,
        12.5,
        Weight::MEDIUM,
        Rect {
            x: row.x + 40,
            y: row.y + 8,
            width: row.width.saturating_sub(172),
            height: 17,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );
    tp.draw(
        frame,
        sub,
        10.5,
        Weight::NORMAL,
        Rect {
            x: row.x + 40,
            y: row.y + 26,
            width: row.width.saturating_sub(172),
            height: 15,
        },
        Color::rgb(INK_SECONDARY[0], INK_SECONDARY[1], INK_SECONDARY[2]),
    );
    let btn = reset_defaults_button_rect(row);
    let bg = if contains(btn, hover) {
        [255, 255, 255, 36]
    } else {
        KEYCAP_BG
    };
    fill_rounded_rect(frame, btn, 7.0, bg);
    stroke_rounded_rect(frame, btn, 7.0, 1.0, CARD_BORDER);
    tp.draw(
        frame,
        button_label,
        11.0,
        Weight::MEDIUM,
        Rect {
            x: btn.x + 14,
            y: btn.y + 6,
            width: btn.width.saturating_sub(20),
            height: 15,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );
}

fn contains(rect: Rect, point: Option<(f32, f32)>) -> bool {
    point.is_some_and(|(x, y)| in_rect(rect, x, y))
}

pub(crate) fn in_rect(rect: Rect, x: f32, y: f32) -> bool {
    let rx = rect.x as f32;
    let ry = rect.y as f32;
    x >= rx && x <= rx + rect.width as f32 && y >= ry && y <= ry + rect.height as f32
}

pub(crate) fn hover_in(rect: Rect, point: Option<(f32, f32)>) -> bool {
    contains(rect, point)
}

pub fn solver_top_pill_tint(hover: bool, active: bool) -> ([u8; 4], [u8; 4]) {
    if active {
        ([88, 97, 103, 240], [255, 255, 255, 58])
    } else if hover {
        ([82, 90, 96, 225], [255, 255, 255, 48])
    } else {
        ([72, 79, 84, 210], [255, 255, 255, 34])
    }
}

pub fn water_chip_tint(hover: bool) -> [u8; 4] {
    if hover {
        [255, 255, 255, 26]
    } else {
        [255, 255, 255, 0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_pane_hits_opacity_and_reset_controls() {
        let pbox = PanelBox::settings_window();
        let px = pbox.panel_x() + 28;
        let pw = (pbox.panel_w() - 56).max(200) as u32;
        let opacity_row = Rect {
            x: px,
            y: 104 + 49,
            width: pw,
            height: 48,
        };
        let dec = stepper_dec_rect(opacity_row);
        let inc = stepper_inc_rect(opacity_row);

        assert_eq!(
            settings_window_hit_test(
                SettingsPane::Appearance,
                dec.x as f32 + 4.0,
                dec.y as f32 + 4.0,
            ),
            Some(PanelHit::OpacityDec)
        );
        assert_eq!(
            settings_window_hit_test(
                SettingsPane::Appearance,
                inc.x as f32 + 4.0,
                inc.y as f32 + 4.0,
            ),
            Some(PanelHit::OpacityInc)
        );
        assert_eq!(
            settings_window_hit_test(SettingsPane::Appearance, px as f32 + 20.0, 104.0 + 115.0),
            Some(PanelHit::ToggleOpacity)
        );
        assert_eq!(
            settings_window_hit_test(SettingsPane::Appearance, px as f32 + 20.0, 104.0 + 165.0),
            Some(PanelHit::ToggleCursorCue)
        );
        let reset_btn = reset_defaults_button_rect(appearance_reset_row_rect(px, pw));
        assert_eq!(
            settings_window_hit_test(
                SettingsPane::Appearance,
                reset_btn.x as f32 + 10.0,
                reset_btn.y as f32 + 10.0,
            ),
            Some(PanelHit::ResetDefaults)
        );
        let fix_btn = privacy_fix_button_rect(Rect {
            x: px,
            y: 104 + 49,
            width: pw,
            height: 48,
        });
        assert_eq!(
            settings_window_hit_test_for(
                SettingsPane::Privacy,
                true,
                fix_btn.x as f32 + 10.0,
                fix_btn.y as f32 + 10.0,
            ),
            Some(PanelHit::FixExtension)
        );
        assert_eq!(
            settings_window_hit_test_for(SettingsPane::Privacy, true, px as f32 + 20.0, 215.0),
            Some(PanelHit::ToggleAutoHideOnCapture)
        );
        assert_eq!(
            settings_window_hit_test_for(SettingsPane::Privacy, false, px as f32 + 20.0, 215.0),
            Some(PanelHit::ToggleLogToDisk)
        );
    }
}
