# Significant failures and limitations

Keep each record open until the original reproduction passes and relevant regression coverage exists. Use unresolved, mitigated, fixed or unverified to describe the evidence.

## FAIL-001 — macOS 13 one-shot capture API

- **Status.** Fallback implemented and exercised on a newer macOS release. The actual macOS 13 runtime remains unverified before advertising support.
- **Expected.** A screenshot hotkey captures one frame on macOS 13+.
- **Evidence.** Inspect `SCScreenshotManager.h` in the macOS SDK for `API_AVAILABLE(macos(14.0))`. The screenshot manager was introduced in macOS 14.
- **Investigation.** A one-frame `SCStream` fallback stops the stream after reading one usable frame. The opt-in capture test exercised both implementations on the development Mac.
- **Verification.** Capture a frame, deny permission, retry and quit on real macOS 13 hardware. Verify resources are released and the browser retains focus. Add regression coverage of runtime capability selection.

## FAIL-002 — Portal capture and memory-only shots

- **Status.** Unresolved on Wayland compositors that need file-backed portal capture. Severity is release-blocking for claiming screenshot support on those configurations.
- **Expected.** The fallback supplies a frame while preserving the memory-only capture contract.
- **Evidence.** The Screenshot portal supplies a URI. A file-backed URI implies a screenshot file already exists. There is no Wayland runtime verification in this scaffold.
- **Investigation.** The current plan uses `grim` stdout and reports file-backed portal capture as degraded. The GNOME fullscreen overlay also requires separate compositor verification.
- **Verification.** Exercise capability reporting with and without `grim` and the portal on real compositor sessions. Verify any supported fallback keeps frames off disk. Add a regression check for the degraded case.

## FAIL-003 — Recorder visibility is capture-source dependent

- **Status.** Visibility depends on the platform and capture source. The user reported on 2026-12-18 that the overlay was absent from OBS recordings and screenshots on macOS Tahoe 26.5.1 with a current development build. The OBS version, capture source, and screenshot method are unknown.
- **Evidence.** Apple calls `NSWindow.SharingType.none` legacy. OBS macOS Screen Capture uses ScreenCaptureKit. On Wayland, upstream niri can omit a layer from its capture render with a compositor rule. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source) · [Wayland architecture](../../ARCHITECTURE.md#wayland)
- **Verification.** Show the lens panel over a fullscreen browser. In OBS, record the display, then record the browser window with the applicable source. Take a screenshot. Record the OS, compositor and active rule where applicable, OBS version, capture source, screenshot tool and whether captures show the panel, a black rectangle, or the browser pixels underneath.

## FAIL-004 — GNOME controls stop receiving clicks after the bar grows

- **Reproduction.** On GNOME Shell 50.1 in the Ubuntu ARM64 VM, share a synthetic Wayland window and click Capture. Once thumbnails appear, click Solve or the Settings gear. The underlying window receives the click even though the bar is visible.
- **Cause.** The overlay sent an input shape for the next frame before resizing the XWayland window. Mutter clipped the shape to the previous bounds. A separate hit-testing bug swapped the Solve and processing flags. The two flags were both true in the existing cancel test.
- **Change.** Resize before updating the input region. Remap when turning off click-through so Mutter restores the interactive input region. Share one typed bar action between drawing and hit testing.
- **Verification.** Compositor-delivered pointer input passed Capture, Solve, Settings, click-through, and input recovery on an isolated GNOME Shell 50.1 virtual monitor. The test shares a synthetic window or display and uses offline or loopback inference.


## FAIL-005 — GNOME Hide shortcut has no effect

- **Reproduction.** Start Finalsight on GNOME and press Shift+Alt+X. Earlier builds displayed shortcut commands without registering keys. During the portal port, GNOME sent an activation signal but GLib's positional filter discarded the object-path session argument.
- **Change.** Register the packaged desktop identity and bind through GNOME's GlobalShortcuts portal. Validate the session path against the typed signal payload. Settings reports the assigned key or indicates the manual fallback.
- **Verification.** GNOME Shell 50.1 with xdg-desktop-portal-gnome 50.0 accepted the keys in a desktop approval dialog. Compositor events hid and restored the bar with click-through on and off while a fullscreen Wayland fixture retained focus.

## FAIL-006 — GNOME cursor cue freezes over native Wayland windows

- **Reproduction.** In the Ubuntu ARM64 VM with GNOME Shell 50.1 and XWayland 24.1.10, show Finalsight with Cursor cue enabled over a native Wayland window. Move onto the Finalsight bar and then back onto the Wayland window.
- **Evidence.** On an isolated GNOME virtual monitor, `XQueryPointer` and `XFixesGetCursorImage` both reported `(520, 115)` over the XWayland bar. Both continued reporting `(520, 115)` after the compositor moved the pointer to `(300, 640)` and `(800, 650)` over native Wayland content.
- **Cause.** The cue read XWayland root coordinates. XWayland retains its last pointer position when the compositor routes pointer motion to a native Wayland surface.
- **Change.** The GNOME Shell extension provides live logical pointer coordinates through the session bus. The XWayland backend maps them to its root window. The cue hides when the extension becomes unavailable. The Ubuntu package enables the extension on launch if the cue is on and GNOME has discovered it.
- **Verification.** The extracted ARM64 package passed on GNOME Shell 50.1 with a native fullscreen GTK window. The cue followed compositor pointer motion in the solver, click-through mode and Preview. The GTK window retained focus. Hide, restore and extension disable passed. [Regression steps](wayland.md#gnome-cursor-cue)
