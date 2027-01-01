# finalsight

Run the capability check.

```sh
mise exec -- just run --check
```

finalsight is a desktop overlay for users who want an algorithm explanation and C++ example for a problem shown on a web page. It buffers captures in memory and streams a response to a scrollable panel. The experimental Linux build supports a GNOME Wayland path and a niri path. Linux desktop acceptance is pending.

## Fast install (`apt`, Homebrew tap, `git pull` + `mise`, or The LLM way)

Choose whichever setup is fastest for your machine from [GitHub Releases](https://github.com/hurshnarayan/finalsight/releases):

- **Ubuntu (`apt` one-liner with prebuilt `.deb`, no `git pull` or `mise` needed):**
  *(Direct `apt` installs the GitHub `.deb` directly; a separate signed `apt` repo is future/pending per `RELEASE_POLICY.md`.)*
  ```sh
  curl -fLO "https://github.com/hurshnarayan/finalsight/releases/download/v0.1.0-dev.6/finalsight-dev_0.1.0-dev.6_$(dpkg --print-architecture).deb"
  sudo apt install --reinstall "./finalsight-dev_0.1.0-dev.6_$(dpkg --print-architecture).deb"
  ```
- **Fedora / `niri` (portable binary, no compiling):** Download `finalsight-0.1.0-dev.6-<target>.tar.gz` (`x86_64` or `aarch64`), unpack, and run `./finalsight --check`.
- **macOS Apple Silicon (Homebrew Tap):**
  ```sh
  brew trust hurshnarayan/tap
  brew install hurshnarayan/tap/finalsight-dev
  ```
- **From Git source (`git clone` / `git pull` + `mise`):**
  ```sh
  git clone --branch experiment/wayland-port https://github.com/hurshnarayan/finalsight.git && cd finalsight
  # (Or to update an existing checkout: git pull origin experiment/wayland-port)
  mise install
  mise exec -- just linux install   # Ubuntu (.deb + apt install + GNOME extension)
  # or Fedora / niri: mise exec -- just linux run
  ```

## The LLM way (let an AI agent set it up for you)

If you're setting up a fresh Ubuntu, Fedora, `niri`, or Mac machine and don't want to touch build commands yourself, paste this into Claude Code, Antigravity, Cursor, or Codex:

```text
Fetch the latest Finalsight development pre-release from https://github.com/hurshnarayan/finalsight/releases for this OS/distro (use `brew trust hurshnarayan/tap && brew install hurshnarayan/tap/finalsight-dev` on Apple Silicon macOS, the prebuilt .deb with `sudo apt install` on Ubuntu, or the portable .tar.gz / `just linux run` on Fedora/niri), verify dependencies (`libglib2.0-dev`, GNOME extension / portal state), configure my API key or mock mode if I provide one, run `--check`, and launch Finalsight.
```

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

To build and install from this repository, open Terminal inside Ubuntu, enter the repository folder, and run the command below after completing the build prerequisites.

```sh
mise exec -- just linux install
```

It builds the experimental release for your machine, packages Finalsight Dev with its desktop launcher and cursor extension, then installs it through APT. APT asks for your Ubuntu password and confirmation. When installation finishes, the recipe prints the steps for opening the app, configuring answers, taking a screenshot, and using the cursor cue. [Build prerequisites and first-run guide](linux-installation-readme.md#build-and-install-from-this-repository)

To build and launch the Linux app directly from source, run `mise exec -- just linux run` inside your Linux desktop session. Use `mise exec -- just linux run --check` to check desktop capabilities. The source build keeps its settings beside its executable. [Running from source](linux-installation-readme.md#run-from-this-repository)

Run `mise exec -- just --list` to see recipes grouped by task. Existing build, packaging, run and check commands are also available.

### niri

Use the experimental portable build in a niri session. [Linux installation guide](linux-installation-readme.md#niri)

To build the experimental Linux executable from source, install `libglib2.0-dev` and run `mise exec -- just build-experimental`. To package it for Ubuntu, run `mise exec -- just package-ubuntu <linux-target> <path-to-binary>`.

## Recording limitations

The macOS panel sets `NSWindow.sharingType = .none`. Apple describes this value as legacy. ScreenCaptureKit and OBS's macOS Screen Capture can show the panel. Results depend on the recording source and its filters. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source)

### Wayland and GNOME limitations

On **niri**, compositor layer rules (`block-out-from "screen-capture" kind="hide"`) exclude the overlay from recordings. On **Ubuntu and Fedora GNOME**, stock Mutter provides no client exclusion flag, so Finalsight ships a 3-layer defense via its bundled GNOME extension: capture auto-hide + `Ctrl+Shift+V` Peek (`Layer 1`, Wayland and X11), stage-only paint exclusion for area shares and `Print Screen` (`Layer 2`, Wayland), and optional patched-Mutter `org.gnome.Mutter.CaptureExclusion` (`Layer 3`). See [shortcuts.md](shortcuts.md) and [Wayland architecture](ARCHITECTURE.md#wayland). Live Linux desktop acceptance is pending.

Development previews are available on [GitHub Releases](https://github.com/hurshnarayan/finalsight/releases). See [AGENTS.md](AGENTS.md) for development rules, [ARCHITECTURE.md](ARCHITECTURE.md) for platform decisions, and [RELEASE_POLICY.md](RELEASE_POLICY.md) for the proposed install channels and release checks.
