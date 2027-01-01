# Finalsight keyboard shortcuts

On macOS, `Ctrl` is Control and the default Hide key uses `Option`. On Ubuntu and Fedora GNOME, approve Finalsight’s shortcut request when it appears (**Settings → Shortcuts** shows the combinations GNOME assigned). On older GNOME versions or **niri**, bind keys directly to the CLI commands below (`finalsight-dev <command>` or `finalsight <command>`). See also [Ubuntu custom shortcuts](linux-installation-readme.md#keyboard-shortcuts) and [Wayland setup](docs/development/wayland.md).

## Shortcut list

| Default | Action | Linux command | Config key |
| --- | --- | --- | --- |
| `Ctrl+Shift+Space` | Take a screenshot and buffer it in memory | `capture` | `hotkeys.capture` |
| `Ctrl+Shift+Enter` | Solve with the buffered screenshots (retry if failed) | `send` | `hotkeys.send` |
| `Ctrl+Shift+P` | Open or close screenshot Preview | `preview` | `hotkeys.preview` |
| `Ctrl+Shift+Backspace` | Drop the newest screenshot | `drop-last` | `hotkeys.dropLast` |
| `Ctrl+Shift+N` | Clear the screenshots and answer | `reset` | `hotkeys.newSession` |
| `Shift+Option+X` (macOS), `Shift+Alt+X` (GNOME) | Hide or restore Finalsight immediately | `hide` (also `show`, `dismiss`) | `hotkeys.hide` |
| `Ctrl+Shift+C` | Toggle between scroll and click-through | `click-through` | `hotkeys.toggleClickThrough` |
| `Ctrl+Shift+O` | Toggle between 10% transparent mode and your normal opacity | `opacity-toggle` | `hotkeys.toggleOpacity` |
| `Ctrl+Shift+Minus` | Decrease glass opacity by 5% (down to 5%) | `opacity-dec` | `hotkeys.opacityDec` |
| `Ctrl+Shift+Equal` | Increase glass opacity by 5% (up to 100%) | `opacity-inc` | `hotkeys.opacityInc` |
| `Ctrl+Shift+V` | Peek overlay for 5 seconds during monitor share (GNOME) | `peek` | `hotkeys.peek` |
| `Ctrl+Shift+A` | Copy the most recent complete code block | `copy` | `hotkeys.copy` |
| `Ctrl+Alt+H` | Preview previous, Settings previous, or close menu | `nav-left` | `hotkeys.vimLeft` |
| `Ctrl+Alt+J` | Preview next, Settings next, or scroll down | `nav-down` | `hotkeys.vimDown` |
| `Ctrl+Alt+K` | Preview previous, Settings previous, or scroll up | `nav-up` | `hotkeys.vimUp` |
| `Ctrl+Alt+L` | Preview next, Settings next, or open Preview | `nav-right` | `hotkeys.vimRight` |
| `Ctrl+Shift+Q` | Quit Finalsight | `quit` | `hotkeys.quit` |

Additional Linux control socket / CLI commands (for GNOME custom shortcuts or niri bindings):

| Command | What it does |
| --- | --- |
| `cancel` | Cancel an active inference request |
| `settings` | Show the overlay and open Settings |
| `show` / `dismiss` | Force-show the overlay (enabling clicks) / return from Preview or Settings to Solver |
| `scroll-up` / `scroll-down` | Scroll the response tray up or down |
| `preview-prev` / `preview-next` / `preview-delete` | Cycle or delete shots while Preview is open |
| `set-key` / `clear-key` | Store or clear the manual API key (`0600` `lens.key`) |

## Preview

Click any thumbnail or press **Ctrl+Shift+P** to review the buffered shots. Use **Previous**, **Next**, or the numbered thumbnails to move between images. **Delete** removes the selected shot, **Send All** starts inference, and **Close** returns to the solver.

On macOS, Preview also accepts the arrow keys, Backspace and Escape while it is open. On GNOME, use the registered navigation shortcuts, **Ctrl+Shift+P**, or the on-screen controls.

## Hide and click-through

The Hide shortcut and the answer tray’s Hide button hide the bar, Preview, Settings and the cursor cue. Press the shortcut again to restore the bar with your screenshots and answer. On Ubuntu, opening **Finalsight Dev** again from the app menu also restores the bar and enables pointer controls.

In click-through mode, pointer events reach the app underneath the solver. Use the shortcut again to restore scrolling and buttons.

## Opacity, transparency, and GNOME stealth

- Press **Ctrl+Shift+O** (or toggle **Transparent mode** in **Settings → Appearance**) to flip between `10%` ultra-transparent stealth glass and your saved normal opacity (`82%` by default).
- Press **Ctrl+Shift+Minus** to step glass opacity down by `5%` (down to `5%`) or **Ctrl+Shift+Equal** to step up by `5%` (up to `100%`). You can also use the **Glass opacity** `-` / `+` buttons or **Reset defaults** in **Settings → Appearance** to restore `14px` font, `82%` opacity, and cues.
- **GNOME 3-layer stealth (Settings → Privacy):** With the bundled GNOME Shell extension enabled, **Auto-hide on share** (on by default) hides both the bar and cursor cue when a full-monitor or uncertain share starts and restores them when it ends (`Layer 1`, Wayland + X11). Press **Ctrl+Shift+V** (`finalsight-dev peek`) during a share for a `5 s` peek. On GNOME Wayland, `Layer 2` keeps area shares and Print Screen screenshots clear without hiding, and optional `Layer 3` activates automatically if patched Mutter (`org.gnome.Mutter.CaptureExclusion`) is installed.
- For custom shortcuts or niri bindings, use `finalsight-dev opacity-toggle`, `finalsight-dev opacity-dec`, `finalsight-dev opacity-inc`, and `finalsight-dev peek`.

## Customizing shortcuts

On macOS, edit `hotkeys` in the `config.json` beside the executable, then restart Finalsight. Supported keys include `Space`, `Enter`, `Backspace`, `Delete`, `Tab`, `Escape`, `Left`/`Right`/`Down`/`Up`, `Minus` (`-`), `Equal` (`=` / `Plus`), `LeftBracket` (`[`), `RightBracket` (`]`), `A`–`Z`, and `0`–`9`. A conflict with another registration can appear as `macOS status -9878`.

On the Ubuntu package, preferences live in `$XDG_CONFIG_HOME/finalsight-dev/config.json` or `~/.config/finalsight-dev/config.json`. The configured keys are suggestions to the GNOME shortcut portal. GNOME manages the actual assignments. The Shortcuts page shows the assignments after approval and labels unassigned actions.
