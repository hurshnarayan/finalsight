- `crates/core` owns JSON config, shared errors, and frame encoding. Resize in memory with Lanczos to at most 2048 px on the long edge. Encode JPEG at quality 92.
- `core::traits` defines synchronous capture and overlay contracts and shares `MonitorId`, `Rect`, and `RgbaImage` across backends.
- `core::shots` keeps up to 10 shots in capture order. It handles byte dedupe, FIFO eviction, drop and reset actions, and the 700 ms debounce.
- `core::inference` owns the Tokio worker, editable prompt, SSE and mock streams, cancellation, 30 s timeout, token counts, latency, and C++ extraction.
- `core::render` uses cosmic-text and tiny-skia for the scrollable panel, thumbnails, waiting state, status footer, and inline errors.
- `crates/capture-x11` is a compile-only placeholder.
- `crates/capture-wayland` uses `grim` via stdout behind `experimental`. Probe the Screenshot portal and report file-based capture as unavailable under the memory-only rule.
- `crates/capture-mac` requests Screen Recording permission and uses SCScreenshotManager on macOS 14+. On macOS 13 it takes one frame from SCStream and stops the stream.
- `crates/overlay-x11` is a compile-only placeholder.
- `crates/overlay-layer-shell` owns the experimental top-right overlay, GlobalShortcuts portal, and GNOME floating fallback. An empty Wayland input region enables click-through.
- `crates/overlay-mac` owns the nonactivating NSPanel, fullscreen Spaces behavior, click-through, and RegisterEventHotKey shortcuts.
- `crates/app` probes at runtime, reports capabilities at startup and via `--check`, and runs the synchronous hotkey, clipboard, and overlay loop. It owns the experimental `lens capture` socket.

## Status and requirements

The module plan describes the target architecture. The workspace has JSON settings, an in-memory shot buffer, and a macOS backend for user-triggered capture, hotkeys and a status panel. lens is for users who want a desktop panel that explains an algorithm problem shown on a web page. Capturing, streaming, hiding and copying must preserve the browser's fullscreen state, tab and focus. Actual browser blur behavior is a desktop acceptance gate.

The first target is macOS 13+ on Apple silicon and Intel. Experimental Wayland comes next on Linux x86-64. Verify the macOS 13 capture path and behavior on each hardware and OS combination before advertising support. Wayland capabilities depend on the compositor and portal versions. Low idle CPU, bounded capture memory and prompt input response matter on both targets.

## Lifecycle and concurrency

Load settings and probe capabilities once per startup or `--check`. The app runs under ordinary desktop user privileges with native APIs. After registering shortcuts, it waits for hotkeys or the experimental `lens capture` socket. The 700 ms debounce is the only timer that schedules application work. There is no page detection, polling or automatic capture. One capture event collects one frame, resizes and compresses it, then updates the session. Identical consecutive shots are deduped. The debounce or send hotkey submits the ordered buffer. Mock mode delivers ready chunks through the same SSE parser. A static gradient appears while waiting and changes only when an event updates the panel.

The app owns the synchronous UI loop, session and panel state. An inference worker owns a single-thread Tokio runtime and the HTTP stream. Its mailbox retains only the latest request. Replacing or clearing it drops the active HTTP future. An accepted new JPEG or a session edit invalidates the current response. The UI ignores events from an earlier request revision. Release captured frames, registered shortcuts, requests and graphics resources on completion, cancellation or shutdown. Report permission, capture and inference failures inline when possible. Use startup diagnostics when the panel is unavailable.

The buffer retains JPEGs in capture order and replaces the oldest entry at capacity. A new shot or dropping a shot while others remain sets the debounce deadline. A consecutive duplicate leaves the deadline intact. Force-send consumes the deadline and takes a snapshot immediately. Clearing the session or dropping its final shot cancels the deadline. The macOS app rearms one nonrepeating AppKit timer for this deadline. Snapshots share immutable JPEG bytes with the buffer so a network worker can own them without copying the entire session.

## Data and service boundaries

The current product design uses in-memory screenshots and response state, JSON settings, and optional diagnostics. Mock mode makes no network requests. With live inference, a user-triggered send or settle posts the buffered JPEGs and editable prompt to the configured OpenAI-compatible endpoint. The provider receives screen contents. Only an explicit copy action writes generated code to the clipboard.

Hosted and local endpoints use the same integration. Additional services need a product reason and the evaluation in [AGENTS.md](AGENTS.md). Document the endpoint, data received, retention and user controls before shipping. Use secure transport for remote endpoints and protect credentials. Keep screenshot contents, credentials and model output out of diagnostics. The request deadline is 30 s. Cancellation and no automatic retry are the starting policy for avoiding duplicate work and charges. Revisit rate limits, error handling and budgets if usage warrants it.

Development and standalone builds use `config.json` beside the executable. First run publishes complete defaults without overwriting a file another instance just created. Saves validate before atomically replacing settings. `apiKey` is an empty compatibility field. Real keys come from the `LENS_API_KEY` environment variable and request errors omit the endpoint URL and provider body. Live requests use HTTPS except for loopback and reject redirects. Live inference reads `system_prompt.txt` beside the executable, with an embedded default for first use. A signed macOS bundle needs an isolated writable settings location outside its signed files before packaging.

## Dependencies and performance

The shared contracts use `image` 0.25.6 for `RgbaImage`, Lanczos resizing and JPEG encoding. Config uses `serde` and `serde_json`. Inference uses reqwest and Tokio. The shared renderer uses cosmic-text for system-font layout and a bounded glyph cache, and tiny-skia to paint the rounded background and accent border. It renders a fixed viewport. Wheel events scroll the response while the numbered previews and footer stay fixed. Thumbnail previews are derived once per retained JPEG and released on eviction or reset. Validate each dependency and the Rust 1.80 minimum when adding it. Use target cfg for platform code and retain a single workspace.

Release the source image after encoding. Keep at most ten compressed shots and allow only one current request. Measure encode costs, memory under a full buffer, idle CPU, startup, overlay latency and teardown. See [benchmarks/README.md](benchmarks/README.md). Current resource targets are design bounds until measured.

## Build channels

Stable builds use `target/release`. Experimental builds enable `experimental` and use `target/experimental/release`. Both read their compiled version (`env!("CARGO_PKG_VERSION")`) from `Cargo.toml`, reporting `lens <version> (<channel>)` via `--version` and showing `Version <version>` in the Settings sidebar. Unreleased, dev, and experimental builds/releases use `-dev` (`vx.x.x-dev` or `vx.x.x-dev.N` tags, e.g., `0.1.0-dev`), while approved stable releases use bare `vx.x.x` only. `just verify-stable` checks the executable intended for stable packaging and rejects both `-dev` prerelease versions and the `experimental` channel. Future bundles must use distinct identities and preferences.

- **Automated `-dev` release packaging & distribution:** Pushing a `v*-dev*` tag on `feature/cursor-cue` triggers [.github/workflows/release-dev.yml](.github/workflows/release-dev.yml) on `macos-14` (`aarch64-apple-darwin`) to run checks and attach `.tar.gz`, `.zip`, and `SHA256SUMS.txt` to GitHub Releases. The companion Homebrew tap `hurshnarayan/homebrew-tap` provides `brew trust hurshnarayan/tap && brew install hurshnarayan/tap/finalsight-dev`.

## Trait contracts

- `Capture::grab` takes a `MonitorId` and optional window `Rect`. It returns one `RgbaImage` or an error. With no usable window bounds it captures the selected monitor. Wayland uses the full monitor.
- `Overlay::show` borrows a rendered `RgbaImage`. `show`, `hide` and `set_click_through` are synchronous and fallible. They preserve the focused app. The app displays recoverable errors inline when the panel is available.
- The UI owns capture and panel state. The inference worker streams updates back to the UI. The shared encoder frees the full-resolution frame after encoding.

## macOS

The capture backend checks Screen Recording access and selects the capture API once at startup. Normal launch requests permission when needed. `--check` reports permission status without prompting. The app selects the cursor's display when a hotkey arrives. When enabled, it looks for an on-screen window owned by the frontmost app and clips the bounds to that display. If it finds no usable window, it captures the display. The capture filter excludes lens windows from its own shots.

One worker receives capture events, grabs a frame, and encodes the JPEG before posting it back to the main queue. It waits for user-triggered work and uses a bounded request queue. The overlay crate owns RegisterEventHotKey registrations and panel calls. AppKit runs on the main thread and Carbon delivers only registered shortcuts. The `objc2` bindings own native references, `block2` owns completion callbacks, and `dispatch2` handles callback queues. The approved Foundation, Core Graphics, Core Media and Core Video bindings provide geometry, display selection and access to the pixel buffers.

- `.borderless` removes standard window controls. `.nonactivatingPanel` lets the panel appear while the browser stays active.
- `.statusBar` puts the panel above ordinary windows. `.canJoinAllSpaces` lets it follow Spaces. `.fullScreenAuxiliary` permits it in a fullscreen Space. `.stationary` keeps its position during Space transitions.
- `hidesOnDeactivate = false` keeps the panel visible while the browser is active. `becomesKeyOnlyIfNeeded = true` limits implicit key-window changes. The native panel subclass rejects main and key windows. Its image view forwards wheel events when pointer input is enabled.
- `ignoresMouseEvents = true` sends clicks through to the browser. `LSUIElement = true` keeps the bundled app out of the Dock and app switcher.
- Set `NSWindow.sharingType = .none` before showing the panel for legacy window sharing. Apple documents `.none` as a legacy value macOS no longer uses. Modern ScreenCaptureKit sources can include the panel. Any recorder exclusion depends on the capture source and its filters. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source)

## Wayland

This branch builds the primary macOS app; Linux support lives on branch `experiment/wayland-port` (`finalsight-dev`), using two desktop modes without ever taking keyboard focus away from your browser or editor:

- **niri Wayland:** Uses `wlr-layer-shell` (`namespace = "lens"`), `grim` in-memory screenshots, click-through input control, and niri’s `block-out-from "screen-capture" kind="hide"` rule so the overlay stays visible to you and invisible in recordings.
- **Ubuntu & Fedora GNOME (Wayland GNOME 46–50 and GNOME X11 fallback):** Normal Ubuntu and Fedora do not ship an OS "hide from recorder" switch, so Finalsight pairs focusless `override_redirect` X11/XWayland windows (`InputHint = false`, in-bar alerts instead of desktop popups) with our bundled GNOME extension (`shell-version` `46`–`50`) in three layers:
  - **Layer 1 (Wayland & X11):** Auto-hides both bar and cursor dot whenever a full-monitor or uncertain screen share starts, leaves single-window shares visible, and lets you peek for 5 seconds via `Ctrl+Shift+V`.
  - **Layer 2 (Wayland only):** Excludes the overlay and cursor dot from `Print Screen` screenshots and area captures without flickering.
  - **Layer 3 (optional patched Mutter only):** If you manually install patched Mutter (`org.gnome.Mutter.CaptureExclusion`) on Ubuntu, Finalsight stays visible on screen while invisible in recordings. Stock Ubuntu and Fedora run Layers 1 + 2 instead; GNOME X11 runs Layer 1 only and reports X11 honestly in `--check` and **Settings → Privacy**. [Wayland image capture protocol](https://wayland.app/protocols/ext-image-copy-capture-v1)

## X11

The workspace keeps the crate names reserved. This implementation track has no X11 capture, overlay, or hotkey FFI.

## Platform comparison: what works, what doesn't, and trade-offs

This table summarizes what works today across macOS and the Linux branch (`experiment/wayland-port`), what does not, and the honest trade-offs on each system.

| Platform / Session | Invisible while visible to you? | Screenshots & area capture | Focus, dock & hotkeys | Honest downsides & trade-offs |
| --- | --- | --- | --- | --- |
| **macOS** (`feature/cursor-cue` · `lens`) | **Yes on legacy APIs**, **limited on ScreenCaptureKit:** `NSWindow.sharingType = .none` hides from legacy capture, though modern ScreenCaptureKit (e.g. OBS Screen Capture) can still see the bar unless sharing a single window. | Hidden from legacy/window capture; test your specific recorder first. | **Works:** Non-activating `NSPanel`, never steals keyboard focus, global hotkeys, `5%–100%` opacity (`Ctrl+Shift+O` / `-` / `=`). | ScreenCaptureKit ignores `.none` on modern macOS versions, so full-screen ScreenCaptureKit captures can show the bar. |
| **Stock Ubuntu & Fedora GNOME (Wayland, GNOME 46–50)** (`experiment/wayland-port`) | **No on full-monitor streams; auto-hides instead (`Layer 1`).** **Yes on single-window/tab shares** and **2nd-monitor shares**. | **Hidden (`Layer 2`):** Extension `Clutter.Effect` hides bar and cursor dot from `Print Screen` and area shares while still visible to you. | **Works:** Non-activating `override_redirect` XWayland windows, never steals focus, no dock/Alt+Tab entry, in-bar notifications only. | Full-monitor video cannot stay visible on your screen and absent from the stream without patching Mutter. Pressing `Ctrl+Shift+V` (**Peek**) shows it for 5 seconds, **and those 5 seconds appear in a full-monitor recording**. Requires our bundled GNOME extension (`Settings → Privacy` warns if off). Live Ubuntu/Fedora testing is still pending. |
| **Ubuntu GNOME Wayland + Patched Mutter (`Layer 3`)** | **Yes:** `org.gnome.Mutter.CaptureExclusion` hides the overlay from recordings while visible to you. | **Hidden (`Layer 2` + Mutter exclusion):** Area captures and `Print Screen` stay clean. | **Works:** Same focusless bar, hotkeys, and Peek; Layer 1 stops auto-hiding when `Effective == true`. | **Manual, brittle setup:** Not shipped by stock Ubuntu or Fedora. Requires `sudo` and rebuilding Mutter from source (~3–8 minutes) for one exact Mutter version, breaks across distro upgrades, gets overwritten by Mutter updates, and does not work on X11. |
| **Ubuntu & Fedora GNOME (X11)** (`XDG_SESSION_TYPE=x11`) | **No (`Layer 1` auto-hide only):** Auto-hides on full screen shares; single-window shares stay visible. | **Visible when not auto-hidden (`Layer 2` skipped):** Wayland stage painting does not exist on X11. | **Works:** `override_redirect` + `InputHint = false` keeps focus on your browser/editor; `--check` and **Settings → Privacy** report X11 honestly. | Both `Layer 2` and `Layer 3` are Wayland-only and explicitly skipped. Live X11 GNOME testing is still pending. |
| **Linux `niri` (Wayland)** (`experiment/wayland-port`) | **Yes:** `wlr-layer-shell` (`namespace = "lens"`) + `block-out-from "screen-capture" kind="hide"` omits the bar from recordings while keeping it visible on your display. | **Hidden** (on `niri` builds with commit `689c1e9`; earlier builds black out the surface). | **Works:** Overlay layer, click-through input region, `keyboard-interactivity = none`, `grim` capture. | Requires running the `niri` Wayland compositor instead of stock GNOME; live `niri` acceptance test is still pending. |
