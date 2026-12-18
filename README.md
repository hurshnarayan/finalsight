# Finalsight

Run the capability check.

```sh
mise exec -- just run --check
```

Finalsight is a desktop overlay for users who want an algorithm explanation and C++ example for a problem shown on a web page. On macOS, it buffers captures in memory and streams a response to a scrollable panel. Experimental Wayland follows macOS, and the X11 crates are placeholders. Full desktop acceptance is pending.

## macOS

Run `mise exec -- just run` before opening the fullscreen page. Grant Screen Recording permission in System Settings when prompted, then relaunch if macOS requires it. `--check` reports permission and capture API without prompting. Use `Ctrl+Shift+Space` to capture, `Shift+Option+X` to toggle the overlay panel on and off, and `Ctrl+Shift+Q` to quit. See [shortcuts.md](shortcuts.md) for the full shortcut reference and [config.schema.json](config.schema.json) for settings. On macOS, letter and digit shortcuts use ANSI key positions. The status panel starts in click-through mode.

Capture the page from top to bottom. Press `Ctrl+Shift+Space` for each shot, then `Ctrl+Shift+Enter` (`Solve`) to submit the buffered screenshots. `Ctrl+Shift+A` copies the last complete fenced code block. To scroll a long response, scroll directly inside the panel (`Ctrl+Shift+C` toggles click-through). Thumbnails and inference stats stay in view while the response scrolls.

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

The first run creates `config.json` next to the executable. See [config.schema.json](config.schema.json) for settings and hotkeys. The renderer uses `fontSize` from 8 to 48 px and `opacity` for the panel background. Keep `apiKey` empty. Provide `FINALSIGHT_API_KEY` (legacy `LENS_API_KEY` also works) through your shell, a credential manager, or a gitignored `.env` copied from [.env.example](.env.example) (`just` loads `.env` automatically). Optional `FINALSIGHT_API_BASE_URL`, `FINALSIGHT_MODEL`, and `FINALSIGHT_MOCK` environment variables override `config.json` at runtime without writing to it. Local HTTP endpoints are supported on loopback and can run without a key. Remote endpoints use HTTPS. The service must support streaming Chat Completions. Finalsight asks for streamed usage and displays token counts when the provider returns them.

Set `mock` to `true` for an offline canned response. Mock mode does not require an API key. To customize the live prompt, place a copy of [system_prompt.txt](system_prompt.txt) beside the executable and edit it. Finalsight reads it on each live request.

The desktop workflow probes capabilities once per startup or `--check`. In live mode, Finalsight sends the buffered screenshots to the inference endpoint you configure. Those images may include other visible material on your screen. The provider's data handling terms apply.

## Recording limitations

The macOS panel sets `NSWindow.sharingType = .none`. Apple describes this value as legacy. ScreenCaptureKit and OBS's macOS Screen Capture can show the panel. Results depend on the recording source and its filters. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source)

### Wayland and GNOME limitations

Wayland full-output recordings include the visible overlay. GNOME lacks layer-shell. On GNOME the planned fallback is an unmanaged floating window where the compositor permits it. Placement above fullscreen and focus behavior require verification in that session.

See [AGENTS.md](AGENTS.md) for development rules, [ARCHITECTURE.md](ARCHITECTURE.md) for platform decisions, and [RELEASE_POLICY.md](RELEASE_POLICY.md) for release checks. This workspace has no license file or stable release yet: unreleased and experimental dev builds use `vx.x.x-dev` (or `vx.x.x-dev.N`), while verified stable releases use `vx.x.x` only.
