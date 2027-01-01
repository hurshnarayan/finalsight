# lens engineering instructions

## Start here

Read this file, [progress.md](progress.md), and [ARCHITECTURE.md](ARCHITECTURE.md) at the start of each session. Inspect the working tree and current implementation. Use the [product brief](spec.md) for the original scope and the architecture for current decisions. Verify support claims on the target OS and hardware.

Use the installed `caveman` skill in `full` mode for responses unless the user requests another mode. Preserve code, commands, paths, identifiers, and exact errors.

## Development

- Use Rust 2021 and keep one Cargo workspace. macOS comes first, experimental Wayland second. X11 crates are placeholders. Keep the overlay nonactivating and keep native FFI in the owning backend, behind target cfg. Document each unsafe block with `// SAFETY:`. Keep Tokio in inference and the UI synchronous.
- Use desktop APIs under ordinary user privileges. Browser extensions, injection, drivers and elevated permissions are out of scope. Respond to hotkeys and the `lens capture` socket. The 700 ms debounce is the only application timer for scheduling work. Probe backend capabilities once per startup or explicit `--check`. Keep page detection, polling and automatic capture out of the runtime.
- Keep capture to the target monitor or supported focused-window bounds. The app displays and copies generated code. Region selection, separate OCR, audio, microphone input, running code or tests, and further multi-monitor management are out of scope.
- Use mise for pinned tools, just for project tasks, Bun for scripts, and `Cargo.lock` for locked builds. Use `just` for packaging. Ask before installing system dependencies or changing system settings.
- Trace behavior before editing. Keep ownership and resource lifetimes explicit. Prefer existing or native APIs. Evaluate new dependencies for maintenance, license, security, size, runtime costs, transitive dependencies and target support. Ask before adding a crate outside the product allowlist or making a major dependency or architecture choice.
- Verify changed behavior with focused checks and tests. Add a regression test for significant bugs. Use synthetic fixtures, mock network responses, and real desktop acceptance where appropriate. Identify cached results and unverified platforms. Keep benchmark and experiment records under [benchmarks](benchmarks/README.md) and significant failures in [docs/development/failures.md](docs/development/failures.md).
- Measure startup, memory, CPU, size and latency once the relevant workflows exist. Preserve correctness, focus, accessibility and responsiveness when tuning. Use comparable workloads and disclose measurement limits.

## UI and visual design

- **Icons (no dashes or emojis):** Never use emojis, Unicode pictographs, dashes (`-`, `—`), asterisks, or ASCII glyphs as UI icons, bullets, or status markers. Use 24x24 Lucide-style stroke vector icons (`stroke-width: 1.75`, round caps and joins — the same vector style used in Hex's `icons.rs`) drawn directly with `tiny-skia` (`PathBuilder` + `Stroke`) rather than adding Material Icons, Font Awesome, or external icon-font dependencies. Keep UI icons monochrome and tinted by semantic text/accent tokens at 12, 14, or 16 px.
- **Typography:** Use sans-serif (`Inter` / `SF Pro`-style via `cosmic-text`) for prose, headings (`600`–`700` weight), and UI labels. Reserve monospace strictly for code blocks, inline code, and keycaps. Keep UI copy terse and scannable.
- **Dark glass palette and surfaces:** Follow the dark-only palette (`#0A0A0A`–`#111111` base, `#1A1A1A` cards and code containers, `#222222` borders, `#FFFFFF` primary text, `#888888`–`#AAAAAA` secondary text, `#6C5CE7`–`#A78BFA` violet accent). Give the overlay a 12–16 px corner radius with concentric inner radii on cards, thumbnails, and chips, a crisp outer border/seal, and a subtle top inner rim highlight so it stays legible over bright web pages.
- **Layout and timers:** Use a 4 pt spacing scale (`4, 8, 12, 16, 24`). Keep thumbnails and the status footer fixed while the response body scrolls. Keep the 700 ms debounce as the sole timer for scheduling capture or inference work; a transient UI animation ticker may run only while water-physics springs, active processing waves, or cursor cues are visible and must stop when idle or hidden.

## Services, security and privacy

- Local and hosted solutions are both valid. For cloud services, external APIs, databases, authentication, object storage, hosted AI and analytics, evaluate latency, scale, availability, operational cost, maintenance, security, privacy and user experience. Choose the smallest suitable setup and avoid unnecessary vendor lock-in.
- Make collection and network transfers intentional and transparent. Document the recipient, fields, purpose, retention, deletion options and user controls. Minimize sensitive data and obtain any required consent. Use synthetic data in tests and benchmarks. Screenshots in the current lens workflow stay in memory and full images go only to the configured inference endpoint when the user triggers a request.
- Keep secrets out of source, Git, logs, fixtures and artifacts. Use platform-protected storage or a secure runtime secret provider. Validate settings and external responses. Apply appropriate transport security, timeouts, cancellation, rate and cost limits, bounded retries and actionable errors. Plan for outages and credential revocation when a service needs them.

## Git authorization and authorship

These rules apply to every coding agent and session. Read-only commands such as `git status`, `git diff`, `git log` and `git show` can run without approval. Get explicit approval for each mutation, including initialization, staging, committing, pushing, creating or switching branches, merging, rebasing, tagging, publishing, creating or merging pull requests, rewriting history, force-pushing, deleting branches, stashing and discarding changes. Approval for one operation grants no approval for any other. Preserve unrelated work and obtain specific approval before any experimental-to-stable merge.

Keep Git authorship and co-authorship human. Preserve legitimate contributor credit and legally required third-party attribution. Keep AI agents, models, companies and assistants out of Git author and co-author fields, `Co-authored-by` trailers and commit-message attribution. Commit messages contain no assistant signatures or promotional text. Leave the user's Git username, email, signing configuration and other authorship settings intact.

## Commit and branch checkpoints

Recommend a commit after a verified feature, significant fix, architectural improvement, measured optimization, experimental milestone or coherent group of changes. Also recommend a checkpoint before potentially risky or unrelated work. Review all modified and untracked files, run relevant checks, exclude secrets, private data, build outputs and unnecessary files, and update [progress.md](progress.md) and relevant docs. Provide the exact commands to stage the reviewed paths and create the proposed commit. Wait for separate approval before running either mutation.

Use concise Conventional Commits with `feat:`, `fix:`, `perf:`, `refactor:`, `docs:`, `test:`, `build:`, `ci:` or `chore:`. Describe the change plainly. Before a major feature, significant refactor or substantial experiment, recommend a descriptive `feature/`, `fix/`, `perf/`, `experiment/`, `refactor/` or `release/` branch and ask the user to create or switch to it.

When a committed checkpoint is suitable for remote backup, give the exact push command for the current branch and intended remote. Ask separately before pushing. Follow [RELEASE_POLICY.md](RELEASE_POLICY.md) for when to recommend a release vs. accumulate work under `CHANGELOG.md` `[Unreleased]` (do not recommend a public release after every individual commit, refactor, or routine fix). Keep the `Cargo.toml` workspace version authoritative and obtain approval before changing the version source, tagging or publishing. Mark all unreleased, experimental, and dev builds/releases with `-dev` (`vx.x.x-dev`, then `vx.x.x-dev.N` such as `v0.1.0-dev.2` for follow-up dev cuts, matching `MAJOR.MINOR.PATCH-dev` in `Cargo.toml`); reserve bare `vx.x.x` (`vMAJOR.MINOR.PATCH` with no `-dev` suffix) strictly for approved, gate-verified stable releases. Keep stable and experimental/dev builds, identities, outputs and preferences distinct at compile/build time, and ensure `just verify-stable` ([scripts/verify_stable_release.sh](scripts/verify_stable_release.sh)) rejects `-dev`, `(dev)`, and `(experimental)` builds. Obtain authorization before installing or replacing an application.

Write `CHANGELOG.md`, `RELEASE_NOTES.md`, `ARCHITECTURE.md`, and commit messages in clear, plain English (no shorthand). Update the architecture when decisions change, `[Unreleased]` in `CHANGELOG.md` for notable technical changes, and plain-English [RELEASE_NOTES.md](RELEASE_NOTES.md) for user-facing changes. At substantial milestones, include a release candidate assessment (`Release recommended: YES/NO`, version, reason, blockers, unverified checks).
