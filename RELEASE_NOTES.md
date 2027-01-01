# Release notes

## [Unreleased]

- **Full-page capture in fullscreen browsers:** Capturing while your browser is in fullscreen now grabs the main problem page instead of clipping only the top navigation bar.
- **Sharper code screenshot reading:** Standard-resolution screenshots are preserved at full crispness so exact starter function names and small editor characters stay clear.
- **Bottom-right pointer indicator:** The small pointer status indicator now sits cleanly below and to the right of your cursor, scales smoothly across macOS pointer sizes, and flips automatically near screen edges.

## Latest pre-release: v0.1.0-dev (macOS Apple Silicon)

There are no finished stable (`vx.x.x`) releases yet. The first development pre-release (`v0.1.0-dev`, targeting `aarch64-apple-darwin` Apple Silicon Macs) adds:

- Nonactivating dark-glass floating bar, screenshot stack, scrollable code tray, and `Try again` retry option when inference fails.
- Minimal triangle cursor cue with blue idle state, subtle blue-green processing pulse, temporary red inline error pill, Accessibility cursor-size spacing, and instant `Shift+Option+X` hide.
- Manual screenshot queue, nonactivating screenshot preview window, monochrome Settings panel, offline mock streaming, and environment-based `LENS_API_KEY` loading.

Pre-release and experimental development builds always carry a `-dev` suffix (`vx.x.x-dev` / `vx.x.x-dev.N`), while approved stable releases use `vx.x.x` only. See [v0.1.0-dev release notes](docs/releases/v0.1.0-dev.md) for checksums, target scope, and known limitations.
