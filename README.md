# lens

Run the capability check.

```sh
mise exec -- just run --check
```

lens is a desktop overlay for users who want an algorithm explanation and C++ example for a problem shown on a web page. The macOS backend can capture screenshots into memory and show session status. Experimental Wayland follows macOS, and the X11 crates are placeholders. Inference and full desktop acceptance are pending.

## macOS

Run `mise exec -- just run` before opening the fullscreen page. Grant Screen Recording permission in System Settings when prompted, then relaunch if macOS requires it. `--check` reports permission and capture API without prompting. Use `Ctrl+Shift+Space` to capture, `Ctrl+Shift+X` to hide the status panel, and `Ctrl+Shift+Q` to quit. See the settings schema for the other shortcuts. On macOS, letter and digit shortcuts use ANSI key positions. The status panel starts in click-through mode.

## Development

Use mise with the versions in `mise.toml`. If just is missing, bootstrap it with `mise install just`. Then run the project tasks through mise.

```sh
mise exec -- just setup
mise exec -- just check
mise exec -- just test
mise exec -- just build
mise exec -- just smoke
```

The build writes a stripped local binary to `target/release/lens`. Smoke checks both build channels. Application bundles and installation instructions come with the release tooling.

Review the [Git authorization and authorship rules](AGENTS.md#git-authorization-and-authorship) and [commit and branch checkpoints](AGENTS.md#commit-and-branch-checkpoints) before changing Git state.

## Configuration and privacy

The first run creates `config.json` next to the executable. To see every setting and hotkey default, open [config.schema.json](config.schema.json). Keep `apiKey` empty. Credentials will use protected storage or secure runtime injection when inference lands. Set `mock` to `true` to see the offline-mode status in `--check`.

The desktop workflow responds to hotkeys and, on experimental Wayland, `lens capture`. It probes capabilities once per startup or `--check`. In live mode, lens will send the buffered screenshots to the inference endpoint you configure. Those images may include other visible material on your screen. The provider's data handling terms apply.

## Recording limitations

The macOS panel sets `NSWindow.sharingType = .none`. Apple describes this value as legacy. ScreenCaptureKit and OBS's macOS Screen Capture can show the panel. Results depend on the recording source and its filters. [Apple AppKit](https://developer.apple.com/documentation/appkit/nswindow/sharingtype-swift.enum/none) · [OBS macOS Screen Capture](https://obsproject.com/kb/macos-screen-capture-source)

### Wayland and GNOME limitations

Wayland full-output recordings include the visible overlay. GNOME lacks layer-shell. On GNOME the planned fallback is an unmanaged floating window where the compositor permits it. Placement above fullscreen and focus behavior require verification in that session.

See [AGENTS.md](AGENTS.md) for development rules, [ARCHITECTURE.md](ARCHITECTURE.md) for platform decisions, and [RELEASE_POLICY.md](RELEASE_POLICY.md) for release checks. This workspace has no license file or public release yet.
