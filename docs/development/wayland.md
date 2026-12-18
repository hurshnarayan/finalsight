# Test lens on niri

Use a Linux niri session and a niri build containing `689c1e9` or later with the layer rule below. Install `grim` and have GNU `timeout` on `PATH`. For OBS, the guest needs PipeWire and niri's screencast portal. [niri capture rule](https://github.com/niri-wm/niri/commit/689c1e914a5af782a476e433b79c15554bf5a312) · [niri screencasting](https://niri-wm.github.io/niri/Screencasting.html)

Add this rule to `~/.config/niri/config.kdl` before starting lens. `lens --check` reports protocol availability. It cannot read the compositor's effective capture rule or verify its result.

```kdl
layer-rule {
    match namespace="^lens$"
    block-out-from "screen-capture" kind="hide"
}
```

Build in the guest with `mise exec -- just build-experimental`, or copy an experimental Linux binary matching the guest architecture into a writable directory. Use Linux ARM64 for an ARM64 guest on Apple silicon. Point the niri bindings below at the resulting binary.

Add these entries inside your existing `binds` block and run `niri validate`. Use an absolute path and resolve any shortcut conflicts reported by niri.

```kdl
Ctrl+Shift+Space { spawn "/path/to/lens" "capture"; }
Ctrl+Shift+Return { spawn "/path/to/lens" "send"; }
Ctrl+Shift+A { spawn "/path/to/lens" "copy"; }
Ctrl+Shift+BackSpace { spawn "/path/to/lens" "drop-last"; }
Ctrl+Shift+N { spawn "/path/to/lens" "reset"; }
Alt+Shift+X { spawn "/path/to/lens" "hide"; }
Ctrl+Shift+C { spawn "/path/to/lens" "click-through"; }
Ctrl+Shift+Q { spawn "/path/to/lens" "quit"; }
```

Start from a terminal on the monitor you want to test. Lens uses that output until it exits. Mock mode keeps the test offline.

```sh
LENS_MOCK=1 /path/to/lens --check
LENS_MOCK=1 /path/to/lens
```

Open a synthetic test page in a fullscreen browser. Capture a shot, scroll, capture again, and send. Scroll the answer panel, preview and delete a shot, copy code to the browser clipboard, then test click-through and hide/show. Confirm the browser keeps focus and the panel has no taskbar or app-switcher entry. The lens session starts with the overlay hidden.

While the panel stays visible locally, record the **guest display** in OBS using Screen Capture (PipeWire). Also take a screenshot using the guest compositor's capture path. Both should show the browser pixels underneath the panel. Record the guest architecture, niri build, OBS version, capture source, and screenshot tool. Recording the VM window from macOS exercises host capture, which includes what the VM shows on screen.
