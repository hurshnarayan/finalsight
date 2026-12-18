# Release notes

Public development previews are available on [GitHub Releases](https://github.com/hurshnarayan/finalsight/releases). Stable packages are pending desktop acceptance.

On Ubuntu, run `mise exec -- just linux install` from a configured source checkout to build and install Finalsight Dev. The command prints what to do next after installation. [Source installation guide](linux-installation-readme.md#build-and-install-from-this-repository)

The experimental Linux build runs in a niri session. It captures screenshots in memory and displays streamed answers in a panel intended to leave browser focus intact. Fullscreen focus and recording exclusion still need Linux desktop verification. [Wayland test instructions](docs/development/wayland.md)

The Ubuntu GNOME preview has the floating bar, animated answer tray, screenshot previews, and Settings. Use the bar or your GNOME shortcuts to capture, send, cancel, and copy. The share dialog asks which window or display to capture. The overlay may appear in recordings. [Ubuntu setup instructions](linux-installation-readme.md#ubuntu-gnome)

Install the matching Ubuntu package and open **Finalsight Dev** from the app menu. The bar opens immediately. Approve the shortcut request to use **Alt+Shift+X** to hide or restore the overlay. Settings shows the keys GNOME assigned. Configure an API key or enable offline mock mode in Settings.

GNOME asks what to share when you take your first screenshot. **Settings → Capture source** opens that picker again. Cancelling keeps your existing source. The overlay briefly hides during display screenshots taken by Finalsight itself.

On GNOME 50, Finalsight Dev enables its bundled cursor extension when you launch with the cue on. The first installation may need a fresh GNOME login. [Setup instructions](linux-installation-readme.md#cursor-cue)
