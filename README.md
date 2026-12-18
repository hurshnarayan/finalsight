# lens

Run the capability check.

```sh
mise exec -- just run --check
```

lens is a desktop overlay for users who want an algorithm explanation and C++ example for a problem shown on a web page. It buffers captures in memory and streams a response to a scrollable panel. The experimental Linux build supports a GNOME Wayland path and a niri path. Linux desktop acceptance is pending.

## macOS

Run `mise exec -- just run` before opening the fullscreen page. Grant Screen Recording permission in System Settings when prompted, then relaunch if macOS requires it. `--check` reports permission and capture API without prompting. Use `Ctrl+Shift+Space` to capture, `Shift+Option+X` to toggle the overlay panel on and off, and `Ctrl+Shift+Q` to quit. See [shortcuts.md](shortcuts.md) for the full shortcut reference and [config.schema.json](config.schema.json) for settings. On macOS, letter and digit shortcuts use ANSI key positions. The status panel starts in click-through mode.

Capture the page from top to bottom. lens submits the session after 700 ms without a change. `Ctrl+Shift+Enter` sends immediately. `Ctrl+Shift+A` copies the last complete fenced code block. To scroll a long response, toggle click-through off with `Ctrl+Shift+C` and scroll over the panel. Thumbnails and inference stats stay in view while the response scrolls.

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

The build writes a stripped local binary to `target/release/lens`. Smoke checks both build channels. The inference smoke check uses a synthetic local server and no model account. Application bundles and installation instructions come with the release tooling.

Review the [Git authorization and authorship rules](AGENTS.md#git-authorization-and-authorship) and [commit and branch checkpoints](AGENTS.md#commit-and-branch-checkpoints) before changing Git state.

## Configuration and privacy

The first run creates `config.json` next to the executable. See [config.schema.json](config.schema.json) for settings and hotkeys. The renderer uses `fontSize` from 8 to 48 px and `opacity` for the panel background. Keep `apiKey` empty in `config.json`. Provide an API key either via `LENS_API_KEY` (shell, credential manager, or gitignored `.env` copied from [.env.example](.env.example)), or manually via **Settings → General → API key → Paste key** on macOS / `lens set-key` on Linux (stored in a `0600` `lens.key` file next to `config.json`; `LENS_API_KEY` takes precedence when set). Optional `LENS_API_BASE_URL`, `LENS_MODEL`, and `LENS_MOCK` environment variables override `config.json` at runtime without writing to it. Local HTTP endpoints are supported on loopback and can run without a key. Remote endpoints use HTTPS. The service must support streaming Chat Completions. lens asks for streamed usage and displays token counts when the provider returns them.

Set `mock` to `true` for an offline canned response. Mock mode does not require an API key. To customize the live prompt, place a copy of [system_prompt.txt](system_prompt.txt) beside the executable and edit it. lens reads it on each live request.

The desktop workflow probes capabilities once per startup or `--check`. In live mode, lens sends the buffered screenshots to the inference endpoint you configure. Those images may include other visible material on your screen. The provider's data handling terms apply.

## Experimental Wayland

### Ubuntu GNOME

Use the normal **Ubuntu** session at login. Install the GNOME runtime dependencies:

```sh
sudo apt-get update
sudo apt-get install -y --no-install-recommends curl xwayland xdg-desktop-portal-gnome gstreamer1.0-tools gstreamer1.0-pipewire gstreamer1.0-plugins-base gstreamer1.0-plugins-good
```

Install the prebuilt experimental Linux archive for ARM64 (`aarch64`), or build from source on `x86_64` (`libglib2.0-dev` + `cargo build --locked --release --workspace --no-default-features --features lens/experimental --target-dir target/experimental`). This block verifies the ARM64 archive and copies the executable to your user bin directory.

```sh
(
  set -eu
  arch=$(uname -m)
  case "$arch" in aarch64) ;; *) echo "Prebuilt archive is aarch64 only; build from source on $arch" >&2; exit 1 ;; esac
  pkg="lens-0.1.0-dev.1-${arch}-unknown-linux-gnu"
  base="https://github.com/hurshnarayan/finalsight/releases/download/v0.1.0-dev.1"
  tmp=$(mktemp -d)
  trap 'rm -r -- "$tmp"' 0
  cd "$tmp"
  curl -fsSL -O "$base/$pkg.tar.gz" -O "$base/SHA256SUMS.txt"
  grep -F "  $pkg.tar.gz" SHA256SUMS.txt | sha256sum -c -
  tar -xzf "$pkg.tar.gz"
  mkdir -p "$HOME/.local/bin"
  install -m 755 "$pkg/lens" "$HOME/.local/bin/lens"
)
```

Check readiness and start in offline mock mode (or set a manual API key in `0600` `~/.local/bin/lens.key` from your clipboard/stdin and launch live):

```sh
LENS_MOCK=1 ~/.local/bin/lens --check
LENS_MOCK=1 ~/.local/bin/lens
# Or save a key manually for live mode (reads clipboard or piped stdin):
~/.local/bin/lens set-key
```

Choose the browser window or display in the GNOME share dialog **before entering fullscreen**. Sharing a browser window keeps the overlay out of the app's own screenshots of that window. GNOME shows its sharing indicator. The floating bar starts hidden. Capture or toggle visibility to show it. Use its controls to solve or cancel, preview shots, scroll, copy, and open Settings. Use `lens click-through` to pass all pointer input back to the underlying app.

In **Settings → Keyboard → View and Customize Shortcuts → Custom Shortcuts**, bind these commands. Replace `/home/YOU` with your home directory.

| Shortcut | Command |
| --- | --- |
| Ctrl+Shift+Space | `/home/YOU/.local/bin/lens capture` |
| Ctrl+Shift+Enter | `/home/YOU/.local/bin/lens send` |
| Ctrl+Shift+A | `/home/YOU/.local/bin/lens copy` |
| Ctrl+Shift+P | `/home/YOU/.local/bin/lens preview` |
| Ctrl+Shift+C | `/home/YOU/.local/bin/lens click-through` |
| Alt+Shift+X | `/home/YOU/.local/bin/lens hide` |
| Ctrl+Alt+K | `/home/YOU/.local/bin/lens scroll-up` |
| Ctrl+Alt+J | `/home/YOU/.local/bin/lens scroll-down` |
| Ctrl+Shift+Q | `/home/YOU/.local/bin/lens quit` |

You can also bind `lens cancel`, `lens preview-prev`, `lens preview-next`, and `lens preview-delete` as custom shortcuts.

The GNOME preview may appear in recordings and display screenshots. Verify fullscreen focus and stacking on your desktop before relying on them. To build from the Linux source snapshot, install `libglib2.0-dev` and run `mise exec -- just build-experimental`.

### niri

Use a niri session with the capture exclusion rule configured before launch. [Build and VM test instructions](docs/development/wayland.md)

## Recording limitations

The macOS panel sets `NSWindow.sharingType = .none`. Apple describes this value as legacy. ScreenCaptureKit and OBS's macOS Screen Capture can show the panel. Results depend on the recording source and its filters. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source)

### Wayland and GNOME limitations

Wayland recording visibility depends on the compositor, its rules, and the capture source. Linux capture exclusion still needs desktop verification. [Wayland architecture](ARCHITECTURE.md#wayland)

See [AGENTS.md](AGENTS.md) for development rules, [ARCHITECTURE.md](ARCHITECTURE.md) for platform decisions, and [RELEASE_POLICY.md](RELEASE_POLICY.md) for release checks. This workspace has no license file or public release yet.
