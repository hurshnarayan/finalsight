- `crates/core` owns JSON config, shared errors, and frame encoding. Resize in memory with Lanczos to at most 1568 px on the long edge. Encode JPEG at quality 80.
- `core::traits` defines synchronous capture and overlay contracts and shares `MonitorId`, `Rect`, and `RgbaImage` across backends.
- `core::shots` keeps up to 10 shots in capture order. It handles byte dedupe, FIFO eviction, drop and reset actions, and the 700 ms debounce.
- `core::inference` owns the Tokio worker, editable prompt, SSE and mock streams, cancellation, 30 s timeout, token counts, latency, and C++ extraction.
- `core::render` uses cosmic-text and tiny-skia for the scrollable panel, thumbnails, shimmer, status footer, and inline errors.
- `crates/capture-x11` is a compile-only placeholder.
- `crates/capture-wayland` uses `grim` via stdout behind `experimental`. Probe the Screenshot portal and report file-based capture as unavailable under the memory-only rule.
- `crates/capture-mac` requests Screen Recording permission and uses SCScreenshotManager on macOS 14+. The proposed macOS 13 path takes one frame from SCStream and stops the stream.
- `crates/overlay-x11` is a compile-only placeholder.
- `crates/overlay-layer-shell` owns the experimental top-right overlay, GlobalShortcuts portal, and GNOME floating fallback. An empty Wayland input region enables click-through.
- `crates/overlay-mac` owns the nonactivating NSPanel, fullscreen Spaces behavior, click-through, and RegisterEventHotKey shortcuts.
- `crates/app` probes at runtime, reports capabilities at startup and via `--check`, and runs the synchronous hotkey, clipboard, and overlay loop. It owns the experimental `lens capture` socket.

## Status and requirements

The module plan describes the target architecture. The current workspace has stub crates, a config schema and build tooling. lens is for users who want a desktop panel that explains an algorithm problem shown on a web page. Capturing, streaming, hiding and copying must preserve the browser's fullscreen state, tab and focus. Actual browser blur behavior is a desktop acceptance gate.

The first target is macOS 13+ on Apple silicon and Intel. Experimental Wayland comes next on Linux x86-64. Verify the macOS 13 capture path and behavior on each hardware and OS combination before advertising support. Wayland capabilities depend on the compositor and portal versions. Low idle CPU, bounded capture memory and prompt input response matter on both targets.

## Lifecycle and concurrency

At startup, load settings and probe capabilities. Register the hotkeys and wait for user input. One capture collects one frame, then resizes and compresses it before updating the session. Identical consecutive shots are deduped. A 700 ms debounce or the send hotkey submits the ordered buffer. Mock mode follows the same session flow with a canned stream.

The app owns the synchronous UI loop, session and panel state. An inference worker owns the Tokio runtime and HTTP stream. Pass stream events to the UI and associate them with the current request. A new capture cancels the active request, and late updates must never replace current output. Release captured frames, registered shortcuts, requests and graphics resources on completion, cancellation or shutdown. Report permission, capture and inference failures inline when possible. Use startup diagnostics when the panel is unavailable.

## Data and service boundaries

The current product design uses in-memory screenshots and response state, JSON settings, and optional diagnostics. Mock mode makes no network requests. With live inference, a user-triggered send or settle posts the buffered JPEGs and editable prompt to the configured OpenAI-compatible endpoint. The provider receives screen contents. Only an explicit copy action writes generated code to the clipboard.

Hosted and local endpoints use the same integration. Additional services need a product reason and the evaluation in [AGENTS.md](AGENTS.md). Document the endpoint, data received, retention and user controls before shipping. Use secure transport for remote endpoints and protect credentials. Keep screenshot contents, credentials and model output out of diagnostics. The request deadline is 30 s. Cancellation and no automatic retry are the starting policy for avoiding duplicate work and charges. Revisit rate limits, error handling and budgets if usage warrants it.

Decide config and secret storage before the first production config implementation. The schema has an empty `apiKey` placeholder. Real keys need protected storage or secure injection. A signed macOS bundle also needs a writable settings location outside its signed files. Define an isolated preference path for each build channel before packaging.

## Dependencies and performance

The scaffold has no external Cargo dependencies. The plan uses `image` for encoding, reqwest and Tokio for inference, cosmic-text and tiny-skia for rendering, and platform-specific crates for native access. Validate each choice and the Rust 1.80 minimum when adding it. Use target cfg for platform code and retain a single workspace.

Release the source image after encoding. Keep at most ten compressed shots and allow only one current request. Measure encode costs, memory under a full buffer, idle CPU, startup, overlay latency and teardown. See [benchmarks/README.md](benchmarks/README.md). Current resource targets are design bounds until measured.

## Build channels

Stable builds use `target/release`. Experimental builds enable `experimental` and use `target/experimental/release`. Both report their compiled channel via `--version`. `just verify-stable` checks the executable intended for stable packaging. Future bundles must use distinct identities and preferences. `Cargo.toml` holds the application version for both tracks.

## Trait contracts

- `Capture::grab` takes a `MonitorId` and optional window `Rect`. It returns one `RgbaImage` or an error. With no usable window bounds it captures the selected monitor. Wayland uses the full monitor.
- `Overlay::show`, `Overlay::hide`, and `Overlay::set_click_through` are synchronous and fallible. They preserve the focused app. The app displays recoverable errors inline when the panel is available.
- The UI owns capture and panel state. The inference worker streams updates back to the UI. The shared encoder frees the full-resolution frame after encoding.

## macOS

This is the first implementation target. Capture and overlay FFI live in their respective crates. The capture backend probes Screen Recording access and the availability of SCScreenshotManager. The overlay crate owns RegisterEventHotKey registrations and all panel calls. Panel operations run on the main thread.

- `.borderless` removes standard window controls. `.nonactivatingPanel` lets the panel appear while the browser stays active.
- `.statusBar` puts the panel above ordinary windows. `.canJoinAllSpaces` lets it follow Spaces. `.fullScreenAuxiliary` permits it in a fullscreen Space. `.stationary` keeps its position during Space transitions.
- `hidesOnDeactivate = false` keeps the panel visible while the browser is active. `becomesKeyOnlyIfNeeded = true` limits implicit key-window changes. The panel uses non-key ordering and contains no controls that require key focus.
- `ignoresMouseEvents = true` sends clicks through to the browser. `LSUIElement = true` keeps the bundled app out of the Dock and app switcher.

## Wayland

This is the second implementation target. The `experimental` feature enables it, and the runtime probes the compositor protocols and portals. `grim` writes the capture to stdout. The Screenshot portal returns a URI. A file-backed screenshot conflicts with in-memory capture, so the probe reports that capability as degraded.

- The layer-shell `overlay` layer places the panel above normal surfaces. Top and right anchors position it in the corner. An exclusive zone of zero keeps the underlying layout intact. Keyboard interactivity `none` leaves keyboard focus with the browser.
- The panel assigns an empty input region for click-through. A null region accepts pointer input across the surface.
- GNOME has no layer-shell. Its floating-window fallback depends on what the compositor allows above fullscreen while preserving focus. The runtime check reports that limitation.

## X11

The workspace keeps the crate names reserved. This implementation track has no X11 capture, overlay, or hotkey FFI.
