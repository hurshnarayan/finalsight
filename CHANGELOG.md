# Changelog

## [Unreleased]

### Added

- Scaffolded the Rust workspace, config schema, and mise and just tasks.
- Documented the plan for macOS first and experimental Wayland second.
- Added project engineering, testing, benchmarking and release standards.
- Added build-channel reporting and a stable build check that rejects experimental binaries.
- Added shared capture and overlay contracts. `lens --check` reports `no backend` until a backend is available.
- Added first-run JSON settings, default shortcuts and mock status in `--check`. Saved settings keep the API key placeholder empty.
- Added an in-memory shot buffer with FIFO eviction, consecutive dedupe and a 700 ms send debounce.
- Added macOS one-shot screen capture, native global shortcuts and a nonactivating status panel.
- Added streaming inference, offline mock replies, an editable prompt and copying the last complete code block.
- Added the translucent response panel with wheel scrolling, monospace code, numbered thumbnails and inference stats.
- Added `.env.example`, `justfile` dotenv loading, optional `LENS_*` runtime config overrides, and [shortcuts.md](shortcuts.md).
- Unified the main overlay into the notch-anchored panel (`MacOverlay`), porting Sizzie's 4-state floating pill (`Idle`, `Processing`, `Attention`, `DoneBulge`), frosted Morph Menu popover, Dedub/Hex-style 4-pane `Settings` view (`General`, `Appearance`, `Shortcuts`, `Privacy` persisted to `config.json`), high-contrast code cards, prominent labelled `Copy`/`Copied` and manual `Send` header pills, interactive thumbnail deletion + nonactivating QuickLook full-screen screenshot preview (`Prev`, `Next`, `Delete`, `Send All`), manual-only capture queueing on macOS, and cursor-following cue without stealing focus (`Shift+Option+X` hides immediately with no animation, interactive scroll mode enabled by default).

### Changed

- Pinned the development tools and made build and test tasks use the Cargo lockfile.
- Documented separate Git approvals, human authorship and commit checkpoint reviews.
- Documented recording limits and source-specific acceptance checks for macOS and Wayland.
- Supported `/openai` and `/chat/completions` inference endpoints, made `Shift+Option+X` toggle overlay visibility, showed `click-through`/`scroll` mode in the footer, ensured `Ctrl+Shift+Q` wakes the macOS event loop to exit cleanly, and redesigned the overlay with Hex's `glass.rs` translucent obsidian glass (`0.5 pt` top rim + dark seal, zero pill borders), wider spacing (`680 pt` bar / `760 pt` tray with `28 pt` padding), centered vector modifier/keycap legends (`Ctrl+Shift+N` `Start over`, `Ctrl+Shift+A` `Copy`), transient toast/cursor feedback (`"Started over · Cleared"`), top-stacked thumbnails, skeleton shimmer loading bars, and line-numbered syntax code.
