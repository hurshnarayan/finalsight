# M0 scaffold history

This historical record preserves earlier plans and tool choices. See [progress.md](../../progress.md) and [ARCHITECTURE.md](../../ARCHITECTURE.md) for the current state, and [AGENTS.md](../../AGENTS.md#git-authorization-and-authorship) for the current Git rules.

## Architecture — 12-module plan

| # | Module | Responsibility |
|---|--------|----------------|
| 1 | `core::traits` | `MonitorId`, `Rect`, `RgbaImage`, `Capture::grab`, `Overlay::{show, hide, set_click_through}` |
| 2 | `core::config` | JSON config beside the binary; defaults written on first run; overridable hotkeys |
| 3 | `core::buffer` | in-memory shot buffer, max 10, FIFO eviction, byte-compare dedupe, dirty flag |
| 4 | `core::debounce` | 700 ms coalescing timer → one request per burst of rapid captures |
| 5 | `core::inference` | OpenAI-compatible `/v1/chat/completions` SSE client; cancel via generation counter; 30 s timeout; mock mode |
| 6 | `core::render` | cosmic-text + tiny-skia → RGBA pixels; cluely styling; thumbnail strip; footer; shimmer |
| 7 | `capture-x11` | XShmGetImage on root; RANDR for cursor's monitor; focused-window bounds fallback |
| 8 | `capture-wayland` | `grim` first; portal Screenshot (interactive=false) fallback via `gdbus` CLI |
| 9 | `capture-mac` | SCScreenshotManager on cursor's display; Screen Recording permission flow |
| 10 | `overlay-x11` | override_redirect + ARGB32 visual + XShape rounded/input regions; XGrabKey hotkeys |
| 11 | `overlay-layer-shell` | wlr-layer-shell layer `overlay`, anchor top-right, exclusive zone 0, no keyboard interactivity |
| 12 | `overlay-mac` | NSPanel `.borderless\|.nonactivatingPanel`, level `.statusBar`, collectionBehavior, hidesOnDeactivate=false; RegisterEventHotKey |

Plus `app` wiring: runtime backend probe, `--check`, event loop, hotkey dispatch, clipboard (arboard).

## Design decisions (so far)

- **Runtime probe, not build time**: `app` picks the backend via cfg + runtime capability check and prints it on startup — one binary per OS works everywhere.
- **Target-specific deps** in `app` so the macOS binary never links x11rb/wayland libs.
- **Inference on a tokio runtime**; events travel back to the synchronous UI loop over `std::mpsc`; no `async fn` in the UI path (spec constraint).
- **Cancellation** via generation counter: a new capture aborts the in-flight request.
- **Wayland portal via `gdbus` CLI** — the spec dep list has no dbus crate, so shell out instead of adding zbus.
- **Click-through** per backend: empty XShape input region / unset wl_surface input region / `ignoresMouseEvents = true`.
- **Shared encode helper in core**: downscale (Lanczos ≤1568 px long edge) + JPEG q80 lives in core so all three capture backends reuse it; source frame freed right after encode.
- Open question: does `smithay-client-toolkit` expose wlr-layer-shell? If not → add `wayland-client` + `wayland-protocols` (+ `wayland-scanner` build-dep).
- Open question: x11rb XShm support — verify at build; fallback `XGetImage` on root.

## Environment

- macOS 26.5.1 arm64, no DISPLAY/WAYLAND_DISPLAY here → only the macOS path is hand-testable on this machine.
- mise pins: `rust@1.100.1`, `bun@1.4.5` (`mise.toml`). bun installed but no JS deps yet; `package.json` records the convention.

## Current task

**Step 1 — scaffold:** root + 8 crate manifests, stub sources, justfile; verify dependency resolution with `cargo check`.

## Next task

**Step 2 — `crates/core`:** traits.rs + config.rs (then buffer/debounce).

## Todo

- [x] Install rust + bun via mise, pin in `mise.toml`
- [x] `spec.md` (faithful to clipboard spec + addenda)
- [x] `justfile` (build / run / check / clippy / fmt / clean)
- [ ] Workspace scaffold: manifests + stubs, `cargo check` passes
- [ ] core: traits (MonitorId / Rect / Capture / Overlay)
- [ ] core: config (JSON beside binary, defaults on first run)
- [ ] core: buffer (max-10 FIFO, dedupe, dirty) + debounce (700 ms)
- [ ] core: inference (SSE, cancel, 30 s timeout, mock mode)
- [ ] core: render (cosmic-text + tiny-skia, cluely styling, thumbnails, footer, shimmer)
- [ ] X11 end to end: capture-x11 + overlay-x11 + XGrabKey
- [ ] macOS: capture-mac + overlay-mac + RegisterEventHotKey + .app bundle
- [ ] Wayland: capture-wayland + overlay-layer-shell + GlobalShortcuts portal / unix socket
- [ ] App wiring: probe, `--check`, hotkey dispatch, event loop, clipboard
- [ ] Deliverables: build.sh, Makefile, lens.desktop, system_prompt.txt
- [ ] README: build, permissions, hotkeys, config reference, Wayland/GNOME limitations, acceptance checklist
- [ ] Run `lens --check` on this Mac; hand-test loop with user (launch → list what to test → wait → commit on OK)
- [ ] Commit: descriptive message, no co-author trailers

## 2026-12-16 — M0 plan

- Landed the 12-line module plan in `architecture.md`. The current milestone order in the request governs the work.
- The root manifest points to eight missing crates, and this directory has no Git repository. The workspace check and milestone commit are pending.
- The macOS SDK marks SCScreenshotManager as macOS 14+. The plan proposes one-frame SCStream capture on macOS 13. Wayland capture must preserve the memory-only rule, and click-through needs an empty input region.
- Next step after plan approval is the M0 scaffold and `cargo check --workspace`.

## 2026-12-16 — M0 scaffold

- Added all eight crate stubs, the config schema, the README and changelog, and the required just recipes. Updated the architecture for macOS first and experimental Wayland second. X11 remains compile-only.
- Set Rust, Bun, and just to `latest` in mise. This machine resolves them to Rust 1.100.1, Bun 1.4.5, and just 1.59.0 without installing tools.
- `mise exec -- just check` passed. Bun parsed the config schema and verified the eight hotkey defaults and ten-shot limit.
- The M0 commit is blocked. `git init -b main` returned `/Users/harsh/code/tuf/.git: Operation not permitted`. M1 follows once the commit can be made or the commit requirement is deferred.
