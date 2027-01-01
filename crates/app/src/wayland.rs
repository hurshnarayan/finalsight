mod control;
mod floating;
mod shortcuts;

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, SyncSender};
use std::time::{Duration, Instant};

use finalsight_capture_wayland::{
    PortalCapture, PortalIdentity, PortalProbe, PortalShortcutEvent, PortalShortcuts,
    WaylandCapture,
};
use finalsight_core::{
    encode_shot, hit_test_in, is_ghost_opacity, last_code_block, preview_hit_test, step_opacity,
    thumbnail_hit_in, toggle_opacity, AppendShot, Capture, CaptureKind, Config, Error,
    FooterStatus, GnomeSessionKind, GnomeStealthState, HudActivity, Inference, InferenceEvent,
    MonitorId, Overlay, PanelBox, PanelHit, PanelRenderFrame, PanelRenderer, PreviewHit,
    PreviewRenderer, Result, SettingsPane, ShotBuffer, UiSettingsSnapshot, ViewMode,
    DEFAULT_FONT_SIZE, DEFAULT_OPACITY, PEEK_DURATION_SECS,
};
use finalsight_overlay_layer_shell::{
    calloop::{channel, generic::Generic, EventLoop, Interest, Mode, PostAction},
    PointerInput, WaylandOverlay, WaylandSource,
};
use finalsight_overlay_x11::{
    repair_gnome_extension, GnomePointer, GnomeStealthClient, Layer3Exclusion,
    PointerInput as XPointerInput, XwaylandOverlay,
};

use self::{control::ControlSocket, floating::FloatingUi};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 480;
const PACKAGE_COMMAND: &str = "finalsight-dev";
const CURSOR_EXTENSION: &str = "finalsight-cursor@hurshnarayan.github.io";

#[derive(Clone, Copy)]
enum Direction {
    Left,
    Down,
    Up,
    Right,
}

#[derive(Clone, Copy)]
enum Action {
    Capture,
    Send,
    Cancel,
    Copy,
    Preview,
    PreviewControl(PreviewHit),
    Navigate(Direction),
    Dismiss,
    Settings,
    Show,
    ToggleVisibility,
    ToggleClickThrough,
    ToggleOpacity,
    OpacityDec,
    OpacityInc,
    Peek,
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
            b"nav-left" => Self::Navigate(Direction::Left),
            b"nav-down" => Self::Navigate(Direction::Down),
            b"nav-up" => Self::Navigate(Direction::Up),
            b"nav-right" => Self::Navigate(Direction::Right),
            b"dismiss" => Self::Dismiss,
            b"settings" => Self::Settings,
            b"show" => Self::Show,
            b"hide" => Self::ToggleVisibility,
            b"click-through" => Self::ToggleClickThrough,
            b"opacity-toggle" => Self::ToggleOpacity,
            b"opacity-dec" => Self::OpacityDec,
            b"opacity-inc" => Self::OpacityInc,
            b"peek" => Self::Peek,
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
    CaptureSource(Option<u64>, Result<bool>),
    Shortcut(PortalShortcutEvent),
    Inference(u64, InferenceEvent),
}

enum CaptureRequest {
    Grab(u64),
    ChooseSource { capture_after: Option<u64> },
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
            Error::new("Use --check, capture, send, cancel, copy, preview, preview-prev, preview-next, preview-delete, settings, dismiss, nav-left, nav-down, nav-up, nav-right, hide, click-through, drop-last, reset, scroll-up, scroll-down, set-key, clear-key or quit")
        })?;
    ControlSocket::send(command)
}

pub fn show_running() -> bool {
    ControlSocket::send(b"show").is_ok()
}

pub fn config_path(executable: &Path) -> Result<PathBuf> {
    let path = settings_path(
        executable,
        std::env::var_os("XDG_CONFIG_HOME").as_deref(),
        std::env::var_os("HOME").as_deref(),
    )?;
    if is_packaged(executable) {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path.parent().expect("settings path has a parent"))
            .map_err(|error| wayland_error("Create the Finalsight settings directory", error))?;
    }
    Ok(path)
}

fn is_packaged(executable: &Path) -> bool {
    executable.file_name() == Some(OsStr::new(PACKAGE_COMMAND))
}

fn settings_path(
    executable: &Path,
    xdg_home: Option<&OsStr>,
    home: Option<&OsStr>,
) -> Result<PathBuf> {
    if !is_packaged(executable) {
        return Ok(executable.with_file_name("config.json"));
    }
    let base = xdg_home
        .map(Path::new)
        .filter(|path| path.is_absolute())
        .map(Path::to_owned)
        .or_else(|| {
            home.map(Path::new)
                .filter(|path| path.is_absolute())
                .map(|path| path.join(".config"))
        })
        .ok_or_else(|| {
            Error::new(
                "Set HOME or XDG_CONFIG_HOME to an absolute directory for Finalsight settings",
            )
        })?;
    Ok(base.join(PACKAGE_COMMAND).join("config.json"))
}

#[cfg(test)]
#[test]
fn packaged_settings_use_xdg_and_portable_settings_stay_beside_the_binary() {
    let package = Path::new("/usr/bin/finalsight-dev");
    let home = Some(OsStr::new("/home/finalsight"));
    assert_eq!(
        settings_path(package, Some(OsStr::new("/tmp/config")), home).unwrap(),
        Path::new("/tmp/config/finalsight-dev/config.json")
    );
    assert_eq!(
        settings_path(package, Some(OsStr::new("relative")), home).unwrap(),
        Path::new("/home/finalsight/.config/finalsight-dev/config.json")
    );
    assert!(settings_path(package, None, None).is_err());
    assert_eq!(
        settings_path(Path::new("/tmp/finalsight"), None, None).unwrap(),
        Path::new("/tmp/config.json")
    );
}

/// Load supported keys from `.env` beside `config.json` or the executable.
/// Real environment variables take priority over file values.
pub fn apply_dotenv(config_path: &Path) {
    let mut paths = vec![config_path.with_file_name(".env")];
    if let Ok(exe) = std::env::current_exe() {
        let candidate = exe.with_file_name(".env");
        if !paths.contains(&candidate) {
            paths.push(candidate);
        }
    }
    finalsight_core::apply_dotenv_files(&paths);
}

fn set_key_command() -> Result<()> {
    let config_path = crate::config_path()?;
    let mut config = Config::load(&config_path)?;
    let raw = if !io::stdin().is_terminal() {
        let mut buf = String::new();
        io::stdin()
            .take(4096)
            .read_to_string(&mut buf)
            .map_err(|error| wayland_error("Read API key from stdin", error))?;
        buf
    } else if let Some(text) = finalsight_overlay_x11::paste_text()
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
    let config_path = crate::config_path()?;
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

enum CaptureSession {
    Grim(WaylandCapture, MonitorId),
    Portal {
        probe: Result<PortalProbe>,
        capture: Option<PortalCapture>,
    },
}

impl CaptureBackend {
    fn open(self) -> CaptureSession {
        match self {
            Self::Grim(capture, monitor) => CaptureSession::Grim(capture, monitor),
            Self::Portal => CaptureSession::Portal {
                probe: PortalCapture::probe(),
                capture: None,
            },
        }
    }
}

impl CaptureSession {
    fn handle(&mut self, request: CaptureRequest) -> Event {
        match request {
            CaptureRequest::Grab(revision) => {
                let frame = match self {
                    Self::Grim(capture, monitor) => capture.grab(*monitor, None),
                    Self::Portal { capture, .. } => capture
                        .as_ref()
                        .ok_or_else(|| Error::new("Choose a GNOME capture source first"))
                        .and_then(|capture| capture.grab(MonitorId(0), None)),
                };
                Event::Capture(revision, frame.and_then(encode_shot))
            }
            CaptureRequest::ChooseSource { capture_after } => Event::CaptureSource(
                capture_after,
                match self {
                    Self::Portal { probe, capture } => probe
                        .as_ref()
                        .map_err(|error| Error::new(error.to_string()))
                        .and_then(PortalProbe::authorize)
                        .map(|replacement| {
                            let includes_overlay = replacement.includes_overlay();
                            *capture = Some(replacement);
                            includes_overlay
                        }),
                    Self::Grim(_, _) => Err(Error::new(
                        "niri capture uses the output selected at launch",
                    )),
                },
            ),
        }
    }
}

/// Active desktop compositor/session selected at runtime:
/// - `GnomeWayland` (Ubuntu/Fedora GNOME 46–50): Layer 1 + Layer 2 via extension, plus optional Layer 3.
/// - `GnomeX11`: Layer 1 auto-hide via extension only (Layers 2 & 3 disabled on X11).
/// - `Niri`: wlr-layer-shell (`namespace = "lens"`) with niri's screen-capture rule.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DesktopSession {
    GnomeWayland,
    GnomeX11,
    Niri,
}

fn detect_desktop_session() -> DesktopSession {
    let is_gnome = std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
        desktop
            .split(':')
            .any(|part| part.eq_ignore_ascii_case("gnome"))
    });
    if !is_gnome {
        return DesktopSession::Niri;
    }
    let session_type = std::env::var("XDG_SESSION_TYPE")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if session_type == "x11"
        || (std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some())
    {
        DesktopSession::GnomeX11
    } else {
        DesktopSession::GnomeWayland
    }
}

struct GnomeStealthRuntime {
    session: GnomeSessionKind,
    layer3: Layer3Exclusion,
    client: Option<GnomeStealthClient>,
    repair_hint: Option<String>,
}

impl GnomeStealthRuntime {
    fn connect(session: GnomeSessionKind, config: &Config) -> Self {
        let layer3 = Layer3Exclusion::probe(session);
        let mut runtime = Self {
            session,
            layer3,
            client: None,
            repair_hint: None,
        };
        runtime.reconnect(config);
        runtime
    }

    fn reconnect(&mut self, config: &Config) {
        self.client = GnomeStealthClient::connect(self.session);
        if let Some(client) = &self.client {
            let enable_l2 = self.session == GnomeSessionKind::Wayland;
            client.register_client("Finalsight", enable_l2);
            client.set_auto_hide(config.auto_hide_on_capture);
            client.set_layer3_active(self.layer3.is_effective());
        }
    }

    fn query(&mut self, config: &Config) -> GnomeStealthState {
        if self.client.is_none() {
            self.reconnect(config);
        }
        match &self.client {
            Some(client) => {
                let state = client.query_state(
                    config.auto_hide_on_capture,
                    self.layer3.is_effective(),
                    self.repair_hint.clone(),
                );
                if !state.extension_running {
                    self.client = None;
                }
                state
            }
            None => GnomeStealthState {
                session: self.session,
                extension_running: false,
                auto_hide_enabled: config.auto_hide_on_capture,
                layer2_active: false,
                layer3_effective: self.layer3.is_effective(),
                capture_kind: CaptureKind::None,
                hidden: false,
                peeking: false,
                repair_hint: self.repair_hint.clone(),
            },
        }
    }
}

fn gnome_cursor(cursor_enabled: bool) -> Option<GnomePointer> {
    GnomePointer::connect().or_else(|| {
        if !cursor_enabled || !std::env::current_exe().is_ok_and(|exe| is_packaged(&exe)) {
            return None;
        }
        let setting = |key| {
            let output = Command::new("/usr/bin/gsettings")
                .args(["get", "org.gnome.shell", key])
                .stderr(Stdio::null())
                .output()
                .ok()?;
            if !output.status.success() {
                return None;
            }
            String::from_utf8(output.stdout).ok()
        };
        if setting("disable-user-extensions")?.trim() != "false"
            || setting("disabled-extensions")?
                .split('\'')
                .any(|uuid| uuid == CURSOR_EXTENSION)
        {
            return None;
        }
        repair_gnome_extension(false).ok().filter(|&ok| ok)?;
        GnomePointer::connect()
    })
}

pub fn run(config: Config, check: bool, show_on_start: bool) -> Result<()> {
    match detect_desktop_session() {
        DesktopSession::GnomeWayland | DesktopSession::GnomeX11 => {
            let session_kind = if detect_desktop_session() == DesktopSession::GnomeX11 {
                GnomeSessionKind::X11
            } else {
                GnomeSessionKind::Wayland
            };
            let wayland_session = session_kind == GnomeSessionKind::Wayland;
            let mut stealth = GnomeStealthRuntime::connect(session_kind, &config);
            let overlay = XwaylandOverlay::connect_with("finalsight-overlay", wayland_session)?;
            let state = stealth.query(&config);

            println!("backend: {} (experimental)", session_kind.title());
            println!(
                "overlay: nonactivating X11/XWayland floating bar with optional click-through"
            );
            println!("capture: GNOME ScreenCast portal + one PipeWire frame per capture");
            for line in state.check_lines() {
                println!("{line}");
            }
            if check {
                if GnomePointer::connect().is_some() {
                    println!("cursor cue: GNOME Shell pointer tracking available");
                } else {
                    println!("cursor cue: Finalsight Cursor & Stealth extension inactive");
                }
                match PortalShortcuts::probe() {
                    Ok(()) => println!("hotkeys: GNOME GlobalShortcuts portal"),
                    Err(error) => println!("hotkeys: use GNOME custom shortcuts ({error})"),
                }
                return PortalCapture::probe().map(|_| ());
            }
            run_desktop(
                config,
                DesktopOverlay::Gnome(Box::new(overlay)),
                Some(stealth),
                None,
                CaptureBackend::Portal,
                show_on_start,
            )
        }
        DesktopSession::Niri => run_niri(config, check, show_on_start),
    }
}

fn run_niri(config: Config, check: bool, show_on_start: bool) -> Result<()> {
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
    println!("hotkeys: niri bindings to the finalsight control socket");
    if !overlay.clipboard_supported() {
        println!("clipboard: Wayland data control unavailable");
    }
    if check {
        return capture.map(|_| ());
    }
    run_desktop(
        config,
        DesktopOverlay::Niri(Box::new(overlay)),
        None,
        Some(source),
        CaptureBackend::Grim(capture?, monitor),
        show_on_start,
    )
}

fn run_desktop(
    config: Config,
    overlay: DesktopOverlay,
    stealth: Option<GnomeStealthRuntime>,
    source: Option<WaylandSource<WaylandOverlay>>,
    capture: CaptureBackend,
    show_on_start: bool,
) -> Result<()> {
    let config_path = crate::config_path()?;
    let prompt_path = config_path.with_file_name("system_prompt.txt");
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
        .map_err(|err| wayland_error("Register finalsight control socket", err))?;

    let (send_event, receive_event) = channel::channel();
    handle
        .insert_source(receive_event, |event, _, state| {
            if let channel::Event::Msg(event) = event {
                state.events.push_back(event);
            }
        })
        .map_err(|err| wayland_error("Register worker events", err))?;

    let gnome = matches!(overlay, DesktopOverlay::Gnome(_));
    let _portal_identity = if gnome {
        let id = if std::env::current_exe().is_ok_and(|exe| is_packaged(&exe)) {
            PACKAGE_COMMAND
        } else {
            "finalsight"
        };
        match PortalIdentity::register(id) {
            Ok(identity) => Some(identity),
            Err(error) => {
                eprintln!("finalsight: {error}");
                None
            }
        }
    } else {
        None
    };
    let (send_capture, receive_capture) = mpsc::sync_channel(1);
    let capture_event = send_event.clone();
    let capture_worker = std::thread::Builder::new()
        .name("finalsight-wayland-capture".into())
        .spawn(move || {
            let mut capture = capture.open();
            while let Ok(request) = receive_capture.recv() {
                if capture_event.send(capture.handle(request)).is_err() {
                    break;
                }
            }
        })
        .map_err(|err| wayland_error("Start Wayland capture worker", err))?;

    let shortcut_worker = if gnome {
        let sender = send_event.clone();
        match PortalShortcuts::start(shortcuts::bindings(&config.hotkeys), move |event| {
            let _ = sender.send(Event::Shortcut(event));
        }) {
            Ok(worker) => Some(worker),
            Err(error) => {
                let _ = send_event.send(Event::Shortcut(PortalShortcutEvent::Unavailable(error)));
                None
            }
        }
    } else {
        None
    };

    let session = Session::new(
        config,
        config_path,
        prompt_path,
        overlay,
        stealth,
        send_capture,
        send_event,
    );
    let mut choosing_source = false;
    let result = session.and_then(|mut session| {
        if show_on_start || gnome {
            session.action(Action::Show)?;
        }
        let result = drive(&mut loop_, &mut session);
        choosing_source = session.choosing_source;
        result
    });
    drop(loop_);
    drop(shortcut_worker);
    if !choosing_source {
        capture_worker
            .join()
            .map_err(|_| Error::new("The Wayland capture worker stopped unexpectedly"))?;
    }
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
        let redraw = session.visible
            && !session.presentation_suspended()
            && (session.dirty || animation_due);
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
    stealth: Option<GnomeStealthRuntime>,
    floating: Option<FloatingUi>,
    renderer: PanelRenderer,
    preview: PreviewRenderer,
    preview_index: Option<usize>,
    hover: Option<(f32, f32)>,
    settings_pane: SettingsPane,
    config: Config,
    config_path: PathBuf,
    prompt_path: PathBuf,
    restore_opacity: f32,
    settings: UiSettingsSnapshot,
    shots: ShotBuffer,
    inference: Result<Inference>,
    send_event: channel::Sender<Event>,
    send_capture: SyncSender<CaptureRequest>,
    events: VecDeque<Event>,
    capture_pending: bool,
    portal_source: Option<bool>,
    choosing_source: bool,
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
        mut stealth: Option<GnomeStealthRuntime>,
        send_capture: SyncSender<CaptureRequest>,
        send_event: channel::Sender<Event>,
    ) -> Result<Self> {
        let mut renderer = PanelRenderer::new(config.font_size, config.opacity)?;
        renderer.set_viewport(WIDTH, HEIGHT, true);
        let shots = ShotBuffer::new(config.max_shots)?;
        let inference = Inference::new(&config, prompt_path.clone());
        let pointer = if stealth.is_some() {
            gnome_cursor(config.cursor_cue)
        } else {
            None
        };
        let floating = match &overlay {
            DesktopOverlay::Gnome(overlay) => Some(FloatingUi::new(
                overlay.screen_size()?,
                config.cursor_cue,
                pointer,
                stealth
                    .as_ref()
                    .is_some_and(|s| s.session == GnomeSessionKind::Wayland),
            )),
            DesktopOverlay::Niri(_) => None,
        };
        let gnome_stealth = stealth.as_mut().map(|s| s.query(&config));
        let settings = UiSettingsSnapshot {
            model: if config.mock {
                "Mock".into()
            } else {
                config.model.clone()
            },
            endpoint_host: config.endpoint_host(),
            api_key_status: config.api_key_status().into(),
            has_manual_api_key: config.has_manual_api_key(),
            capture_window_bounds: false,
            max_shots: config.max_shots,
            mock: config.mock,
            font_size: config.font_size,
            opacity: config.opacity,
            log_to_disk: false,
            auto_hide_on_capture: config.auto_hide_on_capture,
            cursor_cue_enabled: floating.as_ref().is_some_and(FloatingUi::cursor_available)
                && config.cursor_cue,
            hover_notch_enabled: false,
            capture_capability: if floating.is_some() {
                "GNOME ScreenCast"
            } else {
                "grim"
            }
            .into(),
            gnome_stealth,
            gnome_shortcuts: floating.is_some().then(|| {
                shortcuts::display(&config.hotkeys, "Waiting for GNOME · suggested keys", None)
            }),
            hotkeys: config.hotkeys.clone(),
        };
        let restore_opacity = if is_ghost_opacity(config.opacity) {
            DEFAULT_OPACITY
        } else {
            config.opacity
        };
        Ok(Self {
            overlay,
            stealth,
            floating,
            renderer,
            preview: PreviewRenderer::new()?,
            preview_index: None,
            hover: None,
            settings_pane: SettingsPane::General,
            config,
            config_path,
            prompt_path,
            restore_opacity,
            settings,
            shots,
            inference,
            send_event,
            send_capture,
            events: VecDeque::new(),
            capture_pending: false,
            portal_source: None,
            choosing_source: false,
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
        if self.presentation_suspended() {
            return None;
        }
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
        let scene_changed = std::mem::take(&mut self.dirty);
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
                let feedback = ui.toast.as_ref().and_then(|(message, activity, _)| {
                    (*activity == HudActivity::Error).then_some(message.as_str())
                });
                let frame = self.renderer.render_settings_window_premultiplied(
                    pane,
                    &self.settings,
                    self.hover,
                    saved,
                    feedback,
                )?;
                ui.hide_cursor()?;
                return ui.draw_centered(overlay, &frame);
            }
            if let Some(index) = self.preview_index {
                if scene_changed {
                    let (width, height) = ui.screen;
                    let frame = self.preview.render_premultiplied(
                        width,
                        height,
                        &self.shots,
                        index,
                        self.hover,
                    )?;
                    ui.draw_centered(overlay, &frame)?;
                }
                ui.step_preview_cursor(activity, now, scene_changed);
                return Ok(());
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
                scene_changed,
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
                                let count = self.shots.shots().len();
                                self.notice =
                                    "Screenshot ready. Select Send to generate an answer.".into();
                                self.toast(
                                    format!("Shot {count} captured"),
                                    HudActivity::Capturing,
                                );
                            }
                            AppendShot::Duplicate => {
                                if self.answer.is_empty() && !self.activity.is_processing() {
                                    self.notice = "Screenshot already captured.".into();
                                }
                                self.toast("Already captured", HudActivity::Error);
                            }
                        },
                        Err(error) => self.set_error(error),
                    }
                }
            }
            Event::CaptureSource(capture_after, result) => {
                self.choosing_source = false;
                match result {
                    Ok(includes_panel) => {
                        self.portal_source = Some(includes_panel);
                        if let Some(stealth) = &mut self.stealth {
                            if let Some(client) = &stealth.client {
                                let hint = if includes_panel {
                                    CaptureKind::Monitor
                                } else {
                                    CaptureKind::Window
                                };
                                client.set_capture_kind_hint(hint);
                            }
                            self.settings.gnome_stealth = Some(stealth.query(&self.config));
                        }
                        if let Some(revision) = capture_after {
                            if revision == self.capture_revision {
                                self.request_frame()?;
                            }
                        } else {
                            self.toast("Capture source ready", HudActivity::Done);
                        }
                    }
                    Err(error) => self.settings_feedback(error.to_string()),
                }
            }
            Event::Shortcut(PortalShortcutEvent::Activated(id)) => {
                if let Some(action) = Action::parse(id.as_bytes()) {
                    return self.action(action);
                }
            }
            Event::Shortcut(PortalShortcutEvent::Bindings(keys)) => {
                let status = if keys.is_empty() {
                    "No GNOME shortcuts assigned"
                } else {
                    "GNOME global shortcuts"
                };
                self.settings.gnome_shortcuts = Some(shortcuts::display(
                    &self.config.hotkeys,
                    status,
                    Some(&keys),
                ));
            }
            Event::Shortcut(PortalShortcutEvent::Unavailable(error)) => {
                eprintln!("finalsight: {error}");
                self.settings.gnome_shortcuts = Some(shortcuts::display(
                    &self.config.hotkeys,
                    "Suggested keys · set in Ubuntu Settings",
                    None,
                ));
            }
            Event::Inference(revision, event) if revision == self.revision => match event {
                InferenceEvent::Delta(text) => {
                    self.answer.push_str(&text);
                    self.notice.clear();
                    self.activity = HudActivity::Inferring;
                    if self.floating.is_some() {
                        // The animation loop paints streaming chunks together.
                        return Ok(());
                    }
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
                if self.choosing_source {
                    return Ok(());
                }
                if self.floating.is_some() && self.activity.is_inferring() {
                    self.toast("Cancel inference first", HudActivity::Error);
                    self.dirty = true;
                    return Ok(());
                }
                self.visible = true;
                self.open_solver();
                if !self.capture_pending {
                    if self.floating.is_some() && self.portal_source.is_none() {
                        self.choose_source(Some(self.capture_revision))?;
                    } else {
                        self.request_frame()?;
                    }
                }
            }
            Action::Send => {
                if self.choosing_source {
                    return Ok(());
                }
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
                } else if self.floating.is_some() {
                    self.toast("Capture a shot first", HudActivity::Error);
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
                } else if !self.activity.is_processing() {
                    if self.answer.is_empty() && self.floating.is_none() {
                        self.notice = "No complete code block to copy.".into();
                    }
                    self.toast("No solution to copy yet", HudActivity::Error);
                }
            }
            Action::Preview => {
                if self.preview_index.is_some() {
                    self.open_solver();
                } else if self.shots.shots().len() > 0 {
                    self.open_solver();
                    self.visible = true;
                    self.preview_index = Some(self.shots.shots().len() - 1);
                } else if self.floating.is_some() {
                    self.visible = true;
                    self.toast("Capture a shot first", HudActivity::Error);
                }
            }
            Action::PreviewControl(hit) => return self.preview_action(hit),
            Action::Navigate(direction) => return self.navigate(direction),
            Action::Dismiss => self.open_solver(),
            Action::Settings => {
                self.open_solver();
                if self.floating.is_some() {
                    self.visible = true;
                    self.floating_control(PanelHit::OpenSettings)?;
                }
            }
            Action::Show | Action::ToggleVisibility => {
                self.visible = matches!(action, Action::Show) || !self.visible;
                if matches!(action, Action::Show) && self.floating.is_some() {
                    self.click_through = false;
                }
                if !self.visible {
                    self.open_solver();
                    if let Some(ui) = &mut self.floating {
                        ui.copied_until = None;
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
                if self.floating.is_some() {
                    if self.click_through {
                        if let Some(ui) = &mut self.floating {
                            ui.menu_open = false;
                        }
                    }
                    let label = if self.click_through {
                        "Click-through on"
                    } else {
                        "Scroll mode"
                    };
                    self.toast(label, HudActivity::Capturing);
                } else {
                    self.overlay
                        .renderer_overlay()
                        .set_click_through(self.click_through)?;
                }
            }
            Action::ToggleOpacity | Action::OpacityDec | Action::OpacityInc => {
                let hit = match action {
                    Action::ToggleOpacity => PanelHit::ToggleOpacity,
                    Action::OpacityDec => PanelHit::OpacityDec,
                    _ => PanelHit::OpacityInc,
                };
                match self.update_settings(hit) {
                    Ok(()) => {
                        let pct = (self.config.opacity * 100.0).round() as u32;
                        let label = if is_ghost_opacity(self.config.opacity) {
                            format!("Transparent · {pct}%")
                        } else {
                            format!("Opacity · {pct}%")
                        };
                        self.toast(label, HudActivity::Capturing);
                    }
                    Err(error) => self.set_error(error),
                }
            }
            Action::Peek => {
                let outcome = if let Some(stealth) = &mut self.stealth {
                    let state = stealth.query(&self.config);
                    if !state.extension_running {
                        Some((
                            "Extension off — enable in Privacy".to_string(),
                            HudActivity::Error,
                        ))
                    } else if let Some(true) = stealth
                        .client
                        .as_ref()
                        .and_then(|c| c.peek(PEEK_DURATION_SECS))
                    {
                        Some((
                            format!("Peek · {PEEK_DURATION_SECS}s"),
                            HudActivity::Capturing,
                        ))
                    } else {
                        Some((
                            "Peek only works while sharing".to_string(),
                            HudActivity::Idle,
                        ))
                    }
                } else {
                    None
                };
                if let Some((msg, activity)) = outcome {
                    self.toast(msg, activity);
                }
                if let Some(stealth) = &mut self.stealth {
                    self.settings.gnome_stealth = Some(stealth.query(&self.config));
                }
            }
            Action::DropLast => {
                if self.shots.drop_last(Instant::now()) {
                    self.after_edit();
                    self.toast("Dropped last shot", HudActivity::Done);
                }
            }
            Action::Reset => {
                self.open_solver();
                self.shots.clear();
                self.capture_revision = self.capture_revision.wrapping_add(1);
                self.after_edit();
                self.toast("Started over · Cleared", HudActivity::Done);
            }
            Action::Scroll(delta)
                if self.preview_index.is_none()
                    && self.visible
                    && self
                        .floating
                        .as_ref()
                        .map_or(true, |ui| ui.pane.is_none() && !ui.menu_open) =>
            {
                self.dirty |= self.renderer.scroll(delta);
                return Ok(());
            }
            Action::Scroll(_) => return Ok(()),
            Action::ReloadKey => {
                self.reload_key();
            }
            Action::Quit => {
                if let Some(ui) = &mut self.floating {
                    ui.hide()?;
                }
                self.overlay.renderer_overlay().hide()?;
                self.quit = true;
            }
        }
        self.dirty = true;
        Ok(())
    }

    fn hover(&mut self, position: Option<(f32, f32)>) {
        if !self.pointer_enabled() {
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
        if !self.pointer_enabled() {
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
                        self.toast(format!("Removed #{}", index + 1), HudActivity::Done);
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
                    self.toast(format!("Removed #{}", index + 1), HudActivity::Done);
                }
            }
            PreviewHit::SendAll => return self.action(Action::Send),
            PreviewHit::Close => self.open_solver(),
            PreviewHit::ImageArea => return Ok(()),
        }
        self.dirty = true;
        Ok(())
    }

    fn navigate(&mut self, direction: Direction) -> Result<()> {
        if !self.visible || self.choosing_source {
            return Ok(());
        }
        let backwards = matches!(direction, Direction::Left | Direction::Up);
        if self.preview_index.is_some() {
            return self.preview_action(if backwards {
                PreviewHit::Prev
            } else {
                PreviewHit::Next
            });
        }
        if let Some(ui) = &mut self.floating {
            if let Some(pane) = ui.pane {
                let panes = SettingsPane::ALL;
                let index = panes
                    .iter()
                    .position(|&candidate| candidate == pane)
                    .unwrap_or(0);
                if index == 0 && matches!(direction, Direction::Left) {
                    self.open_solver();
                } else {
                    let offset = if backwards { panes.len() - 1 } else { 1 };
                    self.settings_pane = panes[(index + offset) % panes.len()];
                    ui.pane = Some(self.settings_pane);
                    self.hover = None;
                }
                self.dirty = true;
                return Ok(());
            }
            if matches!(direction, Direction::Left) && ui.menu_open {
                ui.menu_open = false;
                self.dirty = true;
                return Ok(());
            }
        }
        match direction {
            Direction::Up => self.action(Action::Scroll(-72.0)),
            Direction::Down => self.action(Action::Scroll(72.0)),
            Direction::Right => self.action(Action::Preview),
            Direction::Left => Ok(()),
        }
    }

    fn pointer_enabled(&self) -> bool {
        self.visible
            && !self.presentation_suspended()
            && (!self.click_through
                || self
                    .floating
                    .as_ref()
                    .is_some_and(|ui| ui.pane.is_some() || self.preview_index.is_some()))
    }

    fn presentation_suspended(&self) -> bool {
        self.choosing_source || (self.capture_pending && self.portal_source == Some(true))
    }

    fn request_frame(&mut self) -> Result<()> {
        if self.portal_source == Some(true) {
            if let Some(ui) = &mut self.floating {
                ui.hide_cursor()?;
            }
            self.overlay.renderer_overlay().hide()?;
        }
        if self
            .send_capture
            .try_send(CaptureRequest::Grab(self.capture_revision))
            .is_ok()
        {
            self.capture_pending = true;
            self.toast("Capturing", HudActivity::Capturing);
        } else {
            self.set_error(Error::new("The Wayland capture worker is unavailable"));
        }
        Ok(())
    }

    fn choose_source(&mut self, capture_after: Option<u64>) -> Result<()> {
        if self.capture_pending || self.choosing_source {
            self.settings_feedback("Wait for capture to finish".into());
        } else if self
            .send_capture
            .try_send(CaptureRequest::ChooseSource { capture_after })
            .is_err()
        {
            self.settings_feedback("Capture worker unavailable".into());
        } else {
            self.choosing_source = true;
            if let Some(ui) = &mut self.floating {
                ui.menu_open = false;
                ui.hide()?;
            }
            self.hover = None;
            self.overlay.renderer_overlay().hide()?;
        }
        Ok(())
    }

    fn after_edit(&mut self) {
        self.invalidate_answer();
        let count = self.shots.shots().len();
        self.preview_index = self
            .preview_index
            .zip(count.checked_sub(1))
            .map(|(index, last)| index.min(last));
        self.notice = if count == 0 {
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
        let message = error.to_string();
        if let Some(ui) = &mut self.floating {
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
            ui.copied_until = None;
        }
        if self.answer.is_empty() {
            self.notice = message;
        } else {
            self.answer.push_str("\n\n");
            self.answer.push_str(&message);
            self.notice.clear();
        }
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

    fn toast(&mut self, title: impl Into<String>, activity: HudActivity) {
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
                ui.toast = None;
                ui.pane = Some(self.settings_pane);
                self.hover = None;
                if let Some(stealth) = &mut self.stealth {
                    self.settings.gnome_stealth = Some(stealth.query(&self.config));
                }
            }
            PanelHit::CloseSettings => self.open_solver(),
            PanelHit::SettingsTab(pane) => {
                self.settings_pane = pane;
                ui.pane = Some(pane);
                self.hover = None;
                if pane == SettingsPane::Privacy {
                    if let Some(stealth) = &mut self.stealth {
                        self.settings.gnome_stealth = Some(stealth.query(&self.config));
                    }
                }
            }
            PanelHit::ToggleMenu => ui.menu_open = !ui.menu_open,
            PanelHit::DismissMenu => ui.menu_open = false,
            PanelHit::ToggleWindowBounds | PanelHit::MenuWindowBounds => {
                self.choose_source(None)?;
            }
            PanelHit::PasteApiKey | PanelHit::ClearApiKey => {
                let result = if hit == PanelHit::PasteApiKey {
                    finalsight_overlay_x11::paste_text()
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
                        self.settings_feedback(error.to_string());
                    }
                }
            }
            PanelHit::FixExtension => match repair_gnome_extension(true) {
                Ok(true) => {
                    if let Some(stealth) = &mut self.stealth {
                        stealth.repair_hint = None;
                        stealth.reconnect(&self.config);
                        self.settings.gnome_stealth = Some(stealth.query(&self.config));
                    }
                    if let Some(ui) = &mut self.floating {
                        let ok = ui.prepare_cursor();
                        self.settings.cursor_cue_enabled = ok && self.config.cursor_cue;
                    }
                    self.toast("Stealth extension active", HudActivity::Done);
                }
                Ok(false) => {
                    let msg = "Log out and back in once so GNOME loads the extension.".to_string();
                    if let Some(stealth) = &mut self.stealth {
                        stealth.repair_hint = Some(msg.clone());
                        self.settings.gnome_stealth = Some(stealth.query(&self.config));
                    }
                    self.settings_feedback(msg);
                }
                Err(msg) => {
                    if let Some(stealth) = &mut self.stealth {
                        stealth.repair_hint = Some(msg.clone());
                        self.settings.gnome_stealth = Some(stealth.query(&self.config));
                    }
                    self.settings_feedback(msg);
                }
            },
            PanelHit::ToggleMock
            | PanelHit::MenuMock
            | PanelHit::SetProviderOpenAi
            | PanelHit::SetProviderGemini
            | PanelHit::ToggleCursorCue
            | PanelHit::MenuCursorCue
            | PanelHit::ToggleAutoHideOnCapture
            | PanelHit::ShotsDec
            | PanelHit::ShotsInc
            | PanelHit::OpacityDec
            | PanelHit::OpacityInc
            | PanelHit::ToggleOpacity
            | PanelHit::ResetDefaults
            | PanelHit::FontDec
            | PanelHit::FontInc => match self.update_settings(hit) {
                Ok(()) => {
                    if let Some(ui) = &mut self.floating {
                        ui.menu_open = false;
                    }
                    self.toast("Settings saved", HudActivity::Done);
                }
                Err(error) => {
                    self.settings_feedback(error.to_string());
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
        if let Ok(mut stored) = Config::load(&self.config_path) {
            let _ = stored.apply_env();
            self.config = stored;
        } else {
            self.config.reload_manual_api_key(&self.config_path);
        }
        self.inference = Inference::new(&self.config, self.prompt_path.clone());
        self.settings.api_key_status = self.config.api_key_status().into();
        self.settings.has_manual_api_key = self.config.has_manual_api_key();
        self.settings.endpoint_host = self.config.endpoint_host();
        self.settings.model = if self.config.mock {
            "Mock".into()
        } else {
            self.config.model.clone()
        };
        if self.answer.is_empty() {
            self.notice = format!("API key: {}.", self.settings.api_key_status);
        }
    }

    fn settings_feedback(&mut self, message: String) {
        if let Some(ui) = &mut self.floating {
            ui.toast = Some((
                message,
                HudActivity::Error,
                Instant::now() + Duration::from_secs(4),
            ));
        }
    }

    fn update_settings(&mut self, hit: PanelHit) -> Result<()> {
        let mut stored = Config::load(&self.config_path)?;
        match hit {
            PanelHit::ToggleMock | PanelHit::MenuMock => stored.mock = !stored.mock,
            PanelHit::SetProviderOpenAi => stored.select_provider_openai(),
            PanelHit::SetProviderGemini => stored.select_provider_gemini(),
            PanelHit::ToggleCursorCue | PanelHit::MenuCursorCue => {
                let ui = self
                    .floating
                    .as_mut()
                    .ok_or_else(|| Error::new("The cursor cue needs GNOME Wayland."))?;
                if ui.cursor_available() {
                    stored.cursor_cue = !stored.cursor_cue;
                } else if ui.prepare_cursor() {
                    stored.cursor_cue = true;
                } else {
                    return Err(Error::new(
                        "Finalsight Cursor is inactive. Check Extensions or sign out after installing.",
                    ));
                }
            }
            PanelHit::ToggleAutoHideOnCapture => {
                stored.auto_hide_on_capture = !stored.auto_hide_on_capture;
            }
            PanelHit::ShotsDec => stored.max_shots = stored.max_shots.saturating_sub(1).max(1),
            PanelHit::ShotsInc => stored.max_shots = (stored.max_shots + 1).min(10),
            PanelHit::FontDec => stored.font_size = (stored.font_size - 1.0).clamp(10.0, 24.0),
            PanelHit::FontInc => stored.font_size = (stored.font_size + 1.0).clamp(10.0, 24.0),
            PanelHit::OpacityDec => stored.opacity = step_opacity(stored.opacity, -1),
            PanelHit::OpacityInc => stored.opacity = step_opacity(stored.opacity, 1),
            PanelHit::ToggleOpacity => {
                stored.opacity = toggle_opacity(stored.opacity, &mut self.restore_opacity);
            }
            PanelHit::ResetDefaults => {
                stored.font_size = DEFAULT_FONT_SIZE;
                stored.opacity = DEFAULT_OPACITY;
                self.restore_opacity = DEFAULT_OPACITY;
                if let Some(ui) = &mut self.floating {
                    stored.cursor_cue = ui.cursor_available() || ui.prepare_cursor();
                } else {
                    stored.cursor_cue = true;
                }
            }
            _ => return Ok(()),
        }
        if !is_ghost_opacity(stored.opacity) {
            self.restore_opacity = stored.opacity;
        }
        stored.save(&self.config_path)?;
        stored.apply_env()?;
        if self.shots.capacity() != usize::from(stored.max_shots) {
            let before = self.shots.shots().len();
            self.shots.set_capacity(stored.max_shots)?;
            if self.shots.shots().len() != before {
                self.after_edit();
            }
        }
        self.renderer.set_font_size(stored.font_size);
        self.renderer.set_opacity(stored.opacity);
        self.settings.max_shots = stored.max_shots;
        self.settings.font_size = stored.font_size;
        self.settings.opacity = stored.opacity;
        self.settings.mock = stored.mock;
        if let Some(ui) = &mut self.floating {
            ui.cursor_enabled = stored.cursor_cue;
            self.settings.cursor_cue_enabled = ui.cursor_available() && stored.cursor_cue;
        }
        self.settings.auto_hide_on_capture = stored.auto_hide_on_capture;
        if let Some(stealth) = &mut self.stealth {
            if let Some(client) = &stealth.client {
                client.set_auto_hide(stored.auto_hide_on_capture);
            }
            self.settings.gnome_stealth = Some(stealth.query(&stored));
        }
        self.settings.endpoint_host = stored.endpoint_host();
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
        .ok_or_else(|| Error::new("Start finalsight in a niri Wayland session"))?;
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
