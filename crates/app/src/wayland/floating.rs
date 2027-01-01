use std::time::{Duration, Instant};

use finalsight_core::{
    floating_bar_rect_for, floating_hit_test_with_action, settings_window_hit_test_for,
    CursorCueRenderer, CursorCueStyle, FloatingBarAction, FloatingLayout, HudActivity, Overlay,
    PanelHit, PanelRenderFrame, PanelRenderer, Rect, Result, RgbaImage, SettingsPane, Spring,
    ViewMode, FLOAT_BAR_COMPACT_W, FLOAT_BAR_GAP, FLOAT_BAR_H, FLOAT_MENU_MIN_TRAY_H,
    FLOAT_SHOT_GAP, FLOAT_SHOT_H, FLOAT_SHOT_W, WATER_FADE, WATER_MORPH, WATER_TRAIL,
};
use finalsight_overlay_x11::{GnomePointer, XwaylandOverlay};

const FRAME_INTERVAL: Duration = Duration::from_millis(16);
const STREAM_PAINT_INTERVAL: Duration = Duration::from_millis(90);
const BAR_TOP: i32 = 96;

pub(super) struct FloatingUi {
    pub pane: Option<SettingsPane>,
    pub menu_open: bool,
    pub cursor_enabled: bool,
    pub copied_until: Option<Instant>,
    pub toast: Option<(String, HudActivity, Instant)>,
    pub screen: (u32, u32),
    layout: Option<FloatingLayout>,
    tray: Spring,
    menu: Spring,
    phase: f32,
    last_frame: Option<Instant>,
    last_panel_upload: Option<Instant>,
    pointer: Option<GnomePointer>,
    cursor: Option<CursorCue>,
    wayland_session: bool,
}

impl FloatingUi {
    pub fn new(
        screen: (u32, u32),
        cursor_enabled: bool,
        pointer: Option<GnomePointer>,
        wayland_session: bool,
    ) -> Self {
        Self {
            pane: None,
            menu_open: false,
            cursor_enabled,
            copied_until: None,
            toast: None,
            screen,
            layout: None,
            tray: Spring::at(0.0),
            menu: Spring::at(0.0),
            phase: 0.0,
            last_frame: None,
            last_panel_upload: None,
            pointer,
            cursor: None,
            wayland_session,
        }
    }

    pub fn cursor_available(&self) -> bool {
        self.pointer.is_some()
    }

    pub fn prepare_cursor(&mut self) -> bool {
        self.pointer = super::gnome_cursor(true);
        self.cursor_available()
    }

    pub fn hit(
        &self,
        x: f32,
        y: f32,
        shots: usize,
        activity: HudActivity,
        has_answer: bool,
    ) -> Option<PanelHit> {
        if let Some(pane) = self.pane {
            return settings_window_hit_test_for(pane, true, x, y);
        }
        let layout = self.layout?;
        floating_hit_test_with_action(
            layout.canvas_w,
            layout.bar_y,
            layout.tray,
            ViewMode::Solver,
            SettingsPane::General,
            self.menu_open,
            x,
            y,
            shots,
            FloatingBarAction::for_activity(shots, activity, has_answer),
        )
        .map(|hit| {
            if hit == PanelHit::MenuHoverNotch {
                PanelHit::Hide
            } else {
                hit
            }
        })
    }

    pub fn wake_after(
        &self,
        now: Instant,
        activity: HudActivity,
        preview: bool,
    ) -> Option<Duration> {
        let deadline = self
            .toast
            .as_ref()
            .map(|(_, _, until)| *until)
            .into_iter()
            .chain(self.copied_until)
            .min();
        let cue_animating = self.cursor.as_ref().is_some_and(|cursor| cursor.visible);
        let animating = self.pane.is_none()
            && (cue_animating
                || (!preview
                    && (activity.is_inferring() || !self.tray.settled() || !self.menu.settled())));
        if animating {
            let next_frame = self.last_frame.unwrap_or(now) + FRAME_INTERVAL;
            Some(next_frame.saturating_duration_since(now))
        } else {
            deadline.map(|until| until.saturating_duration_since(now))
        }
    }

    pub fn tick(&mut self, now: Instant) -> bool {
        let mut changed = false;
        if self
            .toast
            .as_ref()
            .is_some_and(|(_, _, until)| now >= *until)
        {
            self.toast = None;
            changed = true;
        }
        if self.copied_until.is_some_and(|until| now >= until) {
            self.copied_until = None;
            changed = true;
        }
        changed
    }

    pub fn hide(&mut self) -> Result<()> {
        self.last_frame = None;
        self.layout = None;
        self.last_panel_upload = None;
        self.tray.jump(0.0);
        self.menu.jump(0.0);
        self.hide_cursor()
    }

    pub fn hide_cursor(&mut self) -> Result<()> {
        if let Some(cursor) = &mut self.cursor {
            cursor.hide()?;
        }
        Ok(())
    }

    pub fn draw_centered(
        &mut self,
        overlay: &mut XwaylandOverlay,
        frame: &RgbaImage,
    ) -> Result<()> {
        self.layout = None;
        self.last_panel_upload = None;
        let x = self.screen.0.saturating_sub(frame.width()) as i32 / 2;
        let y = self.screen.1.saturating_sub(frame.height()) as i32 / 2;
        overlay.show_premultiplied_at(
            frame,
            x,
            y,
            &[Rect {
                x: 0,
                y: 0,
                width: frame.width(),
                height: frame.height(),
            }],
        )
    }

    pub fn step_preview_cursor(&mut self, activity: HudActivity, now: Instant, uploaded: bool) {
        let dt = self.advance_frame(activity, now);
        self.update_cursor(activity, dt, uploaded);
    }

    fn advance_frame(&mut self, activity: HudActivity, now: Instant) -> f32 {
        let dt = self.last_frame.replace(now).map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        if activity.is_inferring() {
            self.phase = (self.phase + dt * 2.7) % (std::f32::consts::TAU * 16.0);
        }
        dt
    }

    pub fn draw(
        &mut self,
        overlay: &mut XwaylandOverlay,
        renderer: &mut PanelRenderer,
        mut spec: PanelRenderFrame<'_>,
        has_answer: bool,
        scene_changed: bool,
        now: Instant,
    ) -> Result<()> {
        let activity = spec.activity;
        let dt = self.advance_frame(activity, now);
        let processing = activity.is_inferring();
        if !scene_changed
            && !processing
            && self.layout.is_some()
            && self.tray.settled()
            && self.menu.settled()
        {
            self.update_cursor(activity, dt, false);
            return Ok(());
        }
        self.menu
            .step_to(if self.menu_open { 1.0 } else { 0.0 }, WATER_FADE, dt);
        let show_menu = self.menu_open || self.menu.x > 0.01;
        let shots = spec.shots.shots().len();
        let toast = self.toast.as_ref();
        let toast_error = toast.filter(|(_, kind, _)| *kind == HudActivity::Error);
        let badge = if processing || has_answer || show_menu {
            toast_error
        } else {
            toast
        };
        let badge_text = badge.map(|(text, _, _)| text.as_str()).or_else(|| {
            processing.then_some(
                if spec.text.is_empty() || spec.text == "Waiting for inference…" {
                    "Analyzing"
                } else {
                    "Streaming solution"
                },
            )
        });
        let bar_y = if shots > 0 {
            finalsight_core::FLOAT_SHOTS_ROW_H
        } else {
            0
        };
        let top_y = (BAR_TOP - bar_y).max(0);
        let max_height = self
            .screen
            .1
            .saturating_sub(top_y as u32 + 12)
            .clamp(320, 1200);
        let mut layout = renderer.measure_floating_layout(
            spec.text,
            shots,
            processing,
            has_answer,
            activity == HudActivity::Error,
            badge_text.is_some(),
            ViewMode::Solver,
            show_menu,
            max_height,
        );
        if let Some(tray) = &mut layout.tray {
            let target = tray.h as f32;
            if self.tray.x < 1.0 {
                self.tray.jump(52.0_f32.min(target));
            }
            self.tray.step_to(target, WATER_MORPH, dt);
            let min_height = if show_menu {
                FLOAT_MENU_MIN_TRAY_H as i32
            } else {
                64
            };
            tray.h = (self.tray.x.round() as i32).clamp(min_height, max_height as i32);
            tray.dock_y = tray.by + tray.h - 44;
            tray.footer_y = tray.by + tray.h - 32;
            layout.canvas_h = (layout.bar_y + FLOAT_BAR_H + FLOAT_BAR_GAP + tray.h) as u32;
        } else {
            self.tray.jump(0.0);
        }
        if processing
            && !scene_changed
            && self.menu.settled()
            && self
                .last_panel_upload
                .is_some_and(|last| now.saturating_duration_since(last) < STREAM_PAINT_INTERVAL)
        {
            self.update_cursor(activity, dt, false);
            return Ok(());
        }
        spec.phase = self.phase;
        spec.menu_open = show_menu;
        spec.menu_reveal = self.menu.x;
        spec.copied_flash = self.copied_until.is_some();
        spec.toast_activity = badge.map(|(_, activity, _)| *activity);
        let frame =
            renderer.render_floating_premultiplied(&spec, layout, has_answer, badge_text)?;
        let right = self.screen.0.saturating_sub(layout.canvas_w + 8) as i32;
        let x = ((self.screen.0 as i32 - FLOAT_BAR_COMPACT_W) / 2).clamp(8, right.max(8));
        let y = (BAR_TOP - layout.bar_y).max(0);
        let mut regions = vec![floating_bar_rect_for(
            layout.canvas_w,
            layout.bar_y,
            FloatingBarAction::for_activity(shots, activity, has_answer).visible(),
        )];
        for slot in 0..shots.min(5) as i32 {
            regions.push(Rect {
                x: slot * (FLOAT_SHOT_W as i32 + FLOAT_SHOT_GAP),
                y: 0,
                width: FLOAT_SHOT_W,
                height: FLOAT_SHOT_H,
            });
        }
        if let Some(tray) = layout.tray {
            regions.push(Rect {
                x: tray.bx,
                y: tray.by,
                width: tray.w as u32,
                height: tray.h as u32,
            });
        }
        if spec.footer.click_through {
            regions.clear();
        }
        overlay.show_premultiplied_at(&frame, x, y, &regions)?;
        self.layout = Some(layout);
        self.last_panel_upload = Some(now);
        self.update_cursor(activity, dt, true);
        Ok(())
    }

    fn update_cursor(&mut self, activity: HudActivity, dt: f32, raise: bool) {
        if raise {
            if let Some(cursor) = &mut self.cursor {
                cursor.last_paint = None;
            }
        }
        let error_label = self
            .toast
            .as_ref()
            .filter(|(_, kind, _)| *kind == HudActivity::Error)
            .map(|(label, _, _)| label.clone());
        if let Err(error) = self.draw_cursor(activity, error_label.as_deref(), dt) {
            eprintln!("finalsight: Could not display the cursor cue. {error}");
            self.cursor = None;
            self.cursor_enabled = false;
        }
    }

    fn draw_cursor(
        &mut self,
        activity: HudActivity,
        error_label: Option<&str>,
        dt: f32,
    ) -> Result<()> {
        let active = self.cursor_enabled;
        if !active && !self.cursor.as_ref().is_some_and(|cursor| cursor.visible) {
            return Ok(());
        }
        let Some(position) = self
            .pointer
            .as_ref()
            .and_then(|pointer| pointer.position(self.screen))
        else {
            return self.hide_cursor();
        };
        let cursor = match &mut self.cursor {
            Some(cursor) => cursor,
            slot => slot.insert(CursorCue::new(self.wayland_session)?),
        };
        cursor.draw(position, active, activity, error_label, self.phase, dt)
    }
}

struct CursorCue {
    window: XwaylandOverlay,
    renderer: CursorCueRenderer,
    x: Spring,
    y: Spring,
    emerge: Spring,
    alpha: Spring,
    error_expand: Spring,
    error_tint: Spring,
    visible: bool,
    last_paint: Option<(CursorCueStyle, Option<String>)>,
}

impl CursorCue {
    fn new(wayland_session: bool) -> Result<Self> {
        Ok(Self {
            window: XwaylandOverlay::connect_with("finalsight-cursor", wayland_session)?,
            renderer: CursorCueRenderer::new()?,
            x: Spring::at(0.0),
            y: Spring::at(0.0),
            emerge: Spring::at(0.0),
            alpha: Spring::at(0.0),
            error_expand: Spring::at(0.0),
            error_tint: Spring::at(0.0),
            visible: false,
            last_paint: None,
        })
    }

    fn hide(&mut self) -> Result<()> {
        self.visible = false;
        self.last_paint = None;
        self.emerge.jump(0.0);
        self.alpha.jump(0.0);
        self.error_expand.jump(0.0);
        self.error_tint.jump(0.0);
        self.window.hide()
    }

    fn draw(
        &mut self,
        (x, y): (f32, f32),
        active: bool,
        activity: HudActivity,
        error_label: Option<&str>,
        phase: f32,
        dt: f32,
    ) -> Result<()> {
        if !self.visible && active {
            self.x.jump(x + 10.0);
            self.y.jump(y + 10.0);
            self.emerge.jump(0.05);
            self.alpha.jump(1.0);
            self.visible = true;
        }
        let target = if active { 1.0 } else { 0.0 };
        let error = if active && error_label.is_some() {
            1.0
        } else {
            0.0
        };
        self.emerge.step_to(target, WATER_MORPH, dt);
        self.alpha.step_to(target, WATER_FADE, dt);
        self.error_expand.step_to(error, WATER_MORPH, dt);
        self.error_tint.step_to(error, WATER_FADE, dt);
        if !active && self.alpha.x <= 0.02 {
            return self.hide();
        }
        self.x
            .step_to(x + 10.0 + 4.0 * self.emerge.x, WATER_TRAIL, dt);
        self.y
            .step_to(y + 10.0 + 4.0 * self.emerge.x, WATER_TRAIL, dt);
        let quantize = |x: f32| (x.clamp(0.0, 1.0) * 64.0).round() / 64.0;
        let style = CursorCueStyle {
            activity,
            phase: if activity.is_inferring() { phase } else { 0.0 },
            emerge: quantize(self.emerge.x),
            error_expand: quantize(self.error_expand.x),
            error_tint: quantize(self.error_tint.x),
            opacity: quantize(self.alpha.x),
            cursor_scale: 1.0,
        };
        let x = self.x.x.round() as i32;
        let y = self.y.x.round() as i32;
        if self
            .last_paint
            .as_ref()
            .is_some_and(|(paint, label)| *paint == style && label.as_deref() == error_label)
        {
            return self.window.move_visible_to(x, y);
        }
        let frame = self
            .renderer
            .render_premultiplied_styled(error_label, style)?;
        self.window.show_premultiplied_at(&frame, x, y, &[])?;
        self.last_paint = Some((style, error_label.map(str::to_owned)));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wayland::{Action, DesktopOverlay, Event, Session};
    use finalsight_core::{encode_shot, Config, InferenceEvent};
    use finalsight_overlay_layer_shell::calloop::channel;
    use std::path::PathBuf;
    use std::sync::mpsc;

    #[test]
    #[ignore = "requires a GNOME Wayland desktop with XWayland"]
    fn gnome_floating_bar_grows_and_routes_preview_settings_and_cancel() {
        let overlay = DesktopOverlay::Gnome(Box::new(XwaylandOverlay::connect().unwrap()));
        let mut config = Config::default();
        config.mock = true;
        config.cursor_cue = false;
        let (tx_capture, rx_capture) = mpsc::sync_channel(1);
        let (tx_event, _rx_event) = channel::channel();
        let mut session = Session::new(
            config,
            PathBuf::new(),
            PathBuf::new(),
            overlay,
            None,
            tx_capture,
            tx_event,
        )
        .unwrap();
        let now = Instant::now();
        session.action(Action::ToggleVisibility).unwrap();
        session.draw(now).unwrap();
        assert!(session.wake_after(now).is_none());
        assert_eq!(
            session.floating.as_ref().unwrap().layout.unwrap().canvas_h,
            FLOAT_BAR_H as u32
        );
        session.click(25.0, 20.0).unwrap();
        let crate::wayland::CaptureRequest::ChooseSource {
            capture_after: Some(revision),
        } = rx_capture.try_recv().unwrap()
        else {
            panic!("first capture did not request permission");
        };
        session
            .handle(Event::CaptureSource(Some(revision), Ok(false)))
            .unwrap();
        assert!(matches!(
            rx_capture.try_recv(),
            Ok(crate::wayland::CaptureRequest::Grab(revision_after)) if revision_after == revision
        ));
        let shot = RgbaImage::from_raw(24, 16, [180, 60, 150, 255].repeat(24 * 16)).unwrap();
        session
            .handle(Event::Capture(revision, encode_shot(shot)))
            .unwrap();
        let now = now + FRAME_INTERVAL;
        session.draw(now).unwrap();
        session.click(8.0, 8.0).unwrap();
        assert_eq!(session.preview_index, Some(0));
        session.draw(now).unwrap();
        session.action(Action::ToggleVisibility).unwrap();
        assert!(session.preview_index.is_none());
        assert!(session.wake_after(now).is_none());
        session.action(Action::ToggleVisibility).unwrap();
        session.draw(now).unwrap();
        let layout = session.floating.as_ref().unwrap().layout.unwrap();
        let settings =
            finalsight_core::floating_bar_buttons_for(layout.canvas_w, layout.bar_y, true)
                .into_iter()
                .find(|(hit, _)| *hit == PanelHit::OpenSettings)
                .unwrap()
                .1;
        session
            .click((settings.x + 2) as f32, (settings.y + 2) as f32)
            .unwrap();
        assert_eq!(
            session.floating.as_ref().unwrap().pane,
            Some(SettingsPane::General)
        );
        session.draw(now).unwrap();
        session.click(300.0, 124.0).unwrap();
        assert!(matches!(
            rx_capture.try_recv(),
            Ok(crate::wayland::CaptureRequest::ChooseSource {
                capture_after: None
            })
        ));
        session
            .handle(Event::CaptureSource(
                None,
                Err(finalsight_core::Error::new("Cancelled")),
            ))
            .unwrap();
        session.draw(now).unwrap();
        session.click(40.0, 102.0).unwrap();
        assert_eq!(
            session.floating.as_ref().unwrap().pane,
            Some(SettingsPane::Appearance)
        );
        session.click(785.0, 34.0).unwrap();
        session.draw(now).unwrap();
        let bar_y = session.floating.as_ref().unwrap().layout.unwrap().bar_y;
        session.click(460.0, (bar_y + 18) as f32).unwrap();
        assert_eq!(session.activity, HudActivity::Inferring);
        session.draw(now + FRAME_INTERVAL).unwrap();
        let first = session.floating.as_ref().unwrap().layout.unwrap();
        session
            .draw(now + FRAME_INTERVAL + STREAM_PAINT_INTERVAL)
            .unwrap();
        let grown = session.floating.as_ref().unwrap().layout.unwrap();
        assert!(grown.canvas_h > first.canvas_h);
        session.click(460.0, (grown.bar_y + 18) as f32).unwrap();
        assert_eq!(session.activity, HudActivity::Idle);
        session
            .handle(Event::Inference(
                session.revision.wrapping_sub(1),
                InferenceEvent::Delta("stale".into()),
            ))
            .unwrap();
        assert!(session.answer.is_empty());
        session.action(Action::ToggleVisibility).unwrap();
        assert!(session.wake_after(now).is_none());
    }
}
