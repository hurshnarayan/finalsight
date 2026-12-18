# Release policy

## Version and authorization

`[workspace.package].version` in `Cargo.toml` is the version source. Bundles, executable metadata, manifests and release notes must agree with it. Use `vMAJOR.MINOR.PATCH` tags after approval. During 0.x, a patch preserves compatibility and a minor may change it with documented migration steps. Use prerelease identifiers for test releases. The experimental Wayland track plans versions in the `0.2.0-exp.N` series.

Keep changes under Unreleased until publication. Move the released entries into a dated section, write `docs/releases/<version>.md`, and update `RELEASE_NOTES.md` when a release is approved. Version changes, tags, signing distribution builds, publication, installation and stable merges require the applicable user authorization.

The [Git authorization and authorship rules](AGENTS.md#git-authorization-and-authorship) apply to release work. Get separate approval for version changes, staging, commits, tags, branch operations, pushes and publication. A tagged or signed build can be recommended for release once it passes the gates. Publication needs its own approval. Preserve human authorship, required third-party credit and the user's identity and signing settings.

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
