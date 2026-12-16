# lens progress

Updated 2026-12-16.

## Current state

- **Objective.** Establish the engineering foundation, then implement the shared contracts and configuration. Backend order is macOS, then experimental Wayland. X11 stays compile-only.
- **Branch and version.** Git is initialized in the project root with `main` as the initial branch. The first commit is pending. The Cargo workspace version is `0.1.0`, unreleased.
- **Complete.** M0 scaffolding, config schema, locked task recipes, canonical agent rules, build-channel smoke test, release policy, and benchmark and failure record formats. The service policy permits local or hosted solutions according to product fit and documented data handling. No service was added.
- **Git workflow.** [AGENTS.md](AGENTS.md#git-authorization-and-authorship) requires separate authorization for each Git mutation and preserves human authorship and existing Git identity settings. Claude, Gemini and Qwen point to the same rules.
- **In progress.** Engineering foundation verified. M1 implementation awaits the user setting up `feature/core-contracts` and deciding the production settings and credential contract.
- **Next.** Suggested initial commit is `chore: establish lens engineering foundation`. Once the user commits the foundation and selects `feature/core-contracts`, implement synchronous traits, config defaults and `--check`. Ask before adding a direct JSON crate outside the allowlist.

## Verification

- `mise exec -- just fmt-check check lint test smoke docs` passed on Apple silicon macOS. Fresh test build ran zero Rust tests. Smoke built stable and experimental executables, verified both channel labels, and confirmed stable verification rejected the experimental executable.
- After the Git rules update, `mise exec -- just fmt-check check lint test smoke` passed using cached build artifacts. Bun verified that all three agent instruction files point to the same canonical Git sections.
- `mise exec -- just run --version` forwarded the flag to lens. Bun parsed both JSON schemas and verified 35 local Markdown links. Rust 1.100.1, Bun 1.4.5 and just 1.59.0 are pinned. The minimum Rust 1.80 baseline still needs verification once dependencies land.
- Desktop focus, capture, streaming, installation and upgrade are unverified. Benchmark results are pending working capture and render paths. Startup, idle and peak memory, CPU and lifecycle costs have no baseline yet.

## Outstanding decisions and paths

- See [ARCHITECTURE.md](ARCHITECTURE.md) for backend boundaries and proposed macOS 13 fallback. Confirm one-frame `SCStream` and settings outside the signed bundle before shipping macOS support. Select protected storage or secure runtime injection for actual API keys.
- [Failure records](docs/development/failures.md) track macOS 13 capture and the file-backed Wayland Screenshot portal. The GNOME fullscreen fallback still needs real compositor verification.
- [Benchmarks](benchmarks/README.md), [release policy](RELEASE_POLICY.md) and [agent rules](AGENTS.md) define the evidence and approvals each future milestone needs. [M0 history](docs/development/m0-scaffold.md) records the earlier setup.
- **Release assessment.** No release recommended. Keep `0.1.0` as the intended first stable version pending desktop acceptance, comparable performance measurements, security and dependency review, packaging, signing, installation and rollback checks.
