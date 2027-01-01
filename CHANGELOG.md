# Changelog

## [Unreleased]

## [0.1.0-dev.3] - 2027-01-01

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
- Added automatic vertical spacing after `Approach:` / section headings, added a `Try again` (`Ctrl+Shift+Return`) action pill on the floating bar whenever inference fails with buffered shots, sanitized inline LaTeX math into plain text, added smart hanging-indent code wrapping (`wrap_code_line` + `Wrap::WordOrGlyph`) and EOF line clearance, and refined bar labels cleanly (`Take Screenshot` -> `Take Another Screenshot`, compact `500 pt` bar when idle/answered).
- Set `[workspace.package].version` to `0.1.0-dev`, bound the Settings UI footer label dynamically to `env!("CARGO_PKG_VERSION")`, updated `just verify-stable` and `just smoke` to reject `-dev` builds from stable packaging, and codified the `vx.x.x-dev` (`vx.x.x-dev.N`) vs stable `vx.x.x` versioning rules across [AGENTS.md](AGENTS.md), [RELEASE_POLICY.md](RELEASE_POLICY.md), [ARCHITECTURE.md](ARCHITECTURE.md), [RELEASE_NOTES.md](RELEASE_NOTES.md), [README.md](README.md), [CLAUDE.md](CLAUDE.md), [GEMINI.md](GEMINI.md), and [QWEN.md](QWEN.md).
- Redesigned `CursorCueRenderer` into a compact right-pointing triangle (`#0A84FF` blue steady/idle, subtle Blue ↔ Green sinusoidal wave while processing, `#FF453A` red + small `4 s` dynamic error chip collapsing cleanly back to blue under Option A), added Accessibility pointer-size padding (`mouseDriverCursorSize`), cached `move_at_top_left` window movement, and preserved instant `0 ms` hide with `Shift+Option+X`.
- Added high-detail screenshot analysis (`"detail": "high"` + `USER_TEMPLATE_PROMPT`), adopted `Step 0..Step 7` runtime-safety and judge-interface prompt in [system_prompt.txt](system_prompt.txt) while ensuring code output on scrolled views, and fixed inline `Solution: ```cpp` code-fence parsing plus `Diagnosis`/`Need more info` heading spacing in `render.rs`.
- Updated `CursorCueRenderer` and `cursor_cue_offset` to place a rounded, `mouseDriverCursorSize`-scaled (`1.0x`–`4.0x`) triangle cue cleanly at bottom-right of pointer with screen-edge flipping (`clamp_cue_top_left`), fixed `MacCapture::grab_frame` (`select_foreground_region`) to skip auxiliary `< 120x120` nav/helper strips so fullscreen browsers capture full page content, raised JPEG shot bounds to `2048 px` / quality `92` for unblurred `1080p` code text, set `"temperature": 0.1`, and strengthened literal starter identifier + compiler error disambiguation rules in [system_prompt.txt](system_prompt.txt) and `USER_TEMPLATE_PROMPT`.
- Added compile-time release channel detection (`crates/core/src/build_info.rs`), `scripts/verify_stable_release.sh` validation under `just verify-stable` to reject `-dev`, `(dev)`, and `(experimental)` builds from public release tracks, and codified Dedub-style release recommendation criteria (when to release vs. keep accumulating under `[Unreleased]`), `CHANGELOG.md` vs. `RELEASE_NOTES.md` `[Unreleased]` & What's New summary rules, and release candidate assessment structure in [RELEASE_POLICY.md](RELEASE_POLICY.md), [RELEASE_NOTES.md](RELEASE_NOTES.md), and [AGENTS.md](AGENTS.md).
- Fixed glass opacity (`MIN_OPACITY = 0.05` to `MAX_OPACITY = 1.00`, `5%` steps) by removing hardcoded alpha clamps across the floating bar, answer tray, toasts, thumbnails, loading box, Settings shell/content panel, Morph Menu, and notch shell; added `Ctrl+Shift+O` (`hotkeys.toggleOpacity`), `Ctrl+Shift+Minus` (`hotkeys.opacityDec`), and `Ctrl+Shift+Equal` (`hotkeys.opacityInc`) global shortcuts; and added the **Transparent mode** switch (`10%`) and **Reset defaults** button (`14px` font, `82%` opacity, cursor cue on, hover bar off) in **Settings → Appearance** plus [shortcuts.md](shortcuts.md) updates.
