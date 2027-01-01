# Release notes

## [Unreleased]

## [0.1.0-dev.6] - 2027-01-01 (Pre-release)

- **Prebuilt Ubuntu `apt` packages (`amd64` & `arm64`) and portable Linux archives:** First full multi-architecture GitHub Actions Linux build attaching ready-to-install `.deb` installers (`sudo apt install ./finalsight-dev_*.deb`) and portable binaries directly to GitHub Releases.

## [0.1.0-dev.5] - 2027-01-01 (Pre-release)

- **Prebuilt Ubuntu `apt` packages (`amd64` & `arm64`) and portable Linux archives:** Fixes Linux continuous integration packaging and attaches ready-to-install `.deb` installers (`sudo apt install ./finalsight-dev_*.deb`) plus portable binary bundles directly to GitHub Releases.

## [0.1.0-dev.4] - 2027-01-01 (Pre-release)

- **Prebuilt Ubuntu `apt` packages (`amd64` & `arm64`) and portable Linux archives:** GitHub Releases now ship ready-to-install `.deb` installers (`sudo apt install ./finalsight-dev_*.deb`) and portable binary bundles built automatically without requiring Rust on your Linux machine, alongside fast zero-clone install and AI-agent setup instructions.

## [0.1.0-dev.2] - 2027-01-01 (Pre-release)

- **Full-page capture in fullscreen macOS browsers:** Capturing while your browser is in fullscreen now selects the main webpage window instead of clipping only the top navigation bar or a small helper strip.
- **Sharper code screenshot reading:** Standard-resolution screenshots stay at native crispness (`2048 px` max edge, quality `92`) with stricter starter identifier copying so exact platform function names stay accurate.
- **Bottom-right pointer indicator:** The pointer status indicator sits cleanly below and to the right of your cursor, adjusts for macOS cursor sizes, and flips near screen edges.
- **True transparent glass, quick shortcuts & Reset defaults:** Glass opacity now dials smoothly from `5%` to `100%` across every overlay panel while keeping text crisp. Use `Ctrl+Shift+O` (or **Transparent mode** in **Settings → Appearance**) to flip `10%` stealth transparency, `Ctrl+Shift+Minus` / `Ctrl+Shift+Equal` to adjust by `5%`, or click **Reset defaults** in **Settings → Appearance** to restore `14px` font, `82%` opacity, and cues.
- **Layered GNOME stealth (Ubuntu & Fedora):** Both the overlay bar and cursor cue now auto-hide automatically when you start a full-monitor share or recording (staying visible during single-window shares), with a `5 s` **Peek** shortcut (`Ctrl+Shift+V`). On GNOME Wayland, `Print Screen` screenshots and area captures exclude the overlay without flickering, optional patched-Mutter environments stay invisible even during monitor casts, and **Settings → Privacy** shows clear live status plus a one-click **Fix extension** button.
- **Source run and Ubuntu installer:** `just linux run` builds and opens the experimental Linux app from source, alongside `just linux install` for Ubuntu `.deb` packaging.

## Development previews (Finalsight Dev)

Public development previews are available on [GitHub Releases](https://github.com/hurshnarayan/finalsight/releases). Stable packages are pending desktop acceptance.

On Ubuntu, run `mise exec -- just linux install` from a configured source checkout to build and install Finalsight Dev. The command prints what to do next after installation. [Source installation guide](linux-installation-readme.md#build-and-install-from-this-repository)

Use `mise exec -- just linux run` inside your Linux desktop to build and open the app from source. Add `--check` to check desktop capabilities. The source build keeps its own settings beside the executable.

The experimental Linux build runs in a niri session. It captures screenshots in memory and displays streamed answers in a panel intended to leave browser focus intact. Fullscreen focus and recording exclusion still need Linux desktop verification. [Wayland test instructions](docs/development/wayland.md)

The Ubuntu GNOME preview has the floating bar, animated answer tray, screenshot previews, and Settings. Use the bar or your GNOME shortcuts to capture, send, cancel, and copy. The share dialog asks which window or display to capture. The overlay may appear in recordings. [Ubuntu setup instructions](linux-installation-readme.md#ubuntu-gnome)

Install the matching Ubuntu package and open **Finalsight Dev** from the app menu. The bar opens immediately. Approve the shortcut request to use **Alt+Shift+X** to hide or restore the overlay. Settings shows the keys GNOME assigned. Configure an API key or enable offline mock mode in Settings.

GNOME asks what to share when you take your first screenshot. **Settings → Capture source** opens that picker again. Cancelling keeps your existing source. The overlay briefly hides during display screenshots taken by Finalsight itself.

On GNOME 50, Finalsight Dev enables its bundled cursor extension when you launch with the cue on. The first installation may need a fresh GNOME login. [Setup instructions](linux-installation-readme.md#cursor-cue)
