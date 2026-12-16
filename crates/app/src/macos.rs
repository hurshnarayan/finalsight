use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Instant;

use dispatch2::{DispatchQueue, MainThreadBound};
use lens_capture_mac::{CaptureTarget, MacCapture};
use lens_core::{encode_shot, AppendShot, Config, Error, Overlay, Result, ShotBuffer};
use lens_overlay_mac::{run_hotkeys, Action, MacOverlay};
use objc2::MainThreadMarker;

struct Session {
    overlay: MacOverlay,
    shots: ShotBuffer,
    generation: Arc<AtomicU64>,
    visible: bool,
    click_through: bool,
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
    let generation = Arc::new(AtomicU64::new(0));
    let session = Arc::new(MainThreadBound::new(
        RefCell::new(Session {
            overlay: MacOverlay::new(config.opacity)?,
            shots: ShotBuffer::new(config.max_shots)?,
            generation: Arc::clone(&generation),
            visible: false,
            click_through: true,
        }),
        main,
    ));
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
                    let message = match jpeg {
                        Ok(jpeg) => match state.shots.append(jpeg, Instant::now()) {
                            AppendShot::Added => format!(
                                "Captured. {} shot(s) in this session.",
                                state.shots.shots().len()
                            ),
                            AppendShot::Duplicate => "Already captured".into(),
                        },
                        Err(error) => error.to_string(),
                    };
                    if state.visible {
                        status(&state, &message);
                    }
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
                    Ok(()) => status(&state, "Capturing…"),
                    Err(mpsc::TrySendError::Full(_)) => status(&state, "The capture queue is full"),
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        status(&state, "Capture worker is unavailable")
                    }
                }
            }
            Action::Send => {
                state.visible = true;
                let message = if state.shots.force_send().is_some() {
                    "Captured shots are ready. Inference is pending."
                } else {
                    "Capture a shot first"
                };
                status(&state, message);
            }
            Action::DropLast => {
                state.shots.drop_last(Instant::now());
                state.visible = true;
                status(
                    &state,
                    &format!("{} shot(s) in this session", state.shots.shots().len()),
                );
            }
            Action::NewSession => {
                state.generation.fetch_add(1, Ordering::Relaxed);
                state.shots.clear();
                state.visible = true;
                status(&state, "New session. Capture a shot to start.");
            }
            Action::Hide => {
                state.visible = false;
                if let Err(error) = state.overlay.hide() {
                    eprintln!("lens: {error}");
                }
            }
            Action::ToggleClickThrough => {
                let click_through = !state.click_through;
                match state.overlay.set_click_through(click_through) {
                    Ok(()) => state.click_through = click_through,
                    Err(error) => status(&state, &error.to_string()),
                }
            }
            Action::Copy => {
                state.visible = true;
                status(&state, "No solution to copy");
            }
            Action::Quit => {}
        }
    })
}

fn status(session: &Session, message: &str) {
    if let Err(error) = session.overlay.show_status(message) {
        eprintln!("lens: {message}. {error}");
    }
}
