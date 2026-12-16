use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use dispatch2::{DispatchQueue, MainThreadBound};
use lens_capture_mac::{CaptureTarget, MacCapture};
use lens_core::{
    encode_shot, last_code_block, AppendShot, Config, Error, Inference, InferenceEvent, Overlay,
    PanelRenderer, Result, ShotBuffer,
};
use lens_overlay_mac::{copy_text, run_hotkeys, Action, DebounceTimer, MacOverlay};
use objc2::MainThreadMarker;

struct Session {
    overlay: MacOverlay,
    renderer: PanelRenderer,
    shots: ShotBuffer,
    inference: Result<Inference>,
    timer: DebounceTimer,
    model: String,
    revision: u64,
    answer: String,
    notice: Option<String>,
    waiting: bool,
    finished: Option<(Duration, Option<u64>)>,
    code: Option<String>,
    generation: Arc<AtomicU64>,
    visible: bool,
    click_through: bool,
}

type Desktop = Arc<MainThreadBound<RefCell<Session>>>;

impl Session {
    fn invalidate_answer(&mut self) {
        self.timer.cancel();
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

    fn status(&mut self, message: impl Into<String>, waiting: bool) {
        self.notice = Some(message.into());
        self.waiting = waiting;
        self.renderer.reset_scroll();
        self.redraw();
    }

    fn redraw(&mut self) {
        if !self.visible {
            return;
        }
        let count = self.shots.shots().len();
        let noun = if count == 1 { "shot" } else { "shots" };
        let mut footer = format!("{count} {noun} · {}", self.model);
        if let Some((elapsed, tokens)) = self.finished {
            let tokens = tokens.map_or_else(
                || "tokens unavailable".into(),
                |count| format!("{count} tokens"),
            );
            footer.push_str(&format!(" · {:.1}s · {tokens}", elapsed.as_secs_f64()));
        }
        footer.push_str(if self.click_through {
            " · click-through"
        } else {
            " · scroll"
        });
        let text = self.notice.as_deref().unwrap_or_else(|| {
            if self.answer.is_empty() {
                "Ready. Capture a shot to start."
            } else {
                &self.answer
            }
        });
        let shown = self
            .renderer
            .render(text, &self.shots, &footer, self.waiting)
            .and_then(|frame| self.overlay.show(&frame));
        if let Err(error) = shown {
            eprintln!("lens: Could not display the overlay. {error}");
        }
    }
}

struct Request {
    target: CaptureTarget,
    generation: u64,
}

pub fn run(config: Config, check: bool) -> Result<()> {
    let capture = MacCapture::probe(!check);
    println!("capture: {}", capture.capability());
    println!("overlay: nonactivating NSPanel; recorder visibility depends on the capture source");
    println!("hotkeys: RegisterEventHotKey; conflicts checked at registration");
    if check {
        return Ok(());
    }

    let main =
        MainThreadMarker::new().ok_or_else(|| Error::new("The overlay needs the main thread"))?;
    let prompt = std::env::current_exe()
        .map_err(|error| Error::new(format!("Could not locate the lens executable. {error}")))?
        .with_file_name("system_prompt.txt");
    let generation = Arc::new(AtomicU64::new(0));
    let session = Arc::new(MainThreadBound::new(
        RefCell::new(Session {
            overlay: MacOverlay::new()?,
            renderer: PanelRenderer::new(config.font_size, config.opacity)?,
            shots: ShotBuffer::new(config.max_shots)?,
            inference: Inference::new(&config, prompt),
            timer: DebounceTimer::new(main),
            model: if config.mock {
                "Mock".into()
            } else {
                config.model.clone()
            },
            revision: 0,
            answer: String::new(),
            notice: None,
            waiting: false,
            finished: None,
            code: None,
            generation: Arc::clone(&generation),
            visible: false,
            click_through: true,
        }),
        main,
    ));
    let weak = Arc::downgrade(&session);
    session.get(main).borrow().overlay.on_scroll(move |delta| {
        let (Some(session), Some(main)) = (weak.upgrade(), MainThreadMarker::new()) else {
            return;
        };
        let mut state = session.get(main).borrow_mut();
        if state.visible && state.renderer.scroll(delta) {
            state.redraw();
        }
    });
    let (send, receive) = mpsc::sync_channel::<Request>(usize::from(config.max_shots));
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
                    let (message, waiting) = match jpeg {
                        Ok(jpeg) => match state.shots.append(jpeg, Instant::now()) {
                            AppendShot::Added => {
                                state.invalidate_answer();
                                arm(&session, &mut state);
                                ("Waiting for captures to settle…".into(), true)
                            }
                            AppendShot::Duplicate if state.answer.is_empty() => {
                                ("Already captured".into(), state.waiting)
                            }
                            AppendShot::Duplicate => (
                                format!("Already captured\n\n{}", state.answer),
                                state.waiting,
                            ),
                        },
                        Err(error) => (error.to_string(), false),
                    };
                    state.status(message, waiting);
                });
            }
        })
        .map_err(|error| Error::new(format!("Could not start capture worker. {error}")))?;

    let capture_window_bounds = config.capture_window_bounds;
    run_hotkeys(&config.hotkeys, move |action| {
        let mut state = session.get(main).borrow_mut();
        match action {
            Action::Capture => {
                state.visible = true;
                let target = MacCapture::cursor_target(capture_window_bounds);
                let request = Request {
                    target,
                    generation: state.generation.load(Ordering::Relaxed),
                };
                match send.try_send(request) {
                    Ok(()) => state.status("Capturing…", true),
                    Err(mpsc::TrySendError::Full(_)) => {
                        state.status("The capture queue is full", false)
                    }
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        state.status("Capture worker is unavailable", false)
                    }
                }
            }
            Action::Send => {
                state.visible = true;
                if let Some(shots) = state.shots.force_send() {
                    submit(&session, &mut state, shots);
                } else {
                    state.status("Capture a shot first", false);
                }
            }
            Action::DropLast => {
                if state.shots.drop_last(Instant::now()) {
                    state.invalidate_answer();
                    arm(&session, &mut state);
                }
                state.visible = true;
                let waiting = state.shots.is_dirty();
                let message = if waiting {
                    "Waiting for captures to settle…"
                } else {
                    "Capture a shot to start"
                };
                state.status(message, waiting);
            }
            Action::NewSession => {
                state.generation.fetch_add(1, Ordering::Relaxed);
                state.shots.clear();
                state.invalidate_answer();
                state.visible = true;
                state.status("New session. Capture a shot to start.", false);
            }
            Action::Hide => {
                if state.visible {
                    state.visible = false;
                    if let Err(error) = state.overlay.hide() {
                        eprintln!("lens: {error}");
                    }
                } else {
                    state.visible = true;
                    state.redraw();
                }
            }
            Action::ToggleClickThrough => {
                let click_through = !state.click_through;
                match state.overlay.set_click_through(click_through) {
                    Ok(()) => {
                        state.click_through = click_through;
                        state.visible = true;
                        state.redraw();
                    }
                    Err(error) => state.status(error.to_string(), false),
                }
            }
            Action::Copy => {
                state.visible = true;
                let fallback = last_code_block(&state.answer)
                    .filter(|code| !code.trim().is_empty())
                    .map(str::to_owned);
                let message = match state.code.as_deref().or(fallback.as_deref()) {
                    Some(code) => match copy_text(code) {
                        Ok(()) => format!("Code copied\n\n{}", state.answer),
                        Err(error) => error.to_string(),
                    },
                    None => "No solution to copy".into(),
                };
                state.status(message, false);
            }
            Action::Quit => {}
        }
    })
}

fn arm(session: &Desktop, state: &mut Session) {
    let Some(deadline) = state.shots.deadline() else {
        return;
    };
    let weak = Arc::downgrade(session);
    state.timer.schedule(deadline, move || {
        let Some(session) = weak.upgrade() else {
            return;
        };
        DispatchQueue::main().exec_async(move || {
            let Some(main) = MainThreadMarker::new() else {
                return;
            };
            let mut state = session.get(main).borrow_mut();
            if let Some(shots) = state.shots.take_due(Instant::now()) {
                submit(&session, &mut state, shots);
            } else {
                arm(&session, &mut state);
            }
        });
    });
}

fn submit(session: &Desktop, state: &mut Session, shots: Vec<Arc<[u8]>>) {
    state.invalidate_answer();
    let revision = state.revision;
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
                            InferenceEvent::Delta(chunk) => state.answer.push_str(&chunk),
                            InferenceEvent::Finished { tokens, elapsed } => {
                                state.code = last_code_block(&state.answer)
                                    .filter(|code| !code.trim().is_empty())
                                    .map(str::to_owned);
                                state.finished = Some((elapsed, tokens));
                            }
                            InferenceEvent::Failed(error) => {
                                if !state.answer.is_empty() {
                                    state.answer.push_str("\n\n");
                                }
                                state.answer.push_str(&error.to_string());
                            }
                        }
                        state.notice = None;
                        state.waiting = false;
                        state.redraw();
                    });
                })
                .map_err(|error| error.to_string())
        });
    match started {
        Ok(()) => state.status("Waiting for inference…", true),
        Err(message) => state.status(message, false),
    }
}
