use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use block2::RcBlock;
use objc2::{rc::Retained, MainThreadMarker};
use objc2_foundation::NSTimer;

pub struct DebounceTimer {
    active: Option<Retained<NSTimer>>,
    _main: MainThreadMarker,
}

impl DebounceTimer {
    pub fn new(main: MainThreadMarker) -> Self {
        Self {
            active: None,
            _main: main,
        }
    }

    pub fn cancel(&mut self) {
        if let Some(timer) = self.active.take() {
            timer.invalidate();
        }
    }

    pub fn schedule(&mut self, deadline: Instant, fire: impl Fn() + Send + Sync + 'static) {
        self.cancel();
        let callback = RcBlock::new(move |_| fire());
        let delay = deadline
            .saturating_duration_since(Instant::now())
            .as_secs_f64();
        // SAFETY: AppKit's main run loop copies the heap block; its captures are Send + Sync.
        self.active = Some(unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(delay, false, &callback)
        });
    }
}

impl Drop for DebounceTimer {
    fn drop(&mut self) {
        self.cancel();
    }
}

/// Repeating main-thread UI frame ticker that runs only while animations or cursor tracking are active.
pub struct FrameTicker {
    active: Option<Retained<NSTimer>>,
    _main: MainThreadMarker,
}

impl FrameTicker {
    pub fn new(main: MainThreadMarker) -> Self {
        Self {
            active: None,
            _main: main,
        }
    }

    pub fn is_running(&self) -> bool {
        self.active.is_some()
    }

    pub fn start(&mut self, fps: u32, tick: impl Fn() + 'static) {
        if self.active.is_some() {
            return;
        }
        let hz = f64::from(fps.clamp(60, 120));
        let callback_fn: Rc<RefCell<Box<dyn Fn()>>> = Rc::new(RefCell::new(Box::new(tick)));
        let callback = RcBlock::new(move |_| {
            (callback_fn.borrow())();
        });
        // SAFETY: Repeating AppKit timer stays on the main thread and is invalidated on stop/drop.
        self.active = Some(unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0 / hz, true, &callback)
        });
    }

    pub fn stop(&mut self) {
        if let Some(timer) = self.active.take() {
            timer.invalidate();
        }
    }
}

impl Drop for FrameTicker {
    fn drop(&mut self) {
        self.stop();
    }
}
