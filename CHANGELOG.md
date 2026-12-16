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

### Changed

- Pinned the development tools and made build and test tasks use the Cargo lockfile.
- Documented separate Git approvals, human authorship and commit checkpoint reviews.
- Documented recording limits and source-specific acceptance checks for macOS and Wayland.
- Supported `/openai` and `/chat/completions` inference endpoints, made `Shift+Option+X` toggle overlay visibility, showed `click-through`/`scroll` mode in the footer, and ensured `Ctrl+Shift+Q` wakes the macOS event loop to exit cleanly.
