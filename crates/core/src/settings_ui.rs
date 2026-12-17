//! Dedub/Hex-style Settings sidebar & cards plus Sizzie frosted Morph Menu overlay.

use cosmic_text::{Attrs, Buffer, Color, Family, FontSystem, Shaping, SwashCache, Weight};
use tiny_skia::{
    Color as SkiaColor, GradientStop, LinearGradient, Paint, Point, SpreadMode, Stroke, Transform,
};

use crate::config::Hotkeys;
use crate::hud::{EAR_SIZE, EXPANDED_HEIGHT, EXPANDED_WIDTH};
use crate::icons::{draw_icon, Icon};
use crate::theme::{
    draw_buffer_glyphs, draw_hairline, fill_rounded_rect, rect_path, set_scaled_metrics,
    set_scaled_size, stroke_rounded_rect, Canvas, INK_PRIMARY, INK_SECONDARY, WATER_CORAL,
    WATER_MINT,
};
use crate::Rect;

const BX: i32 = EAR_SIZE as i32;
const BODY_W: i32 = EXPANDED_WIDTH as i32;
const BODY_H: i32 = EXPANDED_HEIGHT as i32;
const SIDEBAR_W: i32 = 152;
const DETAIL_X: i32 = BX + SIDEBAR_W + 1;
const DETAIL_W: i32 = BODY_W - SIDEBAR_W - 1;

// Neutral charcoal-slate glass palette matching the reference UI.
const SIDEBAR_BG: [u8; 3] = [20, 23, 26];
const CANVAS_BG: [u8; 3] = [24, 28, 31];
const CARD_BG: [u8; 4] = [34, 39, 43, 232];
const CARD_BORDER: [u8; 4] = [255, 255, 255, 28];
const DIVIDER: [u8; 4] = [255, 255, 255, 18];
const SELECTION_BG: [u8; 4] = [52, 58, 63, 255];
const HOVER_BG: [u8; 4] = [255, 255, 255, 18];
const KEYCAP_BG: [u8; 4] = [45, 50, 54, 245];
const ACCENT_BLUE: [u8; 3] = [132, 198, 214];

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
    Copy,
    ToggleClickThrough,
    ToggleMenu,
    Collapse,
    Hide,
    // Bottom bar (Solver)
    NewSession,
    SendNow,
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
    BackToSolver,
    SettingsTab(SettingsPane),
    ToggleWindowBounds,
    ToggleMock,
    ShotsDec,
    ShotsInc,
    FontDec,
    FontInc,
    OpacityDec,
    OpacityInc,
    ToggleCursorCue,
    ToggleHoverNotch,
    ToggleLogToDisk,
}

/// Snapshot of live settings rendered in the Settings view and Morph Menu.
#[derive(Clone, Debug)]
pub struct UiSettingsSnapshot {
    pub model: String,
    pub endpoint_host: String,
    pub capture_window_bounds: bool,
    pub max_shots: u8,
    pub mock: bool,
    pub font_size: f32,
    pub opacity: f32,
    pub log_to_disk: bool,
    pub cursor_cue_enabled: bool,
    pub hover_notch_enabled: bool,
    pub capture_capability: String,
    pub hotkeys: Hotkeys,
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
        let attrs = Attrs::new().family(self.sans).weight(weight);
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
        let attrs = Attrs::new()
            .family(Family::Monospace)
            .weight(Weight::MEDIUM);
        self.label
            .set_text(self.font, text, &attrs, Shaping::Advanced);
        draw_buffer_glyphs(frame, self.label, self.font, self.glyphs, color, area);
    }
}

/// Draw the Dedub/Hex-style Settings workspace inside the expanded notch shell.
#[allow(clippy::too_many_arguments)]
pub fn draw_settings_view(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    pane: SettingsPane,
    cfg: &UiSettingsSnapshot,
    opacity_u8: u8,
    hover: Option<(f32, f32)>,
    saved_flash: bool,
) {
    // Left sidebar (`sidebarBg` clipped cleanly below top bezel).
    let side_rect = Rect {
        x: BX + 1,
        y: 1,
        width: (SIDEBAR_W - 1) as u32,
        height: (BODY_H - 2) as u32,
    };
    fill_rounded_rect(
        frame,
        side_rect,
        20.0,
        [SIDEBAR_BG[0], SIDEBAR_BG[1], SIDEBAR_BG[2], opacity_u8],
    );
    // Square off top/right corners of sidebar inside notch shell.
    fill_rounded_rect(
        frame,
        Rect {
            x: BX + 1,
            y: 1,
            width: (SIDEBAR_W - 1) as u32,
            height: 44,
        },
        0.0,
        [SIDEBAR_BG[0], SIDEBAR_BG[1], SIDEBAR_BG[2], opacity_u8],
    );
    fill_rounded_rect(
        frame,
        Rect {
            x: BX + SIDEBAR_W - 22,
            y: BODY_H - 24,
            width: 22,
            height: 22,
        },
        0.0,
        [SIDEBAR_BG[0], SIDEBAR_BG[1], SIDEBAR_BG[2], opacity_u8],
    );

    // Right canvas background.
    fill_rounded_rect(
        frame,
        Rect {
            x: DETAIL_X,
            y: 1,
            width: (DETAIL_W - 1) as u32,
            height: (BODY_H - 2) as u32,
        },
        20.0,
        [CANVAS_BG[0], CANVAS_BG[1], CANVAS_BG[2], opacity_u8],
    );

    // Vertical divider hairline between sidebar & detail pane.
    fill_rounded_rect(
        frame,
        Rect {
            x: BX + SIDEBAR_W,
            y: 1,
            width: 1,
            height: (BODY_H - 2) as u32,
        },
        0.0,
        CARD_BORDER,
    );

    // Sidebar title (below hardware notch area at y=44) + Back button at y=10 left wing.
    let back_rect = settings_back_rect();
    let back_hov = contains(back_rect, hover);
    fill_rounded_rect(
        frame,
        back_rect,
        13.0,
        if back_hov {
            [255, 255, 255, 28]
        } else {
            [255, 255, 255, 14]
        },
    );
    stroke_rounded_rect(frame, back_rect, 13.0, 1.0, [255, 255, 255, 22]);
    draw_icon(
        frame,
        Icon::ArrowLeft,
        (back_rect.x + 8) as f32,
        (back_rect.y + 7) as f32,
        12.0,
        [235, 240, 255, 235],
    );
    tp.draw(
        frame,
        "Solver",
        11.5,
        Weight::MEDIUM,
        Rect {
            x: back_rect.x + 24,
            y: back_rect.y + 5,
            width: 48,
            height: 16,
        },
        Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
    );

    // Close/Hide button on top-right wing of Settings header too.
    let hide_rect = settings_hide_rect();
    let hide_hov = contains(hide_rect, hover);
    fill_rounded_rect(
        frame,
        hide_rect,
        13.0,
        if hide_hov {
            [255, 99, 105, 52]
        } else {
            [255, 255, 255, 14]
        },
    );
    stroke_rounded_rect(frame, hide_rect, 13.0, 1.0, [255, 255, 255, 20]);
    draw_icon(
        frame,
        Icon::X,
        (hide_rect.x + 6) as f32,
        (hide_rect.y + 6) as f32,
        14.0,
        [255, 255, 255, 195],
    );

    // Sidebar navigation items (y=52..).
    for (idx, item) in SettingsPane::ALL.iter().enumerate() {
        let rect = sidebar_tab_rect(idx);
        let selected = *item == pane;
        let hovered = contains(rect, hover);
        if selected {
            fill_rounded_rect(frame, rect, 7.0, SELECTION_BG);
        } else if hovered {
            fill_rounded_rect(frame, rect, 7.0, HOVER_BG);
        }
        let icon_color = if selected {
            [ACCENT_BLUE[0], ACCENT_BLUE[1], ACCENT_BLUE[2], 245]
        } else {
            [143, 143, 153, 220]
        };
        draw_icon(
            frame,
            item.icon(),
            (rect.x + 10) as f32,
            (rect.y + 8) as f32,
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
                y: rect.y + 7,
                width: rect.width - 36,
                height: 18,
            },
            if selected {
                Color::rgb(245, 245, 250)
            } else {
                Color::rgb(168, 170, 182)
            },
        );
    }

    // Sidebar footer version tag.
    tp.draw(
        frame,
        "lens 0.1.0",
        10.5,
        Weight::MEDIUM,
        Rect {
            x: BX + 16,
            y: BODY_H - 26,
            width: 110,
            height: 14,
        },
        Color::rgba(143, 143, 153, 170),
    );

    // Detail pane header (y=48, safely below notch!).
    let pad_x = DETAIL_X + 20;
    let content_w = (DETAIL_W - 40) as u32;
    tp.draw(
        frame,
        pane.title(),
        17.0,
        Weight::SEMIBOLD,
        Rect {
            x: pad_x,
            y: 48,
            width: 180,
            height: 24,
        },
        Color::rgb(245, 245, 250),
    );
    if saved_flash {
        let badge = Rect {
            x: pad_x + content_w as i32 - 64,
            y: 50,
            width: 64,
            height: 20,
        };
        fill_rounded_rect(
            frame,
            badge,
            10.0,
            [WATER_MINT[0], WATER_MINT[1], WATER_MINT[2], 32],
        );
        draw_icon(
            frame,
            Icon::Check,
            (badge.x + 7) as f32,
            (badge.y + 4) as f32,
            11.0,
            [WATER_MINT[0], WATER_MINT[1], WATER_MINT[2], 240],
        );
        tp.draw(
            frame,
            "Saved",
            10.5,
            Weight::SEMIBOLD,
            Rect {
                x: badge.x + 21,
                y: badge.y + 3,
                width: 40,
                height: 14,
            },
            Color::rgb(WATER_MINT[0], WATER_MINT[1], WATER_MINT[2]),
        );
    }

    match pane {
        SettingsPane::General => draw_general_pane(frame, tp, cfg, pad_x, content_w, hover),
        SettingsPane::Appearance => draw_appearance_pane(frame, tp, cfg, pad_x, content_w, hover),
        SettingsPane::Shortcuts => draw_shortcuts_pane(frame, tp, &cfg.hotkeys, pad_x, content_w),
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
    let mut y = 86;
    draw_section_label(frame, tp, "CAPTURE", x, y);
    y += 18;
    let card1 = Rect {
        x,
        y,
        width: w,
        height: 148,
    };
    draw_card(frame, card1);

    draw_toggle_row(
        frame,
        tp,
        Rect {
            x,
            y,
            width: w,
            height: 48,
        },
        "Capture focused window",
        "Clip screenshot to active window bounds",
        cfg.capture_window_bounds,
        hover,
    );
    draw_hairline(
        frame,
        (x + 14) as f32,
        (y + 48) as f32,
        (w - 28) as f32,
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
        "Shot buffer capacity",
        "Max screenshots held in memory",
        &format!("{}", cfg.max_shots),
        hover,
    );
    draw_hairline(
        frame,
        (x + 14) as f32,
        (y + 97) as f32,
        (w - 28) as f32,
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
        "Offline mock mode",
        "Stream canned reply without calling API",
        cfg.mock,
        hover,
    );

    y += 168;
    draw_section_label(frame, tp, "INFERENCE", x, y);
    y += 18;
    let card2 = Rect {
        x,
        y,
        width: w,
        height: 92,
    };
    draw_card(frame, card2);
    draw_fact_row(
        frame,
        tp,
        Rect {
            x,
            y,
            width: w,
            height: 45,
        },
        "Model",
        &cfg.model,
    );
    draw_hairline(
        frame,
        (x + 14) as f32,
        (y + 45) as f32,
        (w - 28) as f32,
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
        "Endpoint",
        &cfg.endpoint_host,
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
    let mut y = 86;
    draw_section_label(frame, tp, "GLASS & TYPE", x, y);
    y += 18;
    draw_card(
        frame,
        Rect {
            x,
            y,
            width: w,
            height: 196,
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
        "Code & prose size",
        "Body font size in pixels",
        &format!("{:.0}px", cfg.font_size),
        hover,
    );
    draw_hairline(
        frame,
        (x + 14) as f32,
        (y + 48) as f32,
        (w - 28) as f32,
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
        "Glass opacity",
        "Stealth transparency over pages",
        &format!("{:.0}%", cfg.opacity * 100.0),
        hover,
    );
    draw_hairline(
        frame,
        (x + 14) as f32,
        (y + 97) as f32,
        (w - 28) as f32,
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
        "Cursor follower cue",
        "Show arrowhead + status pill near cursor",
        cfg.cursor_cue_enabled,
        hover,
    );
    draw_hairline(
        frame,
        (x + 14) as f32,
        (y + 146) as f32,
        (w - 28) as f32,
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
        "Hover notch to open",
        "Pop open when pointer enters notch pill",
        cfg.hover_notch_enabled,
        hover,
    );
}

fn draw_shortcuts_pane(frame: &mut Canvas, tp: &mut TextPainter<'_>, hk: &Hotkeys, x: i32, w: u32) {
    let y = 86;
    draw_section_label(frame, tp, "GLOBAL HOTKEYS (config.json)", x, y);
    let list_y = y + 18;
    let vim_hint = format!(
        "{} / {} / {} / {}",
        hk.vim_left,
        hk.vim_down.rsplit('+').next().unwrap_or("J"),
        hk.vim_up.rsplit('+').next().unwrap_or("K"),
        hk.vim_right.rsplit('+').next().unwrap_or("L"),
    );
    let items: [(&str, &str); 10] = [
        ("Capture shot", &hk.capture),
        ("Send manually", &hk.send),
        ("Preview shots", &hk.preview),
        ("Drop last shot", &hk.drop_last),
        ("Vim UI & preview", &vim_hint),
        ("Stealth hide / show", &hk.hide),
        ("Toggle pass / scroll", &hk.toggle_click_through),
        ("Copy code", &hk.copy),
        ("New session", &hk.new_session),
        ("Quit lens", &hk.quit),
    ];
    let row_h = 33;
    draw_card(
        frame,
        Rect {
            x,
            y: list_y,
            width: w,
            height: (items.len() as i32 * row_h) as u32,
        },
    );
    for (i, (label, keys)) in items.iter().enumerate() {
        let ry = list_y + i as i32 * row_h;
        if i > 0 {
            draw_hairline(frame, (x + 14) as f32, ry as f32, (w - 28) as f32, DIVIDER);
        }
        tp.draw(
            frame,
            label,
            11.5,
            Weight::MEDIUM,
            Rect {
                x: x + 14,
                y: ry + 8,
                width: 156,
                height: 16,
            },
            Color::rgb(INK_PRIMARY[0], INK_PRIMARY[1], INK_PRIMARY[2]),
        );
        let key_w = (keys.chars().count() as u32 * 7 + 16).clamp(64, 178);
        let cap = Rect {
            x: x + w as i32 - 14 - key_w as i32,
            y: ry + 6,
            width: key_w,
            height: 21,
        };
        fill_rounded_rect(frame, cap, 6.0, KEYCAP_BG);
        stroke_rounded_rect(frame, cap, 6.0, 1.0, [255, 255, 255, 22]);
        tp.draw_mono(
            frame,
            keys,
            10.0,
            Rect {
                x: cap.x + 8,
                y: cap.y + 4,
                width: key_w - 12,
                height: 14,
            },
            Color::rgb(196, 218, 255),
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
    let mut y = 86;
    draw_section_label(frame, tp, "STEALTH & DATA", x, y);
    y += 18;
    draw_card(
        frame,
        Rect {
            x,
            y,
            width: w,
            height: 146,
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
        "Capture API",
        &cfg.capture_capability,
    );
    draw_hairline(
        frame,
        (x + 14) as f32,
        (y + 48) as f32,
        (w - 28) as f32,
        DIVIDER,
    );
    draw_fact_row(
        frame,
        tp,
        Rect {
            x,
            y: y + 49,
            width: w,
            height: 48,
        },
        "Focus & sharing",
        "Nonactivating · sharingType = none",
    );
    draw_hairline(
        frame,
        (x + 14) as f32,
        (y + 97) as f32,
        (w - 28) as f32,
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
        "Disk diagnostics",
        "Keep screenshots in memory regardless",
        cfg.log_to_disk,
        hover,
    );
}

/// Draw Sizzie's frosted-glass Morph Menu anchored top-right inside the expanded notch card.
pub fn draw_morph_menu(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    cfg: &UiSettingsSnapshot,
    reveal: f32,
    hover: Option<(f32, f32)>,
) {
    let reveal = reveal.clamp(0.0, 1.0);
    if reveal < 0.03 {
        return;
    }
    let menu = morph_menu_rect();
    let y_shift = ((1.0 - reveal) * -8.0).round() as i32;
    let card = Rect {
        x: menu.x,
        y: menu.y + y_shift,
        width: menu.width,
        height: menu.height,
    };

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
        [0, 0, 0, (125.0 * reveal).round() as u8],
    );
    fill_rounded_rect(
        frame,
        card,
        14.0,
        [28, 33, 37, (242.0 * reveal).round() as u8],
    );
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

    let rows: [(&str, Option<&str>, bool, bool); 6] = [
        (
            "Mock mode",
            Some(if cfg.mock { "On" } else { "Off" }),
            cfg.mock,
            false,
        ),
        (
            "Window bounds",
            Some(if cfg.capture_window_bounds {
                "Win"
            } else {
                "Full"
            }),
            cfg.capture_window_bounds,
            false,
        ),
        ("Cursor cue", None, cfg.cursor_cue_enabled, false),
        ("Hover notch", None, cfg.hover_notch_enabled, false),
        ("Settings…", None, false, false),
        ("Quit lens", Some("⌃⇧Q"), false, true),
    ];

    for (idx, (name, badge, active, danger)) in rows.iter().enumerate() {
        let r = morph_row_rect(idx, y_shift);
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
            fill_rounded_rect(
                frame,
                r,
                8.0,
                if *danger {
                    [242, 114, 124, (38.0 * reveal) as u8]
                } else {
                    [255, 255, 255, (22.0 * reveal) as u8]
                },
            );
        }
        let fg = if *danger {
            Color::rgba(
                WATER_CORAL[0],
                WATER_CORAL[1],
                WATER_CORAL[2],
                (240.0 * reveal) as u8,
            )
        } else {
            Color::rgba(
                INK_PRIMARY[0],
                INK_PRIMARY[1],
                INK_PRIMARY[2],
                (242.0 * reveal) as u8,
            )
        };
        tp.draw(
            frame,
            name,
            12.0,
            Weight::MEDIUM,
            Rect {
                x: r.x + 10,
                y: r.y + 7,
                width: 126,
                height: 16,
            },
            fg,
        );
        if let Some(badge) = badge {
            tp.draw(
                frame,
                badge,
                10.5,
                Weight::MEDIUM,
                Rect {
                    x: r.x + r.width as i32 - 54,
                    y: r.y + 8,
                    width: 30,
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
                [158, 193, 255, (240.0 * reveal) as u8],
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
    if menu_open {
        let menu = morph_menu_rect();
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
                if in_rect(morph_row_rect(idx, 0), x, y) {
                    return Some(*hit);
                }
            }
            return None;
        }
        return Some(PanelHit::DismissMenu);
    }

    match view_mode {
        ViewMode::Settings => {
            if in_rect(settings_back_rect(), x, y) {
                return Some(PanelHit::BackToSolver);
            }
            if in_rect(settings_hide_rect(), x, y) {
                return Some(PanelHit::Hide);
            }
            for (idx, tab) in SettingsPane::ALL.iter().enumerate() {
                if in_rect(sidebar_tab_rect(idx), x, y) {
                    return Some(PanelHit::SettingsTab(*tab));
                }
            }
            let px = DETAIL_X + 20;
            let pw = (DETAIL_W - 40) as u32;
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
                        return Some(PanelHit::ToggleCursorCue);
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
                        return Some(PanelHit::ToggleHoverNotch);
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
            for (hit, rect) in solver_header_buttons() {
                if in_rect(rect, x, y) {
                    return Some(hit);
                }
            }
            for (hit, rect) in solver_bottom_buttons() {
                if in_rect(rect, x, y) {
                    return Some(hit);
                }
            }
            None
        }
    }
}

pub fn solver_header_buttons() -> [(PanelHit, Rect); 3] {
    let right_edge = BX + BODY_W - 16;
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
    let thumb_y = 403;
    let thumb_w = 42;
    let thumb_h = 28;
    for index in 0..shot_count.min(10) {
        let tx = BX + 18 + index as i32 * (thumb_w + 6);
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

pub fn solver_bottom_buttons() -> [(PanelHit, Rect); 6] {
    let left_x = BX + 16;
    let right_edge = BX + BODY_W - 16;
    let mid_x = BX + BODY_W / 2;
    [
        (
            PanelHit::Hide,
            Rect {
                x: left_x,
                y: 438,
                width: 24,
                height: 24,
            },
        ),
        (
            PanelHit::NewSession,
            Rect {
                x: mid_x - 62,
                y: 438,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::ToggleClickThrough,
            Rect {
                x: mid_x - 32,
                y: 438,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::ToggleMenu,
            Rect {
                x: mid_x - 2,
                y: 438,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::OpenSettings,
            Rect {
                x: mid_x + 36,
                y: 438,
                width: 26,
                height: 24,
            },
        ),
        (
            PanelHit::Copy,
            Rect {
                x: right_edge - 108,
                y: 438,
                width: 108,
                height: 24,
            },
        ),
    ]
}

fn settings_back_rect() -> Rect {
    Rect {
        x: BX + 16,
        y: 8,
        width: 76,
        height: 26,
    }
}

fn settings_hide_rect() -> Rect {
    Rect {
        x: BX + BODY_W - 44,
        y: 8,
        width: 26,
        height: 26,
    }
}

fn sidebar_tab_rect(idx: usize) -> Rect {
    Rect {
        x: BX + 10,
        y: 52 + idx as i32 * 36,
        width: (SIDEBAR_W - 20) as u32,
        height: 30,
    }
}

fn morph_menu_rect() -> Rect {
    Rect {
        x: BX + BODY_W / 2 - 110,
        y: 232,
        width: 220,
        height: 196,
    }
}

fn morph_row_rect(idx: usize, y_shift: i32) -> Rect {
    let menu = morph_menu_rect();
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
            width: 220,
            height: 15,
        },
        Color::rgb(143, 143, 153),
    );
}

fn draw_card(frame: &mut Canvas, rect: Rect) {
    fill_rounded_rect(frame, rect, 10.0, CARD_BG);
    stroke_rounded_rect(frame, rect, 10.0, 1.0, CARD_BORDER);
}

fn draw_toggle_row(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    row: Rect,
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
    tp.draw(
        frame,
        title,
        12.5,
        Weight::MEDIUM,
        Rect {
            x: row.x + 14,
            y: row.y + 8,
            width: row.width - 70,
            height: 17,
        },
        Color::rgb(241, 241, 246),
    );
    tp.draw(
        frame,
        sub,
        10.5,
        Weight::NORMAL,
        Rect {
            x: row.x + 14,
            y: row.y + 26,
            width: row.width - 70,
            height: 15,
        },
        Color::rgb(143, 143, 153),
    );
    let sw = switch_rect(row);
    let track_rgba = if on {
        [ACCENT_BLUE[0], ACCENT_BLUE[1], ACCENT_BLUE[2], 240]
    } else {
        [255, 255, 255, 36]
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
        [255, 255, 255, 248],
    );
}

fn draw_stepper_row(
    frame: &mut Canvas,
    tp: &mut TextPainter<'_>,
    row: Rect,
    title: &str,
    sub: &str,
    value: &str,
    hover: Option<(f32, f32)>,
) {
    tp.draw(
        frame,
        title,
        12.5,
        Weight::MEDIUM,
        Rect {
            x: row.x + 14,
            y: row.y + 8,
            width: row.width - 120,
            height: 17,
        },
        Color::rgb(241, 241, 246),
    );
    tp.draw(
        frame,
        sub,
        10.5,
        Weight::NORMAL,
        Rect {
            x: row.x + 14,
            y: row.y + 26,
            width: row.width - 120,
            height: 15,
        },
        Color::rgb(143, 143, 153),
    );

    let pill = Rect {
        x: row.x + row.width as i32 - 104,
        y: row.y + 12,
        width: 90,
        height: 24,
    };
    fill_rounded_rect(frame, pill, 12.0, KEYCAP_BG);
    stroke_rounded_rect(frame, pill, 12.0, 1.0, [255, 255, 255, 22]);

    let dec = stepper_dec_rect(row);
    let inc = stepper_inc_rect(row);
    if contains(dec, hover) {
        fill_rounded_rect(frame, dec, 10.0, [255, 255, 255, 26]);
    }
    if contains(inc, hover) {
        fill_rounded_rect(frame, inc, 10.0, [255, 255, 255, 26]);
    }
    draw_icon(
        frame,
        Icon::Minus,
        (dec.x + 6) as f32,
        (dec.y + 6) as f32,
        11.0,
        [220, 225, 240, 235],
    );
    draw_icon(
        frame,
        Icon::Plus,
        (inc.x + 6) as f32,
        (inc.y + 6) as f32,
        11.0,
        [220, 225, 240, 235],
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
        Color::rgb(241, 241, 246),
    );
}

fn draw_fact_row(frame: &mut Canvas, tp: &mut TextPainter<'_>, row: Rect, key: &str, value: &str) {
    tp.draw(
        frame,
        key,
        12.0,
        Weight::MEDIUM,
        Rect {
            x: row.x + 14,
            y: row.y + 15,
            width: 96,
            height: 16,
        },
        Color::rgb(143, 143, 153),
    );
    tp.draw(
        frame,
        value,
        11.5,
        Weight::MEDIUM,
        Rect {
            x: row.x + 114,
            y: row.y + 15,
            width: row.width - 128,
            height: 16,
        },
        Color::rgb(230, 234, 245),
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
