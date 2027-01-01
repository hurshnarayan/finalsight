use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc,
};

use block2::RcBlock;
use dispatch2::DispatchQueue;
use finalsight_core::{Capture, Error, MonitorId, Rect, Result, RgbaImage};
use objc2::{
    define_class, msg_send,
    rc::{autoreleasepool, Retained},
    runtime::ProtocolObject,
    AnyThread, DefinedClass,
};
use objc2_app_kit::NSWorkspace;
use objc2_core_graphics::{
    CGDisplayBounds, CGDisplayPixelsHigh, CGDisplayPixelsWide, CGError, CGEvent,
    CGGetDisplaysWithPoint, CGMainDisplayID, CGPreflightScreenCaptureAccess,
    CGRequestScreenCaptureAccess,
};
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{
    kCVPixelFormatType_32BGRA, CVPixelBuffer, CVPixelBufferGetBaseAddress,
    CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType,
    CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStream, SCStreamConfiguration,
    SCStreamDelegate, SCStreamOutput, SCStreamOutputType,
};

#[derive(Clone, Copy)]
pub struct MacCapture {
    permission: bool,
    screenshot_manager: bool,
}

pub struct CaptureTarget {
    monitor: MonitorId,
    foreground: Option<i32>,
}

impl MacCapture {
    pub fn probe(request_permission: bool) -> Self {
        let permission = CGPreflightScreenCaptureAccess()
            || (request_permission && CGRequestScreenCaptureAccess());
        Self {
            permission,
            screenshot_manager: objc2::available!(macos = 14.0),
        }
    }

    pub fn capability(self) -> &'static str {
        if !self.permission {
            "Screen Recording permission is missing. Grant access in System Settings and relaunch finalsight."
        } else if self.screenshot_manager {
            "SCScreenshotManager available"
        } else {
            "One-frame SCStream fallback available"
        }
    }

    pub fn cursor_target(capture_window_bounds: bool) -> CaptureTarget {
        let foreground = capture_window_bounds
            .then(|| {
                NSWorkspace::sharedWorkspace()
                    .frontmostApplication()
                    .map(|app| app.processIdentifier())
            })
            .flatten();
        let mut display = CGMainDisplayID();
        if let Some(event) = CGEvent::new(None) {
            let mut count = 0;
            let mut cursor_display = 0;
            // SAFETY: The two output pointers are writable, and only one display ID can be written.
            let status = unsafe {
                CGGetDisplaysWithPoint(
                    CGEvent::location(Some(&event)),
                    1,
                    &mut cursor_display,
                    &mut count,
                )
            };
            if status == CGError::Success && count > 0 {
                display = cursor_display;
            }
        }
        CaptureTarget {
            monitor: MonitorId(u64::from(display)),
            foreground,
        }
    }

    pub fn grab_target(&self, target: CaptureTarget) -> Result<RgbaImage> {
        self.grab_frame(target.monitor, None, target.foreground)
    }

    fn grab_frame(
        &self,
        monitor: MonitorId,
        window: Option<Rect>,
        foreground: Option<i32>,
    ) -> Result<RgbaImage> {
        if !self.permission {
            return Err(Error::new(self.capability()));
        }
        autoreleasepool(|_| {
            let display_id =
                u32::try_from(monitor.0).map_err(|_| Error::new("Invalid macOS display ID"))?;
            let content = available_content()?;
            // SAFETY: The retained snapshot provides immutable arrays of the currently shareable objects.
            let (displays, windows) = unsafe { (content.0.displays(), content.0.windows()) };
            let display = (0..displays.count())
                .map(|index| displays.objectAtIndex(index))
                .find(|display| {
                    // SAFETY: Each display is retained for this enumeration.
                    unsafe { display.displayID() == display_id }
                })
                .ok_or_else(|| Error::new("The selected display is no longer available"))?;
            let mut own_windows = Vec::new();
            let mut explicit_region = window.map(|rect| {
                NSRect::new(
                    NSPoint::new(f64::from(rect.x), f64::from(rect.y)),
                    NSSize::new(f64::from(rect.width), f64::from(rect.height)),
                )
            });
            let screen = CGDisplayBounds(display_id);
            let mut foreground_frames = Vec::new();
            for window in (0..windows.count()).map(|index| windows.objectAtIndex(index)) {
                // SAFETY: ScreenCaptureKit owns the window metadata and returns retained owning applications.
                let (pid, frame, layer) = unsafe {
                    (
                        window.owningApplication().map(|app| app.processID()),
                        window.frame(),
                        window.windowLayer(),
                    )
                };
                if pid == Some(std::process::id() as i32) {
                    own_windows.push(window);
                } else if explicit_region.is_none()
                    && pid.is_some()
                    && pid == foreground
                    && layer == 0
                {
                    foreground_frames.push(frame);
                }
            }
            let excluded = NSArray::from_retained_slice(&own_windows);
            let region = explicit_region
                .take()
                .and_then(|rect| region_on_display(screen, rect))
                .or_else(|| select_foreground_region(screen, foreground_frames.into_iter()));
            let width = CGDisplayPixelsWide(display_id);
            let height = CGDisplayPixelsHigh(display_id);
            if width == 0 || height == 0 || screen.size.width <= 0.0 || screen.size.height <= 0.0 {
                return Err(Error::new("The selected display has no usable bounds"));
            }
            // SAFETY: The display/filter objects are live, and the configuration contains only validated, positive BGRA dimensions.
            let (filter, config) = unsafe {
                let filter = SCContentFilter::initWithDisplay_excludingWindows(
                    SCContentFilter::alloc(),
                    &display,
                    &excluded,
                );
                let config = SCStreamConfiguration::new();
                config.setPixelFormat(kCVPixelFormatType_32BGRA);
                config.setShowsCursor(false);
                config.setCapturesAudio(false);
                if let Some(region) = region {
                    config.setSourceRect(region);
                    config.setWidth(
                        ((region.size.width * width as f64 / screen.size.width).round() as usize)
                            .max(1),
                    );
                    config.setHeight(
                        ((region.size.height * height as f64 / screen.size.height).round()
                            as usize)
                            .max(1),
                    );
                } else {
                    config.setWidth(width);
                    config.setHeight(height);
                }
                (filter, config)
            };
            if self.screenshot_manager {
                screenshot(&filter, &config)
            } else {
                stream_frame(&filter, &config)
            }
        })
    }
}

impl Capture for MacCapture {
    fn grab(&self, monitor: MonitorId, window: Option<Rect>) -> Result<RgbaImage> {
        self.grab_frame(monitor, window, None)
    }
}

fn select_foreground_region(
    display: NSRect,
    frames: impl Iterator<Item = NSRect>,
) -> Option<NSRect> {
    let mut best: Option<(f64, NSRect)> = None;
    for frame in frames {
        let Some(clipped) = region_on_display(display, frame) else {
            continue;
        };
        // Skip fullscreen toolbar strips and tiny floating helper surfaces in favor of main content.
        if clipped.size.width < 120.0 || clipped.size.height < 120.0 {
            continue;
        }
        let area = clipped.size.width * clipped.size.height;
        if best.map_or(true, |(best_area, _)| area > best_area) {
            best = Some((area, clipped));
        }
    }
    best.map(|(_, rect)| rect)
}

fn region_on_display(display: NSRect, region: NSRect) -> Option<NSRect> {
    let left = display.origin.x.max(region.origin.x);
    let top = display.origin.y.max(region.origin.y);
    let right = (display.origin.x + display.size.width).min(region.origin.x + region.size.width);
    let bottom = (display.origin.y + display.size.height).min(region.origin.y + region.size.height);
    (right > left && bottom > top).then(|| {
        NSRect::new(
            NSPoint::new(left - display.origin.x, top - display.origin.y),
            NSSize::new(right - left, bottom - top),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_region_clips_to_cursor_display_and_uses_local_coordinates() {
        let display = NSRect::new(NSPoint::new(-1920.0, 0.0), NSSize::new(1920.0, 1080.0));
        let window = NSRect::new(NSPoint::new(-300.0, 100.0), NSSize::new(600.0, 500.0));
        let clipped = NSRect::new(NSPoint::new(1620.0, 100.0), NSSize::new(300.0, 500.0));
        assert_eq!(region_on_display(display, window), Some(clipped));
        let off_display = NSRect::new(NSPoint::new(100.0, 100.0), NSSize::new(600.0, 500.0));
        assert!(region_on_display(display, off_display).is_none());
    }

    #[test]
    fn foreground_region_prefers_main_content_over_fullscreen_nav_bar_or_helper() {
        let display = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1920.0, 1080.0));
        let nav_bar = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1920.0, 88.0));
        let helper = NSRect::new(NSPoint::new(3.0, 1034.0), NSSize::new(175.0, 43.0));
        let content = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1920.0, 1080.0));
        let selected = select_foreground_region(display, [nav_bar, helper, content].into_iter());
        assert_eq!(selected, Some(content));

        let toolbar_only = select_foreground_region(display, [nav_bar, helper].into_iter());
        assert!(toolbar_only.is_none());
    }

    #[test]
    #[ignore = "requires an active macOS desktop with Screen Recording access"]
    fn native_capture_returns_an_in_memory_frame() {
        let mut capture = MacCapture::probe(false);
        assert!(
            capture.permission,
            "Screen Recording permission is required"
        );
        if capture.screenshot_manager {
            let image = capture
                .grab_target(MacCapture::cursor_target(false))
                .expect("one-shot screenshot");
            assert!(image.width() > 0 && image.height() > 0);
        }
        capture.screenshot_manager = false;
        let image = capture
            .grab_target(MacCapture::cursor_target(false))
            .expect("one-frame stream");
        assert!(image.width() > 0 && image.height() > 0);
    }
}

struct ShareableContent(Retained<SCShareableContent>);

// SAFETY: The callback transfers its retained immutable snapshot once to the capture worker.
unsafe impl Send for ShareableContent {}

fn available_content() -> Result<ShareableContent> {
    let (send, receive) = mpsc::sync_channel(1);
    let callback = RcBlock::new(
        move |content: *mut SCShareableContent, _error: *mut NSError| {
            // SAFETY: The callback provides a live object or null. Retain it before leaving the callback.
            let content = unsafe { Retained::retain(content) };
            let _ = send.try_send(content.map(ShareableContent).ok_or_else(|| {
                Error::new("Could not read shareable displays. Check Screen Recording permission.")
            }));
        },
    );
    // SAFETY: ScreenCaptureKit copies the heap block and invokes it with the shareable-content result.
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(true, true, &callback)
    };
    drop(callback);
    receive
        .recv()
        .map_err(|_| Error::new("The display lookup ended without a result"))?
}

fn screenshot(filter: &SCContentFilter, config: &SCStreamConfiguration) -> Result<RgbaImage> {
    let (send, receive) = mpsc::sync_channel(1);
    let callback = RcBlock::new(move |sample: *mut CMSampleBuffer, _error: *mut NSError| {
        // SAFETY: ScreenCaptureKit supplies a sample that remains live for the duration of this callback.
        let frame = unsafe { sample.as_ref() }
            .ok_or_else(|| Error::new("Could not capture a screenshot"))
            .and_then(frame_from_sample);
        let _ = send.try_send(frame);
    });
    // SAFETY: The selected runtime supports SCScreenshotManager, and the filter, config and heap block are live.
    unsafe {
        SCScreenshotManager::captureSampleBufferWithFilter_configuration_completionHandler(
            filter,
            config,
            Some(&callback),
        )
    };
    drop(callback);
    receive
        .recv()
        .map_err(|_| Error::new("Screenshot capture ended without a result"))?
}

struct FrameState {
    send: mpsc::SyncSender<Result<RgbaImage>>,
    received: AtomicBool,
}

define_class!(
    // SAFETY: This NSObject subclass only adds thread-safe state for the native stream callbacks.
    #[unsafe(super(NSObject))]
    #[ivars = FrameState]
    struct FrameOutput;

    // SAFETY: NSObject provides the inherited protocol methods.
    unsafe impl NSObjectProtocol for FrameOutput {}

    // SAFETY: The callback signature matches SCStreamOutput; no sample pointer escapes the call.
    unsafe impl SCStreamOutput for FrameOutput {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        unsafe fn output(
            &self,
            _stream: &SCStream,
            sample: &CMSampleBuffer,
            kind: SCStreamOutputType,
        ) {
            let state = self.ivars();
            if kind != SCStreamOutputType::Screen || state.received.load(Ordering::Relaxed) {
                return;
            }
            // SAFETY: The sample and its pixel buffer remain valid during the output callback.
            if let Some(buffer) = unsafe { sample.image_buffer() } {
                if !state.received.swap(true, Ordering::Relaxed) {
                    let _ = state.send.try_send(copy_pixels(&buffer));
                }
            }
        }
    }

    // SAFETY: The delegate only forwards a failure through a thread-safe channel.
    unsafe impl SCStreamDelegate for FrameOutput {
        #[unsafe(method(stream:didStopWithError:))]
        unsafe fn failed(&self, _stream: &SCStream, error: &NSError) {
            let _ = self.ivars().send.try_send(Err(Error::new(format!(
                "Screen capture stopped. {}",
                error.localizedDescription()
            ))));
        }
    }
);

fn stream_frame(filter: &SCContentFilter, config: &SCStreamConfiguration) -> Result<RgbaImage> {
    let (send, receive) = mpsc::sync_channel(1);
    let output = FrameOutput::alloc().set_ivars(FrameState {
        send: send.clone(),
        received: AtomicBool::new(false),
    });
    // SAFETY: Initialize the freshly allocated output object before registering it as a delegate.
    let output: Retained<FrameOutput> = unsafe { msg_send![super(output), init] };
    let queue = DispatchQueue::new("app.finalsight.one-frame", None);
    let start = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: The completion error is borrowed from ScreenCaptureKit for the duration of the callback.
        if let Some(error) = unsafe { error.as_ref() } {
            let _ = send.try_send(Err(Error::new(format!(
                "Could not start screen capture. {}",
                error.localizedDescription()
            ))));
        }
    });
    // SAFETY: All stream arguments stay retained until capture is stopped. The serial queue drives the output off the UI thread.
    let stream = unsafe {
        let stream = SCStream::initWithFilter_configuration_delegate(
            SCStream::alloc(),
            filter,
            config,
            Some(ProtocolObject::from_ref(&*output)),
        );
        stream
            .addStreamOutput_type_sampleHandlerQueue_error(
                ProtocolObject::from_ref(&*output),
                SCStreamOutputType::Screen,
                Some(&queue),
            )
            .map_err(|error| {
                Error::new(format!(
                    "Could not register screen output. {}",
                    error.localizedDescription()
                ))
            })?;
        stream.startCaptureWithCompletionHandler(Some(&start));
        stream
    };
    drop(start);
    let frame = receive
        .recv()
        .map_err(|_| Error::new("Screen capture ended without a frame"));
    let (finished, stopped) = mpsc::sync_channel(1);
    let completion = RcBlock::new(move |error: *mut NSError| {
        // SAFETY: The native error is live for this callback and is copied into an owned message.
        let result = unsafe { error.as_ref() }.map_or(Ok(()), |error| {
            Err(Error::new(format!(
                "Could not stop screen capture. {}",
                error.localizedDescription()
            )))
        });
        let _ = finished.try_send(result);
    });
    // SAFETY: The stream is retained and the heap block remains valid until ScreenCaptureKit copies it.
    unsafe { stream.stopCaptureWithCompletionHandler(Some(&completion)) };
    drop(completion);
    let stop = stopped
        .recv()
        .map_err(|_| Error::new("Screen capture did not confirm shutdown"));
    let frame = frame??;
    stop??;
    Ok(frame)
}

fn frame_from_sample(sample: &CMSampleBuffer) -> Result<RgbaImage> {
    // SAFETY: The borrowed sample is live and the returned pixel buffer is retained.
    let buffer = unsafe { sample.image_buffer() }
        .ok_or_else(|| Error::new("Screen capture returned no pixels"))?;
    copy_pixels(&buffer)
}

fn copy_pixels(buffer: &CVPixelBuffer) -> Result<RgbaImage> {
    if CVPixelBufferGetPixelFormatType(buffer) != kCVPixelFormatType_32BGRA {
        return Err(Error::new(
            "Screen capture returned an unsupported pixel format",
        ));
    }
    let width = CVPixelBufferGetWidth(buffer);
    let height = CVPixelBufferGetHeight(buffer);
    let row = width
        .checked_mul(4)
        .ok_or_else(|| Error::new("Screen capture row is too wide"))?;
    let stride = CVPixelBufferGetBytesPerRow(buffer);
    let size = row
        .checked_mul(height)
        .filter(|size| *size <= isize::MAX as usize)
        .ok_or_else(|| Error::new("Screen capture dimensions are too large"))?;
    let flags = CVPixelBufferLockFlags::ReadOnly;
    // SAFETY: The retained pixel buffer is live and this call is balanced by the same flags below.
    let status = unsafe { CVPixelBufferLockBaseAddress(buffer, flags) };
    if status != 0 {
        return Err(Error::new(format!(
            "Could not access captured pixels (status {status})"
        )));
    }
    let base = CVPixelBufferGetBaseAddress(buffer).cast::<u8>();
    let result = if base.is_null()
        || row > stride
        || stride
            .checked_mul(height)
            .map_or(true, |size| size > isize::MAX as usize)
    {
        Err(Error::new(
            "Screen capture returned an invalid pixel layout",
        ))
    } else {
        let mut rgba = Vec::with_capacity(size);
        for y in 0..height {
            // SAFETY: The buffer is locked in nonplanar BGRA format. Each row fits in its checked stride.
            let pixels = unsafe { std::slice::from_raw_parts(base.add(y * stride), row) };
            for bgra in pixels.chunks_exact(4) {
                rgba.extend_from_slice(&[bgra[2], bgra[1], bgra[0], bgra[3]]);
            }
        }
        RgbaImage::from_raw(width as u32, height as u32, rgba)
            .ok_or_else(|| Error::new("Invalid captured image dimensions"))
    };
    // SAFETY: This balances the successful read-only lock above, after the copy no longer borrows the buffer.
    let status = unsafe { CVPixelBufferUnlockBaseAddress(buffer, flags) };
    if status != 0 {
        return Err(Error::new(format!(
            "Could not release captured pixels (status {status})"
        )));
    }
    result
}
