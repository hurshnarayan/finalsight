# lens keyboard shortcuts

All shortcuts work globally while your browser stays in fullscreen. The overlay panel never activates or steals focus from your browser.

On macOS, `Ctrl` means the **Control** key (`⌃`), not **Command** (`⌘`).

## Shortcut list

| Shortcut | Action | What it does | Config key |
| --- | --- | --- | --- |
| `Ctrl+Shift+Space` | Capture screenshot | Captures the current screen/window, adds it to the shot buffer (up to 10 shots), and shows the panel. Sending starts automatically 700 ms after your last capture. | `hotkeys.capture` |
| `Ctrl+Shift+Enter` | Send now | Sends all buffered screenshots immediately without waiting 700 ms (or re-sends the current buffer). | `hotkeys.send` |
| `Ctrl+Shift+Backspace` | Drop last shot | Removes the most recent screenshot from the buffer. If shots remain, it re-arms the 700 ms send timer. | `hotkeys.dropLast` |
| `Ctrl+Shift+N` | Reset session | Clears all screenshots and the current answer so you can start a new problem. | `hotkeys.newSession` |
| `Shift+Option+X` | Toggle overlay on/off | Hides the overlay panel when visible, and shows it again (with your current response and shots intact) when hidden. | `hotkeys.hide` |
| `Ctrl+Shift+C` | Toggle click-through / scroll | Switches the panel between click-through mode (clicks pass to the browser, footer shows `click-through`) and scroll mode (hover the panel and scroll with your mouse or trackpad, footer shows `scroll`). | `hotkeys.toggleClickThrough` |
| `Ctrl+Shift+A` | Copy code | Copies the last complete fenced code block from the response to your clipboard. | `hotkeys.copy` |
| `Ctrl+Shift+Q` | Quit | Closes `lens`, unregisters all shortcuts, and exits cleanly. | `hotkeys.quit` |

## Common workflows

### Taking multiple screenshots of a long problem

1. Press `Ctrl+Shift+Space` at the top of the problem.
2. Scroll the browser page and press `Ctrl+Shift+Space` again for each next part (up to 10 shots; identical consecutive shots are skipped).
3. Pause for 700 ms to send automatically, or press `Ctrl+Shift+Enter` to send right away.

### Toggling the overlay panel on and off

- Press `Shift+Option+X` to hide the panel while keeping your shots and answer in memory.
- Press `Shift+Option+X` again to bring the panel back without stealing focus or sending a new request.

### Scrolling a long answer without leaving the browser

- By default, the panel starts in `click-through` mode so mouse clicks and scrolls pass straight through to the browser.
- Press `Ctrl+Shift+C` once (the footer changes to `scroll`), move your pointer over the panel, and scroll.
- Press `Ctrl+Shift+C` again when done so clicks pass through to the browser again.

## Customizing shortcuts

Edit the `hotkeys` section of `config.json` beside the `lens` executable (for development builds, `target/debug/config.json`) and restart `lens`.

- Supported modifiers: `Ctrl` (`Control`), `Shift`, `Alt` (`Option`), `Cmd` (`Command`).
- Supported keys: `Space`, `Enter` (`Return`), `Backspace`, `Delete`, `Tab`, `Escape` (`Esc`), `Left`, `Right`, `Down`, `Up`, `A`-`Z`, and `0`-`9`.
- Shortcuts are registered exclusively on macOS. If another app or an already-running `lens` process holds a shortcut, startup reports `macOS status -9878` for that shortcut; quit the other instance or change the key in `config.json`.
- Key remapping tools (such as Karabiner-Elements) can intercept physical `Control+Shift` combinations before macOS delivers them. If a default shortcut does not fire from your keyboard, rebind it in `config.json` to an unused combination such as `Cmd+Alt+...` or `Ctrl+Alt+...`.
