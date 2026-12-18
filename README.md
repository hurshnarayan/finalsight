# finalsight

Run the capability check.

```sh
mise exec -- just run --check
```

finalsight is a desktop overlay for users who want an algorithm explanation and C++ example for a problem shown on a web page. It buffers captures in memory and streams a response to a scrollable panel. The experimental Linux build supports a GNOME Wayland path and a niri path. Linux desktop acceptance is pending.

## macOS

Run `mise exec -- just run` before opening the fullscreen page. Grant Screen Recording permission in System Settings when prompted, then relaunch if macOS requires it. `--check` reports permission and capture API without prompting. Use `Ctrl+Shift+Space` to capture, `Shift+Option+X` to toggle the overlay panel on and off, and `Ctrl+Shift+Q` to quit. See [shortcuts.md](shortcuts.md) for the full shortcut reference and [config.schema.json](config.schema.json) for settings. On macOS, letter and digit shortcuts use ANSI key positions. The status panel starts in click-through mode.

Capture the page from top to bottom. finalsight submits the session after 700 ms without a change. `Ctrl+Shift+Enter` sends immediately. `Ctrl+Shift+A` copies the last complete fenced code block. To scroll a long response, toggle click-through off with `Ctrl+Shift+C` and scroll over the panel. Thumbnails and inference stats stay in view while the response scrolls.

## Development

Use mise with the versions in `mise.toml`. If just is missing, bootstrap it with `mise install just`. Then run the project tasks through mise.

```sh
mise exec -- just setup
mise exec -- just check
mise exec -- just test
mise exec -- just build
mise exec -- just smoke
mise exec -- just smoke-inference
```

The build writes a stripped local binary to `target/release/finalsight`. Smoke checks both build channels. The inference smoke check uses a synthetic local server and no model account. Application bundles and installation instructions come with the release tooling.

Review the [Git authorization and authorship rules](AGENTS.md#git-authorization-and-authorship) and [commit and branch checkpoints](AGENTS.md#commit-and-branch-checkpoints) before changing Git state.

## Configuration and privacy

Portable builds create `config.json` next to the executable. The Ubuntu package uses `~/.config/finalsight-dev` by default. See [config.schema.json](config.schema.json) for settings and hotkeys. The renderer uses `fontSize` from 8 to 48 px and `opacity` for the panel background. Keep `apiKey` empty in `config.json`. Set a key in **Settings → General → API key → Paste key**, or run the executable with `set-key` on Linux. Finalsight stores the key in a private `lens.key` file beside `config.json`. The `FINALSIGHT_API_KEY` environment variable takes precedence. Optional `FINALSIGHT_API_BASE_URL`, `FINALSIGHT_MODEL`, and `FINALSIGHT_MOCK` environment variables override `config.json` at runtime without writing to it. Local HTTP endpoints are supported on loopback and can run without a key. Remote endpoints use HTTPS. The service must support streaming Chat Completions. finalsight asks for streamed usage and displays token counts when the provider returns them.

Set `mock` to `true` for an offline canned response. Mock mode does not require an API key. To customize the live prompt, place a copy of [system_prompt.txt](system_prompt.txt) beside `config.json` and edit it. finalsight reads it on each live request.

The desktop workflow probes capabilities once per startup or `--check`. In live mode, finalsight sends the buffered screenshots to the inference endpoint you configure. Those images may include other visible material on your screen. The provider's data handling terms apply.

## Experimental Wayland

### Ubuntu GNOME

Use the normal **Ubuntu** session at login. Save the Finalsight Dev `.deb` in Downloads. Choose **arm64** for an Ubuntu VM on Apple silicon and **amd64** for an Intel or AMD PC. If unsure, run `dpkg --print-architecture` in Ubuntu.

```sh
cd ~/Downloads
sudo apt install "./finalsight-dev_0.1.0-dev.1_$(dpkg --print-architecture).deb"
```

Open **Finalsight Dev** from the app menu. The bar opens immediately. Select **Take Screenshot** and choose a window or display in Ubuntu’s share dialog. Use **Solve** when you’re ready to send the screenshots. For live responses, paste your API key under **Settings → General**. Choose **OpenAI** or **Gemini** in the **Provider** row, then paste the matching API key. The choice sets the endpoint and model. To try it offline, turn on **Offline mock mode** in the same tab. Select **Capture source** there to set or change the shared window or display. Cancelling keeps the previous selection.

The share dialog grants Finalsight local access to the selected source through GNOME’s ScreenCast portal. Each capture stores one screenshot in memory. Live inference sends the buffered screenshots to your configured endpoint when you select **Solve**.

The package keeps your settings, API key, and optional `system_prompt.txt` in `~/.config/finalsight-dev` or under `$XDG_CONFIG_HOME`. To use a non-default endpoint or model, place a `.env` file there with `FINALSIGHT_API_BASE_URL` and `FINALSIGHT_MODEL` (or `LENS_API_BASE_URL` and `LENS_MODEL`, as in the macOS `.env`). Environment variables set before launch take priority. Quit Finalsight before replacing it. Add `--reinstall` to the install command if the updated local package has the same version.

For an offline capability check, run `FINALSIGHT_MOCK=1 finalsight-dev --check`. The GNOME overlay can appear in display screenshots and recordings.

#### Cursor cue

The Ubuntu package includes **Finalsight Cursor** for GNOME 50. Finalsight Dev enables it on launch when **Settings → Appearance → Cursor cue** is on. If you just installed the package into an open GNOME session, sign out and back in once so GNOME discovers the extension, then open Finalsight Dev.

The extension answers current pointer position requests from apps on the local session bus. Finalsight reads the coordinates while the cue is visible to position it over native Wayland apps. The extension keeps no history and sends nothing over the network. Disable it in **Extensions** to stop sharing the coordinates. Finalsight respects that choice on later launches.

For a portable build, copy the [extension directory](integrations/gnome-shell/finalsight-cursor@hurshnarayan.github.io) into `~/.local/share/gnome-shell/extensions/`. Sign out and back in, then enable **Finalsight Cursor** in **Extensions** before opening Finalsight.

#### Keyboard shortcuts

When GNOME offers to add Finalsight’s keyboard shortcuts, select **Add**. Open **Finalsight Settings → Shortcuts** to see the keys GNOME assigned. **Alt+Shift+X** hides or restores the overlay by default. While Preview is open, use **Ctrl+Alt+H/J/K/L** to move between images and **Ctrl+Shift+P** to close it. Use the on-screen **Delete** button to remove the current image.

On GNOME versions without the shortcut portal, or for a shortcut GNOME left unassigned, bind the commands below in **Ubuntu Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts**.

| Shortcut | Command |
| --- | --- |
| Ctrl+Shift+Space | `finalsight-dev capture` |
| Ctrl+Shift+Enter | `finalsight-dev send` |
| Ctrl+Shift+A | `finalsight-dev copy` |
| Ctrl+Shift+P | `finalsight-dev preview` |
| Ctrl+Shift+Backspace | `finalsight-dev drop-last` |
| Ctrl+Shift+N | `finalsight-dev reset` |
| Ctrl+Shift+C | `finalsight-dev click-through` |
| Alt+Shift+X | `finalsight-dev hide` |
| Ctrl+Alt+H | `finalsight-dev nav-left` |
| Ctrl+Alt+J | `finalsight-dev nav-down` |
| Ctrl+Alt+K | `finalsight-dev nav-up` |
| Ctrl+Alt+L | `finalsight-dev nav-right` |
| Ctrl+Shift+Q | `finalsight-dev quit` |

The navigation keys scroll the answer, move between preview images, or switch Settings tabs according to the current view. Open **Finalsight Dev** from the app menu to restore pointer controls after enabling click-through.

For a portable build, install the package’s runtime dependencies, then run the executable from a writable folder with `finalsight --show`. Settings stay beside that executable. To build a portable executable from source on Linux, install `libglib2.0-dev` and run `mise exec -- just build-experimental`. To create a `.deb` from a Linux build, run `mise exec -- just package-ubuntu <linux-target> <path-to-binary>`.

### niri

Use a niri session with the capture exclusion rule configured before launch. [Build and VM test instructions](docs/development/wayland.md)

## Recording limitations

The macOS panel sets `NSWindow.sharingType = .none`. Apple describes this value as legacy. ScreenCaptureKit and OBS's macOS Screen Capture can show the panel. Results depend on the recording source and its filters. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source)

### Wayland and GNOME limitations

Wayland recording visibility depends on the compositor, its rules, and the capture source. Linux capture exclusion still needs desktop verification. [Wayland architecture](ARCHITECTURE.md#wayland)

Development previews are available on [GitHub Releases](https://github.com/hurshnarayan/finalsight/releases). See [AGENTS.md](AGENTS.md) for development rules, [ARCHITECTURE.md](ARCHITECTURE.md) for platform decisions, and [RELEASE_POLICY.md](RELEASE_POLICY.md) for the proposed install channels and release checks.
