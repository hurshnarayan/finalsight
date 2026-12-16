# Significant failures and limitations

Keep each record open until the original reproduction passes and relevant regression coverage exists. Use unresolved, mitigated, fixed or unverified to describe the evidence.

## FAIL-001 — macOS 13 one-shot capture API

- **Status.** Unresolved for the planned macOS 13 target. Severity is release-blocking for advertised macOS 13 capture.
- **Expected.** A screenshot hotkey captures one frame on macOS 13+.
- **Evidence.** Inspect `SCScreenshotManager.h` in the macOS SDK for `API_AVAILABLE(macos(14.0))`. The screenshot manager was introduced in macOS 14. The scaffold has no working capture implementation or runtime reproduction yet.
- **Investigation.** A one-frame `SCStream` fallback is proposed. No fix has been implemented.
- **Verification.** Capture a frame, deny permission, retry and quit on real macOS 13 hardware. Verify resources are released and the browser retains focus. Add regression coverage of runtime capability selection.

## FAIL-002 — Portal capture and memory-only shots

- **Status.** Unresolved on Wayland compositors that need file-backed portal capture. Severity is release-blocking for claiming screenshot support on those configurations.
- **Expected.** The fallback supplies a frame while preserving the memory-only capture contract.
- **Evidence.** The Screenshot portal supplies a URI. A file-backed URI implies a screenshot file already exists. There is no Wayland runtime verification in this scaffold.
- **Investigation.** The current plan uses `grim` stdout and reports file-backed portal capture as degraded. The GNOME fullscreen overlay also requires separate compositor verification.
- **Verification.** Exercise capability reporting with and without `grim` and the portal on real compositor sessions. Verify any supported fallback keeps frames off disk. Add a regression check for the degraded case.

## FAIL-003 — Recorder visibility is capture-source dependent

- **Status.** Platform limitation. Actual lens panel behavior is unverified until M3 and M7. Blocks claims of universal recording exclusion.
- **Evidence.** Apple calls `NSWindow.SharingType.none` legacy and unused. OBS macOS Screen Capture uses ScreenCaptureKit. Wayland full-output capture reads the composited output through the compositor. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source) · [Wayland image capture protocol](https://wayland.app/protocols/ext-image-copy-capture-v1)
- **Verification.** Show the lens panel over a fullscreen browser. In OBS, record the display, then record the browser window with the applicable source. Record the OS, compositor where applicable, OBS version, source and whether the panel appears. A visible panel in Wayland full-output capture is an expected result.
