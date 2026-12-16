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
