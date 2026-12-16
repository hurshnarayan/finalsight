# lens progress

Updated 2026-12-16.

## Current state

- **Objective.** Connect captures to live and offline inference, then implement the full overlay renderer. Experimental Wayland follows the macOS track. X11 stays compile-only.
- **Branch and version.** `feature/inference` starts at `2056d1c`, the approved M3 commit. The Cargo workspace version is `0.1.0`, unreleased.
- **Complete.** M0 scaffolding, config schema, locked task recipes, canonical agent rules, build-channel smoke test, release policy, and benchmark and failure record formats. The service policy permits local or hosted solutions according to product fit and documented data handling. No service was added.
- **Git workflow.** [AGENTS.md](AGENTS.md#git-authorization-and-authorship) requires separate authorization for each Git mutation and preserves human authorship and existing Git identity settings. Claude, Gemini and Qwen point to the same rules.
- **M1.** The shared contracts, JSON config and hotkey defaults are implemented. First run creates `config.json` beside the binary. `lens --check` prints `no backend` and adds mock status when configured. Backend crates are still stubs.
- **M2.** Shared core now keeps up to ten JPEGs in capture order. It handles FIFO eviction, consecutive dedupe, drop, clear and force-send. The 700 ms debounce is represented by a deadline and owns no timer. Hotkeys and the experimental socket are the only capture triggers.
- **M3.** Implemented startup permission checks, cursor-display capture, focused-app window bounds, the approved one-frame macOS 13 fallback, in-memory JPEG encoding, the nonactivating status panel and Carbon hotkeys. The app runs capture work off the main thread. `--check` reports macOS capabilities. The six approved platform bindings are scoped to macOS.
- **M5.** The one-shot macOS debounce or a force-send submits the shot snapshot to live or mock SSE. A new shot or edit cancels active inference, and stale revisions cannot update the panel. The status panel streams text and shows duration and provider token totals. The copy hotkey writes the last complete code block. API keys come from `LENS_API_KEY` and prompt edits come from `system_prompt.txt` beside the binary. Offline mock chunks have no timed delays.
- **Next.** M5 checkpoint is `feat: stream live and mock inference`. M4 was skipped per the X11 scope decision. Use `feature/overlay-rendering` for M6. Implement full scrollable response rendering and test the visible workflow on macOS.

## Verification

- `mise exec -- just fmt-check check lint test smoke docs` passed on Apple silicon macOS. Fresh test build ran zero Rust tests. Smoke built stable and experimental executables, verified both channel labels, and confirmed stable verification rejected the experimental executable.
- After the Git rules update, `mise exec -- just fmt-check check lint test smoke` passed using cached build artifacts. Bun verified that all three agent instruction files point to the same canonical Git sections.
- On `feature/core-contracts`, `mise exec -- cargo check --workspace` and `mise exec -- just fmt-check check lint test smoke run --check` passed. Three config tests cover concurrent first launch, saving and reloading settings and preserving invalid input without exposing credentials.
- A relocated release binary created defaults matching `config.schema.json`, preserved edited settings on startup, and reported mock mode. `--version` worked without creating a config. Dependency metadata lists no declared Rust minimum above 1.80. The actual Rust 1.80 build remains unverified.
- M2 passed `mise exec -- cargo check --workspace` and `mise exec -- cargo test -p lens-core`. Seven tests passed, including five-capture coalescing, configured-capacity eviction, dedupe and cancellation after edits.
- M3 passed `MACOSX_DEPLOYMENT_TARGET=13.0 mise exec -- just fmt-check check lint test smoke run --check` on arm64 macOS 26.5.1. Ten regular tests passed. The separate `just smoke-macos` test captured an in-memory frame through each native path on that host. A normal launch registered shortcuts and entered the event loop. No new permission was granted during verification.
- M5 passed `MACOSX_DEPLOYMENT_TARGET=13.0 mise exec -- just fmt-check check lint test smoke-inference smoke run --check`. Thirteen regular tests passed, including the offline shot-buffer-to-code path. `just smoke-inference` verified the request body, prompt, streamed text and usage, and cancellation against a synthetic Bun server. A release binary with no API key reported offline mock mode. Actual Rust 1.80 compilation remains unverified. The active macOS and Linux dependency graphs declare no higher minimum.
- `mise exec -- just run --version` forwarded the flag to lens. Bun parsed both JSON schemas and verified 35 local Markdown links. Rust 1.100.1, Bun 1.4.5 and just 1.59.0 are pinned. The minimum Rust 1.80 baseline still needs verification once dependencies land.
- Fullscreen focus and blur behavior, actual hotkey and clipboard use, OBS visibility, Intel macOS, macOS 13 runtime, hosted inference, installation and upgrade are unverified. Startup, idle and peak memory, CPU and lifecycle costs have no benchmark baseline. The workspace currently has about 2,400 Rust lines including tests, above the original roughly 1,400-line target.

## Outstanding decisions and paths

- See [ARCHITECTURE.md](ARCHITECTURE.md) for backend boundaries. Exercise the one-frame `SCStream` path on actual macOS 13 hardware. Select a writable settings path outside the signed bundle and a protected credential injection workflow for packaged launches. JSON requires the `apiKey` placeholder to stay empty.
- [Failure records](docs/development/failures.md) track macOS 13 capture and the file-backed Wayland Screenshot portal. The GNOME fullscreen fallback still needs real compositor verification.
- The macOS panel sets `NSWindow.sharingType = .none`. OBS acceptance records visibility per source because Apple documents that value as legacy. Wayland full-output recordings are expected to include the visible overlay. The Windows API is documented for reference.
- [Benchmarks](benchmarks/README.md), [release policy](RELEASE_POLICY.md) and [agent rules](AGENTS.md) define the evidence and approvals each future milestone needs. [M0 history](docs/development/m0-scaffold.md) records the earlier setup.
- **Release assessment.** No release recommended. Keep `0.1.0` as the intended first stable version pending desktop acceptance, comparable performance measurements, security and dependency review, packaging, signing, installation and rollback checks.
