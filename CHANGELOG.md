# Changelog

## [Unreleased]

## [0.1.0-dev.6] - 2027-01-01

### Fixed

- Fixed Linux borrow checker error in `Action::Peek` (`crates/app/src/wayland.rs`) and missing `stealth` test argument in `crates/app/src/wayland/floating.rs`, plus documented automated CI `.deb` / Homebrew tap packaging across `ARCHITECTURE.md` and `linux-installation-readme.md`.

## [0.1.0-dev.5] - 2027-01-01

### Fixed

- Refactored `crates/overlay-x11/src/stealth.rs` synchronous D-Bus helper to pass target metadata via `DbusTarget`, resolving `-D clippy::too-many-arguments` on Linux CI runners (`x86_64` and `aarch64`).

## [0.1.0-dev.4] - 2027-01-01

### Added

- Added automated GitHub Actions multi-architecture Linux release packaging (`.github/workflows/release-dev.yml`) producing `amd64` and `arm64` Ubuntu `.deb` installers, portable `.tar.gz` archives, source tarball, and `SHA256SUMS.txt` on `v*-dev*` tags, plus `brew install hurshnarayan/tap/finalsight-dev` Tap documentation.

## [0.1.0-dev.2] - 2027-01-01

### Added

- Added compile-time release channel detection (`crates/core/src/build_info.rs`), `scripts/verify_stable_release.sh` under `just verify-stable` rejecting `-dev`, `(dev)`, and `(experimental)` builds, and Dedub-aligned release recommendation, `CHANGELOG.md` vs. `RELEASE_NOTES.md` `[Unreleased]`, and What's New rules across [RELEASE_POLICY.md](RELEASE_POLICY.md), [RELEASE_NOTES.md](RELEASE_NOTES.md), and [AGENTS.md](AGENTS.md).
- Added `just linux run` to build and launch the experimental Linux app from source, with app arguments such as `--check` forwarded.
- Added `just linux install` for building and installing the Ubuntu development package from source, with grouped recipe listings and printed first-run instructions.
- Added an experimental niri backend with a nonactivating Wayland overlay, in-memory capture, manual send, preview, scrolling, and clipboard copy.
- Added an experimental Ubuntu GNOME Wayland backend with a keyboard-controlled XWayland overlay and in-memory ScreenCast portal capture.
- Added Ubuntu `.deb` packages for ARM64 and AMD64. The package installs an app-menu launcher and keeps per-user settings in the XDG configuration directory.
- Added manual API key management (`Paste key` / `Clear` in Settings → General on macOS, `set-key` / `clear-key` on Linux) persisted in `0600` `lens.key` while keeping `config.json`'s `apiKey` empty.
- Scaffolded the Rust workspace, config schema, and mise and just tasks.
- Documented the plan for macOS first and experimental Wayland second.
- Added project engineering, testing, benchmarking and release standards.
- Added build-channel reporting and a stable build check that rejects experimental binaries.
- Added shared capture and overlay contracts. `finalsight --check` reports `no backend` until a backend is available.
- Added first-run JSON settings, default shortcuts and mock status in `--check`. Saved settings keep the API key placeholder empty.
- Added an in-memory shot buffer with FIFO eviction, consecutive dedupe and a 700 ms send debounce.
- Added macOS one-shot screen capture, native global shortcuts and a nonactivating status panel.
- Added streaming inference, offline mock replies, an editable prompt and copying the last complete code block.
- Added the translucent response panel with wheel scrolling, monospace code, numbered thumbnails and inference stats.
- Added `.env.example`, `justfile` dotenv loading, optional `FINALSIGHT_*` runtime config overrides, and [shortcuts.md](shortcuts.md).
- Unified the main overlay into the notch-anchored panel (`MacOverlay`), porting Sizzie's 4-state floating pill (`Idle`, `Processing`, `Attention`, `DoneBulge`), frosted Morph Menu popover, Dedub/Hex-style 4-pane `Settings` view (`General`, `Appearance`, `Shortcuts`, `Privacy` persisted to `config.json`), high-contrast code cards, prominent labelled `Copy`/`Copied` and manual `Send` header pills, interactive thumbnail deletion + nonactivating QuickLook full-screen screenshot preview (`Prev`, `Next`, `Delete`, `Send All`), manual-only capture queueing on macOS, and cursor-following cue without stealing focus (`Shift+Option+X` hides immediately with no animation, interactive scroll mode enabled by default).

### Changed

- Updated `CursorCueRenderer` and `cursor_cue_offset` to place a rounded, `mouseDriverCursorSize`-scaled (`1.0x`–`4.0x`) triangle cue at bottom-right of pointer with edge flipping (`clamp_cue_top_left`) on macOS and aligned GNOME cue offset; fixed `MacCapture::grab_frame` (`select_foreground_region`) to skip `< 120x120` toolbar/helper strips so fullscreen browsers capture full page content; raised JPEG bounds to `2048 px` / quality `92`; enabled `"detail": "high"`, `"temperature": 0.1`, and `CRITICAL IDENTIFIER RULE` prompt/template rules; and wired `SetProviderOpenAi`/`SetProviderGemini` inside `crates/app/src/macos.rs`.
- Fixed glass opacity (`5%–100%` in `5%` steps) across the floating bar, answer tray, toasts, thumbnails, loading box, Settings shell/content panel, Morph Menu, and notch shell; added `Ctrl+Shift+O` (`opacity-toggle`), `Ctrl+Shift+Minus` (`opacity-dec`), and `Ctrl+Shift+Equal` (`opacity-inc`) across macOS hotkeys, GNOME portal shortcuts, and Wayland IPC commands; and added the **Transparent mode** switch (`10%`) and **Reset defaults** button in **Settings → Appearance**, plus [shortcuts.md](shortcuts.md) and [linux-installation-readme.md](linux-installation-readme.md) documentation.
- Added the 3-layer GNOME stealth system for Ubuntu and Fedora (`integrations/gnome-shell/finalsight-cursor@hurshnarayan.github.io`, `crates/overlay-x11/src/stealth.rs`, `crates/core/src/stealth.rs`, and `crates/app/src/wayland.rs`): Layer 1 compositor actor auto-hide (`actor.hide()` for both overlay & cursor cue on monitor/uncertain captures, `5 s` `Ctrl+Shift+V` Peek summon, single-window passthrough, crash restoration), Layer 2 (`Clutter.Effect` off-screen paint exclusion on Wayland for area shares & Print Screen), Layer 3 (optional `org.gnome.Mutter.CaptureExclusion` + `_MUTTER_EXCLUDE_FROM_CAPTURE` hook), explicit GNOME X11 fallback skipping Layers 2–3, **Settings → Privacy** status + one-click **Fix extension** + **Auto-hide on share** toggle (default ON), `--check` stealth diagnostics, and extension enablement in `just linux install`.
- The Ubuntu app enables its bundled Finalsight Cursor extension when the cue is on, so it keeps tracking across native Wayland apps.
- GNOME opens the floating bar before screen-sharing permission. The first screenshot or Capture source in Settings opens the system picker.
- Added GNOME portal shortcuts with actual key combinations in Settings. Hide clears Preview, Settings and the menu, then restores the solver on the next press. The cursor cue follows the pointer while the solver or Preview is visible.

- Fixed GNOME pointer input after resizing the overlay or restoring click-through. Settings can change the shared source and persist appearance and cursor cue preferences.
- Fixed Linux inference endpoint configuration: Linux builds load `FINALSIGHT_*` and legacy `LENS_*` values from `.env` beside `config.json` or the executable. Settings → General adds a **Provider** row with **OpenAI** and **Gemini** buttons that set the endpoint and model before you paste the key. Existing environment variables take priority.

- Ported the current floating bar, animated answer tray, screenshot preview, and Settings to experimental GNOME Wayland. Added pointer controls, click-through, and inference cancellation.

- Pinned the development tools and made build and test tasks use the Cargo lockfile.
- Documented separate Git approvals, human authorship and commit checkpoint reviews.
- Documented recording limits and source-specific acceptance checks for macOS and Wayland.
- Added automatic vertical spacing after `Approach:` / section headings, added a `Try again` (`Ctrl+Shift+Return`) action pill on the floating bar whenever inference fails with buffered shots, sanitized inline LaTeX math into plain text, added smart hanging-indent code wrapping (`wrap_code_line` + `Wrap::WordOrGlyph`) and EOF line clearance, and refined bar labels cleanly (`Take Screenshot` -> `Take Another Screenshot`, compact `500 pt` bar when idle/answered).
