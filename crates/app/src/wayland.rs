mod control;
mod floating;

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};

use lens_capture_wayland::{PortalCapture, WaylandCapture};
use lens_core::{
    encode_shot, hit_test_in, last_code_block, preview_hit_test, thumbnail_hit_in, AppendShot,
    Capture, Config, Error, FooterStatus, HudActivity, Inference, InferenceEvent, MonitorId,
    Overlay, PanelBox, PanelHit, PanelRenderFrame, PanelRenderer, PreviewHit, PreviewRenderer,
    Result, SettingsPane, ShotBuffer, UiSettingsSnapshot, ViewMode,
};
use lens_overlay_layer_shell::{
    calloop::{channel, generic::Generic, EventLoop, Interest, Mode, PostAction},
    PointerInput, WaylandOverlay, WaylandSource,
};
use lens_overlay_x11::{PointerInput as XPointerInput, XwaylandOverlay};

use self::{control::ControlSocket, floating::FloatingUi};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 480;

#[derive(Clone, Copy)]
enum Action {
    Capture,
    Send,
    Cancel,
    Copy,
    Preview,
    PreviewControl(PreviewHit),
    ToggleVisibility,
    ToggleClickThrough,
    DropLast,
    Reset,
    Scroll(f32),
    ReloadKey,
    Quit,
}

impl Action {
    fn parse(command: &[u8]) -> Option<Self> {
        Some(match command {
            b"capture" => Self::Capture,
            b"send" => Self::Send,
            b"cancel" => Self::Cancel,
            b"copy" => Self::Copy,
            b"preview" => Self::Preview,
            b"preview-prev" => Self::PreviewControl(PreviewHit::Prev),
            b"preview-next" => Self::PreviewControl(PreviewHit::Next),
            b"preview-delete" => Self::PreviewControl(PreviewHit::Delete),
            b"hide" => Self::ToggleVisibility,
            b"click-through" => Self::ToggleClickThrough,
            b"drop-last" => Self::DropLast,
            b"reset" => Self::Reset,
            b"scroll-up" => Self::Scroll(-112.0),
            b"scroll-down" => Self::Scroll(112.0),
            b"reload-key" => Self::ReloadKey,
            b"quit" => Self::Quit,
            _ => return None,
        })
    }
}

enum Event {
    Action(Action),
    Capture(u64, Result<Vec<u8>>),
    Inference(u64, InferenceEvent),
}

pub fn send_command(command: &OsStr) -> Result<()> {
    let command = command.as_encoded_bytes();
    if command == b"set-key" {
        return set_key_command();
    }
    if command == b"clear-key" {
        return clear_key_command();
    }
    Action::parse(command)
        .filter(|action| !matches!(action, Action::ReloadKey))
        .ok_or_else(|| {
            Error::new("Use --check, capture, send, cancel, copy, preview, preview-prev, preview-next, preview-delete, hide, click-through, drop-last, reset, scroll-up, scroll-down, set-key, clear-key or quit")
        })?;
    ControlSocket::send(command)
}

fn config_path_for_cli() -> Result<PathBuf> {
    std::env::current_exe()
        .map(|exe| exe.with_file_name("config.json"))
        .map_err(|error| wayland_error("Find lens executable", error))
}

fn set_key_command() -> Result<()> {
    let config_path = config_path_for_cli()?;
    let mut config = Config::load(&config_path)?;
    let raw = if !io::stdin().is_terminal() {
        let mut buf = String::new();
        io::stdin()
            .take(4096)
            .read_to_string(&mut buf)
            .map_err(|error| wayland_error("Read API key from stdin", error))?;
        buf
    } else if let Some(text) = lens_overlay_x11::paste_text()
        .ok()
        .filter(|text| !text.trim().is_empty())
    {
        text
    } else {
        eprint!("Paste API key and press Enter: ");
        io::stderr().flush().ok();
        let mut line = String::new();
        io::stdin()
            .read_line(&mut line)
            .map_err(|error| wayland_error("Read API key", error))?;
        line
    };
    config.save_manual_api_key(&config_path, &raw)?;
    let _ = ControlSocket::send(b"reload-key");
    println!(
        "Saved API key to {}",
        Config::api_key_path(&config_path).display()
    );
    Ok(())
}

fn clear_key_command() -> Result<()> {
    let config_path = config_path_for_cli()?;
    let mut config = Config::load(&config_path)?;
    config.clear_manual_api_key(&config_path)?;
    let _ = ControlSocket::send(b"reload-key");
    println!("Cleared saved API key.");
    Ok(())
}

enum DesktopOverlay {
    Niri(Box<WaylandOverlay>),
    Gnome(Box<XwaylandOverlay>),
}

impl DesktopOverlay {
    fn renderer_overlay(&mut self) -> &mut dyn Overlay {
        match self {
            Self::Niri(overlay) => overlay.as_mut(),
            Self::Gnome(overlay) => overlay.as_mut(),
        }
    }

    fn copy_text(&mut self, text: String) -> Result<()> {
        match self {
            Self::Niri(overlay) => overlay.copy_text(text),
            Self::Gnome(overlay) => overlay.copy_text(text),
        }
    }
}

enum CaptureBackend {
    Grim(WaylandCapture, MonitorId),
    Portal,
}

impl CaptureBackend {
    fn open(self) -> Result<(Box<dyn Capture>, MonitorId)> {
        match self {
            Self::Grim(capture, monitor) => Ok((Box::new(capture), monitor)),
            Self::Portal => Ok((Box::new(PortalCapture::probe()?.authorize()?), MonitorId(0))),
        }
    }
}

fn is_gnome_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
            desktop
                .split(':')
                .any(|part| part.eq_ignore_ascii_case("gnome"))
        })
}

pub fn run(config: Config, check: bool) -> Result<()> {
    if is_gnome_wayland() {
        let overlay = XwaylandOverlay::connect()?;
        println!("backend: GNOME Wayland (experimental)");
        println!("overlay: nonactivating XWayland floating bar with optional click-through");
        println!("capture: GNOME ScreenCast portal + one PipeWire frame per capture");
        if check {
            return PortalCapture::probe().map(|_| ());
        }
        run_desktop(
            config,
            DesktopOverlay::Gnome(Box::new(overlay)),
            None,
            CaptureBackend::Portal,
        )
    } else {
        run_niri(config, check)
    }
}

fn run_niri(config: Config, check: bool) -> Result<()> {
    let output = focused_output()?;
    let (overlay, source) = WaylandOverlay::connect(&output)?;
    let monitor = overlay.monitor();
    let capture = if overlay.capture_supported() {
        WaylandCapture::probe(monitor, output.clone())
    } else {
        Err(Error::new(
            "The compositor does not advertise a supported output capture protocol",
        ))
    };
    println!("backend: Wayland (experimental niri)");
    println!("output: {output}");
    println!("overlay: keyboard interactivity none, layer namespace lens");
    match &capture {
        Ok(_) => println!("capture: grim to memory"),
        Err(error) => println!("capture: {error}"),
    }
    println!("capture exclusion: configure niri's screen-capture hide rule before use");
    println!("hotkeys: niri bindings to the lens control socket");
    if !overlay.clipboard_supported() {
        println!("clipboard: Wayland data control unavailable");
    }
    if check {
        return capture.map(|_| ());
    }
    run_desktop(
        config,
        DesktopOverlay::Niri(Box::new(overlay)),
        Some(source),
        CaptureBackend::Grim(capture?, monitor),
    )
}

fn run_desktop(
    config: Config,
    overlay: DesktopOverlay,
    source: Option<WaylandSource<WaylandOverlay>>,
    capture: CaptureBackend,
) -> Result<()> {
    let executable =
        std::env::current_exe().map_err(|err| wayland_error("Find lens executable", err))?;
    let (_control, socket) = ControlSocket::bind()?;
    let mut loop_ =
        EventLoop::<Session>::try_new().map_err(|err| wayland_error("Open event loop", err))?;
    let handle = loop_.handle();
    if let DesktopOverlay::Gnome(overlay) = &overlay {
        handle
            .insert_source(
                Generic::new(overlay.event_fd()?, Interest::READ, Mode::Level),
                |_, _, _| Ok(PostAction::Continue),
            )
            .map_err(|err| wayland_error("Register XWayland pointer events", err))?;
    }
    if let Some(source) = source {
        handle
            .insert_source(source, |_, queue, state| {
                let DesktopOverlay::Niri(overlay) = &mut state.overlay else {
                    return Ok(0);
                };
                queue.dispatch_pending(overlay)
            })
            .map_err(|err| wayland_error("Register Wayland event source", err))?;
    }
    handle
        .insert_source(
            Generic::new(socket, Interest::READ, Mode::Level),
            |_, socket, state| {
                let mut bytes = [0; 32];
                match socket.recv(&mut bytes) {
                    Ok(size) => {
                        if let Some(action) = Action::parse(&bytes[..size]) {
                            state.events.push_back(Event::Action(action));
                        }
                        Ok(PostAction::Continue)
                    }
                    Err(err) if err.kind() == io::ErrorKind::WouldBlock => Ok(PostAction::Continue),
                    Err(err) => Err(err),
                }
            },
        )
        .map_err(|err| wayland_error("Register lens control socket", err))?;

    let (send_event, receive_event) = channel::channel();
    handle
        .insert_source(receive_event, |event, _, state| {
            if let channel::Event::Msg(event) = event {
                state.events.push_back(event);
            }
        })
        .map_err(|err| wayland_error("Register worker events", err))?;

    let (send_capture, receive_capture) = mpsc::sync_channel(1);
    let (send_ready, receive_ready) = mpsc::sync_channel(1);
    let capture_event = send_event.clone();
    let capture_worker = std::thread::Builder::new()
        .name("lens-wayland-capture".into())
        .spawn(move || {
            let (capture, monitor) = match capture.open() {
                Ok(capture) => capture,
                Err(error) => {
                    let _ = send_ready.send(Err(error));
                    return;
                }
            };
            if send_ready.send(Ok(())).is_err() {
                return;
            }
            while let Ok(revision) = receive_capture.recv() {
                let jpeg = capture.grab(monitor, None).and_then(encode_shot);
                if capture_event.send(Event::Capture(revision, jpeg)).is_err() {
                    break;
                }
            }
        })
        .map_err(|err| wayland_error("Start Wayland capture worker", err))?;

    if matches!(overlay, DesktopOverlay::Gnome(_)) {
        println!("Choose the browser window or monitor in the GNOME share dialog before entering fullscreen.");
    }
    receive_ready
        .recv()
        .map_err(|err| wayland_error("Wait for capture permissions", err))??;

    let session = Session::new(
        config,
        executable.with_file_name("config.json"),
        executable.with_file_name("system_prompt.txt"),
        overlay,
        send_capture,
        send_event,
    );
    let result = session.and_then(|mut session| drive(&mut loop_, &mut session));
    drop(loop_);
    capture_worker
        .join()
        .map_err(|_| Error::new("The Wayland capture worker stopped unexpectedly"))?;
    result
}

fn drive(loop_: &mut EventLoop<Session>, session: &mut Session) -> Result<()> {
    while !session.quit {
        while let Some(event) = session.events.pop_front() {
            session.handle(event)?;
            if session.quit {
                break;
            }
        }
        if session.quit {
            break;
        }
        let inputs = match &mut session.overlay {
            DesktopOverlay::Niri(overlay) => {
                if overlay.closed() {
                    return Err(Error::new("The Wayland overlay output closed"));
                }
                overlay.take_input()
            }
            DesktopOverlay::Gnome(overlay) => overlay
                .take_input()?
                .into_iter()
                .map(|input| match input {
                    XPointerInput::Click(x, y) => PointerInput::Click(x, y),
                    XPointerInput::Hover(position) => PointerInput::Hover(position),
                    XPointerInput::Scroll(delta) => PointerInput::Scroll(delta),
                })
                .collect(),
        };
        for input in inputs {
            match input {
                PointerInput::Click(x, y) => session.click(x, y)?,
                PointerInput::Hover(position) => session.hover(position),
                PointerInput::Scroll(delta) => session.action(Action::Scroll(delta))?,
            }
            if session.quit {
                break;
            }
        }
        if session.quit {
            break;
        }
        let now = Instant::now();
        let animation_due = session.wake_after(now).is_some_and(|wait| wait.is_zero());
        if let Some(ui) = &mut session.floating {
            session.dirty |= ui.tick(now);
        }
        let redraw = session.visible && (std::mem::take(&mut session.dirty) || animation_due);
        if redraw {
            session.draw(now)?;
        }
        if let DesktopOverlay::Niri(overlay) = &mut session.overlay {
            overlay.present()?;
        }
        // An X11 reply can buffer pointer events while uploading. Drain them on the next pass.
        let wait = if redraw && session.floating.is_some() {
            Some(Duration::ZERO)
        } else {
            session.wake_after(Instant::now())
        };
        loop_
            .dispatch(wait, session)
            .map_err(|err| wayland_error("Wait for Wayland events", err))?;
    }
    Ok(())
}

struct Session {
    overlay: DesktopOverlay,
    floating: Option<FloatingUi>,
    renderer: PanelRenderer,
    preview: PreviewRenderer,
    preview_index: Option<usize>,
    hover: Option<(f32, f32)>,
    config: Config,
    config_path: PathBuf,
    prompt_path: PathBuf,
    settings: UiSettingsSnapshot,
    shots: ShotBuffer,
    inference: Result<Inference>,
    send_event: channel::Sender<Event>,
    send_capture: SyncSender<u64>,
    events: VecDeque<Event>,
    capture_pending: bool,
    capture_revision: u64,
    revision: u64,
    answer: String,
    notice: String,
    activity: HudActivity,
    finished: Option<(Duration, Option<u64>)>,
    visible: bool,
    click_through: bool,
    dirty: bool,
    quit: bool,
}

impl Session {
    fn new(
        config: Config,
        config_path: PathBuf,
        prompt_path: PathBuf,
        overlay: DesktopOverlay,
        send_capture: SyncSender<u64>,
        send_event: channel::Sender<Event>,
    ) -> Result<Self> {
        let mut renderer = PanelRenderer::new(config.font_size, config.opacity)?;
        renderer.set_viewport(WIDTH, HEIGHT, true);
        let shots = ShotBuffer::new(config.max_shots)?;
        let inference = Inference::new(&config, prompt_path.clone());
        let floating = match &overlay {
            DesktopOverlay::Gnome(overlay) => Some(FloatingUi::new(overlay.screen_size()?)),
            DesktopOverlay::Niri(_) => None,
        };
        let settings = UiSettingsSnapshot {
            model: if config.mock {
                "Mock".into()
            } else {
                config.model.clone()
            },
            endpoint_host: String::new(),
            api_key_status: config.api_key_status().into(),
            has_manual_api_key: config.has_manual_api_key(),
            capture_window_bounds: false,
            max_shots: config.max_shots,
            mock: config.mock,
            font_size: config.font_size,
            opacity: config.opacity,
            log_to_disk: false,
            cursor_cue_enabled: floating.is_some(),
            hover_notch_enabled: false,
            capture_capability: if floating.is_some() {
                "GNOME ScreenCast"
            } else {
                "grim"
            }
            .into(),
            gnome_portal: floating.is_some(),
            hotkeys: config.hotkeys.clone(),
        };
        Ok(Self {
            overlay,
            floating,
            renderer,
            preview: PreviewRenderer::new()?,
            preview_index: None,
            hover: None,
            config,
            config_path,
            prompt_path,
            settings,
            shots,
            inference,
            send_event,
            send_capture,
            events: VecDeque::new(),
            capture_pending: false,
            capture_revision: 0,
            revision: 0,
            answer: String::new(),
            notice: "Capture a screenshot to begin.".into(),
            activity: HudActivity::Idle,
            finished: None,
            visible: false,
            click_through: false,
            dirty: false,
            quit: false,
        })
    }

    fn wake_after(&self, now: Instant) -> Option<Duration> {
        self.floating
            .as_ref()
            .filter(|_| self.visible)
            .and_then(|ui| ui.wake_after(now, self.activity, self.preview_index.is_some()))
    }

    fn preview_size(&self) -> (u32, u32) {
        self.floating
            .as_ref()
            .map_or((WIDTH, HEIGHT), |ui| ui.screen)
    }

    fn has_answer(&self) -> bool {
        !self.answer.is_empty() || self.activity == HudActivity::Error
    }

    fn draw(&mut self, now: Instant) -> Result<()> {
        let has_answer = self.has_answer();
        let activity = if self.capture_pending {
            HudActivity::Capturing
        } else {
            self.activity
        };
        if let (DesktopOverlay::Gnome(overlay), Some(ui)) = (&mut self.overlay, &mut self.floating)
        {
            if let Some(pane) = ui.pane {
                let saved = ui
                    .toast
                    .as_ref()
                    .is_some_and(|(_, activity, _)| *activity == HudActivity::Done);
                let frame = self.renderer.render_settings_window_premultiplied(
                    pane,
                    &self.settings,
                    self.hover,
                    saved,
                )?;
                return ui.draw_centered(overlay, &frame, self.click_through);
            }
            if let Some(index) = self.preview_index {
                let (width, height) = ui.screen;
                let frame = self.preview.render_premultiplied(
                    width,
                    height,
                    &self.shots,
                    index,
                    self.hover,
                )?;
                return ui.draw_centered(overlay, &frame, self.click_through);
            }
            let footer = FooterStatus {
                shot_count: self.shots.shots().len(),
                max_shots: self.shots.capacity(),
                model: self.settings.model.clone(),
                finished: self.finished,
                click_through: self.click_through,
                has_code: last_code_block(&self.answer).is_some_and(|code| !code.trim().is_empty()),
            };
            return ui.draw(
                overlay,
                &mut self.renderer,
                PanelRenderFrame {
                    text: if self.answer.is_empty() {
                        &self.notice
                    } else {
                        &self.answer
                    },
                    shots: &self.shots,
                    footer: &footer,
                    activity,
                    phase: 0.0,
                    reveal: 1.0,
                    view_mode: ViewMode::Solver,
                    settings_pane: SettingsPane::General,
                    settings: &self.settings,
                    menu_open: false,
                    menu_reveal: 0.0,
                    hover: self.hover,
                    saved_flash: false,
                    copied_flash: false,
                    toast_activity: None,
                },
                has_answer,
                now,
            );
        }
        let frame = if let Some(index) = self.preview_index {
            self.preview
                .render(WIDTH, HEIGHT, &self.shots, index, self.hover)?
        } else {
            let footer = FooterStatus {
                shot_count: self.shots.shots().len(),
                max_shots: self.shots.capacity(),
                model: self.settings.model.clone(),
                finished: self.finished,
                click_through: self.click_through,
                has_code: last_code_block(&self.answer).is_some(),
            };
            let text = if self.notice.is_empty() {
                &self.answer
            } else {
                &self.notice
            };
            self.renderer.render_solver_frame(&PanelRenderFrame {
                text,
                shots: &self.shots,
                footer: &footer,
                activity,
                phase: 0.0,
                reveal: 1.0,
                view_mode: ViewMode::Solver,
                settings_pane: SettingsPane::General,
                settings: &self.settings,
                menu_open: false,
                menu_reveal: 0.0,
                hover: self.hover,
                saved_flash: false,
                copied_flash: false,
                toast_activity: None,
            })?
        };
        self.overlay.renderer_overlay().show(&frame)
    }

    fn handle(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Action(action) => return self.action(action),
            Event::Capture(revision, jpeg) => {
                self.capture_pending = false;
                if revision == self.capture_revision {
                    match jpeg {
                        Ok(jpeg) => match self.shots.append(jpeg, Instant::now()) {
                            AppendShot::Added => {
                                self.invalidate_answer();
                                self.notice =
                                    "Screenshot ready. Select Send to generate an answer.".into();
                                self.toast("Screenshot ready", HudActivity::Idle);
                            }
                            AppendShot::Duplicate => {
                                if self.answer.is_empty() && !self.activity.is_processing() {
                                    self.notice = "Screenshot already captured.".into();
                                    self.toast("Already captured", HudActivity::Idle);
                                }
                            }
                        },
                        Err(error) => self.set_error(error),
                    }
                }
            }
            Event::Inference(revision, event) if revision == self.revision => match event {
                InferenceEvent::Delta(text) => {
                    self.answer.push_str(&text);
                    self.notice.clear();
                    self.activity = HudActivity::Inferring;
                }
                InferenceEvent::Finished { tokens, elapsed } => {
                    self.finished = Some((elapsed, tokens));
                    self.activity = HudActivity::Done;
                }
                InferenceEvent::Failed(error) => self.set_error(error),
            },
            Event::Inference(..) => return Ok(()),
        }
        self.dirty = true;
        Ok(())
    }

    fn action(&mut self, action: Action) -> Result<()> {
        match action {
            Action::Capture => {
                if self.floating.is_some() && self.activity.is_inferring() {
                    self.toast("Cancel inference first", HudActivity::Error);
                    self.dirty = true;
                    return Ok(());
                }
                self.visible = true;
                self.open_solver();
                if !self.capture_pending {
                    match self.send_capture.try_send(self.capture_revision) {
                        Ok(()) => {
                            self.capture_pending = true;
                            self.toast("Capturing", HudActivity::Capturing);
                        }
                        Err(_) => {
                            self.set_error(Error::new("The Wayland capture worker is unavailable"))
                        }
                    }
                }
            }
            Action::Send => {
                if self.floating.is_some() && self.activity.is_inferring() {
                    return Ok(());
                }
                self.visible = true;
                self.open_solver();
                if self.capture_pending {
                    self.notice = "Wait for capture to finish, then send.".into();
                } else if let Some(shots) = self.shots.force_send() {
                    self.invalidate_answer();
                    let revision = self.revision;
                    let send = self.send_event.clone();
                    let start = self
                        .inference
                        .as_ref()
                        .map_err(|error| Error::new(error.to_string()))
                        .and_then(|inference| {
                            inference.start(shots, move |event| {
                                let _ = send.send(Event::Inference(revision, event));
                            })
                        });
                    match start {
                        Ok(()) => {
                            self.activity = HudActivity::Inferring;
                            self.notice = "Waiting for inference…".into();
                        }
                        Err(error) => self.set_error(error),
                    }
                } else {
                    self.set_error(Error::new("Capture a screenshot before sending"));
                }
            }
            Action::Cancel => {
                if self.activity.is_inferring() {
                    self.invalidate_answer();
                    self.notice = "Inference cancelled.".into();
                    self.toast("Inference cancelled", HudActivity::Idle);
                }
            }
            Action::Copy => {
                if let Some(code) =
                    last_code_block(&self.answer).filter(|code| !code.trim().is_empty())
                {
                    match self.overlay.copy_text(code.to_owned()) {
                        Ok(()) => {
                            if let Some(ui) = &mut self.floating {
                                ui.copied_until = Some(Instant::now() + Duration::from_secs(2));
                            } else if !self.activity.is_processing() {
                                self.notice.clear();
                                self.activity = HudActivity::Copied;
                            }
                        }
                        Err(error) => self.set_error(error),
                    }
                } else if self.answer.is_empty() && !self.activity.is_processing() {
                    self.notice = "No complete code block to copy.".into();
                }
            }
            Action::Preview => {
                if self.preview_index.is_some() {
                    self.open_solver();
                } else if self.shots.shots().len() > 0 {
                    self.open_solver();
                    self.visible = true;
                    self.preview_index = Some(self.shots.shots().len() - 1);
                }
            }
            Action::PreviewControl(hit) => return self.preview_action(hit),
            Action::ToggleVisibility => {
                self.visible = !self.visible;
                if !self.visible {
                    self.hover = None;
                    if let Some(ui) = &mut self.floating {
                        ui.hide()?;
                    }
                    self.overlay.renderer_overlay().hide()?;
                } else if let (DesktopOverlay::Gnome(overlay), Some(ui)) =
                    (&self.overlay, &mut self.floating)
                {
                    ui.screen = overlay.screen_size()?;
                }
            }
            Action::ToggleClickThrough => {
                self.click_through = !self.click_through;
                self.hover = None;
                if self.floating.is_none() {
                    self.overlay
                        .renderer_overlay()
                        .set_click_through(self.click_through)?;
                }
            }
            Action::DropLast => {
                if self.shots.drop_last(Instant::now()) {
                    self.after_edit();
                }
            }
            Action::Reset => {
                self.shots.clear();
                self.capture_revision = self.capture_revision.wrapping_add(1);
                self.after_edit();
            }
            Action::Scroll(delta)
                if self.preview_index.is_none()
                    && self.visible
                    && self.floating.as_ref().map_or(true, |ui| ui.pane.is_none()) =>
            {
                self.dirty |= self.renderer.scroll(delta);
                return Ok(());
            }
            Action::Scroll(_) => return Ok(()),
            Action::ReloadKey => {
                self.reload_key();
            }
            Action::Quit => {
                self.overlay.renderer_overlay().hide()?;
                self.quit = true;
            }
        }
        self.dirty = true;
        Ok(())
    }

    fn hover(&mut self, position: Option<(f32, f32)>) {
        if self.click_through || !self.visible {
            return;
        }
        let count = self.shots.shots().len();
        self.dirty |= if self.preview_index.is_some() {
            let (width, height) = self.preview_size();
            let hit = |position: Option<(f32, f32)>| {
                position.and_then(|(x, y)| preview_hit_test(width, height, count, x, y))
            };
            hit(position) != hit(self.hover)
        } else {
            let hit =
                |position: Option<(f32, f32)>| position.and_then(|(x, y)| self.hit(x, y, count));
            hit(position) != hit(self.hover)
        };
        self.hover = position;
    }

    fn click(&mut self, x: f32, y: f32) -> Result<()> {
        if self.click_through || !self.visible {
            return Ok(());
        }
        let count = self.shots.shots().len();
        if self.preview_index.is_some() {
            let (width, height) = self.preview_size();
            return self.preview_action(
                preview_hit_test(width, height, count, x, y).unwrap_or(PreviewHit::Close),
            );
        } else {
            match self.hit(x, y, count) {
                Some(PanelHit::CaptureShot) => return self.action(Action::Capture),
                Some(PanelHit::SendNow) => return self.action(Action::Send),
                Some(PanelHit::CancelInference) => return self.action(Action::Cancel),
                Some(PanelHit::Copy) => return self.action(Action::Copy),
                Some(PanelHit::Collapse | PanelHit::Hide) => {
                    return self.action(Action::ToggleVisibility)
                }
                Some(PanelHit::NewSession) => return self.action(Action::Reset),
                Some(PanelHit::ToggleClickThrough) => {
                    return self.action(Action::ToggleClickThrough)
                }
                Some(PanelHit::PreviewShot(index)) => self.preview_index = Some(index),
                Some(PanelHit::DeleteShot(index)) => {
                    if self.shots.remove_at(index, Instant::now()) {
                        self.after_edit();
                    }
                }
                Some(hit) if self.floating.is_some() => self.floating_control(hit)?,
                _ => return Ok(()),
            }
        }
        self.dirty = true;
        Ok(())
    }

    fn preview_action(&mut self, hit: PreviewHit) -> Result<()> {
        let Some(index) = self.preview_index else {
            return Ok(());
        };
        let count = self.shots.shots().len();
        match hit {
            PreviewHit::Prev => self.preview_index = Some((index + count - 1) % count),
            PreviewHit::Next => self.preview_index = Some((index + 1) % count),
            PreviewHit::Select(index) => self.preview_index = Some(index),
            PreviewHit::Delete => {
                if self.shots.remove_at(index, Instant::now()) {
                    self.after_edit();
                    if self.floating.is_some() && count > 1 {
                        self.preview_index = Some(index.min(count - 2));
                    }
                }
            }
            PreviewHit::SendAll => return self.action(Action::Send),
            PreviewHit::Close => self.open_solver(),
            PreviewHit::ImageArea => return Ok(()),
        }
        self.dirty = true;
        Ok(())
    }

    fn after_edit(&mut self) {
        self.invalidate_answer();
        self.preview_index = None;
        self.notice = if self.shots.shots().len() == 0 {
            "Capture a screenshot to begin."
        } else {
            "Select Send to generate an answer."
        }
        .into();
    }

    fn invalidate_answer(&mut self) {
        self.revision = self.revision.wrapping_add(1);
        if let Ok(inference) = &self.inference {
            inference.cancel();
        }
        self.answer.clear();
        self.finished = None;
        self.activity = HudActivity::Idle;
        if let Some(ui) = &mut self.floating {
            ui.copied_until = None;
            ui.toast = None;
        }
        self.renderer.retain_thumbnails(&self.shots);
        self.renderer.reset_scroll();
    }

    fn set_error(&mut self, error: Error) {
        if let Some(ui) = &mut self.floating {
            let message = error.to_string();
            let title = if message.contains("timed out") {
                "Timed out"
            } else if self.capture_pending
                || message.contains("capture")
                || message.contains("PipeWire")
            {
                "Capture failed"
            } else {
                "Error"
            };
            ui.toast = Some((
                title.into(),
                HudActivity::Error,
                Instant::now() + Duration::from_secs(4),
            ));
            self.answer.clear();
            ui.copied_until = None;
        }
        self.notice = error.to_string();
        self.activity = HudActivity::Error;
        self.renderer.reset_scroll();
    }

    fn open_solver(&mut self) {
        self.preview_index = None;
        self.hover = None;
        if let Some(ui) = &mut self.floating {
            ui.pane = None;
            ui.menu_open = false;
        }
    }

    fn hit(&self, x: f32, y: f32, count: usize) -> Option<PanelHit> {
        match &self.floating {
            Some(ui) => ui.hit(x, y, count, self.activity, self.has_answer()),
            None => solver_hit(x, y, count),
        }
    }

    fn toast(&mut self, title: &str, activity: HudActivity) {
        if let Some(ui) = &mut self.floating {
            ui.toast = Some((
                title.into(),
                activity,
                Instant::now() + Duration::from_millis(1400),
            ));
        }
    }

    fn floating_control(&mut self, hit: PanelHit) -> Result<()> {
        let Some(ui) = &mut self.floating else {
            return Ok(());
        };
        match hit {
            PanelHit::OpenSettings | PanelHit::MenuOpenSettings => {
                ui.menu_open = false;
                ui.pane = Some(SettingsPane::General);
                self.hover = None;
            }
            PanelHit::CloseSettings => self.open_solver(),
            PanelHit::SettingsTab(pane) => ui.pane = Some(pane),
            PanelHit::ToggleMenu => ui.menu_open = !ui.menu_open,
            PanelHit::DismissMenu => ui.menu_open = false,
            PanelHit::ToggleCursorCue | PanelHit::MenuCursorCue => {
                ui.cursor_enabled = !ui.cursor_enabled;
                self.settings.cursor_cue_enabled = ui.cursor_enabled;
            }
            PanelHit::PasteApiKey | PanelHit::ClearApiKey => {
                let result = if hit == PanelHit::PasteApiKey {
                    lens_overlay_x11::paste_text()
                        .and_then(|key| self.config.save_manual_api_key(&self.config_path, &key))
                } else {
                    self.config.clear_manual_api_key(&self.config_path)
                };
                match result {
                    Ok(()) => {
                        self.reload_key();
                        self.toast("Settings saved", HudActivity::Done);
                    }
                    Err(error) => {
                        self.open_solver();
                        self.set_error(error);
                    }
                }
            }
            PanelHit::ToggleMock
            | PanelHit::MenuMock
            | PanelHit::ShotsDec
            | PanelHit::ShotsInc
            | PanelHit::OpacityDec
            | PanelHit::OpacityInc
            | PanelHit::FontDec
            | PanelHit::FontInc => match self.update_settings(hit) {
                Ok(()) => self.toast("Settings saved", HudActivity::Done),
                Err(error) => {
                    self.open_solver();
                    self.set_error(error);
                }
            },
            PanelHit::MenuQuit => return self.action(Action::Quit),
            _ => {}
        }
        Ok(())
    }

    fn reload_key(&mut self) {
        if self.activity.is_inferring() {
            self.invalidate_answer();
        }
        self.config.reload_manual_api_key(&self.config_path);
        self.inference = Inference::new(&self.config, self.prompt_path.clone());
        self.settings.api_key_status = self.config.api_key_status().into();
        self.settings.has_manual_api_key = self.config.has_manual_api_key();
        if self.answer.is_empty() {
            self.notice = format!("API key: {}.", self.settings.api_key_status);
        }
    }

    fn update_settings(&mut self, hit: PanelHit) -> Result<()> {
        let mut stored = Config::load(&self.config_path)?;
        match hit {
            PanelHit::ToggleMock | PanelHit::MenuMock => stored.mock = !stored.mock,
            PanelHit::ShotsDec => stored.max_shots = stored.max_shots.saturating_sub(1).max(1),
            PanelHit::ShotsInc => stored.max_shots = (stored.max_shots + 1).min(10),
            PanelHit::FontDec => stored.font_size = (stored.font_size - 1.0).clamp(10.0, 24.0),
            PanelHit::FontInc => stored.font_size = (stored.font_size + 1.0).clamp(10.0, 24.0),
            PanelHit::OpacityDec => stored.opacity = (stored.opacity - 0.04).clamp(0.56, 0.96),
            PanelHit::OpacityInc => stored.opacity = (stored.opacity + 0.04).clamp(0.56, 0.96),
            _ => return Ok(()),
        }
        stored.save(&self.config_path)?;
        stored.apply_env()?;
        if self.shots.capacity() != usize::from(stored.max_shots) {
            self.shots.set_capacity(stored.max_shots)?;
            self.after_edit();
        }
        self.renderer.set_font_size(stored.font_size);
        self.renderer.set_opacity(stored.opacity);
        self.settings.max_shots = stored.max_shots;
        self.settings.font_size = stored.font_size;
        self.settings.opacity = stored.opacity;
        self.settings.mock = stored.mock;
        self.settings.model = if stored.mock {
            "Mock".into()
        } else {
            stored.model.clone()
        };
        let inference_changed = self.config.mock != stored.mock
            || self.config.model != stored.model
            || self.config.api_base_url != stored.api_base_url
            || self.config.effective_api_key() != stored.effective_api_key();
        self.config = stored;
        if inference_changed {
            self.reload_key();
        }
        Ok(())
    }
}

fn solver_hit(x: f32, y: f32, count: usize) -> Option<PanelHit> {
    let panel = PanelBox::floating(WIDTH, HEIGHT);
    thumbnail_hit_in(panel, x, y, count)
        .or_else(|| hit_test_in(panel, ViewMode::Solver, SettingsPane::General, false, x, y))
        .filter(|hit| !matches!(hit, PanelHit::ToggleMenu | PanelHit::OpenSettings))
}

fn focused_output() -> Result<String> {
    let socket = std::env::var_os("NIRI_SOCKET")
        .ok_or_else(|| Error::new("Start lens in a niri Wayland session"))?;
    let mut stream =
        UnixStream::connect(socket).map_err(|err| wayland_error("Connect to niri IPC", err))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .and_then(|_| stream.set_write_timeout(Some(Duration::from_secs(2))))
        .and_then(|_| stream.write_all(b"\"FocusedOutput\"\n"))
        .map_err(|err| wayland_error("Request niri focused output", err))?;
    let mut message = String::new();
    BufReader::new(stream.take(64 * 1024))
        .read_line(&mut message)
        .map_err(|err| wayland_error("Read niri focused output", err))?;
    let reply: serde_json::Value = serde_json::from_str(&message)
        .map_err(|err| wayland_error("Decode niri focused output", err))?;
    reply
        .pointer("/Ok/FocusedOutput/name")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| Error::new("niri has no focused output"))
}

fn wayland_error(action: &str, error: impl std::fmt::Display) -> Error {
    Error::new(format!("{action}. {error}"))
}
