# lens — build spec

Original product brief. See [ARCHITECTURE.md](ARCHITECTURE.md) for current backend order and [AGENTS.md](AGENTS.md) for current development and service policy.

Build a lightweight desktop contest overlay in Rust, cross-platform, for competitive programming contests that run in a browser in enforced fullscreen. Codename: **"lens"**.

## TARGETS

Linux x86_64 (X11 primary, Wayland secondary) and macOS 13+ (aarch64 + x86_64). One Cargo workspace, three platform backends, shared core. Target under ~1400 lines. No GUI toolkit. No browser extension. No drivers. No injection. No root/admin.

## PURPOSE

While the browser is fullscreen on a contest page, one hotkey captures a full-screen shot and appends it to a shot buffer for the current problem. The user scrolls the page and captures again as many times as needed. The buffer is sent to a vision LLM, which locates the statement in the shots and streams back an approach + solution into a translucent always-on-top overlay. The browser must never lose focus, never change tab, never leave fullscreen, never see a blur event.

There is no crop tool and no saved regions. Every shot is the whole screen.

## NON-GOALS

- No region picker, no crop rectangles, no OCR of the user's own code as a separate path
- No audio, no mic, no continuous capture loop, no auto-detection
- The initial workflow needs only capture, an overlay, and configured inference. Evaluate additional services against the project service and data-handling policy.
- No code execution, no test running
- No multi-monitor management beyond "the monitor with the cursor"

## WORKSPACE LAYOUT

```
crates/core              traits, config, shot buffer, debounce, HTTP/SSE, render
crates/capture-x11
crates/capture-wayland
crates/capture-mac
crates/overlay-x11
crates/overlay-layer-shell
crates/overlay-mac
crates/app               binary, runtime backend probe
```

Probe at runtime, not build time, so one binary per OS works everywhere. Print the selected backend on startup.

## CAPTURE

Trait: `fn grab(&self, monitor: MonitorId, window: Option<Rect>) -> Result<RgbaImage>`
One frame per invocation, no retained session.

- Capture the whole monitor containing the cursor. Config flag `captureWindowBounds` (default true on X11/macOS): if set, use the focused window's bounds instead, falling back to the full monitor — this drops desktop clutter. Wayland always uses the full monitor.
- X11: XShmGetImage on root. Wayland: `grim` first, portal Screenshot (interactive=false) as fallback. macOS: SCScreenshotManager on the cursor's display; request Screen Recording permission on first run with clear instructions on denial.
- Downscale so the long edge is at most 1568px, then JPEG-encode at quality 80. Full-res PNGs are too heavy for a multi-shot buffer. Keep aspect ratio, use Lanczos.
- Free the source frame immediately after encode.

## SHOT BUFFER

Per-problem session, in memory only, max 10 shots, FIFO eviction past 10.

- A capture appends and marks the buffer dirty. A 700ms debounce timer then fires one request containing every shot in order. Rapid scroll-and-fire coalesces into one request instead of five.
- Byte-compare against the previous shot; if identical, skip the append and show a brief "already captured" toast.
- Shots are ordered top-to-bottom in document order and the model is told so.
- Ctrl+Shift+Backspace drops the newest shot, Ctrl+Shift+N clears the session.
- Overlay shows a small thumbnail strip with indices and a count, so the user knows what's in the buffer.

## INFERENCE

POST the JPEG buffer in order to an OpenAI-compatible `/v1/chat/completions` with SSE streaming. Read `apiBaseUrl` and `model` from config. Keep the `apiKey` placeholder empty and supply `LENS_API_KEY` at launch. Read the system prompt from an editable `system_prompt.txt` beside the executable, with a built-in default:

> "You are solving a competitive programming problem. You are given several full-screen screenshots of the same browser page, in top-to-bottom document order. Ignore browser chrome, tabs, sidebars and unrelated UI. Locate the problem statement, read all of it across all screenshots, and ignore anything that is not the problem or the user's code. Then give (1) a 2-3 line approach, (2) complexity, (3) complete correct code in C++17. Be terse. No preamble."

Cancellation: a new capture aborts the in-flight request. 30s timeout. Strip fenced code into a copyable buffer for Ctrl+Shift+A.

## OVERLAY

Trait: `show(content)`, `hide()`, `set_click_through(bool)`.
Borderless, dark translucent (~82%), rounded, 1px accent border, monospace for code blocks, scrollable, shimmer while waiting, footer with shot count, model, latency, tokens.

Window flags — this is the whole point, get them exact:

- **X11:** `override_redirect=1`, `_NET_WM_STATE_ABOVE`, `_NET_WM_STATE_SKIP_TASKBAR`, `_NET_WM_STATE_SKIP_PAGER`, `_NET_WM_WINDOW_TYPE_UTILITY`, 32-bit ARGB visual, XShape for the rounded region. Never `XSetInputFocus`.
- **Wayland:** wlr-layer-shell, layer `overlay`, anchor top-right, exclusive zone 0, keyboard interactivity `none`.
- **macOS:** NSPanel, `.borderless | .nonactivatingPanel`, `level = .statusBar`, `collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]`, `hidesOnDeactivate = false`, `becomesKeyOnlyIfNeeded = true`, `NSWindow.sharingType = .none`, Info.plist `LSUIElement = true`.
- **Click-through:** empty XShape input region / empty `wl_surface` input region / `ignoresMouseEvents = true`.
- Never activate, never focus, never raise the browser.

### Screen recording limitations

- **macOS:** Set `NSWindow.sharingType = .none` before showing the panel. Apple calls `.none` a legacy value macOS no longer uses. ScreenCaptureKit-based sources such as OBS macOS Screen Capture can include the panel. Verify each recording source and report the result. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source)
- **Wayland:** The compositor includes the visible layer-shell overlay in the composited output. Full-output recordings are expected to show it. Layer-shell has no client flag that excludes the surface. GNOME lacks layer-shell and uses the planned floating-window fallback where the compositor permits it. [Wayland image capture protocol](https://wayland.app/protocols/ext-image-copy-capture-v1)
- **Windows:** The equivalent to evaluate for a future backend is `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)` on the app's own top-level window. Windows 10 version 2004 and later support that value for compatible capture sources. Windows is outside the current backend scope. [Microsoft Win32](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-setwindowdisplayaffinity)

## HOTKEYS

Ctrl+Shift+Space capture, Ctrl+Shift+Enter force-send now, Ctrl+Shift+Backspace drop last shot, Ctrl+Shift+N new session, Ctrl+Shift+X hide, Ctrl+Shift+C toggle click-through, Ctrl+Shift+A copy last code block, Ctrl+Shift+Q quit.

- X11: XGrabKey. macOS: RegisterEventHotKey (no Accessibility needed).
- Wayland: GlobalShortcuts portal; if unsupported, print the exact keybind snippet for Hyprland/Sway/KDE and listen on a Unix socket for `lens capture`.

## ROBUSTNESS

- All unsafe FFI isolated per backend crate, documented.
- Errors render inline in the overlay, never as a modal.
- `lens --check` probes OS/compositor/permissions, prints the backend and every degraded capability. Run first.
- No logs on disk unless config says so. Shots never touch disk.

## CONFIG

JSON beside the binary, defaults written on first run: apiBaseUrl, apiKey, model, captureWindowBounds, maxShots, fontSize, opacity, hotkeys. Hotkeys overridable.

## DELIVERABLES

1. Full source tree.
2. Makefile + build.sh: `cargo build --release`, strip, `.desktop` file with `Terminal=false`, macOS `.app` bundle with the LSUIElement plist.
3. README: build, permission grants, hotkey list, config reference, and an honest "Wayland and GNOME limitations" section (GNOME has no layer-shell; the overlay becomes an unmanaged floating window there).
4. MOCK MODE (config flag): skip network, stream a canned response so the overlay and buffer are testable with no API key.
5. Acceptance checklist: browser stays fullscreen; no blur fired (verify with a console.log on blur); overlay absent from Alt+Tab / Cmd+Tab / taskbar / Dock; hotkeys work while browser is focused; 10-shot buffer evicts correctly; identical-shot dedupe works; debounce coalesces 5 rapid captures into 1 request; hide/show round-trips 50 times; click-through passes clicks through. Record overlay visibility in OBS with the OS, compositor where applicable, OBS version, and capture source. On macOS test display and browser-window capture separately. Expect the visible overlay in Wayland full-output capture.

## CONSTRAINTS

Rust 1.80+, edition 2021. Deps: reqwest, serde, tokio, x11rb, smithay-client-toolkit, objc2 + objc2-app-kit + objc2-screen-capture-kit, image, cosmic-text, tiny-skia, softbuffer, arboard. No async fn in the UI path. No unwrap on FFI. Every backend must compile on every OS via cfg.

**Build order:** start with a 12-line module plan, then the traits, then X11 end to end, then macOS, then Wayland, then the app wiring.

## ADDENDA (typed by user)

- **UI/UX:** just like [cluely.com](https://cluely.com/) — dark-only palette (#0A0A0A–#111111 bg, #1A1A1A surfaces, #222 borders), white primary / #888–#AAA secondary text, violet accent (#6C5CE7–#A78BFA), Inter/SF Pro-style sans for prose (600–700 headings), monospace for code, 12–16px radii, minimal shadows, dark glassmorphism/frosted-glass overlay.
- **Tooling:** use **mise** (toolchains — rust + bun pinned in `mise.toml`), **justfile** (tasks), and **bun** for JS dependencies only. No JS dependencies exist yet; `package.json` records the convention.
