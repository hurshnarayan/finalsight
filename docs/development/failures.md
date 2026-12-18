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
