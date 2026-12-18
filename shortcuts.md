# Finalsight keyboard shortcuts

On macOS, Ctrl is Control and the default Hide key uses Option. On Ubuntu GNOME, approve Finalsight’s shortcut request when it appears. **Settings → Shortcuts** shows the combinations GNOME assigned. Older versions of GNOME can use [Ubuntu custom shortcuts](linux-installation-readme.md#keyboard-shortcuts).

| Default | Action | Config key |
| --- | --- | --- |
| Ctrl+Shift+Space | Take a screenshot and buffer it in memory | `hotkeys.capture` |
| Ctrl+Shift+Enter | Solve with the buffered screenshots | `hotkeys.send` |
| Ctrl+Shift+P | Open or close screenshot Preview | `hotkeys.preview` |
| Ctrl+Shift+Backspace | Drop the newest screenshot | `hotkeys.dropLast` |
| Ctrl+Shift+N | Clear the screenshots and answer | `hotkeys.newSession` |
| Shift+Option+X (macOS), Shift+Alt+X (GNOME) | Hide or restore Finalsight immediately | `hotkeys.hide` |
| Ctrl+Shift+C | Toggle between scroll and click-through | `hotkeys.toggleClickThrough` |
| Ctrl+Shift+A | Copy the most recent complete code block | `hotkeys.copy` |
| Ctrl+Alt+H | Preview previous, Settings previous, or close the menu | `hotkeys.vimLeft` |
| Ctrl+Alt+J | Preview next, Settings next, or scroll down | `hotkeys.vimDown` |
| Ctrl+Alt+K | Preview previous, Settings previous, or scroll up | `hotkeys.vimUp` |
| Ctrl+Alt+L | Preview next, Settings next, or open Preview | `hotkeys.vimRight` |
| Ctrl+Shift+Q | Quit Finalsight | `hotkeys.quit` |

## Preview

Click any thumbnail or press **Ctrl+Shift+P** to review the buffered shots. Use **Previous**, **Next**, or the numbered thumbnails to move between images. **Delete** removes the selected shot, **Send All** starts inference, and **Close** returns to the solver.

On macOS, Preview also accepts the arrow keys, Backspace and Escape while it is open. On GNOME, use the registered navigation shortcuts, **Ctrl+Shift+P**, or the on-screen controls.

## Hide and click-through

The Hide shortcut and the answer tray’s Hide button hide the bar, Preview, Settings and the cursor cue. Press the shortcut again to restore the bar with your screenshots and answer. On Ubuntu, opening **Finalsight Dev** again from the app menu also restores the bar and enables pointer controls.

In click-through mode, pointer events reach the app underneath the solver. Use the shortcut again to restore scrolling and buttons.

## Customizing shortcuts

On macOS, edit `hotkeys` in the `config.json` beside the executable, then restart Finalsight. A conflict with another registration can appear as `macOS status -9878`.

On the Ubuntu package, preferences live in `$XDG_CONFIG_HOME/finalsight-dev/config.json` or `~/.config/finalsight-dev/config.json`. The configured keys are suggestions to the GNOME shortcut portal. GNOME manages the actual assignments. The Shortcuts page shows the assignments after approval and labels unassigned actions.
