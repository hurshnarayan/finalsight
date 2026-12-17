use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, MainThreadBound};
use lens_capture_mac::{CaptureTarget, MacCapture};
use lens_core::{
    encode_shot, hit_test, last_code_block, preview_hit_test, thumbnail_hit, AppendShot, Config,
    CursorCueRenderer, Error, FooterStatus, HudActivity, Inference, InferenceEvent, NotchQueue,
    NotchRenderer, Overlay, PanelHit, PanelRenderFrame, PanelRenderer, PillLayout, PillMode,
    PreviewHit, PreviewRenderer, Result, SettingsPane, ShotBuffer, Spring, UiSettingsSnapshot,
    ViewMode, WATER_FADE, WATER_MORPH, WATER_SWELL, WATER_TRAIL,
};
use lens_overlay_mac::{
    copy_text, cursor_location, cursor_screen, request_quit, run_hotkeys, set_preview_keys, Action,
    FloatingHudWindow, FrameTicker, MacOverlay,
};
use objc2::MainThreadMarker;

const CURSOR_OFFSET_X: f64 = 18.0;
const CURSOR_OFFSET_Y: f64 = -14.0;
const CURSOR_DONE_HOLD: Duration = Duration::from_secs(4);
const TOAST_TTL: Duration = Duration::from_millis(1400);
const BULGE_TTL: Duration = Duration::from_millis(2400);
const ATTENTION_TTL: Duration = Duration::from_millis(2600);
const SAVED_FLASH_TTL: Duration = Duration::from_millis(1400);
const HOVER_LEAVE_GRACE: Duration = Duration::from_millis(140);

struct Session {
    overlay: MacOverlay,
    cursor_window: FloatingHudWindow,
    preview_window: FloatingHudWindow,
    renderer: PanelRenderer,
    notch_renderer: NotchRenderer,
    cursor_renderer: CursorCueRenderer,
    preview_renderer: PreviewRenderer,
    notch_queue: NotchQueue,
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
    saved_until: Option<Instant>,
    cursor_cue_enabled: bool,
    hover_notch_enabled: bool,
    hover_leave_since: Option<Instant>,
    pill_w: Spring,
    pill_h: Spring,
    pill_margin: Spring,
    content_reveal: Spring,
    cursor_x: Spring,
    cursor_y: Spring,
    cursor_alpha: Spring,
    cursor_primed: bool,
    cursor_hold_until: Option<Instant>,
    phase: f32,
    last_tick: Instant,
    last_shimmer: Instant,
}

type Desktop = Arc<MainThreadBound<RefCell<Session>>>;

impl Session {
    fn invalidate_answer(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        if let Ok(inference) = &self.inference {
            inference.cancel();
        }
        self.answer.clear();
        self.code = None;
        self.finished = None;
        self.renderer.retain_thumbnails(&self.shots);
        self.renderer.reset_scroll();
    }

    fn set_status(&mut self, message: impl Into<String>, activity: HudActivity) {
        self.notice = Some(message.into());
        self.activity = activity;
        self.panel_dirty = true;
        self.renderer.reset_scroll();
    }

    fn settings_snapshot(&self) -> UiSettingsSnapshot {
        let host = self
            .config
            .api_base_url
            .trim_start_matches("https://")
            .trim_start_matches("http://")
            .split('/')
            .next()
            .unwrap_or("configured")
            .to_string();
        UiSettingsSnapshot {
            model: self.model.clone(),
            endpoint_host: host,
            capture_window_bounds: self.config.capture_window_bounds,
            max_shots: self.config.max_shots,
            mock: self.config.mock,
            font_size: self.config.font_size,
            opacity: self.config.opacity,
            log_to_disk: self.config.log_to_disk,
            cursor_cue_enabled: self.cursor_cue_enabled,
            hover_notch_enabled: self.hover_notch_enabled,
            capture_capability: self.capture_capability.clone(),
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
        if let Err(error) = disk.save(&self.config_path) {
            self.notch_queue.push(
                "Could not save config",
                None,
                HudActivity::Error,
                PillMode::Attention,
                ATTENTION_TTL,
            );
            eprintln!("lens: {error}");
        } else {
            self.saved_until = Some(Instant::now() + SAVED_FLASH_TTL);
        }
        self.panel_dirty = true;
    }

    fn new_session(&mut self) {
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.shots.clear();
        self.close_preview();
        self.invalidate_answer();
        self.expanded = false;
        self.menu_open = false;
        self.view_mode = ViewMode::Solver;
        self.notch_queue.clear_transient();
        self.notch_queue
            .set_base("Ready", None, HudActivity::Idle, PillMode::Idle);
        self.notch_queue.push(
            "New session",
            Some("Buffer cleared".into()),
            HudActivity::Done,
            PillMode::DoneBulge,
            TOAST_TTL,
        );
        self.cursor_hold_until = None;
        self.set_status("New session. Capture a shot to start.", HudActivity::Idle);
    }

    fn copy_solution(&mut self) {
        let fallback = last_code_block(&self.answer)
            .filter(|code| !code.trim().is_empty())
            .map(str::to_owned);
        match self.code.as_deref().or(fallback.as_deref()) {
            Some(code) => match copy_text(code) {
                Ok(()) => {
                    let lines = code.lines().count();
                    self.notch_queue.push(
                        "Copied to clipboard",
                        Some(format!("C++17 · {lines} lines")),
                        HudActivity::Copied,
                        PillMode::DoneBulge,
                        BULGE_TTL,
                    );
                    self.cursor_hold_until = Some(Instant::now() + CURSOR_DONE_HOLD);
                    let msg = format!("Code copied\n\n{}", self.answer);
                    self.set_status(msg, HudActivity::Copied);
                }
                Err(error) => {
                    self.notch_queue.push(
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
                self.notch_queue.push(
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
                self.notch_queue.push(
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
            PanelHit::Copy => self.copy_solution(),
            PanelHit::ToggleClickThrough => self.toggle_click_through(),
            PanelHit::ToggleMenu => {
                self.menu_open = !self.menu_open;
                self.panel_dirty = true;
            }
            PanelHit::Collapse => {
                self.expanded = false;
                self.menu_open = false;
                self.view_mode = ViewMode::Solver;
                self.hover_leave_since = None;
            }
            PanelHit::Hide => {
                self.hide_all();
                return;
            }
            PanelHit::NewSession => self.new_session(),
            PanelHit::SendNow => {
                if let Some(shots) = self.shots.force_send() {
                    submit(session, self, shots);
                    return;
                }
                self.notch_queue.push(
                    "Capture a shot first",
                    None,
                    HudActivity::Error,
                    PillMode::Attention,
                    TOAST_TTL,
                );
                self.set_status("Capture a shot first", HudActivity::Idle);
            }
            PanelHit::OpenSettings | PanelHit::MenuOpenSettings => {
                self.close_preview();
                self.menu_open = false;
                self.view_mode = ViewMode::Settings;
                self.expanded = true;
                self.panel_dirty = true;
            }
            PanelHit::PreviewShot(index) => {
                if index < self.shots.shots().len() {
                    self.open_preview(index);
                }
                return;
            }
            PanelHit::DeleteShot(index) => {
                self.delete_shot(index);
            }
            PanelHit::BackToSolver => {
                self.view_mode = ViewMode::Solver;
                self.panel_dirty = true;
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
                if !self.cursor_cue_enabled {
                    self.cursor_window.hide();
                }
                self.menu_open = false;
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
                let step = if hit == PanelHit::OpacityInc {
                    0.04
                } else {
                    -0.04
                };
                let next = ((self.config.opacity + step) * 25.0).round() / 25.0;
                let next = next.clamp(0.56, 0.96);
                self.config.opacity = next;
                self.renderer.set_opacity(next);
                self.persist_config();
            }
            PanelHit::MenuQuit => {
                self.hide_all();
                request_quit(self.main);
                return;
            }
        }
        self.reveal(session);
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
                None => "done".into(),
            }),
            HudActivity::Copied => Some("copied".into()),
            HudActivity::Error => Some("error".into()),
            HudActivity::Idle => None,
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
                    self.view_mode = ViewMode::Solver;
                }
                Action::VimLeft | Action::VimUp => {
                    self.settings_pane = panes[(cur + panes.len() - 1) % panes.len()];
                }
                Action::VimRight | Action::VimDown => {
                    self.settings_pane = panes[(cur + 1) % panes.len()];
                }
                _ => return,
            }
            self.panel_dirty = true;
            self.reveal(session);
            return;
        }

        match action {
            Action::VimDown => {
                if !self.expanded {
                    self.expanded = true;
                    self.panel_dirty = true;
                    self.reveal(session);
                } else {
                    self.pending_scroll += 72.0;
                    self.ensure_ticker(session);
                }
            }
            Action::VimUp => {
                if self.expanded {
                    self.pending_scroll -= 72.0;
                    self.ensure_ticker(session);
                }
            }
            Action::VimRight => {
                if !self.expanded {
                    self.expanded = true;
                    self.panel_dirty = true;
                    self.reveal(session);
                } else if self.shots.shots().len() > 0 {
                    let n = self.shots.shots().len();
                    self.open_preview(n - 1);
                }
            }
            Action::VimLeft => {
                if self.menu_open {
                    self.menu_open = false;
                    self.panel_dirty = true;
                    self.reveal(session);
                } else if self.expanded {
                    self.expanded = false;
                    self.hover = None;
                    self.hover_hit = None;
                    self.reveal(session);
                }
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
        if n == 0 {
            self.close_preview();
            self.notch_queue
                .set_base("Ready", None, HudActivity::Idle, PillMode::Idle);
            self.set_status(
                "All screenshots removed. Capture a shot to start.",
                HudActivity::Idle,
            );
        } else {
            if let Some(prev) = self.preview_index {
                self.preview_index = Some(prev.min(n - 1));
            }
            self.notch_queue.set_base(
                format!("{n}/{cap} ready"),
                None,
                HudActivity::Idle,
                PillMode::Idle,
            );
            self.set_status(
                format!("{n}/{cap} screenshots ready. Click a thumbnail to review or press Send."),
                HudActivity::Idle,
            );
        }
        self.notch_queue.push(
            format!("Deleted shot #{}", index + 1),
            Some(format!("{n}/{cap} remaining")),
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
                eprintln!("lens: Could not display preview. {err}");
            }
        }
    }

    fn hide_all(&mut self) {
        self.visible = false;
        self.expanded = false;
        self.menu_open = false;
        self.hover = None;
        self.hover_hit = None;
        self.pending_scroll = 0.0;
        self.hover_leave_since = None;
        self.close_preview();
        self.ticker.stop();
        self.pill_w.jump(88.0);
        self.pill_h.jump(14.0);
        self.pill_margin.jump(5.0);
        self.content_reveal.jump(0.0);
        self.menu_reveal.jump(0.0);
        self.cursor_alpha.jump(0.0);
        self.cursor_primed = false;
        if let Err(error) = self.overlay.hide() {
            eprintln!("lens: {error}");
        }
        self.cursor_window.hide();
    }

    fn reveal(&mut self, session: &Desktop) {
        let now = Instant::now();
        if !self.visible {
            self.visible = true;
            self.panel_dirty = true;
            self.last_tick = now;
            self.pill_w.jump(88.0);
            self.pill_h.jump(14.0);
            self.pill_margin.jump(5.0);
            self.content_reveal.jump(0.0);
            self.cursor_primed = false;
        }
        if self.activity.is_processing() {
            self.cursor_hold_until = None;
        }
        self.step_frame(session, now);
    }

    fn step_hover_notch(&mut self, now: Instant) {
        if !self.hover_notch_enabled || self.menu_open || self.view_mode == ViewMode::Settings {
            self.hover_leave_since = None;
            return;
        }
        if !self.expanded {
            if self.overlay.pointer_in_notch() {
                self.expanded = true;
                self.panel_dirty = true;
                self.hover_leave_since = None;
            }
        } else if !self.activity.is_processing() && self.click_through {
            if self.overlay.pointer_in_panel() || self.overlay.pointer_in_notch() {
                self.hover_leave_since = None;
            } else {
                let since = *self.hover_leave_since.get_or_insert(now);
                if now.duration_since(since) >= HOVER_LEAVE_GRACE {
                    self.expanded = false;
                    self.hover_leave_since = None;
                }
            }
        }
    }

    fn step_frame(&mut self, session: &Desktop, now: Instant) {
        if !self.visible {
            self.ticker.stop();
            return;
        }
        let dt = now.saturating_duration_since(self.last_tick).as_secs_f32();
        self.last_tick = now;

        self.step_hover_notch(now);

        if self.saved_until.is_some_and(|until| now >= until) {
            self.saved_until = None;
            self.panel_dirty = true;
        }

        if self.pending_scroll.abs() > 0.01 {
            let delta = std::mem::take(&mut self.pending_scroll);
            if self.renderer.scroll(delta) {
                self.panel_dirty = true;
            }
        }

        let queue_pending = self.notch_queue.prune(now);
        let (_, _, pill_activity, queue_mode, _) = self.notch_queue.current();
        let target_mode = if self.expanded {
            PillMode::Expanded
        } else {
            queue_mode
        };

        if self.activity.is_processing() || pill_activity.is_processing() {
            self.phase = (self.phase + dt * 2.7) % (std::f32::consts::TAU * 16.0);
        }

        let notch_width = cursor_screen(self.main)
            .ok()
            .and_then(|s| s.notch.map(|n| n.width as f32))
            .unwrap_or(0.0);
        let (target_w, target_h, target_margin) = target_mode.target_dimensions(notch_width);
        let size_spec = if self.expanded {
            WATER_MORPH
        } else {
            WATER_SWELL
        };
        self.pill_w.step_to(target_w, size_spec, dt);
        self.pill_h.step_to(target_h, size_spec, dt);
        self.pill_margin.step_to(target_margin, WATER_MORPH, dt);
        let reveal_target = if self.expanded && self.pill_h.x >= 56.0 {
            1.0
        } else {
            0.0
        };
        self.content_reveal.step_to(reveal_target, WATER_FADE, dt);
        self.menu_reveal
            .step_to(if self.menu_open { 1.0 } else { 0.0 }, WATER_FADE, dt);

        let show_cursor = self.cursor_cue_enabled
            && (self.activity.is_processing()
                || self.cursor_hold_until.is_some_and(|until| now < until));
        if !show_cursor {
            self.cursor_hold_until = None;
        }

        let pointer = cursor_location();
        let target_x = (pointer.x + CURSOR_OFFSET_X) as f32;
        let target_y = (pointer.y + CURSOR_OFFSET_Y) as f32;
        if show_cursor && !self.cursor_primed {
            self.cursor_x.jump(target_x);
            self.cursor_y.jump(target_y);
            self.cursor_primed = true;
        } else if show_cursor {
            self.cursor_x.step_to(target_x, WATER_TRAIL, dt);
            self.cursor_y.step_to(target_y, WATER_TRAIL, dt);
        }
        self.cursor_alpha
            .step_to(if show_cursor { 1.0 } else { 0.0 }, WATER_FADE, dt);

        self.draw_all(target_mode, now);

        let still_animating = self.activity.is_processing()
            || self.hover_notch_enabled
            || self.saved_until.is_some()
            || self.pending_scroll.abs() > 0.01
            || self.panel_dirty
            || queue_pending
            || show_cursor
            || !self.pill_w.settled()
            || !self.pill_h.settled()
            || !self.pill_margin.settled()
            || !self.content_reveal.settled()
            || !self.menu_reveal.settled()
            || self.cursor_alpha.x > 0.01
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
        let scale = cursor_screen(self.main)
            .map(|s| s.backing_scale)
            .unwrap_or(2.0);
        let scale_f32 = scale as f32;
        self.renderer.set_scale(scale_f32);
        self.notch_renderer.set_scale(scale_f32);
        self.cursor_renderer.set_scale(scale_f32);
        scale
    }

    fn draw_all(&mut self, mode: PillMode, now: Instant) {
        let scale = self.sync_backing_scale();
        let show_card = self.expanded || self.pill_h.x > 64.0;

        if show_card {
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
            let text = self.notice.as_deref().unwrap_or_else(|| {
                if self.answer.is_empty() {
                    "Ready. Press Ctrl+Shift+Space to capture."
                } else {
                    &self.answer
                }
            });
            let morphing = !self.pill_w.settled() || !self.pill_h.settled() || !self.expanded;
            let shimmer_due = self.activity.is_processing()
                && now.duration_since(self.last_shimmer) >= Duration::from_millis(66);
            let needs_panel = self.panel_dirty
                || shimmer_due
                || morphing
                || !self.content_reveal.settled()
                || !self.menu_reveal.settled();
            if needs_panel {
                if shimmer_due {
                    self.last_shimmer = now;
                }
                self.panel_dirty = false;
                let snapshot = self.settings_snapshot();
                let saved_flash = self.saved_until.is_some_and(|until| now < until);
                let morph_size = morphing.then_some((self.pill_w.x, self.pill_h.x));
                let shown = self
                    .renderer
                    .render_morph_frame_premultiplied(
                        &PanelRenderFrame {
                            text,
                            shots: &self.shots,
                            footer: &footer,
                            activity: self.activity,
                            phase: self.phase,
                            reveal: self.content_reveal.x,
                            view_mode: self.view_mode,
                            settings_pane: self.settings_pane,
                            settings: &snapshot,
                            menu_open: self.menu_open,
                            menu_reveal: self.menu_reveal.x,
                            hover: self.hover,
                            saved_flash,
                        },
                        morph_size,
                    )
                    .and_then(|frame| self.overlay.show_at_notch_premultiplied(&frame, scale, 1.0));
                if let Err(error) = shown {
                    eprintln!("lens: Could not display the notch screen. {error}");
                }
            }
        } else {
            let (title, sub, pill_act, _, queued) = self.notch_queue.current();
            let layout = PillLayout {
                body_width: self.pill_w.x,
                body_height: self.pill_h.x,
                top_margin: self.pill_margin.x,
                mode,
                phase: self.phase,
                opacity: self.config.opacity,
            };
            if let Ok(pill_img) = self
                .notch_renderer
                .render_premultiplied(title, sub, pill_act, queued, layout)
            {
                if let Err(error) = self
                    .overlay
                    .show_at_notch_premultiplied(&pill_img, scale, 1.0)
                {
                    eprintln!("lens: Could not display the notch pill. {error}");
                }
            }
        }

        if self.cursor_cue_enabled && self.cursor_alpha.x > 0.02 {
            let cue = self.cursor_cue_label();
            if let Ok(cue_img) = self.cursor_renderer.render_premultiplied(
                cue.as_deref(),
                self.activity,
                self.phase,
                self.cursor_alpha.x,
            ) {
                if let Err(error) = self.cursor_window.show_at_top_left_premultiplied(
                    f64::from(self.cursor_x.x),
                    f64::from(self.cursor_y.x),
                    &cue_img,
                    scale,
                ) {
                    eprintln!("lens: Could not display the cursor cue. {error}");
                }
            }
        } else {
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
    let exe = std::env::current_exe()
        .map_err(|error| Error::new(format!("Could not locate the lens executable. {error}")))?;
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

    let session = Arc::new(MainThreadBound::new(
        RefCell::new(Session {
            overlay: MacOverlay::new()?,
            cursor_window: FloatingHudWindow::new_cursor(main)?,
            preview_window: FloatingHudWindow::new_preview(main)?,
            renderer,
            notch_renderer: NotchRenderer::with_scale(initial_scale)?,
            cursor_renderer: CursorCueRenderer::with_scale(initial_scale)?,
            preview_renderer: PreviewRenderer::new()?,
            notch_queue,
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
            saved_until: None,
            cursor_cue_enabled: true,
            hover_notch_enabled: false,
            hover_leave_since: None,
            pill_w: Spring::at(88.0),
            pill_h: Spring::at(14.0),
            pill_margin: Spring::at(5.0),
            content_reveal: Spring::at(0.0),
            cursor_x: Spring::at(0.0),
            cursor_y: Spring::at(0.0),
            cursor_alpha: Spring::at(0.0),
            cursor_primed: false,
            cursor_hold_until: None,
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
            && state.expanded
            && state.view_mode == ViewMode::Solver
            && !state.menu_open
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
        if state.visible && state.expanded {
            let hit = pos.and_then(|(x, y)| {
                let count = state.shots.shots().len();
                hit_test(state.view_mode, state.settings_pane, state.menu_open, x, y).or_else(
                    || {
                        (state.view_mode == ViewMode::Solver && !state.menu_open)
                            .then(|| thumbnail_hit(x, y, count))
                            .flatten()
                    },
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
        if !state.expanded {
            state.expanded = true;
            state.panel_dirty = true;
            state.reveal(&session);
            return;
        }
        let count = state.shots.shots().len();
        let hit =
            hit_test(state.view_mode, state.settings_pane, state.menu_open, x, y).or_else(|| {
                (state.view_mode == ViewMode::Solver && !state.menu_open)
                    .then(|| thumbnail_hit(x, y, count))
                    .flatten()
            });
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
                    state.draw_all(PillMode::Expanded, Instant::now());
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

    let (send, receive) = mpsc::sync_channel::<Request>(10);
    let capture_session = Arc::clone(&session);
    std::thread::Builder::new()
        .name("lens-capture".into())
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
                                (
                                    format!(
                                        "{n}/{cap} screenshots ready. Click a thumbnail to review or press Send."
                                    ),
                                    HudActivity::Idle,
                                )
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
                            state.cursor_hold_until = Some(Instant::now() + CURSOR_DONE_HOLD);
                            (error.to_string(), HudActivity::Error)
                        }
                    };
                    state.set_status(message, activity);
                    state.reveal(&session);
                });
            }
        })
        .map_err(|error| Error::new(format!("Could not start capture worker. {error}")))?;

    run_hotkeys(&hotkeys_for_run, move |action| {
        let mut state = session.get(main).borrow_mut();
        match action {
            Action::Capture => {
                let target = MacCapture::cursor_target(state.config.capture_window_bounds);
                let request = Request {
                    target,
                    generation: state.generation.load(Ordering::Relaxed),
                };
                match send.try_send(request) {
                    Ok(()) => {
                        state.notch_queue.set_base(
                            "Capturing",
                            None,
                            HudActivity::Capturing,
                            PillMode::Processing,
                        );
                        state.set_status("Capturing…", HudActivity::Capturing);
                    }
                    Err(mpsc::TrySendError::Full(_)) => {
                        state.notch_queue.push(
                            "Capture queue full",
                            None,
                            HudActivity::Error,
                            PillMode::Attention,
                            ATTENTION_TTL,
                        );
                        state.set_status("The capture queue is full", HudActivity::Error);
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        state.notch_queue.push(
                            "Capture worker offline",
                            None,
                            HudActivity::Error,
                            PillMode::Attention,
                            ATTENTION_TTL,
                        );
                        state.set_status("Capture worker is unavailable", HudActivity::Error);
                    }
                }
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
                        format!("{n}/{cap} ready"),
                        None,
                        HudActivity::Idle,
                        PillMode::Idle,
                    );
                    if let Some(idx) = state.preview_index {
                        state.preview_index = Some(idx.min(n - 1));
                        state.draw_preview();
                    }
                    state.set_status(
                        format!("{n}/{cap} screenshots ready. Click a thumbnail to review or press Send."),
                        HudActivity::Idle,
                    );
                } else {
                    state.close_preview();
                    state
                        .notch_queue
                        .set_base("Ready", None, HudActivity::Idle, PillMode::Idle);
                    state.set_status("Capture a shot to start", HudActivity::Idle);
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
                    state.draw_all(PillMode::Expanded, Instant::now());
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
            Action::Copy => {
                state.copy_solution();
                state.reveal(&session);
            }
            Action::Quit => state.hide_all(),
        }
    })
}

fn submit(session: &Desktop, state: &mut Session, shots: Vec<Arc<[u8]>>) {
    state.invalidate_answer();
    let revision = state.revision;
    let shot_count = shots.len();
    let weak = Arc::downgrade(session);
    let started = state
        .inference
        .as_ref()
        .map_err(ToString::to_string)
        .and_then(|inference| {
            inference
                .start(shots, move |event| {
                    let Some(session) = weak.upgrade() else {
                        return;
                    };
                    DispatchQueue::main().exec_async(move || {
                        let Some(main) = MainThreadMarker::new() else {
                            return;
                        };
                        let mut state = session.get(main).borrow_mut();
                        if state.revision != revision {
                            return;
                        }
                        match event {
                            InferenceEvent::Delta(chunk) => {
                                state.answer.push_str(&chunk);
                                state.activity = HudActivity::Inferring;
                                state.notch_queue.set_base(
                                    "Streaming solution",
                                    None,
                                    HudActivity::Inferring,
                                    PillMode::Processing,
                                );
                            }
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
                                        format!("{n} shots · {} · {secs:.1}s · {tok}t", state.model)
                                    }
                                    None => format!("{n} shots · {} · {secs:.1}s", state.model),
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
                                    BULGE_TTL,
                                );
                                state.cursor_hold_until = Some(Instant::now() + CURSOR_DONE_HOLD);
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
                                state.cursor_hold_until = Some(Instant::now() + CURSOR_DONE_HOLD);
                            }
                        }
                        state.notice = None;
                        state.panel_dirty = true;
                        if state.visible {
                            state.step_frame(&session, Instant::now());
                        }
                    });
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
            state.cursor_hold_until = Some(Instant::now() + CURSOR_DONE_HOLD);
            state.set_status(message, HudActivity::Error);
            state.reveal(session);
        }
    }
}
