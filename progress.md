# lens progress

Updated 2026-12-16.

## Current state

- **Objective.** Finish shared contracts and configuration, then implement the shot buffer and event-driven debounce. Backend order is macOS, then experimental Wayland. X11 stays compile-only.
- **Branch and version.** `feature/core-contracts` starts at `6268a51`, the approved foundation commit on `main`. The Cargo workspace version is `0.1.0`, unreleased.
- **Complete.** M0 scaffolding, config schema, locked task recipes, canonical agent rules, build-channel smoke test, release policy, and benchmark and failure record formats. The service policy permits local or hosted solutions according to product fit and documented data handling. No service was added.
- **Git workflow.** [AGENTS.md](AGENTS.md#git-authorization-and-authorship) requires separate authorization for each Git mutation and preserves human authorship and existing Git identity settings. Claude, Gemini and Qwen point to the same rules.
- **M1.** The shared contracts, JSON config and hotkey defaults are implemented. First run creates `config.json` beside the binary. `lens --check` prints `no backend` and adds mock status when configured. Backend crates are still stubs.
- **Next.** M1 is verified and ready for review. Suggested commit is `feat: add core contracts and JSON settings`. M2 follows the approved checkpoint with in-memory FIFO, dedupe and the 700 ms debounce. Hotkeys and the experimental socket are the only capture triggers.

## Verification

- `mise exec -- just fmt-check check lint test smoke docs` passed on Apple silicon macOS. Fresh test build ran zero Rust tests. Smoke built stable and experimental executables, verified both channel labels, and confirmed stable verification rejected the experimental executable.
- After the Git rules update, `mise exec -- just fmt-check check lint test smoke` passed using cached build artifacts. Bun verified that all three agent instruction files point to the same canonical Git sections.
- On `feature/core-contracts`, `mise exec -- cargo check --workspace` and `mise exec -- just fmt-check check lint test smoke run --check` passed. Three config tests cover concurrent first launch, saving and reloading settings and preserving invalid input without exposing credentials.
- A relocated release binary created defaults matching `config.schema.json`, preserved edited settings on startup, and reported mock mode. `--version` worked without creating a config. Dependency metadata lists no declared Rust minimum above 1.80. The actual Rust 1.80 build remains unverified.
- `mise exec -- just run --version` forwarded the flag to lens. Bun parsed both JSON schemas and verified 35 local Markdown links. Rust 1.100.1, Bun 1.4.5 and just 1.59.0 are pinned. The minimum Rust 1.80 baseline still needs verification once dependencies land.
- Desktop focus, capture, streaming, installation and upgrade are unverified. Benchmark results are pending working capture and render paths. Startup, idle and peak memory, CPU and lifecycle costs have no baseline yet.

## Outstanding decisions and paths

- See [ARCHITECTURE.md](ARCHITECTURE.md) for backend boundaries and proposed macOS 13 fallback. Confirm one-frame `SCStream` and a writable settings location outside the signed bundle before shipping macOS support. Select protected storage or secure runtime injection for actual API keys before implementing inference. JSON requires the `apiKey` placeholder to stay empty.
- [Failure records](docs/development/failures.md) track macOS 13 capture and the file-backed Wayland Screenshot portal. The GNOME fullscreen fallback still needs real compositor verification.
- The overlay spec now calls for `NSWindow.sharingType = .none` in M3 and records its legacy status. OBS acceptance records visibility per source. Wayland full-output recordings are expected to include the visible overlay. The Windows API is documented for reference. Platform recording behavior still needs desktop verification.
- [Benchmarks](benchmarks/README.md), [release policy](RELEASE_POLICY.md) and [agent rules](AGENTS.md) define the evidence and approvals each future milestone needs. [M0 history](docs/development/m0-scaffold.md) records the earlier setup.
- **Release assessment.** No release recommended. Keep `0.1.0` as the intended first stable version pending desktop acceptance, comparable performance measurements, security and dependency review, packaging, signing, installation and rollback checks.
