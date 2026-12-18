use std::time::{Duration, Instant};

use lens_core::{
    floating_bar_rect_for, floating_bar_shows_solve, floating_hit_test_state,
    settings_window_hit_test, CursorCueRenderer, CursorCueStyle, FloatingLayout, HudActivity,
    Overlay, PanelHit, PanelRenderFrame, PanelRenderer, Rect, Result, RgbaImage, SettingsPane,
    Spring, ViewMode, FLOAT_BAR_COMPACT_W, FLOAT_BAR_GAP, FLOAT_BAR_H, FLOAT_SHOT_GAP,
    FLOAT_SHOT_H, FLOAT_SHOT_W, WATER_FADE, WATER_MORPH, WATER_TRAIL,
};
use lens_overlay_x11::XwaylandOverlay;

const FRAME_INTERVAL: Duration = Duration::from_millis(16);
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
    input_regions: Vec<Rect>,
    cursor: Option<CursorCue>,
}

impl FloatingUi {
    pub fn new(screen: (u32, u32)) -> Self {
        Self {
            pane: None,
            menu_open: false,
            cursor_enabled: true,
            copied_until: None,
            toast: None,
            screen,
            layout: None,
            tray: Spring::at(0.0),
            menu: Spring::at(0.0),
            phase: 0.0,
            last_frame: None,
            input_regions: Vec::new(),
            cursor: None,
        }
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
            return settings_window_hit_test(pane, x, y);
        }
        let layout = self.layout?;
        let processing = activity.is_inferring();
        floating_hit_test_state(
            layout.canvas_w,
            layout.bar_y,
            layout.tray,
            ViewMode::Solver,
            SettingsPane::General,
            self.menu_open,
            x,
            y,
            shots,
            floating_bar_shows_solve(
                shots,
                processing,
                has_answer,
                activity == HudActivity::Error,
            ),
            processing,
        )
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
        let animating = !preview
            && self.pane.is_none()
            && (activity.is_inferring()
                || !self.tray.settled()
                || !self.menu.settled()
                || self.cursor.as_ref().is_some_and(|cursor| cursor.visible));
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
        click_through: bool,
    ) -> Result<()> {
        self.hide_cursor()?;
        self.last_frame = None;
        self.set_regions(
            overlay,
            click_through,
            vec![Rect {
                x: 0,
                y: 0,
                width: frame.width(),
                height: frame.height(),
            }],
        )?;
        let x = self.screen.0.saturating_sub(frame.width()) as i32 / 2;
        let y = self.screen.1.saturating_sub(frame.height()) as i32 / 2;
        overlay.show_premultiplied_at(frame, x, y)
    }

    pub fn draw(
        &mut self,
        overlay: &mut XwaylandOverlay,
        renderer: &mut PanelRenderer,
        mut spec: PanelRenderFrame<'_>,
        has_answer: bool,
        now: Instant,
    ) -> Result<()> {
        let dt = self.last_frame.replace(now).map_or(0.0, |last| {
            now.saturating_duration_since(last).as_secs_f32()
        });
        let activity = spec.activity;
        let processing = activity.is_inferring();
        if processing {
            self.phase = (self.phase + dt * 2.7) % (std::f32::consts::TAU * 16.0);
        }
        self.menu
            .step_to(if self.menu_open { 1.0 } else { 0.0 }, WATER_FADE, dt);
        let show_menu = self.menu_open || self.menu.x > 0.01;
        let shots = spec.shots.shots().len();
        let badge = self
            .toast
            .as_ref()
            .map(|(text, _, _)| text.as_str())
            .or(processing.then_some("Analyzing"));
        let max_height = self
            .screen
            .1
            .saturating_sub(BAR_TOP as u32 + 12)
            .clamp(320, 1200);
        let mut layout = renderer.measure_floating_layout(
            spec.text,
            shots,
            processing,
            has_answer,
            activity == HudActivity::Error,
            badge.is_some(),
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
            tray.h = (self.tray.x.round() as i32).clamp(64, max_height as i32);
            tray.dock_y = tray.by + tray.h - 44;
            tray.footer_y = tray.by + tray.h - 32;
            layout.canvas_h = (layout.bar_y + FLOAT_BAR_H + FLOAT_BAR_GAP + tray.h) as u32;
        } else {
            self.tray.jump(0.0);
        }
        spec.phase = self.phase;
        spec.menu_open = show_menu;
        spec.menu_reveal = self.menu.x;
        spec.copied_flash = self.copied_until.is_some();
        spec.toast_activity = self.toast.as_ref().map(|(_, activity, _)| *activity);
        let frame = renderer.render_floating_premultiplied(&spec, layout, has_answer, badge)?;
        let right = self.screen.0.saturating_sub(layout.canvas_w + 8) as i32;
        let x = ((self.screen.0 as i32 - FLOAT_BAR_COMPACT_W) / 2).clamp(8, right.max(8));
        let y = (BAR_TOP - layout.bar_y).max(0);
        let error_label = self
            .toast
            .as_ref()
            .filter(|(_, kind, _)| *kind == HudActivity::Error)
            .map(|(label, _, _)| label.clone());
        let mut regions = vec![floating_bar_rect_for(
            layout.canvas_w,
            layout.bar_y,
            floating_bar_shows_solve(
                shots,
                processing,
                has_answer,
                activity == HudActivity::Error,
            ),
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
        self.set_regions(overlay, spec.footer.click_through, regions)?;
        overlay.show_premultiplied_at(&frame, x, y)?;
        self.layout = Some(layout);
        if let Err(error) = self.draw_cursor(overlay, activity, error_label.as_deref(), dt) {
            eprintln!("lens: Could not display the cursor cue. {error}");
            self.cursor = None;
            self.cursor_enabled = false;
        }
        Ok(())
    }

    fn set_regions(
        &mut self,
        overlay: &mut XwaylandOverlay,
        click_through: bool,
        mut regions: Vec<Rect>,
    ) -> Result<()> {
        if click_through {
            regions.clear();
        }
        if self.input_regions != regions {
            overlay.set_input_regions(&regions)?;
            self.input_regions = regions;
        }
        Ok(())
    }

    fn draw_cursor(
        &mut self,
        overlay: &XwaylandOverlay,
        activity: HudActivity,
        error_label: Option<&str>,
        dt: f32,
    ) -> Result<()> {
        let active = self.cursor_enabled && (activity.is_inferring() || error_label.is_some());
        if self.cursor.is_none() && active {
            self.cursor = Some(CursorCue::new()?);
        }
        if let Some(cursor) = &mut self.cursor {
            cursor.draw(overlay, active, activity, error_label, self.phase, dt)?;
        }
        Ok(())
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
}

impl CursorCue {
    fn new() -> Result<Self> {
        Ok(Self {
            window: XwaylandOverlay::connect()?,
            renderer: CursorCueRenderer::new()?,
            x: Spring::at(0.0),
            y: Spring::at(0.0),
            emerge: Spring::at(0.0),
            alpha: Spring::at(0.0),
            error_expand: Spring::at(0.0),
            error_tint: Spring::at(0.0),
            visible: false,
        })
    }

    fn hide(&mut self) -> Result<()> {
        self.visible = false;
        self.emerge.jump(0.0);
        self.alpha.jump(0.0);
        self.error_expand.jump(0.0);
        self.error_tint.jump(0.0);
        self.window.hide()
    }

    fn draw(
        &mut self,
        overlay: &XwaylandOverlay,
        active: bool,
        activity: HudActivity,
        error_label: Option<&str>,
        phase: f32,
        dt: f32,
    ) -> Result<()> {
        if !active && !self.visible {
            return Ok(());
        }
        let (x, y) = overlay.pointer_position()?;
        if !self.visible && active {
            self.x.jump(x + 2.0);
            self.y.jump(y + 2.0);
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
            .step_to(x + 2.0 + 16.0 * self.emerge.x, WATER_TRAIL, dt);
        self.y
            .step_to(y + 2.0 + 12.0 * self.emerge.x, WATER_TRAIL, dt);
        let frame = self.renderer.render_premultiplied_styled(
            error_label,
            CursorCueStyle {
                activity,
                phase,
                emerge: self.emerge.x,
                error_expand: self.error_expand.x,
                error_tint: self.error_tint.x,
                opacity: self.alpha.x,
            },
        )?;
        self.window
            .show_premultiplied_at(&frame, self.x.x.round() as i32, self.y.x.round() as i32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wayland::{Action, DesktopOverlay, Event, Session};
    use lens_core::{encode_shot, Config, InferenceEvent};
    use lens_overlay_layer_shell::calloop::channel;
    use std::path::PathBuf;
    use std::sync::mpsc;

    #[test]
    #[ignore = "requires a GNOME Wayland desktop with XWayland"]
    fn gnome_floating_bar_grows_and_routes_preview_settings_and_cancel() {
        let overlay = DesktopOverlay::Gnome(Box::new(XwaylandOverlay::connect().unwrap()));
        let mut config = Config::default();
        config.mock = true;
        let (tx_capture, rx_capture) = mpsc::sync_channel(1);
        let (tx_event, _rx_event) = channel::channel();
        let mut session = Session::new(
            config,
            PathBuf::new(),
            PathBuf::new(),
            overlay,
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
        let revision = rx_capture.try_recv().unwrap();
        let shot = RgbaImage::from_raw(24, 16, [180, 60, 150, 255].repeat(24 * 16)).unwrap();
        session
            .handle(Event::Capture(revision, encode_shot(shot)))
            .unwrap();
        let now = now + FRAME_INTERVAL;
        session.draw(now).unwrap();
        session.click(8.0, 8.0).unwrap();
        assert_eq!(session.preview_index, Some(0));
        session.draw(now).unwrap();
        session.action(Action::Preview).unwrap();
        let layout = session.floating.as_ref().unwrap().layout.unwrap();
        let settings = lens_core::floating_bar_buttons_for(layout.canvas_w, layout.bar_y, true)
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
        session.action(Action::Send).unwrap();
        session.draw(now + FRAME_INTERVAL).unwrap();
        let first = session.floating.as_ref().unwrap().layout.unwrap();
        session.draw(now + Duration::from_millis(90)).unwrap();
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
