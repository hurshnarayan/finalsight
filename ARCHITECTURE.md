- `crates/core` owns JSON config, shared errors, and frame encoding. Resize in memory with Lanczos to at most 2048 px on the long edge. Encode JPEG at quality 92.
- `core::traits` defines synchronous capture and overlay contracts and shares `MonitorId`, `Rect`, and `RgbaImage` across backends.
- `core::shots` keeps up to 10 shots in capture order. It handles byte dedupe, FIFO eviction, drop and reset actions, and the 700 ms debounce.
- `core::inference` owns the Tokio worker, editable prompt, SSE and mock streams, cancellation, 30 s timeout, token counts, latency, and C++ extraction.
- `core::render` uses cosmic-text and tiny-skia for the scrollable panel, thumbnails, waiting state, status footer, and inline errors.
- `crates/capture-x11` is a compile-only placeholder.
- `crates/capture-wayland` reads one bounded frame from `grim` on niri or from GNOME's ScreenCast portal and GStreamer PipeWire source. Both paths keep frames in memory.
- `crates/capture-mac` requests Screen Recording permission and uses SCScreenshotManager on macOS 14+. On macOS 13 it takes one frame from SCStream and stops the stream.
- `crates/overlay-x11` owns the ARGB overlay for GNOME Wayland via XWayland.
- `crates/overlay-layer-shell` owns the experimental top-right overlay, shared-memory buffers, pointer input, and Wayland clipboard access. An empty Wayland input region enables click-through.
- `crates/overlay-mac` owns the nonactivating NSPanel, fullscreen Spaces behavior, click-through, and RegisterEventHotKey shortcuts.
- `crates/app` probes at runtime, reports capabilities at startup and via `--check`, and runs the synchronous hotkey, clipboard, and overlay loop. It owns the experimental `finalsight capture` socket.

## Status and requirements

The module plan describes the target architecture. The workspace has JSON settings, an in-memory shot buffer, and a macOS backend for user-triggered capture, hotkeys and a status panel. finalsight is for users who want a desktop panel that explains an algorithm problem shown on a web page. Capturing, streaming, hiding and copying must preserve the browser's fullscreen state, tab and focus. Actual browser blur behavior is a desktop acceptance gate.

The first target is macOS 13+ on Apple silicon and Intel. Experimental Wayland starts with niri on Linux. An ARM64 Linux build supports VM testing on Apple silicon. Verify behavior on each hardware and OS combination before advertising support. Wayland capabilities depend on the compositor and portal versions. Low idle CPU, bounded capture memory and prompt input response matter on both targets.

## Lifecycle and concurrency

Load settings and probe capabilities once per startup or `--check`. The app runs under ordinary desktop user privileges with native APIs. macOS waits for registered hotkeys. Wayland waits for compositor bindings through the `finalsight` control socket. One capture event collects one frame, resizes and compresses it, then updates the session. Identical consecutive shots are deduped. Explicit Send submits the ordered buffer. Mock mode delivers ready chunks through the same SSE parser.

The app owns the synchronous UI loop, session and panel state. An inference worker owns a single-thread Tokio runtime and the HTTP stream. Its mailbox retains only the latest request. Replacing or clearing it drops the active HTTP future. An accepted new JPEG or a session edit invalidates the current response. The UI ignores events from an earlier request revision. Release captured frames, registered shortcuts, requests and graphics resources on completion, cancellation or shutdown. Report permission, capture and inference failures inline when possible. Use startup diagnostics when the panel is unavailable.

The buffer retains JPEGs in capture order and replaces the oldest entry at capacity. The core represents the optional 700 ms debounce as a deadline. The current macOS and Wayland flows send only on request. Snapshots share immutable JPEG bytes with the buffer so a network worker can own them without copying the entire session.

## Data and service boundaries

The current product design uses in-memory screenshots and response state, JSON settings, and optional diagnostics. Mock mode makes no network requests. With live inference, a user-triggered send or settle posts the buffered JPEGs and editable prompt to the configured OpenAI-compatible endpoint. The provider receives screen contents. Only an explicit copy action writes generated code to the clipboard.

Hosted and local endpoints use the same integration. Additional services need a product reason and the evaluation in [AGENTS.md](AGENTS.md). Document the endpoint, data received, retention and user controls before shipping. Use secure transport for remote endpoints and protect credentials. Keep screenshot contents, credentials and model output out of diagnostics. The request deadline is 30 s. Cancellation and no automatic retry are the starting policy for avoiding duplicate work and charges. Revisit rate limits, error handling and budgets if usage warrants it.

Development and standalone builds use `config.json` beside the executable. First run publishes complete defaults without overwriting a file another instance just created. Saves validate before atomically replacing settings. `apiKey` is an empty compatibility field. Real keys come from the `FINALSIGHT_API_KEY` environment variable and request errors omit the endpoint URL and provider body. Live requests use HTTPS except for loopback and reject redirects. Live inference reads `system_prompt.txt` beside the executable, with an embedded default for first use. A signed macOS bundle needs an isolated writable settings location outside its signed files before packaging.

The Ubuntu package uses the `finalsight-dev` executable name to keep settings and the control socket separate from portable builds. It stores `config.json`, `lens.key`, and optional `system_prompt.txt` under `$XDG_CONFIG_HOME/finalsight-dev` or `~/.config/finalsight-dev`. The app-menu launcher opens the bar or restores the existing instance.

## Dependencies and performance

The shared contracts use `image` 0.25.6 for `RgbaImage`, Lanczos resizing and JPEG encoding. Config uses `serde` and `serde_json`. Inference uses reqwest and Tokio. The shared renderer uses cosmic-text for system-font layout and a bounded glyph cache, and tiny-skia to paint the rounded background and accent border. It renders a fixed viewport. Wheel events scroll the response while the numbered previews and footer stay fixed. Thumbnail previews are derived once per retained JPEG and released on eviction or reset. Validate each dependency and the Rust 1.80 minimum when adding it. Use target cfg for platform code and retain a single workspace.

Release the source image after encoding. Keep at most ten compressed shots and allow only one current request. Measure encode costs, memory under a full buffer, idle CPU, startup, overlay latency and teardown. See [benchmarks/README.md](benchmarks/README.md). Current resource targets are design bounds until measured.

## Build channels

Stable builds use `target/release`. Experimental builds enable `experimental` and use `target/experimental/release`. Both read their compiled version (`env!("CARGO_PKG_VERSION")`) from `Cargo.toml`, reporting `finalsight <version> (<channel>)` via `--version` (`stable`, `dev`, or `experimental`) and showing `Version <version>` in Settings. Unreleased, dev, and experimental builds/releases use `-dev` (`vx.x.x-dev` / `vx.x.x-dev.N`), while approved stable releases use bare `vx.x.x` only. `just verify-stable` runs [scripts/verify_stable_release.sh](scripts/verify_stable_release.sh) and rejects `-dev`, `(dev)`, and `(experimental)` builds. Future bundles must use distinct identities and preferences.

- **Automated `-dev` release packaging & distribution:** Pushing a `v*-dev*` tag on `experiment/wayland-port` triggers [.github/workflows/release-dev.yml](.github/workflows/release-dev.yml) across `ubuntu-24.04` (`amd64`) and `ubuntu-24.04-arm` (`arm64`) to run workspace checks and attach Ubuntu `.deb` installers (`finalsight-dev_<ver>_<arch>.deb`), portable `.tar.gz` binaries, a source tarball, and `SHA256SUMS.txt` directly to GitHub Releases. On macOS, `hurshnarayan/homebrew-tap` serves `brew install hurshnarayan/tap/finalsight-dev` (`brew trust hurshnarayan/tap` on first tap).

## Trait contracts

- `Capture::grab` takes a `MonitorId` and optional window `Rect`. It returns one `RgbaImage` or an error. With no usable window bounds it captures the selected monitor. niri captures the selected output. GNOME captures the authorized window or display.
- `Overlay::show` borrows a rendered `RgbaImage`. `show`, `hide` and `set_click_through` are synchronous and fallible. They preserve the focused app. The app displays recoverable errors inline when the panel is available.
- The UI owns capture and panel state. The inference worker streams updates back to the UI. The shared encoder frees the full-resolution frame after encoding.

## macOS

The capture backend checks Screen Recording access and selects the capture API once at startup. Normal launch requests permission when needed. `--check` reports permission status without prompting. The app selects the cursor's display when a hotkey arrives. When enabled, it looks for an on-screen window owned by the frontmost app and clips the bounds to that display. If it finds no usable window, it captures the display. The capture filter excludes finalsight windows from its own shots.

One worker receives capture events, grabs a frame, and encodes the JPEG before posting it back to the main queue. It waits for user-triggered work and uses a bounded request queue. The overlay crate owns RegisterEventHotKey registrations and panel calls. AppKit runs on the main thread and Carbon delivers only registered shortcuts. The `objc2` bindings own native references, `block2` owns completion callbacks, and `dispatch2` handles callback queues. The approved Foundation, Core Graphics, Core Media and Core Video bindings provide geometry, display selection and access to the pixel buffers.

- `.borderless` removes standard window controls. `.nonactivatingPanel` lets the panel appear while the browser stays active.
- `.statusBar` puts the panel above ordinary windows. `.canJoinAllSpaces` lets it follow Spaces. `.fullScreenAuxiliary` permits it in a fullscreen Space. `.stationary` keeps its position during Space transitions.
- `hidesOnDeactivate = false` keeps the panel visible while the browser is active. `becomesKeyOnlyIfNeeded = true` limits implicit key-window changes. The native panel subclass rejects main and key windows. Its image view forwards wheel events when pointer input is enabled.
- `ignoresMouseEvents = true` sends clicks through to the browser. `LSUIElement = true` keeps the bundled app out of the Dock and app switcher.
- Set `NSWindow.sharingType = .none` before showing the panel for legacy window sharing. Apple documents `.none` as a legacy value macOS no longer uses. Modern ScreenCaptureKit sources can include the panel. Any recorder exclusion depends on the capture source and its filters. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source)

## Wayland

The `experimental` app reads the focused output from niri IPC at startup and binds the overlay and `grim` to that output. The app probes layer-shell, output capture, and clipboard data control once. A worker reads one frame from `grim` stdout through a bounded process deadline and encodes it in memory. The niri session controls shortcuts using a private Unix socket. The synchronous loop waits for Wayland, socket, and worker events. Explicit Send submits the buffered images.

- The layer-shell `overlay` layer places the panel above normal surfaces. Top and right anchors position it in the corner. An exclusive zone of zero keeps the underlying layout intact. Keyboard interactivity `none` leaves keyboard focus with the browser.
- The panel assigns an empty input region for click-through. A null region accepts pointer input across the surface.
- **Plain-English overview on GNOME (Ubuntu & Fedora):** On Linux GNOME, normal apps cannot simply flip an OS switch to hide from screen recorders like on macOS or Windows. Instead, Finalsight keeps keyboard focus on your browser/editor (`override_redirect` X11/XWayland windows with `InputHint = false`), keeps all messages inside its own bar instead of desktop popups, and protects visibility using three layers:
  - **Layer 1 — Auto-hide on screen share (stock Fedora & Ubuntu GNOME Wayland, plus GNOME X11; ON by default):** Our bundled GNOME extension (`integrations/gnome-shell/finalsight-cursor@hurshnarayan.github.io`) watches GNOME’s screen-sharing status (`screenSharing`, `screenRecording`, and `RemoteAccessController`). The instant a full-monitor share or uncertain recording starts, both the overlay bar and cursor dot hide automatically (`actor.hide()`), returning when sharing stops or the recorder crashes. Sharing just one browser/editor window leaves Finalsight visible, and pressing `Ctrl+Shift+V` (**Peek**) shows it for 5 seconds during a share before re-hiding.
  - **Layer 2 — Hide from screenshots & area shares (GNOME Wayland only):** Attaches a Wayland compositor paint filter (`Clutter.Effect` between `stage` `before-paint` / `after-paint`) so off-screen captures like `Print Screen` and area recordings omit both the bar and cursor dot even while you still see them on screen. (Full-monitor video streams copy the screen directly, which is why Layer 1 covers them.)
  - **Layer 3 — Always-visible video exclusion (optional patched Mutter only, Wayland):** Stock Ubuntu and Fedora do **not** include this by default. If you manually install a patched Mutter build (`org.gnome.Mutter.CaptureExclusion`), Finalsight connects at startup (`ExcludeClient` + `_MUTTER_EXCLUDE_FROM_CAPTURE` on Wayland), tells Layer 1 not to hide, and stays visible on your screen while staying invisible in recordings. (Upstream `mutter!5466` / `gnome-shell!4543` track native exclusion flags for future GNOME versions.)
  - **If the extension is off:** Everything warns clearly in `finalsight-dev --check` and **Settings → Privacy**, which offers a one-click **Fix extension** button (`just linux install` also installs and enables it).
- **What runs on each Linux distro / compositor right now:**
  - **Fedora GNOME Wayland (GNOME 46–50, e.g. GNOME 49) & stock Ubuntu GNOME Wayland (24.04–26.04):** Runs `Layer 1 + Layer 2` out of the box via `"shell-version": ["46", "47", "48", "49", "50"]`.
  - **Ubuntu with manually patched Mutter (`leandrodaf/gnome-hide-from-capture`):** Runs `Layer 3` (+ `Layer 2` for screenshots).
  - **GNOME X11 (`XDG_SESSION_TYPE=x11`):** Explicitly skips `Layer 2` and `Layer 3` (which require Wayland), keeps `Layer 1` auto-hide running, and reports X11 honestly in `GetState()`, `--check`, and **Settings → Privacy**.
  - **niri Wayland:** Uses `wlr-layer-shell` (`namespace = "lens"`) with niri's `block-out-from "screen-capture" kind="hide"` rule.
- **Simple workarounds without patches or auto-hide:** Share a single browser window or tab instead of the whole screen, place Finalsight on Monitor 1 while sharing Monitor 2 (Mutter streams each monitor separately), or press `Ctrl+Shift+O` to dial glass opacity down to `5%–10%`.
- The GNOME UI schedules animation frames only while processing, a spring is settling, or the cursor cue is visible. One-shot feedback wakes on expiry. Hidden and settled views wait for input and worker events.
- The GNOME bar maps before ScreenCast authorization. The first capture and **Settings → Capture source** can open the picker. Cancelling a source change preserves the previous session. The capture worker authorizes a replacement in a private GLib context, then swaps sessions after grant. It requests a fresh authorized PipeWire connection and reads one PNG per capture. For display capture, the overlay briefly unmaps during its own capture (`portal_source == Some(true)`). The app takes screenshots only on explicit capture commands. GIO owns D-Bus transport and GStreamer owns the PipeWire frame conversion.
- Layer-shell controls placement and input. The compositor decides which surfaces appear in full-output capture. [Wayland image capture protocol](https://wayland.app/protocols/ext-image-copy-capture-v1)

For capture exclusion, test a layer-shell surface with namespace `lens` on a niri build containing commit `689c1e9`. The rule below omits that surface from niri's screen capture render while keeping it visible on the display. Released niri 26.04 supports blacking out the surface. Hyprland 0.57.2 also draws a black rectangle for a layer marked `no_screen_share` in monitor capture. [niri layer rules](https://niri-wm.github.io/niri/Configuration%3A-Layer-Rules.html#block-out-from) · [niri implementation](https://github.com/niri-wm/niri/commit/689c1e914a5af782a476e433b79c15554bf5a312) · [Hyprland 0.57.2 capture code](https://github.com/hyprwm/Hyprland/blob/v0.57.2/src/managers/screenshare/ScreenshareFrame.cpp#L262)

```kdl
layer-rule {
    match namespace="^lens$"
    block-out-from "screen-capture" kind="hide"
}
```

Verify OBS PipeWire display capture and a compositor screenshot while the panel stays visible over a focused fullscreen browser. A successful capture shows the browser content underneath with no overlay or black rectangle. Record exact compositor, portal, OBS and screenshot tool versions. Linux desktop acceptance is pending.

## X11

Stand-alone non-GNOME X11 backends (`capture-x11`, global X11 hotkeys) remain compile-only placeholders. GNOME X11 sessions run the XWayland/X11 overlay with Layer 1 extension auto-hide (`--check` reports X11 session status honestly with Layers 2 and 3 skipped).

## Platform comparison: what works, what doesn't, and trade-offs

This table summarizes what works today across macOS and Linux, what does not, and the exact trade-offs to expect. Linux runtime behavior below was compiled and validated on macOS; live desktop verification on Ubuntu and Fedora hardware is still pending.

| Platform / Session | Invisible while visible to you? | Screenshots & area capture | Focus, taskbar, dock & hotkeys | Honest downsides & trade-offs |
| --- | --- | --- | --- | --- |
| **macOS** (`feature/cursor-cue` · `lens`) | **Yes on legacy APIs**, **limited on ScreenCaptureKit:** `NSWindow.sharingType = .none` hides from legacy capture, but modern ScreenCaptureKit (e.g. OBS Screen Capture) can still see the panel unless you share a single window. | Hidden from standard macOS window/legacy capture; verify your specific recorder before a call. | **Works:** Non-activating floating panel (`NSPanel`), never steals keyboard focus, global hotkeys, `5%–100%` glass opacity (`Ctrl+Shift+O` / `-` / `=`). | ScreenCaptureKit ignores `.none` on modern macOS versions, so full-display ScreenCaptureKit streams can still reveal the overlay. |
| **Stock Ubuntu & Fedora GNOME (Wayland, GNOME 46–50)** (`experiment/wayland-port`) | **No on full-monitor streams; auto-hides instead (`Layer 1`).** **Yes on single-window/tab shares** and **2nd-monitor shares**. | **Hidden (`Layer 2`):** Extension `Clutter.Effect` keeps bar and cursor cue out of `Print Screen` and area shares while visible. | **Works:** Non-activating `override_redirect` XWayland bar & cursor cue, never steals focus, hidden from dock/Alt+Tab, in-bar toasts (no desktop popups), `Ctrl+Shift+V` Peek. | Full-monitor video cannot stay visible to you and invisible in the recording simultaneously without patching Mutter. Pressing `Ctrl+Shift+V` (**Peek**) shows the overlay for 5 seconds, **and those 5 seconds will appear in a full-monitor recording** while you read it. Requires our bundled extension (on by default; warns in `--check` and **Settings → Privacy** if off). Live Ubuntu/Fedora run pending. |
| **Ubuntu GNOME Wayland + Patched Mutter (`Layer 3`)** | **Yes:** `org.gnome.Mutter.CaptureExclusion` hides all overlay windows in the compositor stream while keeping them visible to you. | **Hidden (`Layer 2` + Mutter exclusion):** Area captures and `Print Screen` stay clean. | **Works:** Same focusless bar, cursor cue, hotkeys, and Peek; Layer 1 stops auto-hiding automatically when `Effective == true`. | **Manual, brittle setup:** Not included in stock Ubuntu or Fedora. Requires `sudo` and rebuilding Mutter from source (~3–8 minutes) pinned to an exact Mutter version (e.g., Ubuntu 24.04 Mutter 46.2). Not portable across distro upgrades, gets overwritten by Mutter security/system updates, and does not apply on X11. |
| **Ubuntu & Fedora GNOME (X11)** (`XDG_SESSION_TYPE=x11`) | **No (`Layer 1` auto-hide only):** Hides automatically on screen shares; single-window shares stay visible. | **Visible when not auto-hidden (`Layer 2` skipped):** GNOME X11 lacks Wayland stage paint interception. | **Works:** `override_redirect` + `InputHint = false` keeps focus on your browser/editor; `GetState()`, `--check`, and **Settings → Privacy** report X11 honestly. | Both `Layer 2` (screenshot exclusion) and `Layer 3` (patched Mutter) are Wayland-only and explicitly skipped. Live X11 GNOME test pending. |
| **Linux `niri` (Wayland)** (`experiment/wayland-port`) | **Yes:** `wlr-layer-shell` (`namespace = "lens"`) with `block-out-from "screen-capture" kind="hide"` hides the overlay from full recordings while keeping it visible on your screen. | **Hidden** (subject to `niri` build containing commit `689c1e9`; older builds black out the surface). | **Works:** `overlay` layer, empty input click-through, `keyboard-interactivity = none`, `grim` capture. | Requires the `niri` Wayland compositor instead of stock GNOME; live `niri` + OBS capture acceptance pending. |

### Key practical takeaways

1. **Why GNOME hides instead of staying invisible on full-monitor share:** Linux has no built-in OS flag like macOS or Windows to omit a window from a full-screen compositor scanout stream while keeping it visible on your screen. `Layer 1` makes the safe trade-off on stock Ubuntu and Fedora: disappear automatically when sharing starts (or if detection is uncertain) so nothing leaks accidentally.
2. **Remember the Peek caveat:** `Ctrl+Shift+V` is strictly an emergency 5-second peek during an active full-monitor share—because the bar becomes visible on screen during a scanout stream, **anyone watching a full-monitor recording sees it during those 5 seconds**.
3. **Best zero-patch ways to stay visible AND hidden on stock GNOME:** Share a single browser window or tab instead of the entire screen, or put Finalsight on Monitor 1 while sharing Monitor 2.
4. **Everything else still works cleanly:** Even without `Layer 3` patched Mutter, focus isolation (`override_redirect`, zero focus stealing), multi-monitor screenshot capture, Gemini AI problem solving, `5%–100%` opacity dimming (`Ctrl+Shift+O`), cursor cue positioning, and in-bar alerts work as designed.
