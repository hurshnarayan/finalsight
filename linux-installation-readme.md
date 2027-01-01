# Install Finalsight on Linux

Choose the fastest install method for your setup:

1. **Fastest on Ubuntu (one-step `apt`, no `git pull` or `mise` needed)** — installs the prebuilt `.deb` directly from [GitHub Releases](https://github.com/hurshnarayan/finalsight/releases/tag/v0.1.0-dev.6). *(There is no hosted `apt install finalsight-dev` repository yet; installing the downloaded `.deb` with `apt` handles all system dependencies automatically.)*
2. **Fedora / `niri` (portable binary, no compiling)** — download `finalsight-0.1.0-dev.6-<target>.tar.gz` from [GitHub Releases](https://github.com/hurshnarayan/finalsight/releases/tag/v0.1.0-dev.6).
3. **Build & update from Git (`git clone` / `git pull` + `mise`)** — compile straight from `experiment/wayland-port`.
4. **The LLM way** — paste one prompt into Claude Code, Antigravity, Cursor, or Codex and let it handle setup.

*(On macOS Apple Silicon, use Homebrew instead: `brew trust hurshnarayan/tap && brew install hurshnarayan/tap/finalsight-dev`.)*

---

## Fast install (no `git pull`, no `mise`)

### Ubuntu GNOME (`apt` with prebuilt `.deb`)

Works on both `amd64` (Intel/AMD) and `arm64` (Apple Silicon VM):

```sh
curl -fLO "https://github.com/hurshnarayan/finalsight/releases/download/v0.1.0-dev.6/finalsight-dev_0.1.0-dev.6_$(dpkg --print-architecture).deb"
sudo apt install --reinstall "./finalsight-dev_0.1.0-dev.6_$(dpkg --print-architecture).deb"
```

After installation, continue to [Open Finalsight Dev](#3-open-finalsight-dev). (On first install, sign out and back in once if GNOME hasn't discovered the cursor & stealth extension yet, or click **Fix extension** in **Settings -> Privacy**.)

### Fedora & `niri` (portable binary tarball)

Download the matching `finalsight-0.1.0-dev.6-x86_64-unknown-linux-gnu.tar.gz` or `finalsight-0.1.0-dev.6-aarch64-unknown-linux-gnu.tar.gz` archive (plus `SHA256SUMS.txt`) from [v0.1.0-dev.6](https://github.com/hurshnarayan/finalsight/releases/tag/v0.1.0-dev.6):

```sh
tar -xzf finalsight-0.1.0-dev.6-$(uname -m)-unknown-linux-gnu.tar.gz
cd finalsight-0.1.0-dev.6-$(uname -m)-unknown-linux-gnu
./finalsight --check
./finalsight --show
```

*(Fedora GNOME users also copy `integrations/gnome-shell/finalsight-cursor@hurshnarayan.github.io` from source if using the extension manually, or run `mise exec -- just linux run` from a Git checkout.)*

### The LLM way (let an AI agent install & configure everything)

Paste this into Claude Code, Antigravity, Cursor, or Codex on your Linux desktop:

```text
Go to https://github.com/hurshnarayan/finalsight/releases/tag/v0.1.0-dev.6, download the matching .deb for this Ubuntu architecture (or the portable .tar.gz on Fedora/niri), verify SHA256SUMS.txt, install it with sudo apt install (or unpack and install runtime deps + GNOME extension), set up my API key or offline mock mode if I provide one, run `--check`, and start Finalsight.
```

---

## Ubuntu GNOME

### Build and update from this repository (`git clone` / `git pull` + `mise`)

Run these steps in Ubuntu's Terminal on the machine where you want to use Finalsight. Quit Finalsight Dev before updating an existing installation.

1. Install the tools and GLib development files needed to compile and package the app.

   ```sh
   sudo apt install build-essential pkg-config libglib2.0-dev git file
   ```

2. Install and activate mise if you do not already use it. Follow the Linux setup instructions, then return to this guide. [mise installation instructions](https://mise.jdx.dev/getting-started.html)
3. Clone the repository (first time) or pull the latest commits (updates):

   ```sh
   # First time:
   git clone --branch experiment/wayland-port https://github.com/hurshnarayan/finalsight.git
   cd finalsight

   # Updating an existing clone:
   git pull origin experiment/wayland-port
   ```

4. Install the pinned tools and build + APT-install Finalsight Dev:

   ```sh
   mise install
   mise exec -- just linux install
   ```

The recipe detects ARM64 or AMD64, builds the experimental release, and creates a `.deb` in `dist/`. It then asks APT to install that package, including the runtime dependencies, app-menu entry, and GNOME cursor extension. Enter your Ubuntu password when asked and approve APT's installation. Your terminal will print the next steps only after installation succeeds.

When the command finishes, continue with [Open Finalsight Dev](#3-open-finalsight-dev). A first installation may need one sign-out and back in for GNOME to discover the cursor extension.

To update later, obtain the source version you want to install, quit Finalsight Dev, and run `mise exec -- just linux install` again. It reinstalls the package even when the version number is unchanged. It keeps your preferences and API key in their existing configuration folder.

### Run from this repository

After setting up the build tools above, open Terminal in the repository folder inside your Linux desktop session and run the command below.

```sh
mise exec -- just linux run
```

It builds the experimental Linux release and launches it. The first build can take a while. On GNOME the bar opens when the app starts. On niri, use your configured shortcuts to capture and show the overlay.

You can pass app commands and flags after `run`. For example, this command checks the desktop capabilities and exits.

```sh
mise exec -- just linux run --check
```

This source build uses its own `config.json` and API key beside the executable under `target/experimental/`. Configure its provider and key, or enable offline mock mode, when you first open it. On GNOME, the recipe prints a cursor setup reminder before launching. Source runs need **Finalsight Cursor** enabled in GNOME **Extensions** and **Cursor cue** turned on in **Settings → Appearance**. [Source extension setup](#portable-build-on-ubuntu)

To open the copy installed by `just linux install`, use **Finalsight Dev** in Ubuntu's app menu. The install recipe prints the first-run steps, including when to sign out and back in for GNOME to discover the extension.

### Recipe reference

Run these commands from the repository folder. `just linux install` builds and installs the Ubuntu app. The earlier `just install` and `just install-ubuntu` commands also work.

| Command | What it does |
| --- | --- |
| `mise exec -- just --list` | Show recipes grouped by task |
| `mise exec -- just linux install` | Build, package and install Finalsight Dev on Ubuntu, then print next steps |
| `mise exec -- just linux run` | Build and launch the experimental Linux app from source |
| `mise exec -- just linux run --check` | Build and check the Linux desktop capabilities, then exit |
| `mise exec -- just build-experimental` | Build the experimental executable in `target/experimental/release/` |
| `mise exec -- just package-ubuntu <linux-target> <path-to-binary>` | Create a `.deb` from an existing Linux executable |
| `mise exec -- just package-wayland <linux-target> <path-to-binary>` | Create a portable archive from an existing Linux executable |
| `mise exec -- just check` | Type-check the workspace |
| `mise exec -- just test` | Run the workspace tests |

The package commands accept `aarch64-unknown-linux-gnu` for ARM64 and `x86_64-unknown-linux-gnu` for AMD64. The install recipe selects the target automatically. A build triggered by the install recipe lives under `target/experimental/<linux-target>/release/`.

### Install a downloaded package

If you built and installed with `just linux install`, continue with [Open Finalsight Dev](#3-open-finalsight-dev). Follow the steps below when you have a downloaded `.deb`.

### 1. Choose the right installer

At Ubuntu login, select **Ubuntu** for the Wayland session. In Ubuntu’s Terminal, run `dpkg --print-architecture` to see which file to use.

| Terminal output | Filename ends with | Typical machine |
| --- | --- | --- |
| `arm64` | `_arm64.deb` | Ubuntu VM on an Apple silicon Mac |
| `amd64` | `_amd64.deb` | Intel or AMD PC |

Use the `.deb` provided with your build. Published downloads are listed under **Assets** on the release page. [GitHub Releases](https://github.com/hurshnarayan/finalsight/releases)

### 2. Install or update

If Finalsight Dev is already running, quit it from the bar’s menu before installing. To download and install directly from GitHub Releases via `apt` in one step (zero `git pull`, zero Rust toolchain):

```sh
curl -fLO "https://github.com/hurshnarayan/finalsight/releases/download/v0.1.0-dev.6/finalsight-dev_0.1.0-dev.6_$(dpkg --print-architecture).deb"
sudo apt install --reinstall "./finalsight-dev_0.1.0-dev.6_$(dpkg --print-architecture).deb"
```

Or if you saved the `.deb` directly in **Downloads**, run this in Ubuntu’s Terminal.

```sh
sudo apt install --reinstall "$HOME/Downloads/finalsight-dev_0.1.0-dev.6_$(dpkg --print-architecture).deb"
```

If the filename or folder differs, use the exact path to your download and keep the quotes around it. Enter your Ubuntu password if asked. Terminal doesn’t display characters while you type the password. Wait for the command to finish. `--reinstall` also works when the new `.deb` has the same version as the installed copy.

### 3. Open Finalsight Dev

Open Ubuntu’s app menu, search for **Finalsight Dev**, and launch it. The floating bar should appear. If GNOME asks to add keyboard shortcuts, choose **Add**. You can use the bar’s buttons right away and see the shortcuts GNOME assigned under **Settings → Shortcuts**. If GNOME leaves a shortcut unassigned, see [keyboard shortcuts](#keyboard-shortcuts).

### 4. Choose offline or live answers

Open **Settings** from the floating bar and select **General**.

- **Try it offline.** Turn on **Offline mock mode**. You can take screenshots and press **Solve** to see a sample answer without an account.
- **Use live answers.** Turn off **Offline mock mode**. In **Provider**, choose **OpenAI** or **Gemini**. Copy the API key for that provider and click **Paste key** on the **API key** row. The provider choice sets the endpoint and model.

### 5. Take your first screenshot and solve

1. Open the window you want to capture. Click **Take Screenshot** in the Finalsight bar.
2. In Ubuntu’s share dialog, select a window or display, then click **Share**. The first screenshot appears as a thumbnail. If you cancel, click **Take Screenshot** again when ready.
3. Take more screenshots if the content spans several views. Click a thumbnail to review it. You can delete individual shots in Preview.
4. Click **Solve** when the shots are ready. The answer appears in the tray. Use **Copy** to copy the generated code.

To change the window or display later, open **Settings → General → Capture source** and click **Choose**. Cancelling a source change keeps your existing selection. Screenshots stay in memory, and **Solve** sends them to your provider in live mode.

### Cursor cue

On GNOME 50, Finalsight Dev automatically enables the bundled **Finalsight Cursor** extension on launch when **Settings → Appearance → Cursor cue** is on. If the cue is missing after the first install, sign out of Ubuntu and back in once so GNOME discovers the extension. Then open Finalsight Dev again.

The extension shares the current pointer position with apps on the local session bus. It keeps no history and sends nothing over the network. You can disable **Finalsight Cursor** in GNOME **Extensions**. Finalsight respects that setting on later launches.

### Keyboard shortcuts

**Alt+Shift+X** hides or restores the bar by default. See **Settings → Shortcuts** for your actual bindings. If the bar is hidden or clicks pass through it, open **Finalsight Dev** again from Ubuntu’s app menu to restore the bar and its buttons. [Full shortcut reference](shortcuts.md)

If GNOME leaves an action unassigned, or your version of GNOME does not offer shortcut approval, open **Ubuntu Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts**. Add a shortcut using the command for that action.

| Suggested shortcut | Command |
| --- | --- |
| Ctrl+Shift+Space | `finalsight-dev capture` |
| Ctrl+Shift+Enter | `finalsight-dev send` |
| Ctrl+Shift+A | `finalsight-dev copy` |
| Ctrl+Shift+P | `finalsight-dev preview` |
| Ctrl+Shift+Backspace | `finalsight-dev drop-last` |
| Ctrl+Shift+N | `finalsight-dev reset` |
| Ctrl+Shift+C | `finalsight-dev click-through` |
| Ctrl+Shift+O | `finalsight-dev opacity-toggle` |
| Ctrl+Shift+Minus | `finalsight-dev opacity-dec` |
| Ctrl+Shift+Equal | `finalsight-dev opacity-inc` |
| Ctrl+Shift+V | `finalsight-dev peek` |
| Alt+Shift+X | `finalsight-dev hide` |
| Ctrl+Alt+H | `finalsight-dev nav-left` |
| Ctrl+Alt+J | `finalsight-dev nav-down` |
| Ctrl+Alt+K | `finalsight-dev nav-up` |
| Ctrl+Alt+L | `finalsight-dev nav-right` |
| Ctrl+Shift+Q | `finalsight-dev quit` |

### Settings and checks

Updates keep your settings and key in `~/.config/finalsight-dev/`, or in `finalsight-dev/` under `$XDG_CONFIG_HOME` if you set it. To use a custom endpoint or model, set `FINALSIGHT_API_BASE_URL` and `FINALSIGHT_MODEL` in a `.env` file in that folder. Environment variables set before launch take priority. [Configuration reference](README.md#configuration-and-privacy)

If the bar or capture fails to start, open Terminal in the Ubuntu desktop and run the capability check.

```sh
FINALSIGHT_MOCK=1 finalsight-dev --check
```

### Portable build on Ubuntu

On an Ubuntu GNOME desktop, install the runtime tools and libraries for the portable executable.

```sh
sudo apt install ca-certificates libglib2.0-bin xwayland xdg-desktop-portal-gnome \
  gstreamer1.0-tools gstreamer1.0-pipewire gstreamer1.0-plugins-base gstreamer1.0-plugins-good
```

Put the binary in a writable folder, then run `./finalsight --show` from that folder. Preferences stay beside the executable. For the cursor cue, copy `integrations/gnome-shell/finalsight-cursor@hurshnarayan.github.io` from the source tree to `~/.local/share/gnome-shell/extensions/`. Sign out and back in, enable **Finalsight Cursor** in GNOME **Extensions**, then open Finalsight.

## niri

Use the experimental portable Linux build in a niri session. Install `grim` and make sure GNU `timeout` is available. Put the executable in a writable folder, and add niri shortcuts pointing to that executable. The [niri setup and test guide](docs/development/wayland.md#niri) has the build command and exact shortcut entries.

From the executable’s folder, run `./finalsight --check`. For a first test without an API key, start the app with `FINALSIGHT_MOCK=1 ./finalsight`. The overlay starts hidden. Use your Capture shortcut to take a screenshot, then use your Send shortcut to see a sample answer. Once your provider is configured, launch with `./finalsight` for live answers. [Configuration reference](README.md#configuration-and-privacy)
