use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, MainThreadBound};
use finalsight_capture_mac::{CaptureTarget, MacCapture};
use finalsight_core::{
    encode_shot, floating_hit_test_with_action, is_ghost_opacity, last_code_block,
    preview_hit_test, settings_window_hit_test, step_opacity, toggle_opacity, AppendShot, Config,
    CursorCueRenderer, CursorCueStyle, Error, FloatingBarAction, FloatingLayout, FooterStatus,
    HudActivity, Inference, InferenceEvent, NotchQueue, Overlay, PanelHit, PanelRenderFrame,
    PanelRenderer, PillMode, PreviewHit, PreviewRenderer, Result, SettingsPane, ShotBuffer, Spring,
    UiSettingsSnapshot, ViewMode, DEFAULT_FONT_SIZE, DEFAULT_OPACITY, FLOAT_BAR_COMPACT_W,
    FLOAT_BAR_GAP, FLOAT_BAR_H, FLOAT_MENU_MIN_TRAY_H, MAX_OPACITY, MIN_OPACITY, WATER_FADE,
    WATER_MORPH, WATER_TRAIL,
};
use finalsight_overlay_mac::{
    clamp_cue_top_left, copy_text, cursor_cue_offset, cursor_location, cursor_scale_factor,
    cursor_screen, request_quit, run_hotkeys, set_preview_keys, Action, FloatingHudWindow,
    FrameTicker, MacOverlay, ScreenMetrics,
};
use objc2::MainThreadMarker;

const CURSOR_ERROR_HOLD: Duration = Duration::from_secs(4);
const TOAST_TTL: Duration = Duration::from_millis(1400);
const COPIED_FLASH_TTL: Duration = Duration::from_millis(2000);
const ATTENTION_TTL: Duration = Duration::from_millis(2600);
const SAVED_FLASH_TTL: Duration = Duration::from_millis(1400);
const STREAM_PAINT_INTERVAL: Duration = Duration::from_millis(90);

#[derive(Clone, PartialEq, Eq)]
struct CursorRenderKey {
    is_processing: bool,
    wave_q: i32,
    emerge_q: i32,
    expand_q: i32,
    tint_q: i32,
    alpha_q: i32,
    scale_bits: u32,
    cursor_scale_q: i32,
    label: Option<String>,
}

struct CursorRenderCache {
    last_render: Option<CursorRenderKey>,
    last_size: (f64, f64),
}

impl CursorRenderCache {
    fn new() -> Self {
        Self {
            last_render: None,
            last_size: (24.0, 24.0),
        }
    }

    fn invalidate(&mut self) {
        self.last_render = None;
    }

    fn try_reuse_with(
        &self,
        key: &CursorRenderKey,
        reposition: impl FnOnce(f64, f64) -> bool,
    ) -> bool {
        self.last_render.as_ref() == Some(key) && reposition(self.last_size.0, self.last_size.1)
    }

    fn record_shown(&mut self, key: CursorRenderKey, width: f64, height: f64) {
        self.last_size = (width, height);
        self.last_render = Some(key);
    }
}

struct Session {
    overlay: MacOverlay,
    cursor_window: FloatingHudWindow,
    preview_window: FloatingHudWindow,
    settings_window: FloatingHudWindow,
    renderer: PanelRenderer,
    cursor_renderer: CursorCueRenderer,
    preview_renderer: PreviewRenderer,
    notch_queue: NotchQueue,
    capture_send: mpsc::SyncSender<Request>,
    shots: ShotBuffer,
    inference: Result<Inference>,
    ticker: FrameTicker,
    main: MainThreadMarker,
    config: Config,
    config_path: PathBuf,
    prompt_path: PathBuf,
    capture_capability: String,
    model: String,
    revision: u64,
    answer: String,
    notice: Option<String>,
    activity: HudActivity,
    finished: Option<(Duration, Option<u64>)>,
    code: Option<String>,
    generation: Arc<AtomicU64>,
    visible: bool,
    expanded: bool,
    click_through: bool,
    panel_dirty: bool,
    stream_dirty: bool,
    floating_uploaded: bool,
    last_layout: Option<FloatingLayout>,
    cached_content_layout: Option<FloatingLayout>,
    had_toast: bool,
    tray_h: Spring,
    view_mode: ViewMode,
    settings_pane: SettingsPane,
    menu_open: bool,
    menu_reveal: Spring,
    hover: Option<(f32, f32)>,
    hover_hit: Option<PanelHit>,
    pending_scroll: f32,
    preview_index: Option<usize>,
    preview_hover: Option<(f32, f32)>,
    preview_hover_hit: Option<PreviewHit>,
    settings_hover: Option<(f32, f32)>,
    settings_hover_hit: Option<PanelHit>,
    saved_until: Option<Instant>,
    copied_until: Option<Instant>,
    cursor_cue_enabled: bool,
    hover_notch_enabled: bool,
    restore_opacity: f32,
    cursor_x: Spring,
    cursor_y: Spring,
    cursor_emerge: Spring,
    cursor_alpha: Spring,
    cursor_error_expand: Spring,
    cursor_error_tint: Spring,
    cursor_primed: bool,
    cursor_error_until: Option<Instant>,
    cursor_scale_cache: (f64, Instant),
    cursor_cache: CursorRenderCache,
    phase: f32,
    last_tick: Instant,
    last_shimmer: Instant,
}

type Desktop = Arc<MainThreadBound<RefCell<Session>>>;

impl Session {
    fn has_answer(&self) -> bool {
        !self.answer.is_empty() || (self.activity == HudActivity::Error && self.notice.is_some())
    }

    fn bar_action(&self) -> FloatingBarAction {
        FloatingBarAction::for_activity(self.shots.shots().len(), self.activity, self.has_answer())
    }

    fn invalidate_answer(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        if let Ok(inference) = &self.inference {
            inference.cancel();
        }
        self.answer.clear();
        self.code = None;
        self.finished = None;
        self.copied_until = None;
        self.expanded = false;
        self.stream_dirty = false;
        self.cached_content_layout = None;
        self.cursor_error_until = None;
        self.renderer.retain_thumbnails(&self.shots);
        self.renderer.reset_scroll();
    }

    fn set_status(&mut self, message: impl Into<String>, activity: HudActivity) {
        self.notice = Some(message.into());
        self.activity = activity;
        if activity == HudActivity::Error {
            self.cursor_error_until = Some(Instant::now() + CURSOR_ERROR_HOLD);
        } else {
            self.cursor_error_until = None;
        }
        self.panel_dirty = true;
        self.renderer.reset_scroll();
    }

    fn settings_snapshot(&self) -> UiSettingsSnapshot {
        UiSettingsSnapshot {
            model: self.model.clone(),
            endpoint_host: self.config.endpoint_host(),
            api_key_status: self.config.api_key_status().into(),
            gnome_shortcuts: None,
            has_manual_api_key: self.config.has_manual_api_key(),
            capture_window_bounds: self.config.capture_window_bounds,
            max_shots: self.config.max_shots,
            mock: self.config.mock,
            font_size: self.config.font_size,
            opacity: self.config.opacity,
            log_to_disk: self.config.log_to_disk,
            auto_hide_on_capture: self.config.auto_hide_on_capture,
            cursor_cue_enabled: self.cursor_cue_enabled,
            hover_notch_enabled: self.hover_notch_enabled,
            capture_capability: self.capture_capability.clone(),
            gnome_stealth: None,
            hotkeys: self.config.hotkeys.clone(),
        }
    }

    fn persist_config(&mut self) {
        let mut disk = Config::load(&self.config_path).unwrap_or_default();
        disk.capture_window_bounds = self.config.capture_window_bounds;
        disk.max_shots = self.config.max_shots;
        disk.font_size = self.config.font_size;
        disk.opacity = self.config.opacity;
        disk.mock = self.config.mock;
        disk.log_to_disk = self.config.log_to_disk;
        disk.cursor_cue = self.cursor_cue_enabled;
        if let Err(error) = disk.save(&self.config_path) {
            self.notch_queue.push(
                "Could not save config",
                None,
                HudActivity::Error,
                PillMode::Attention,
                ATTENTION_TTL,
            );
            eprintln!("finalsight: {error}");
        } else {
            self.saved_until = Some(Instant::now() + SAVED_FLASH_TTL);
        }
        self.panel_dirty = true;
    }

    fn new_session(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.shots.clear();
        self.close_preview();
        self.settings_window.hide();
        self.invalidate_answer();
        self.expanded = false;
        self.menu_open = false;
        self.view_mode = ViewMode::Solver;
        self.notice = None;
        self.finished = None;
        self.copied_until = None;
        self.activity = HudActivity::Done;
        self.notch_queue.clear_transient();
        self.notch_queue
            .set_base("Ready", None, HudActivity::Idle, PillMode::Idle);
        self.notch_queue.replace(
            "Started over · Cleared",
            None,
            HudActivity::Done,
            PillMode::DoneBulge,
            TOAST_TTL,
        );
        self.cursor_error_until = None;
        self.panel_dirty = true;
    }

    fn cancel_inference(&mut self) {
        self.invalidate_answer();
        self.notice = None;
        self.activity = HudActivity::Idle;
        let n = self.shots.shots().len();
        let cap = self.shots.capacity();
        let base = if n > 0 {
            format!("{n}/{cap} ready")
        } else {
            "Ready".into()
        };
        self.notch_queue
            .set_base(base, None, HudActivity::Idle, PillMode::Idle);
        self.notch_queue.replace(
            "Inference cancelled",
            None,
            HudActivity::Idle,
            PillMode::Attention,
            TOAST_TTL,
        );
        self.panel_dirty = true;
    }

    fn copy_solution(&mut self) {
        let fallback = last_code_block(&self.answer)
            .filter(|code| !code.trim().is_empty())
            .map(str::to_owned);
        match self.code.as_deref().or(fallback.as_deref()) {
            Some(code) => match copy_text(code) {
                Ok(()) => {
                    self.copied_until = Some(Instant::now() + COPIED_FLASH_TTL);
                    self.panel_dirty = true;
                }
                Err(error) => {
                    self.notch_queue.replace(
                        "Copy failed",
                        None,
                        HudActivity::Error,
                        PillMode::Attention,
                        ATTENTION_TTL,
                    );
                    self.set_status(error.to_string(), HudActivity::Error);
                }
            },
            None => {
                self.notch_queue.replace(
                    "No solution to copy yet",
                    None,
                    HudActivity::Error,
                    PillMode::Attention,
                    TOAST_TTL,
                );
                self.set_status("No solution to copy", HudActivity::Idle);
            }
        }
    }

    fn set_opacity(&mut self, next: f32, show_toast: bool) {
        let next = next.clamp(MIN_OPACITY, MAX_OPACITY);
        if !is_ghost_opacity(next) {
            self.restore_opacity = next;
        }
        self.config.opacity = next;
        self.renderer.set_opacity(next);
        self.persist_config();
        if show_toast && self.view_mode != ViewMode::Settings {
            let pct = (next * 100.0).round() as u32;
            let label = if is_ghost_opacity(next) {
                format!("Transparent · {pct}%")
            } else {
                format!("Opacity · {pct}%")
            };
            self.notch_queue.replace(
                label,
                None,
                HudActivity::Capturing,
                PillMode::Attention,
                TOAST_TTL,
            );
            self.panel_dirty = true;
        }
    }

    fn toggle_click_through(&mut self) {
        let click_through = !self.click_through;
        match self.overlay.set_click_through(click_through) {
            Ok(()) => {
                self.click_through = click_through;
                if click_through {
                    self.hover = None;
                    self.menu_open = false;
                }
                self.panel_dirty = true;
                let (title, sub) = if click_through {
                    ("Click-through on", "Clicks pass to browser")
                } else {
                    ("Scroll mode", "Interactive notch card")
                };
                self.notch_queue.replace(
                    title,
                    Some(sub.into()),
                    HudActivity::Capturing,
                    PillMode::DoneBulge,
                    TOAST_TTL,
                );
            }
            Err(error) => self.set_status(error.to_string(), HudActivity::Error),
        }
    }

    fn apply_hit(&mut self, session: &Desktop, hit: PanelHit) {
        match hit {
            PanelHit::CaptureShot => {
                self.request_capture();
                self.reveal(session);
                return;
            }
            PanelHit::Copy => self.copy_solution(),
            PanelHit::ToggleClickThrough => self.toggle_click_through(),
            PanelHit::ToggleMenu => {
                self.menu_open = !self.menu_open;
                self.panel_dirty = true;
            }
            PanelHit::Collapse => {
                self.menu_open = false;
                self.view_mode = ViewMode::Solver;
                self.panel_dirty = true;
            }
            PanelHit::Hide => {
                self.hide_all();
                return;
            }
            PanelHit::NewSession => self.new_session(),
            PanelHit::CancelInference => self.cancel_inference(),
            PanelHit::SendNow => {
                if self.activity.is_inferring() {
                    return;
                }
                if let Some(shots) = self.shots.force_send() {
                    submit(session, self, shots);
                    return;
                }
                self.notch_queue.replace(
                    "Capture first",
                    None,
                    HudActivity::Error,
                    PillMode::Attention,
                    TOAST_TTL,
                );
                self.panel_dirty = true;
            }
            PanelHit::OpenSettings | PanelHit::MenuOpenSettings => {
                if self.view_mode == ViewMode::Settings {
                    self.close_settings_window(session);
                } else {
                    self.open_settings_window();
                }
                return;
            }
            PanelHit::PreviewShot(index) => {
                if index < self.shots.shots().len() {
                    self.open_preview(index);
                    self.ensure_ticker(session);
                }
                return;
            }
            PanelHit::DeleteShot(index) => {
                self.delete_shot(index);
            }
            PanelHit::CloseSettings => {
                self.close_settings_window(session);
                return;
            }
            PanelHit::SettingsTab(pane) => {
                self.settings_pane = pane;
                self.panel_dirty = true;
            }
            PanelHit::DismissMenu => {
                self.menu_open = false;
                self.panel_dirty = true;
            }
            PanelHit::MenuMock | PanelHit::ToggleMock => {
                self.config.mock = !self.config.mock;
                self.model = if self.config.mock {
                    "Mock".into()
                } else {
                    self.config.model.clone()
                };
                self.inference = Inference::new(&self.config, self.prompt_path.clone());
                self.menu_open = false;
                self.persist_config();
            }
            PanelHit::MenuWindowBounds | PanelHit::ToggleWindowBounds => {
                self.config.capture_window_bounds = !self.config.capture_window_bounds;
                self.menu_open = false;
                self.persist_config();
            }
            PanelHit::MenuCursorCue | PanelHit::ToggleCursorCue => {
                self.cursor_cue_enabled = !self.cursor_cue_enabled;
                if self.cursor_cue_enabled {
                    self.cursor_primed = false;
                } else {
                    self.reset_cursor_cue();
                }
                self.menu_open = false;
                self.persist_config();
                self.panel_dirty = true;
            }
            PanelHit::MenuHoverNotch | PanelHit::ToggleHoverNotch => {
                self.hover_notch_enabled = !self.hover_notch_enabled;
                self.menu_open = false;
                self.panel_dirty = true;
            }
            PanelHit::ToggleLogToDisk => {
                self.config.log_to_disk = !self.config.log_to_disk;
                self.persist_config();
            }
            PanelHit::PasteApiKey => {
                let result = finalsight_overlay_mac::paste_text()
                    .and_then(|key| self.config.save_manual_api_key(&self.config_path, &key));
                match result {
                    Ok(()) => {
                        self.inference = Inference::new(&self.config, self.prompt_path.clone());
                        self.notch_queue.push(
                            "API key saved",
                            None,
                            HudActivity::Done,
                            PillMode::Attention,
                            TOAST_TTL,
                        );
                    }
                    Err(error) => {
                        self.notch_queue.push(
                            "Invalid API key",
                            Some(error.to_string()),
                            HudActivity::Error,
                            PillMode::Attention,
                            ATTENTION_TTL,
                        );
                    }
                }
            }
            PanelHit::ClearApiKey => {
                if self.config.has_manual_api_key() {
                    match self.config.clear_manual_api_key(&self.config_path) {
                        Ok(()) => {
                            self.inference = Inference::new(&self.config, self.prompt_path.clone());
                            self.notch_queue.push(
                                "API key cleared",
                                None,
                                HudActivity::Done,
                                PillMode::Attention,
                                TOAST_TTL,
                            );
                        }
                        Err(error) => {
                            self.notch_queue.push(
                                "Could not clear key",
                                Some(error.to_string()),
                                HudActivity::Error,
                                PillMode::Attention,
                                ATTENTION_TTL,
                            );
                        }
                    }
                }
            }
            PanelHit::ShotsDec | PanelHit::ShotsInc => {
                let next = if hit == PanelHit::ShotsInc {
                    self.config.max_shots.saturating_add(1).min(10)
                } else {
                    self.config.max_shots.saturating_sub(1).max(1)
                };
                if self.shots.set_capacity(next).is_ok() {
                    self.config.max_shots = next;
                    self.persist_config();
                }
            }
            PanelHit::FontDec | PanelHit::FontInc => {
                let step = if hit == PanelHit::FontInc { 1.0 } else { -1.0 };
                let next = (self.config.font_size + step).clamp(10.0, 24.0);
                self.config.font_size = next;
                self.renderer.set_font_size(next);
                self.persist_config();
            }
            PanelHit::OpacityDec | PanelHit::OpacityInc => {
                let delta = if hit == PanelHit::OpacityInc { 1 } else { -1 };
                let next = step_opacity(self.config.opacity, delta);
                self.set_opacity(next, false);
            }
            PanelHit::ToggleOpacity => {
                let next = toggle_opacity(self.config.opacity, &mut self.restore_opacity);
                self.set_opacity(next, false);
            }
            PanelHit::ResetDefaults => {
                self.config.font_size = DEFAULT_FONT_SIZE;
                self.config.opacity = DEFAULT_OPACITY;
                self.restore_opacity = DEFAULT_OPACITY;
                self.config.cursor_cue = true;
                self.cursor_cue_enabled = true;
                self.cursor_primed = false;
                self.hover_notch_enabled = false;
                self.renderer.set_font_size(DEFAULT_FONT_SIZE);
                self.renderer.set_opacity(DEFAULT_OPACITY);
                self.persist_config();
            }
            PanelHit::SetProviderOpenAi | PanelHit::SetProviderGemini => {
                if hit == PanelHit::SetProviderOpenAi {
                    self.config.select_provider_openai();
                } else {
                    self.config.select_provider_gemini();
                }
                self.model = if self.config.mock {
                    "Mock".into()
                } else {
                    self.config.model.clone()
                };
                self.inference = Inference::new(&self.config, self.prompt_path.clone());
                self.persist_config();
            }
            PanelHit::ToggleAutoHideOnCapture | PanelHit::FixExtension => {}
            PanelHit::MenuQuit => {
                self.hide_all();
                request_quit(self.main);
                return;
            }
        }
        if self.view_mode == ViewMode::Settings {
            self.draw_settings_window();
        } else {
            self.reveal(session);
        }
    }

    fn cursor_cue_label(&self) -> Option<String> {
        let count = self.shots.shots().len();
        match self.activity {
            HudActivity::Capturing => Some(if count > 0 {
                format!("{count}/{}", self.shots.capacity())
            } else {
                "capture".into()
            }),
            HudActivity::Waiting => Some(format!("{count} queued")),
            HudActivity::Inferring => Some("inferring".into()),
            HudActivity::Done => Some(match self.finished {
                Some((elapsed, _)) => format!("done {:.1}s", elapsed.as_secs_f64()),
                None if self.shots.shots().len() == 0 && self.answer.is_empty() => {
                    "started over".into()
                }
                None => "done".into(),
            }),
            HudActivity::Copied => Some("copied".into()),
            HudActivity::Error => Some("error".into()),
            HudActivity::Idle => None,
        }
    }

    fn reset_cursor_cue(&mut self) {
        self.cursor_primed = false;
        self.cursor_emerge.jump(0.0);
        self.cursor_alpha.jump(0.0);
        self.cursor_error_expand.jump(0.0);
        self.cursor_error_tint.jump(0.0);
        self.cursor_cache.invalidate();
        self.cursor_window.hide();
    }

    fn open_settings_window(&mut self) {
        self.close_preview();
        self.menu_open = false;
        self.view_mode = ViewMode::Settings;
        self.settings_hover = None;
        self.settings_hover_hit = None;
        self.floating_uploaded = false;
        self.last_layout = None;
        self.cached_content_layout = None;
        self.hover = None;
        self.hover_hit = None;
        self.ticker.stop();
        if let Err(error) = self.overlay.hide() {
            eprintln!("finalsight: {error}");
        }
        self.reset_cursor_cue();
        self.visible = true;
        self.draw_settings_window();
    }

    fn close_settings_window(&mut self, session: &Desktop) {
        self.settings_window.hide();
        self.settings_hover = None;
        self.settings_hover_hit = None;
        self.view_mode = ViewMode::Solver;
        self.panel_dirty = true;
        self.visible = true;
        self.reveal(session);
    }

    fn draw_settings_window(&mut self) {
        let scale = self.sync_backing_scale();
        let snapshot = self.settings_snapshot();
        let saved_flash = self.saved_until.is_some_and(|until| Instant::now() < until);
        let rendered = self.renderer.render_settings_window_premultiplied(
            self.settings_pane,
            &snapshot,
            self.settings_hover,
            saved_flash,
            None,
        );
        match rendered {
            Ok(img) => {
                if let Err(error) = self
                    .settings_window
                    .show_centered_premultiplied(self.main, &img, scale)
                {
                    eprintln!("finalsight: Could not display settings window. {error}");
                }
            }
            Err(error) => eprintln!("finalsight: Could not render settings window. {error}"),
        }
    }

    fn open_preview(&mut self, index: usize) {
        let n = self.shots.shots().len();
        if n == 0 {
            return;
        }
        self.preview_index = Some(index.min(n - 1));
        self.preview_hover = None;
        self.preview_hover_hit = None;
        set_preview_keys(self.main, true);
        self.draw_preview();
    }

    fn close_preview(&mut self) {
        self.preview_index = None;
        self.preview_hover = None;
        self.preview_hover_hit = None;
        set_preview_keys(self.main, false);
        self.preview_window.hide();
    }

    fn step_vim(&mut self, session: &Desktop, action: Action) {
        if let Some(idx) = self.preview_index {
            let n = self.shots.shots().len();
            if n == 0 {
                self.close_preview();
                return;
            }
            let next = match action {
                Action::VimLeft | Action::VimUp => (idx + n - 1) % n,
                Action::VimRight | Action::VimDown => (idx + 1) % n,
                _ => return,
            };
            self.preview_index = Some(next);
            self.draw_preview();
            return;
        }

        if self.view_mode == ViewMode::Settings {
            let panes = [
                SettingsPane::General,
                SettingsPane::Appearance,
                SettingsPane::Shortcuts,
                SettingsPane::Privacy,
            ];
            let cur = panes
                .iter()
                .position(|&p| p == self.settings_pane)
                .unwrap_or(0);
            match action {
                Action::VimLeft if cur == 0 => {
                    self.close_settings_window(session);
                    return;
                }
                Action::VimLeft | Action::VimUp => {
                    self.settings_pane = panes[(cur + panes.len() - 1) % panes.len()];
                }
                Action::VimRight | Action::VimDown => {
                    self.settings_pane = panes[(cur + 1) % panes.len()];
                }
                _ => return,
            }
            self.draw_settings_window();
            return;
        }

        match action {
            Action::VimDown => {
                self.pending_scroll += 72.0;
                self.ensure_ticker(session);
            }
            Action::VimUp => {
                self.pending_scroll -= 72.0;
                self.ensure_ticker(session);
            }
            Action::VimRight => {
                let n = self.shots.shots().len();
                if n > 0 {
                    self.open_preview(n - 1);
                    self.ensure_ticker(session);
                }
            }
            Action::VimLeft if self.menu_open => {
                self.menu_open = false;
                self.panel_dirty = true;
                self.reveal(session);
            }
            _ => {}
        }
    }

    fn delete_shot(&mut self, index: usize) {
        if !self.shots.remove_at(index, Instant::now()) {
            return;
        }
        self.invalidate_answer();
        let n = self.shots.shots().len();
        let cap = self.shots.capacity();
        self.notice = None;
        if n == 0 {
            self.close_preview();
            self.activity = HudActivity::Idle;
            self.notch_queue
                .set_base("Ready", None, HudActivity::Idle, PillMode::Idle);
        } else {
            if let Some(prev) = self.preview_index {
                self.preview_index = Some(prev.min(n - 1));
            }
            self.activity = HudActivity::Idle;
            self.notch_queue.set_base(
                format!("{n}/{cap}"),
                None,
                HudActivity::Idle,
                PillMode::Idle,
            );
        }
        self.notch_queue.push(
            format!("Removed #{}", index + 1),
            None,
            HudActivity::Done,
            PillMode::Attention,
            TOAST_TTL,
        );
        self.panel_dirty = true;
        self.draw_preview();
    }

    fn draw_preview(&mut self) {
        let Some(idx) = self.preview_index else {
            self.preview_window.hide();
            return;
        };
        let n = self.shots.shots().len();
        if n == 0 {
            self.close_preview();
            return;
        }
        let idx = idx.min(n - 1);
        self.preview_index = Some(idx);
        let Ok(screen) = cursor_screen(self.main) else {
            return;
        };
        let w = (screen.frame.size.width.round() as u32).max(640);
        let h = (screen.frame.size.height.round() as u32).max(480);
        if let Ok(img) =
            self.preview_renderer
                .render_premultiplied(w, h, &self.shots, idx, self.preview_hover)
        {
            if let Err(err) = self
                .preview_window
                .show_frame_premultiplied(screen.frame, &img, 1.0)
            {
                eprintln!("finalsight: Could not display preview. {err}");
            }
        }
    }

    fn request_capture(&mut self) {
        let target = MacCapture::cursor_target(self.config.capture_window_bounds);
        let request = Request {
            target,
            generation: self.generation.load(Ordering::Relaxed),
        };
        match self.capture_send.try_send(request) {
            Ok(()) => {
                self.notch_queue.set_base(
                    "Capturing",
                    None,
                    HudActivity::Capturing,
                    PillMode::Processing,
                );
                self.activity = HudActivity::Capturing;
                self.panel_dirty = true;
            }
            Err(mpsc::TrySendError::Full(_)) => {
                self.notch_queue.push(
                    "Queue full",
                    None,
                    HudActivity::Error,
                    PillMode::Attention,
                    ATTENTION_TTL,
                );
                self.activity = HudActivity::Error;
                self.panel_dirty = true;
            }
            Err(mpsc::TrySendError::Disconnected(_)) => {
                self.notch_queue.push(
                    "Capture offline",
                    None,
                    HudActivity::Error,
                    PillMode::Attention,
                    ATTENTION_TTL,
                );
                self.activity = HudActivity::Error;
                self.panel_dirty = true;
            }
        }
    }

    fn hide_all(&mut self) {
        self.visible = false;
        self.expanded = false;
        self.floating_uploaded = false;
        self.last_layout = None;
        self.cached_content_layout = None;
        self.menu_open = false;
        self.view_mode = ViewMode::Solver;
        self.hover = None;
        self.hover_hit = None;
        self.settings_hover = None;
        self.settings_hover_hit = None;
        self.pending_scroll = 0.0;
        self.close_preview();
        self.settings_window.hide();
        self.ticker.stop();
        self.tray_h.jump(0.0);
        self.menu_reveal.jump(0.0);
        if let Err(error) = self.overlay.hide() {
            eprintln!("finalsight: {error}");
        }
        self.reset_cursor_cue();
    }

    fn reveal(&mut self, session: &Desktop) {
        if self.view_mode == ViewMode::Settings {
            self.visible = true;
            self.draw_settings_window();
            return;
        }
        let now = Instant::now();
        if !self.visible {
            self.visible = true;
            self.panel_dirty = true;
            self.last_tick = now;
            self.cursor_primed = false;
            self.cursor_cache.invalidate();
            self.cursor_scale_cache = (cursor_scale_factor(), now);
        }
        self.step_frame(session, now);
    }

    fn step_frame(&mut self, session: &Desktop, now: Instant) {
        if !self.visible {
            self.ticker.stop();
            return;
        }
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;

        if self.saved_until.is_some_and(|until| now >= until) {
            self.saved_until = None;
            self.panel_dirty = true;
        }
        if self.copied_until.is_some_and(|until| now >= until) {
            self.copied_until = None;
            self.panel_dirty = true;
        }

        if self.pending_scroll.abs() > 0.01 {
            let delta = std::mem::take(&mut self.pending_scroll);
            if self.renderer.scroll(delta) {
                self.panel_dirty = true;
            }
        }

        let queue_pending = self.notch_queue.prune(now);
        if queue_pending != self.had_toast {
            self.had_toast = queue_pending;
            self.panel_dirty = true;
        }
        if !queue_pending
            && self.activity == HudActivity::Done
            && self.shots.shots().len() == 0
            && self.answer.is_empty()
        {
            self.activity = HudActivity::Idle;
        }
        let (_, _, pill_activity, queue_mode, _) = self.notch_queue.current();

        if self.activity.is_processing() || pill_activity.is_processing() {
            self.phase = (self.phase + dt * 2.7) % (std::f32::consts::TAU * 16.0);
        }

        let max_canvas_h = cursor_screen(self.main)
            .map(|s| (s.visible.size.height as f32 - 24.0).clamp(320.0, 1200.0) as u32)
            .unwrap_or(760);
        let shot_count = self.shots.shots().len();
        let has_answer = self.has_answer();
        let body_text = if !self.answer.is_empty() {
            self.answer.as_str()
        } else {
            self.notice.as_deref().unwrap_or_default()
        };
        let stream_due = now.duration_since(self.last_shimmer) >= STREAM_PAINT_INTERVAL;
        let should_remeasure = self.panel_dirty
            || !self.floating_uploaded
            || self.cached_content_layout.is_none()
            || (self.stream_dirty && stream_due);
        let mut target_layout = if should_remeasure {
            self.stream_dirty = false;
            let measured = self.renderer.measure_floating_layout(
                body_text,
                shot_count,
                self.activity.is_inferring(),
                has_answer,
                self.activity == HudActivity::Error,
                queue_pending,
                self.view_mode,
                self.menu_open,
                max_canvas_h,
            );
            self.cached_content_layout = Some(measured);
            measured
        } else {
            self.cached_content_layout.unwrap()
        };
        let target_tray_h = target_layout.tray.map_or(0.0, |t| t.h as f32);
        if target_tray_h > 0.0 && self.tray_h.x < 1.0 {
            self.tray_h.jump(52.0_f32.min(target_tray_h));
        }
        if target_tray_h <= 0.0 {
            self.tray_h.jump(0.0);
        } else {
            self.tray_h.step_to(target_tray_h, WATER_MORPH, dt);
        }
        if let Some(ref mut tray_box) = target_layout.tray {
            let min_height = if self.menu_open {
                FLOAT_MENU_MIN_TRAY_H
            } else {
                64
            };
            let anim_h = (self.tray_h.x.round() as u32).clamp(min_height, max_canvas_h);
            tray_box.h = anim_h as i32;
            tray_box.dock_y = tray_box.by + tray_box.h - 44;
            tray_box.footer_y = tray_box.by + tray_box.h - 32;
            target_layout.canvas_h =
                (target_layout.bar_y + FLOAT_BAR_H + FLOAT_BAR_GAP) as u32 + anim_h;
        }
        self.menu_reveal
            .step_to(if self.menu_open { 1.0 } else { 0.0 }, WATER_FADE, dt);

        let show_cursor =
            self.cursor_cue_enabled && self.visible && self.view_mode != ViewMode::Settings;
        let error_active = self.activity == HudActivity::Error
            && self.cursor_error_until.is_some_and(|until| now < until);
        if !error_active && self.cursor_error_until.is_some() {
            self.cursor_error_until = None;
        }
        if now.duration_since(self.cursor_scale_cache.1) >= Duration::from_secs(1) {
            self.cursor_scale_cache = (cursor_scale_factor(), now);
        }
        let cursor_scale = self.cursor_scale_cache.0;
        let (dx, dy) = cursor_cue_offset(cursor_scale);
        let pointer = cursor_location();
        let goal_x = pointer.x + dx;
        let goal_y = pointer.y + dy;
        let origin_x = goal_x - 4.0;
        let origin_y = goal_y + 4.0;
        if show_cursor && !self.cursor_primed {
            self.cursor_x.jump(origin_x as f32);
            self.cursor_y.jump(origin_y as f32);
            self.cursor_emerge.jump(0.05);
            self.cursor_alpha.jump(1.0);
            self.cursor_primed = true;
        }
        self.cursor_emerge
            .step_to(if show_cursor { 1.0 } else { 0.0 }, WATER_MORPH, dt);
        self.cursor_alpha
            .step_to(if show_cursor { 1.0 } else { 0.0 }, WATER_FADE, dt);
        self.cursor_error_expand.step_to(
            if show_cursor && error_active {
                1.0
            } else {
                0.0
            },
            WATER_MORPH,
            dt,
        );
        self.cursor_error_tint.step_to(
            if show_cursor && error_active {
                1.0
            } else {
                0.0
            },
            WATER_FADE,
            dt,
        );

        let e = f64::from(self.cursor_emerge.x.clamp(0.0, 1.0));
        let target_x = (origin_x + (goal_x - origin_x) * e) as f32;
        let target_y = (origin_y + (goal_y - origin_y) * e) as f32;
        if show_cursor || self.cursor_emerge.x > 0.02 {
            self.cursor_x.step_to(target_x, WATER_TRAIL, dt);
            self.cursor_y.step_to(target_y, WATER_TRAIL, dt);
        } else {
            self.cursor_primed = false;
        }

        self.draw_floating(target_layout, has_answer, queue_pending, now);
        let _ = queue_mode;

        let still_animating = self.activity.is_processing()
            || self.saved_until.is_some()
            || self.copied_until.is_some()
            || self.pending_scroll.abs() > 0.01
            || self.panel_dirty
            || self.stream_dirty
            || queue_pending
            || show_cursor
            || !self.tray_h.settled()
            || !self.menu_reveal.settled()
            || self.cursor_emerge.x > 0.02
            || !self.cursor_emerge.settled()
            || !self.cursor_error_expand.settled()
            || !self.cursor_error_tint.settled()
            || self.cursor_alpha.x > 0.02
            || !self.cursor_alpha.settled();
        if still_animating {
            self.ensure_ticker(session);
        } else {
            self.ticker.stop();
        }
    }

    fn ensure_ticker(&mut self, session: &Desktop) {
        if self.ticker.is_running() {
            return;
        }
        self.last_tick = Instant::now();
        let weak = Arc::downgrade(session);
        self.ticker.start(60, move || {
            let (Some(session), Some(main)) = (weak.upgrade(), MainThreadMarker::new()) else {
                return;
            };
            let mut state = session.get(main).borrow_mut();
            state.step_frame(&session, Instant::now());
        });
    }

    fn sync_backing_scale(&mut self) -> f64 {
        self.sync_backing_scale_with_screen().0
    }

    fn sync_backing_scale_with_screen(&mut self) -> (f64, Option<ScreenMetrics>) {
        let screen_metrics = cursor_screen(self.main).ok();
        let scale = screen_metrics.map(|s| s.backing_scale).unwrap_or(2.0);
        let scale_f32 = scale as f32;
        self.renderer.set_scale(scale_f32);
        self.cursor_renderer.set_scale(scale_f32);
        (scale, screen_metrics)
    }

    fn draw_floating(
        &mut self,
        layout: FloatingLayout,
        has_answer: bool,
        has_toast: bool,
        now: Instant,
    ) {
        let (scale, screen_metrics) = self.sync_backing_scale_with_screen();
        let count = self.shots.shots().len();
        let footer = FooterStatus {
            shot_count: count,
            max_shots: self.shots.capacity(),
            model: self.model.clone(),
            finished: self.finished,
            click_through: self.click_through,
            has_code: self.code.is_some()
                || last_code_block(&self.answer).is_some_and(|c| !c.trim().is_empty()),
        };
        let text = if !self.answer.is_empty() {
            self.answer.as_str()
        } else {
            self.notice.as_deref().unwrap_or_default()
        };
        let shimmer_due = self.activity.is_processing()
            && now.duration_since(self.last_shimmer) >= STREAM_PAINT_INTERVAL;
        let resize_due = if self.activity.is_processing() {
            shimmer_due
        } else {
            self.last_layout != Some(layout)
        };
        let needs_panel = !self.floating_uploaded
            || self.panel_dirty
            || shimmer_due
            || !self.menu_reveal.settled()
            || resize_due;

        if needs_panel {
            self.last_shimmer = now;
            self.panel_dirty = false;
            self.last_layout = Some(layout);
            let snapshot = self.settings_snapshot();
            let saved_flash = self.saved_until.is_some_and(|until| now < until);
            let (toast_title, _, _, _, _) = self.notch_queue.current();
            let status_badge = if self.activity.is_processing() || has_toast {
                Some(toast_title)
            } else {
                None
            };
            let shown = self
                .renderer
                .render_floating_premultiplied(
                    &PanelRenderFrame {
                        text,
                        shots: &self.shots,
                        footer: &footer,
                        activity: self.activity,
                        phase: self.phase,
                        reveal: 1.0,
                        view_mode: self.view_mode,
                        settings_pane: self.settings_pane,
                        settings: &snapshot,
                        menu_open: self.menu_open,
                        menu_reveal: self.menu_reveal.x,
                        hover: self.hover,
                        saved_flash,
                        copied_flash: false,
                        toast_activity: None,
                    },
                    layout,
                    has_answer,
                    status_badge,
                )
                .and_then(|frame| {
                    self.overlay.show_top_center_premultiplied(
                        &frame,
                        scale,
                        1.0,
                        f64::from(layout.bar_y),
                        f64::from(FLOAT_BAR_COMPACT_W),
                    )
                });
            match shown {
                Ok(()) => self.floating_uploaded = true,
                Err(error) => {
                    eprintln!("finalsight: Could not display floating bar. {error}");
                }
            }
        }

        let cursor_visible = self.visible
            && self.view_mode != ViewMode::Settings
            && self.cursor_emerge.x > 0.03
            && self.cursor_alpha.x > 0.02
            && (self.cursor_cue_enabled || !self.cursor_emerge.settled());
        if cursor_visible {
            let expand = self.cursor_error_expand.x.clamp(0.0, 1.0);
            let tint = self.cursor_error_tint.x.clamp(0.0, 1.0);
            let emerge = self.cursor_emerge.x.clamp(0.0, 1.0);
            let opacity = self.cursor_alpha.x.clamp(0.0, 1.0);
            let cue = (expand > 0.02).then(|| self.cursor_cue_label()).flatten();
            let wave_q = if self.activity.is_inferring() && tint <= 0.01 {
                ((0.5 - 0.5 * (self.phase * 1.15).cos()) * 64.0).round() as i32
            } else {
                0
            };
            let cursor_scale = self.cursor_scale_cache.0;
            let key = CursorRenderKey {
                is_processing: self.activity.is_inferring(),
                wave_q,
                emerge_q: (emerge * 48.0).round() as i32,
                expand_q: (expand * 48.0).round() as i32,
                tint_q: (tint * 32.0).round() as i32,
                alpha_q: (opacity * 32.0).round() as i32,
                scale_bits: (scale as f32).to_bits(),
                cursor_scale_q: (cursor_scale * 16.0).round() as i32,
                label: cue.clone(),
            };
            let anchor_x = f64::from(self.cursor_x.x);
            let anchor_y = f64::from(self.cursor_y.x);
            let pointer = cursor_location();
            let screen_frame = screen_metrics.map(|s| s.frame);
            let resolve_top_left = |w: f64, h: f64| {
                if let Some(frame) = screen_frame {
                    clamp_cue_top_left(anchor_x, anchor_y, w, h, frame, pointer, cursor_scale)
                } else {
                    (anchor_x, anchor_y)
                }
            };
            let reused_visible = self.cursor_cache.try_reuse_with(&key, |w, h| {
                let (tl_x, tl_y) = resolve_top_left(w, h);
                self.cursor_window.move_at_top_left(tl_x, tl_y, h)
            });
            if !reused_visible {
                let style = CursorCueStyle {
                    activity: self.activity,
                    phase: self.phase,
                    emerge,
                    error_expand: expand,
                    error_tint: tint,
                    opacity,
                    cursor_scale: cursor_scale as f32,
                };
                if let Ok(cue_img) = self
                    .cursor_renderer
                    .render_premultiplied_styled(cue.as_deref(), style)
                {
                    let cue_w = f64::from(cue_img.width()) / scale.clamp(1.0, 3.0);
                    let cue_h = f64::from(cue_img.height()) / scale.clamp(1.0, 3.0);
                    let (tl_x, tl_y) = resolve_top_left(cue_w, cue_h);
                    match self
                        .cursor_window
                        .show_at_top_left_premultiplied(tl_x, tl_y, &cue_img, scale)
                    {
                        Ok(height) => self.cursor_cache.record_shown(key, cue_w, height),
                        Err(error) => {
                            eprintln!("finalsight: Could not display the cursor cue. {error}");
                        }
                    }
                }
            }
        } else {
            self.cursor_cache.invalidate();
            self.cursor_window.hide();
        }
    }
}

struct Request {
    target: CaptureTarget,
    generation: u64,
}

pub fn run(config: Config, check: bool) -> Result<()> {
    let capture = MacCapture::probe(!check);
    let cap_text = capture.capability().to_string();
    println!("capture: {cap_text}");
    println!("overlay: nonactivating notch-anchored NSPanel + Sizzie pill, menu & settings");
    println!("hotkeys: RegisterEventHotKey; conflicts checked at registration");
    if check {
        return Ok(());
    }

    let main =
        MainThreadMarker::new().ok_or_else(|| Error::new("The overlay needs the main thread"))?;
    let exe = std::env::current_exe().map_err(|error| {
        Error::new(format!(
            "Could not locate the finalsight executable. {error}"
        ))
    })?;
    let config_path = exe.with_file_name("config.json");
    let prompt_path = exe.with_file_name("system_prompt.txt");
    let generation = Arc::new(AtomicU64::new(0));
    let mut notch_queue = NotchQueue::default();
    notch_queue.set_base("Ready", None, HudActivity::Idle, PillMode::Idle);

    let initial_scale = cursor_screen(main).map_or(2.0_f32, |s| s.backing_scale as f32);
    let renderer = PanelRenderer::with_scale(config.font_size, config.opacity, initial_scale)?;
    let shots = ShotBuffer::new(config.max_shots)?;
    let inference = Inference::new(&config, prompt_path.clone());
    let model = if config.mock {
        "Mock".into()
    } else {
        config.model.clone()
    };
    let hotkeys_for_run = config.hotkeys.clone();
    let cursor_cue_enabled = config.cursor_cue;
    let initial_restore = if is_ghost_opacity(config.opacity) {
        DEFAULT_OPACITY
    } else {
        config.opacity
    };

    let (send, receive) = mpsc::sync_channel::<Request>(10);
    let session = Arc::new(MainThreadBound::new(
        RefCell::new(Session {
            overlay: MacOverlay::new()?,
            cursor_window: FloatingHudWindow::new_cursor(main)?,
            preview_window: FloatingHudWindow::new_preview(main)?,
            settings_window: FloatingHudWindow::new_settings(main)?,
            renderer,
            cursor_renderer: CursorCueRenderer::with_scale(initial_scale)?,
            preview_renderer: PreviewRenderer::new()?,
            notch_queue,
            capture_send: send.clone(),
            shots,
            inference,
            ticker: FrameTicker::new(main),
            main,
            config,
            config_path,
            prompt_path,
            capture_capability: cap_text,
            model,
            revision: 0,
            answer: String::new(),
            notice: None,
            activity: HudActivity::Idle,
            finished: None,
            code: None,
            generation: Arc::clone(&generation),
            visible: false,
            expanded: false,
            click_through: false,
            panel_dirty: true,
            stream_dirty: false,
            floating_uploaded: false,
            last_layout: None,
            cached_content_layout: None,
            had_toast: false,
            tray_h: Spring::at(0.0),
            view_mode: ViewMode::Solver,
            settings_pane: SettingsPane::General,
            menu_open: false,
            menu_reveal: Spring::at(0.0),
            hover: None,
            hover_hit: None,
            pending_scroll: 0.0,
            preview_index: None,
            preview_hover: None,
            preview_hover_hit: None,
            settings_hover: None,
            settings_hover_hit: None,
            saved_until: None,
            copied_until: None,
            cursor_cue_enabled,
            hover_notch_enabled: false,
            restore_opacity: initial_restore,
            cursor_x: Spring::at(0.0),
            cursor_y: Spring::at(0.0),
            cursor_emerge: Spring::at(0.0),
            cursor_alpha: Spring::at(0.0),
            cursor_error_expand: Spring::at(0.0),
            cursor_error_tint: Spring::at(0.0),
            cursor_primed: false,
            cursor_error_until: None,
            cursor_scale_cache: (cursor_scale_factor(), Instant::now()),
            cursor_cache: CursorRenderCache::new(),
            phase: 0.0,
            last_tick: Instant::now(),
            last_shimmer: Instant::now(),
        }),
        main,
    ));

    let weak_scroll = Arc::downgrade(&session);
    session.get(main).borrow().overlay.on_scroll(move |delta| {
        let (Some(session), Some(main)) = (weak_scroll.upgrade(), MainThreadMarker::new()) else {
            return;
        };
        let mut state = session.get(main).borrow_mut();
        if state.visible
            && state.view_mode == ViewMode::Solver
            && !state.menu_open
            && state
                .last_layout
                .and_then(|l| l.tray)
                .is_some_and(|t| !t.show_cta)
        {
            state.pending_scroll += delta;
            state.ensure_ticker(&session);
        }
    });

    let weak_hover = Arc::downgrade(&session);
    session.get(main).borrow().overlay.on_hover(move |pos| {
        let (Some(session), Some(main)) = (weak_hover.upgrade(), MainThreadMarker::new()) else {
            return;
        };
        let mut state = session.get(main).borrow_mut();
        if state.visible {
            let Some(layout) = state.last_layout else {
                return;
            };
            let hit = pos.and_then(|(x, y)| {
                floating_hit_test_with_action(
                    layout.canvas_w,
                    layout.bar_y,
                    layout.tray,
                    state.view_mode,
                    state.settings_pane,
                    state.menu_open,
                    x,
                    y,
                    state.shots.shots().len(),
                    state.bar_action(),
                )
            });
            if hit != state.hover_hit || (hit.is_none() && state.hover.is_some()) {
                state.hover_hit = hit;
                state.hover = hit.and(pos);
                state.panel_dirty = true;
                state.ensure_ticker(&session);
            }
        }
    });

    let weak_click = Arc::downgrade(&session);
    session.get(main).borrow().overlay.on_click(move |x, y| {
        let (Some(session), Some(main)) = (weak_click.upgrade(), MainThreadMarker::new()) else {
            return;
        };
        let mut state = session.get(main).borrow_mut();
        if !state.visible {
            return;
        }
        let Some(layout) = state.last_layout else {
            return;
        };
        let hit = floating_hit_test_with_action(
            layout.canvas_w,
            layout.bar_y,
            layout.tray,
            state.view_mode,
            state.settings_pane,
            state.menu_open,
            x,
            y,
            state.shots.shots().len(),
            state.bar_action(),
        );
        if let Some(hit) = hit {
            state.apply_hit(&session, hit);
        }
    });

    let weak_preview_hover = Arc::downgrade(&session);
    session
        .get(main)
        .borrow()
        .preview_window
        .on_hover(move |pos| {
            let (Some(session), Some(main)) =
                (weak_preview_hover.upgrade(), MainThreadMarker::new())
            else {
                return;
            };
            let mut state = session.get(main).borrow_mut();
            if state.preview_index.is_none() {
                return;
            }
            let Ok(screen) = cursor_screen(main) else {
                return;
            };
            let w = (screen.frame.size.width.round() as u32).max(640);
            let h = (screen.frame.size.height.round() as u32).max(480);
            let n = state.shots.shots().len();
            let hit = pos.and_then(|(x, y)| preview_hit_test(w, h, n, x, y));
            if hit != state.preview_hover_hit {
                state.preview_hover_hit = hit;
                state.preview_hover = hit.and(pos);
                state.draw_preview();
            }
        });

    let weak_preview_click = Arc::downgrade(&session);
    session
        .get(main)
        .borrow()
        .preview_window
        .on_click(move |x, y| {
            let (Some(session), Some(main)) =
                (weak_preview_click.upgrade(), MainThreadMarker::new())
            else {
                return;
            };
            let mut state = session.get(main).borrow_mut();
            let Some(idx) = state.preview_index else {
                return;
            };
            let Ok(screen) = cursor_screen(main) else {
                state.close_preview();
                return;
            };
            let w = (screen.frame.size.width.round() as u32).max(640);
            let h = (screen.frame.size.height.round() as u32).max(480);
            let n = state.shots.shots().len();
            if n == 0 {
                state.close_preview();
                return;
            }
            match preview_hit_test(w, h, n, x, y) {
                Some(PreviewHit::Prev) => {
                    state.preview_index = Some((idx + n - 1) % n);
                    state.draw_preview();
                }
                Some(PreviewHit::Next) => {
                    state.preview_index = Some((idx + 1) % n);
                    state.draw_preview();
                }
                Some(PreviewHit::Select(i)) => {
                    if i < n {
                        state.preview_index = Some(i);
                        state.draw_preview();
                    }
                }
                Some(PreviewHit::Delete) => {
                    state.delete_shot(idx);
                    state.reveal(&session);
                }
                Some(PreviewHit::SendAll) => {
                    state.close_preview();
                    if let Some(shots) = state.shots.force_send() {
                        submit(&session, &mut state, shots);
                    }
                }
                Some(PreviewHit::ImageArea) => {}
                Some(PreviewHit::Close) | None => state.close_preview(),
            }
        });

    let weak_settings_hover = Arc::downgrade(&session);
    session
        .get(main)
        .borrow()
        .settings_window
        .on_hover(move |pos| {
            let (Some(session), Some(main)) =
                (weak_settings_hover.upgrade(), MainThreadMarker::new())
            else {
                return;
            };
            let mut state = session.get(main).borrow_mut();
            if state.view_mode != ViewMode::Settings {
                return;
            }
            let hit = pos.and_then(|(x, y)| settings_window_hit_test(state.settings_pane, x, y));
            if hit != state.settings_hover_hit || (hit.is_none() && state.settings_hover.is_some())
            {
                state.settings_hover_hit = hit;
                state.settings_hover = pos;
                state.draw_settings_window();
            }
        });

    let weak_settings_click = Arc::downgrade(&session);
    session
        .get(main)
        .borrow()
        .settings_window
        .on_click(move |x, y| {
            let (Some(session), Some(main)) =
                (weak_settings_click.upgrade(), MainThreadMarker::new())
            else {
                return;
            };
            let mut state = session.get(main).borrow_mut();
            if state.view_mode != ViewMode::Settings {
                return;
            }
            if let Some(hit) = settings_window_hit_test(state.settings_pane, x, y) {
                state.apply_hit(&session, hit);
            }
        });

    let capture_session = Arc::clone(&session);
    std::thread::Builder::new()
        .name("finalsight-capture".into())
        .spawn(move || {
            for request in receive {
                if request.generation != generation.load(Ordering::Relaxed) {
                    continue;
                }
                let jpeg = capture.grab_target(request.target).and_then(encode_shot);
                let session = Arc::clone(&capture_session);
                DispatchQueue::main().exec_async(move || {
                    let Some(main) = MainThreadMarker::new() else {
                        return;
                    };
                    let mut state = session.get(main).borrow_mut();
                    if request.generation != state.generation.load(Ordering::Relaxed) {
                        return;
                    }
                    let (message, activity) = match jpeg {
                        Ok(jpeg) => match state.shots.append(jpeg, Instant::now()) {
                            AppendShot::Added => {
                                state.invalidate_answer();
                                let n = state.shots.shots().len();
                                let cap = state.shots.capacity();
                                state.notch_queue.set_base(
                                    format!("{n}/{cap} ready"),
                                    None,
                                    HudActivity::Idle,
                                    PillMode::Idle,
                                );
                                state.notch_queue.push(
                                    format!("Shot {n} captured"),
                                    Some(format!(
                                        "{n}/{cap} ready · Press Ctrl+Shift+Return or Send"
                                    )),
                                    HudActivity::Capturing,
                                    PillMode::DoneBulge,
                                    TOAST_TTL,
                                );
                                if state.preview_index.is_some() {
                                    state.preview_index = Some(n.saturating_sub(1));
                                    state.draw_preview();
                                }
                                state.notice = None;
                                state.activity = HudActivity::Idle;
                                (String::new(), HudActivity::Idle)
                            }
                            AppendShot::Duplicate => {
                                state.notch_queue.push(
                                    "Already captured",
                                    None,
                                    HudActivity::Error,
                                    PillMode::Attention,
                                    TOAST_TTL,
                                );
                                let msg = if state.answer.is_empty() {
                                    "Already captured".into()
                                } else {
                                    format!("Already captured\n\n{}", state.answer)
                                };
                                (msg, state.activity)
                            }
                        },
                        Err(error) => {
                            state.notch_queue.push(
                                "Capture failed",
                                None,
                                HudActivity::Error,
                                PillMode::Attention,
                                ATTENTION_TTL,
                            );
                            (error.to_string(), HudActivity::Error)
                        }
                    };
                    if message.is_empty() {
                        state.notice = None;
                        state.activity = activity;
                    } else {
                        state.set_status(message, activity);
                    }
                    state.panel_dirty = true;
                    state.reveal(&session);
                });
            }
        })
        .map_err(|error| Error::new(format!("Could not start capture worker. {error}")))?;

    run_hotkeys(&hotkeys_for_run, move |action| {
        let mut state = session.get(main).borrow_mut();
        match action {
            Action::Capture => {
                state.request_capture();
                state.reveal(&session);
            }
            Action::Send => {
                if let Some(shots) = state.shots.force_send() {
                    submit(&session, &mut state, shots);
                } else {
                    state.notch_queue.push(
                        "Capture a shot first",
                        None,
                        HudActivity::Error,
                        PillMode::Attention,
                        TOAST_TTL,
                    );
                    state.set_status("Capture a shot first", HudActivity::Idle);
                    state.reveal(&session);
                }
            }
            Action::DropLast => {
                if state.shots.drop_last(Instant::now()) {
                    state.invalidate_answer();
                    state.notch_queue.push(
                        "Dropped last shot",
                        None,
                        HudActivity::Done,
                        PillMode::Attention,
                        TOAST_TTL,
                    );
                }
                let n = state.shots.shots().len();
                let cap = state.shots.capacity();
                if n > 0 {
                    state.notch_queue.set_base(
                        format!("{n}/{cap}"),
                        None,
                        HudActivity::Idle,
                        PillMode::Idle,
                    );
                    if let Some(idx) = state.preview_index {
                        state.preview_index = Some(idx.min(n - 1));
                        state.draw_preview();
                    }
                    state.notice = None;
                    state.activity = HudActivity::Idle;
                } else {
                    state.close_preview();
                    state
                        .notch_queue
                        .set_base("Ready", None, HudActivity::Idle, PillMode::Idle);
                    state.notice = None;
                    state.activity = HudActivity::Idle;
                }
                state.reveal(&session);
            }
            Action::Preview => {
                if state.preview_index.is_some() {
                    state.close_preview();
                } else {
                    let n = state.shots.shots().len();
                    if n > 0 {
                        state.visible = true;
                        state.expanded = true;
                        state.panel_dirty = true;
                        state.reveal(&session);
                        state.open_preview(n - 1);
                    } else {
                        state.notch_queue.push(
                            "Capture a shot first",
                            None,
                            HudActivity::Error,
                            PillMode::Attention,
                            TOAST_TTL,
                        );
                        state.set_status("Capture a shot to preview", HudActivity::Idle);
                        state.reveal(&session);
                    }
                }
            }
            Action::PreviewClose => state.close_preview(),
            Action::PreviewDelete => {
                if let Some(idx) = state.preview_index {
                    state.delete_shot(idx);
                    state.reveal(&session);
                }
            }
            Action::VimLeft | Action::VimDown | Action::VimUp | Action::VimRight => {
                state.step_vim(&session, action);
            }
            Action::NewSession => {
                state.new_session();
                state.reveal(&session);
            }
            Action::Hide => {
                if state.visible {
                    state.hide_all();
                } else {
                    if !state.answer.is_empty() || state.activity.is_processing() {
                        state.expanded = true;
                    }
                    state.reveal(&session);
                }
            }
            Action::ToggleClickThrough => {
                state.toggle_click_through();
                state.reveal(&session);
            }
            Action::ToggleOpacity => {
                let next = toggle_opacity(state.config.opacity, &mut state.restore_opacity);
                state.set_opacity(next, true);
                state.reveal(&session);
            }
            Action::OpacityDec => {
                let next = step_opacity(state.config.opacity, -1);
                state.set_opacity(next, true);
                state.reveal(&session);
            }
            Action::OpacityInc => {
                let next = step_opacity(state.config.opacity, 1);
                state.set_opacity(next, true);
                state.reveal(&session);
            }
            Action::Copy => {
                state.copy_solution();
                state.reveal(&session);
            }
            Action::Quit => state.hide_all(),
        }
    })
}

struct StreamInbox {
    chunks: String,
    wake_pending: bool,
}

fn submit(session: &Desktop, state: &mut Session, shots: Vec<Arc<[u8]>>) {
    state.invalidate_answer();
    let revision = state.revision;
    let shot_count = shots.len();
    let weak = Arc::downgrade(session);
    let inbox = Arc::new(Mutex::new(StreamInbox {
        chunks: String::new(),
        wake_pending: false,
    }));
    let started = state
        .inference
        .as_ref()
        .map_err(ToString::to_string)
        .and_then(|inference| {
            let inbox = Arc::clone(&inbox);
            inference
                .start(shots, move |event| {
                    let Some(session) = weak.upgrade() else {
                        return;
                    };
                    match event {
                        InferenceEvent::Delta(chunk) => {
                            let should_wake = {
                                let mut guard = inbox.lock().unwrap_or_else(|e| e.into_inner());
                                guard.chunks.push_str(&chunk);
                                if guard.wake_pending {
                                    false
                                } else {
                                    guard.wake_pending = true;
                                    true
                                }
                            };
                            if !should_wake {
                                return;
                            }
                            let inbox_wake = Arc::clone(&inbox);
                            DispatchQueue::main().exec_async(move || {
                                let drained = {
                                    let mut guard =
                                        inbox_wake.lock().unwrap_or_else(|e| e.into_inner());
                                    guard.wake_pending = false;
                                    std::mem::take(&mut guard.chunks)
                                };
                                if drained.is_empty() {
                                    return;
                                }
                                let Some(main) = MainThreadMarker::new() else {
                                    return;
                                };
                                let mut state = session.get(main).borrow_mut();
                                if state.revision != revision {
                                    return;
                                }
                                state.answer.push_str(&drained);
                                state.activity = HudActivity::Inferring;
                                state.notch_queue.set_base(
                                    "Streaming solution",
                                    None,
                                    HudActivity::Inferring,
                                    PillMode::Processing,
                                );
                                state.notice = None;
                                state.stream_dirty = true;
                                if state.visible {
                                    state.ensure_ticker(&session);
                                }
                            });
                        }
                        event => {
                            let inbox_done = Arc::clone(&inbox);
                            DispatchQueue::main().exec_async(move || {
                                let trailing = {
                                    let mut guard =
                                        inbox_done.lock().unwrap_or_else(|e| e.into_inner());
                                    guard.wake_pending = false;
                                    std::mem::take(&mut guard.chunks)
                                };
                                let Some(main) = MainThreadMarker::new() else {
                                    return;
                                };
                                let mut state = session.get(main).borrow_mut();
                                if state.revision != revision {
                                    return;
                                }
                                if !trailing.is_empty() {
                                    state.answer.push_str(&trailing);
                                }
                                match event {
                                    InferenceEvent::Delta(_) => {}
                                    InferenceEvent::Finished { tokens, elapsed } => {
                                        state.code = last_code_block(&state.answer)
                                            .filter(|code| !code.trim().is_empty())
                                            .map(str::to_owned);
                                        state.finished = Some((elapsed, tokens));
                                        state.activity = HudActivity::Done;
                                        let secs = elapsed.as_secs_f64();
                                        let n = state.shots.shots().len();
                                        let sub = match tokens {
                                            Some(tok) => {
                                                format!(
                                                    "{n} shots · {} · {secs:.1}s · {tok}t",
                                                    state.model
                                                )
                                            }
                                            None => {
                                                format!("{n} shots · {} · {secs:.1}s", state.model)
                                            }
                                        };
                                        state.notch_queue.set_base(
                                            "Ready",
                                            None,
                                            HudActivity::Idle,
                                            PillMode::Idle,
                                        );
                                        state.notch_queue.push(
                                            "Solution ready",
                                            Some(sub),
                                            HudActivity::Done,
                                            PillMode::DoneBulge,
                                            ATTENTION_TTL,
                                        );
                                    }
                                    InferenceEvent::Failed(error) => {
                                        if !state.answer.is_empty() {
                                            state.answer.push_str("\n\n");
                                        }
                                        state.answer.push_str(&error.to_string());
                                        state.activity = HudActivity::Error;
                                        state.notch_queue.set_base(
                                            "Ready",
                                            None,
                                            HudActivity::Idle,
                                            PillMode::Idle,
                                        );
                                        state.notch_queue.push(
                                            "Inference failed",
                                            None,
                                            HudActivity::Error,
                                            PillMode::Attention,
                                            ATTENTION_TTL,
                                        );
                                    }
                                }
                                state.notice = None;
                                state.stream_dirty = false;
                                state.panel_dirty = true;
                                if state.visible {
                                    state.step_frame(&session, Instant::now());
                                }
                            });
                        }
                    }
                })
                .map_err(|error| error.to_string())
        });
    match started {
        Ok(()) => {
            state.expanded = true;
            state.view_mode = ViewMode::Solver;
            state.menu_open = false;
            let noun = if shot_count == 1 { "shot" } else { "shots" };
            state.notch_queue.set_base(
                format!("Inferring · {shot_count} {noun}"),
                None,
                HudActivity::Inferring,
                PillMode::Processing,
            );
            state.set_status("Waiting for inference…", HudActivity::Inferring);
            state.reveal(session);
        }
        Err(message) => {
            state.expanded = true;
            state.view_mode = ViewMode::Solver;
            state.menu_open = false;
            state.notch_queue.push(
                "Inference error",
                None,
                HudActivity::Error,
                PillMode::Attention,
                ATTENTION_TTL,
            );
            state.set_status(message, HudActivity::Error);
            state.reveal(session);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_key() -> CursorRenderKey {
        CursorRenderKey {
            is_processing: false,
            wave_q: 0,
            emerge_q: 48,
            expand_q: 0,
            tint_q: 0,
            alpha_q: 32,
            scale_bits: 2.0_f32.to_bits(),
            cursor_scale_q: 16,
            label: None,
        }
    }

    #[test]
    fn cursor_cache_forces_reshow_after_invalidation_or_hidden_window() {
        let key = sample_key();
        let mut cache = CursorRenderCache::new();
        assert!(!cache.try_reuse_with(&key, |_, _| true));

        cache.record_shown(key.clone(), 24.0, 24.0);
        assert!(
            cache.try_reuse_with(&key, |w, h| (w - 24.0).abs() < f64::EPSILON
                && (h - 24.0).abs() < f64::EPSILON)
        );
        assert!(!cache.try_reuse_with(&key, |_, _| false));

        cache.invalidate();
        assert!(!cache.try_reuse_with(&key, |_, _| true));
    }
}
