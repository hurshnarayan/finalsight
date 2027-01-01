# Release policy

## Version and authorization

`[workspace.package].version` in `Cargo.toml` is the single version source. Bundles, executable metadata, manifests, `--version`, Settings footer text and release notes must read from or agree with it. During 0.x, a patch preserves compatibility, a minor may change it with documented migration steps, and `MAJOR` breaks compatibility.

- **Dev & experimental builds/releases (`vx.x.x-dev` / `vx.x.x-dev.N`):** All unreleased builds, debug builds, and experimental test releases MUST carry the `-dev` prerelease identifier (`MAJOR.MINOR.PATCH-dev` or `MAJOR.MINOR.PATCH-dev.N` in `Cargo.toml`, e.g., `0.1.0-dev.1`; `v0.1.0-dev`, then `v0.1.0-dev.2` for sequential dev cuts on GitHub). The experimental Wayland track uses `v0.2.0-dev` / `v0.2.0-dev.N` (no separate `-exp` suffix). Never tag, label, or package a `-dev` build as bare `vx.x.x`.
- **Stable public releases (`vx.x.x` only):** Reserve bare `vMAJOR.MINOR.PATCH` tags and non-`-dev` `Cargo.toml` versions (for example `0.1.0` / `v0.1.0`) strictly for approved releases that pass all release gates. Remove `-dev` only as part of an approved stable release step.

## Changelog vs. release notes

- **`CHANGELOG.md` (technical record):** Preserve complete version history and maintain `[Unreleased]` at the top for every meaningful engineering change (features, bug fixes, capture/inference improvements, measurements, and known limitations) written in clear, plain English.
- **`RELEASE_NOTES.md` (user-facing):** Maintain an `[Unreleased]` section for upcoming user-facing highlights and keep published version sections below it. Write short, plain-English notes focused on tangible user benefits. Never include source file paths, internal symbol names, or debug jargon in `RELEASE_NOTES.md`.

## When to recommend a release (and when not to)

- **Do NOT recommend a public release** after every individual commit, single routine bug fix, internal refactor, documentation edit, or maintenance task. Continue accumulating verified work under `[Unreleased]` in `CHANGELOG.md`.
- **Recommend a public (`vx.x.x`) release ONLY when** one or more of the following hold and the release gates can pass:
  - A significant milestone or user-facing feature track is complete and verified.
  - A substantial improvement in capture reliability, accuracy, latency, or resource usage is verified.
  - Enough smaller verified fixes and improvements have accumulated to provide meaningful user value.
  - A critical reliability, compatibility, or security bug requires a timely patch release.
- **Developer/experimental pre-releases (`vx.x.x-dev.N` via `just package-wayland` / `just package-ubuntu`):** May be recommended or cut when explicit desktop testing is needed across builds, keeping `-dev` intact.

## Release candidate assessment & authorization

At substantial milestones, include a concise **Release candidate assessment**:
- **Release recommended:** `YES` or `NO`
- **Current / Suggested version:**
- **Reason:**
- **Most significant user-facing improvements:**
- **Remaining release blockers & unverified checks:**

Only prepare a final versioned release after explicit user authorization:
1. Verify the approved version number and remove `-dev` in `Cargo.toml` (only on explicit approval).
2. Move `[Unreleased]` entries in `CHANGELOG.md` and `RELEASE_NOTES.md` into their matching dated version sections.
3. Prepare a concise **What's New** summary (short user-benefit bullets for `docs/releases/<version>.md`, GitHub Releases, and any in-app or website announcement) derived from the verified `RELEASE_NOTES.md` highlights without internal jargon or unverified claims.
4. Run all release gates (`just fmt-check check lint test smoke smoke-inference smoke-macos accept docs`) and `just verify-stable` ([scripts/verify_stable_release.sh](scripts/verify_stable_release.sh)).
5. Obtain separate approval for staging, committing, tagging, pushing, and publishing per [AGENTS.md](AGENTS.md#git-authorization-and-authorship).

## Build-configuration isolation (developer vs. public)

Developer and experimental paths must be separated at compile/build time (`crates/core/src/build_info.rs` `IS_DEV_BUILD` / `CHANNEL`), never via disabled-by-default runtime toggles alone:
- Public stable builds (`just build` on a non-`-dev` `Cargo.toml` without `experimental`) compile with `IS_DEV_BUILD = false` (`CHANNEL = "stable"`).
- Debug (`cargo run`), `-dev` prerelease (`0.1.0-dev.1`), and `experimental` (`--features finalsight/experimental`) builds compile with `IS_DEV_BUILD = true` (`CHANNEL = "dev"` or `"experimental"`).
- `just verify-stable` runs [scripts/verify_stable_release.sh](scripts/verify_stable_release.sh) to reject `-dev` versions, `(dev)` / `(experimental)` channels, and `Dev` / `Experimental` bundle identities.

The [Git authorization and authorship rules](AGENTS.md#git-authorization-and-authorship) apply to release work. Get separate approval for version changes, staging, commits, tags, branch operations, pushes and publication. Preserve human authorship, required third-party credit and the user's identity and signing settings.

## Proposed distribution

Use GitHub Releases as the source for versioned downloads and checksums. Mark development tags as prereleases. Keep stable releases free of development assets and use a stable version only after acceptance. The next proposed development version after the existing `v0.1.0-dev.1` is `v0.1.0-dev.2`. [Finalsight release history](https://github.com/hurshnarayan/finalsight/releases)

| Platform | Stable | Development |
| --- | --- | --- |
| macOS Homebrew tap | `brew install --cask hurshnarayan/tap/finalsight` | `brew install --cask hurshnarayan/tap/finalsight-dev` |
| Ubuntu APT repository | `sudo apt install finalsight` | `sudo apt install finalsight-dev` |

These are proposed install commands. Each macOS cask should pin the SHA-256 and version for its release asset. Ship signed and notarized app bundles with separate stable and development bundle identifiers and settings paths. A private development package can be evaluated locally while signing and desktop acceptance are pending. [Homebrew taps](https://docs.brew.sh/Taps) · [Apple notarization](https://developer.apple.com/documentation/security/notarizing_macos_software_before_distribution)

Ship architecture-specific Ubuntu `.deb` files. Users can install a local download with `apt` before an update repository exists. For the repository, publish signed APT metadata and configure the signing key only for the Finalsight source using `Signed-By`. Stable Ubuntu packages wait for GNOME desktop acceptance. [APT source configuration](https://manpages.debian.org/stable/apt/sources.list.5.en.html)

## Release gates

- **Source and tests.** Build from a reviewed, clean tree with the pinned mise toolchains and committed `Cargo.lock`. Run `just fmt-check`, `just check`, `just lint`, `just test`, `just smoke` and `just accept`. Run feature-specific tests on their target OS. Include real fullscreen, blur, shortcuts, click-through, cancellation and teardown checks. A stub or placeholder gate provides no release evidence.
- **Platforms.** Verify the oldest and current macOS versions on Apple silicon and Intel before advertising either CPU. For experimental Wayland, record tested Linux hardware, compositor versions, portal permissions and degraded paths. List supported hardware from actual evidence. X11 is a placeholder in the current scope.
- **Recording.** Record OS, compositor and rules where applicable, OBS version, capture source and overlay visibility. Test display and browser-window sources separately. Make capture exclusion claims only for combinations verified to omit the panel.
- **Performance and reliability.** Record comparable measurements for cold and warm startup, idle CPU and memory, peak memory with ten shots, encode and stream latency, and binary and bundle size. Test 50 show/hide cycles and verify no focus loss or persistent resource growth. Establish the first maintenance baseline on supported hardware before recommending release. Investigate user-visible regressions and obtain agreement on any accepted trade-off. Open critical or high failures, focus regressions and unintended data disclosures block release. Document narrower limitations and their verification.
- **Dependencies and security.** Review the locked dependency graph and licenses, outstanding advisories and platform requirements. Check packages and tested logs for keys, screenshots and private records. Validate permissions, credential storage, request failure paths and teardown. If the build uses external services, verify data flow disclosures, user controls, retention, authentication, transport protection, timeouts, rate and cost limits, and degraded behavior when the service is unavailable. Check these against the service actually shipped.
- **Artifact isolation and identity.** Build stable and experimental outputs separately. Run `just verify-stable` on the exact executable being put in the stable artifact. Reject experimental identities, flags and internal tools in the stable package. Verify distinct bundle identifiers and settings paths before shipping both channels. Compare package metadata and `--version` to the release version. Produce checksums for the final artifacts. For public macOS distribution, verify signing, notarization and Gatekeeper on the packaged app.
- **Install and rollback.** On clean and existing installations, verify startup, required permission grants, upgrade and settings preservation. Test installing experimental alongside stable. Keep the previous signed build and checksums available. Back up any settings affected by migrations. Verify that the previous build can be restored with its settings without exposing credentials. Rehearse this before publishing an incompatible change.
- **Documentation.** Confirm installation, hotkeys, configuration, privacy, support and release notes match the shipped behavior. Include known limitations and changes users must make. Check and update the Linux guide with each Linux release. [Linux installation guide](linux-installation-readme.md)

Assess each substantial milestone with the current and suggested version, user-facing changes, release yes or no, known issues, performance evidence, unverified behavior and remaining gates. Share the assessment before asking for publication approval.
