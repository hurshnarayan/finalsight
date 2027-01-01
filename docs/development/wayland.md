# Test Finalsight on Wayland

## niri

Use a Linux niri session and a niri build containing `689c1e9` or later with the layer rule below. Install `grim` and have GNU `timeout` on `PATH`. For OBS, the guest needs PipeWire and niri's screencast portal. [niri capture rule](https://github.com/niri-wm/niri/commit/689c1e914a5af782a476e433b79c15554bf5a312) · [niri screencasting](https://niri-wm.github.io/niri/Screencasting.html)

Add this rule to `~/.config/niri/config.kdl` before starting finalsight. `finalsight --check` reports protocol availability. It cannot read the compositor's effective capture rule or verify its result.

```kdl
layer-rule {
    match namespace="^lens$"
    block-out-from "screen-capture" kind="hide"
}
```

Build in the guest with `mise exec -- just build-experimental`, or copy an experimental Linux binary matching the guest architecture into a writable directory. Use Linux ARM64 for an ARM64 guest on Apple silicon. Point the niri bindings below at the resulting binary.

Add these entries inside your existing `binds` block and run `niri validate`. Use an absolute path and resolve any shortcut conflicts reported by niri.

```kdl
Ctrl+Shift+Space { spawn "/path/to/finalsight" "capture"; }
Ctrl+Shift+Return { spawn "/path/to/finalsight" "send"; }
Ctrl+Shift+A { spawn "/path/to/finalsight" "copy"; }
Ctrl+Shift+P { spawn "/path/to/finalsight" "preview"; }
Ctrl+Shift+BackSpace { spawn "/path/to/finalsight" "drop-last"; }
Ctrl+Shift+N { spawn "/path/to/finalsight" "reset"; }
Alt+Shift+X { spawn "/path/to/finalsight" "hide"; }
Ctrl+Shift+C { spawn "/path/to/finalsight" "click-through"; }
Ctrl+Shift+O { spawn "/path/to/finalsight" "opacity-toggle"; }
Ctrl+Shift+Minus { spawn "/path/to/finalsight" "opacity-dec"; }
Ctrl+Shift+Equal { spawn "/path/to/finalsight" "opacity-inc"; }
Ctrl+Alt+J { spawn "/path/to/finalsight" "scroll-down"; }
Ctrl+Alt+K { spawn "/path/to/finalsight" "scroll-up"; }
Ctrl+Shift+Q { spawn "/path/to/finalsight" "quit"; }
```

Start from a terminal on the monitor you want to test. Finalsight uses that output until it exits. Mock mode keeps the test offline.

```sh
FINALSIGHT_MOCK=1 /path/to/finalsight --check
FINALSIGHT_MOCK=1 /path/to/finalsight
```

Open a synthetic test page in a fullscreen browser. Capture a shot, scroll, capture again, and send. Scroll the answer panel, preview and delete a shot, copy code to the browser clipboard, then test click-through and hide/show. Confirm the browser keeps focus and the panel has no taskbar or app-switcher entry. The finalsight session starts with the overlay hidden.

While the panel stays visible locally, record the **guest display** in OBS using Screen Capture (PipeWire). Also take a screenshot using the guest compositor's capture path. Both should show the browser pixels underneath the panel. Record the guest architecture, niri build, OBS version, capture source, and screenshot tool. Recording the VM window from macOS exercises host capture, which includes what the VM shows on screen.

## GNOME stealth layers (Wayland & X11)

Use a stock Ubuntu or Fedora GNOME Wayland session (`shell-version` 46–50+) or a GNOME X11 session, plus a native test window and an experimental Finalsight build in mock mode. [Extension setup](../../linux-installation-readme.md#cursor-cue)

1. Install (`just linux install`) or click **Fix extension** in **Settings → Privacy**. Run `finalsight-dev --check` and confirm it reports the active session (`GNOME Wayland` or `GNOME X11`), `stealth extension: running`, and the active layer (`layer1+layer2` on stock Wayland, `layer3` if `org.gnome.Mutter.CaptureExclusion` is available, or `layer1` with an X11 notice on X11).
2. **Layer 1 (Wayland & X11):** Open Finalsight with cursor cue on, start a full-monitor ScreenCast share (OBS PipeWire / browser / GNOME recorder), and confirm both the overlay bar and cursor cue hide immediately (`< 250 ms`). Stop or force-kill (`kill -9`) the recorder and confirm both return. Start a **single-window** share and confirm the overlay stays visible.
3. **Peek (`Ctrl+Shift+V` / `finalsight-dev peek`):** During an active monitor share, trigger Peek and confirm the overlay returns for `5 s`, then automatically re-hides.
4. **Layer 2 (Wayland only):** Keep the bar visible outside a monitor share (`Print Screen` or area ScreenCast capture) and verify neither the overlay nor the cursor cue appears in the captured area/screenshot, without flicker.
5. **Layer 3 (optional patched Mutter on Wayland):** When `org.gnome.Mutter.CaptureExclusion` is active (`Effective == true`), confirm `--check` reports `layer3` and full-monitor streams omit both overlay and cursor cue while keeping them visible locally.
6. **Cursor cue check:** Move the pointer across the bar, Preview, and test window; hide/show with `Shift+Alt+X`; and confirm disabling the extension warns clearly in **Settings → Privacy**.
