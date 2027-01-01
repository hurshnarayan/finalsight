# lens keyboard shortcuts

All shortcuts work globally while your browser stays in fullscreen. The overlay panel never activates or steals focus from your browser.

On macOS, `Ctrl` means the **Control** key (`⌃`), not **Command** (`⌘`).

## Shortcut list

| Shortcut | Action | What it does | Config key |
| --- | --- | --- | --- |
| `Ctrl+Shift+Space` | Capture screenshot | Captures the current screen/window and appends it to the in-memory shot buffer (up to 10 shots) without auto-sending. Keeps the notch pill collapsed if already collapsed and shows `{n}/10 ready`. | `hotkeys.capture` |
| `Ctrl+Shift+Enter` | Send manually | Expands the notch card and sends all buffered screenshots to the inference endpoint (or re-sends the current buffer). | `hotkeys.send` |
| `Ctrl+Shift+P` | Toggle screenshot preview | Opens or closes the nonactivating full-screen QuickLook preview on your captured screenshots. | `hotkeys.preview` |
| `Ctrl+Shift+Backspace` | Drop last shot | Removes the most recent screenshot from the buffer (updates preview if open). To delete any specific shot out of order, use a thumbnail `X` or the Preview `Delete` button. | `hotkeys.dropLast` |
| `Ctrl+Shift+N` | Reset session | Clears all screenshots, closes Preview if open, clears the answer, and resets back to ready state. | `hotkeys.newSession` |
| `Shift+Option+X` | Hide / show immediately | Immediately hides the notch panel, QuickLook preview, and cursor cue with zero fade/shrink animation (`0 ms`). Press again to restore without stealing focus. | `hotkeys.hide` |
| `Ctrl+Shift+C` | Toggle scroll / click-through | Toggles between interactive scroll mode (default: scroll wheel & button clicks work inside the card) and click-through mode (mouse passes through to the browser/editor). | `hotkeys.toggleClickThrough` |
| `Ctrl+Shift+O` | Toggle transparent mode | Instantly toggles between 10% ultra-transparent stealth glass and your normal opacity level. | `hotkeys.toggleOpacity` |
| `Ctrl+Shift+Minus` | Decrease opacity | Lowers glass opacity in 5% steps down to 5% (`-`). | `hotkeys.opacityDec` |
| `Ctrl+Shift+Equal` | Increase opacity | Raises glass opacity in 5% steps up to 100% (`+`). | `hotkeys.opacityInc` |
| `Ctrl+Shift+A` | Copy code | Copies the last complete fenced code block (or streaming code if still inferring) to your clipboard and flashes `Copied`. | `hotkeys.copy` |
| `Ctrl+Alt+H` | Vim left / collapse | **In Preview:** previous shot. **In Settings:** previous tab (or back to Solver). **In card:** close menu or collapse card back to notch pill. | `hotkeys.vimLeft` |
| `Ctrl+Alt+J` | Vim down | **In expanded card:** scroll answer down smoothly. **In collapsed pill:** expand card. **In Preview:** next shot. **In Settings:** next tab. | `hotkeys.vimDown` |
| `Ctrl+Alt+K` | Vim up | **In expanded card:** scroll answer up smoothly. **In Preview:** previous shot. **In Settings:** previous tab. | `hotkeys.vimUp` |
| `Ctrl+Alt+L` | Vim right / open | **In collapsed pill:** expand card. **In expanded card:** open QuickLook screenshot Preview. **In Preview:** next shot. **In Settings:** next tab. | `hotkeys.vimRight` |
| `Ctrl+Shift+Q` | Quit | Hides everything, unregisters all global shortcuts, and exits cleanly. | `hotkeys.quit` |

> **Why `Ctrl+Alt+H/J/K/L` instead of `Fn+H/J/K/L`?** macOS's non-privileged `RegisterEventHotKey` API does not expose the hardware `Fn`/Globe modifier key (`Fn` interception requires Input Monitoring permissions / `CGEventTap`). `Ctrl+Alt+H/J/K/L` works everywhere with zero extra permissions, and all 4 bindings are customizable in `config.json`.

## Contextual Preview Keys (Active Only While QuickLook Preview Is Open)

While full-screen Preview is open (and **only** while Preview is open), `lens` temporarily claims these keys so you can triage screenshots rapidly without touching the mouse and without stealing focus from your browser:

| Key | Action | What it does |
| --- | --- | --- |
| `Left` / `Up` | Previous shot | Cycles backward through captured screenshots (`0` -> last). |
| `Right` / `Down` | Next shot | Cycles forward through captured screenshots (last -> `0`). |
| `Backspace` | Delete active shot | Deletes whichever screenshot you are currently viewing and steps cleanly to the next one (closes Preview if buffer becomes empty). |
| `Escape` | Close Preview | Dismisses Preview back to the notch card and immediately releases arrow/`Escape`/`Backspace` keys back to macOS. |

## UI & Mouse Controls (Zero Focus Steal)

Every surface — floating notch pill, expanded notch card, Morph Menu, Settings view, QuickLook screenshot preview, and cursor cue — uses nonactivating `FocuslessPanel` windows (`canBecomeKeyWindow = false`, `NSWindowSharingType::None`), so clicking or scrolling never steals focus from fullscreen apps or appears in screen shares.

### Notch Pill & Expanded Header

- **Collapsed notch pill:** Shows capture count and quick toasts while you collect multiple screenshots (`Shot N captured`). Click the pill anytime to expand the notch card.
- **Collapse (`Minimize` icon):** Shrinks the expanded card smoothly back into the compact notch pill.
- **Copy (`Copy` / `Copied` pill):** Copies the solution's code block to the clipboard cleanly. Also available at bottom-right as `Copy ^ S A`.
- **Send (`Send` pill):** Manually submits all buffered screenshots to inference when you are done reviewing them.

### Reviewing & Deleting Screenshots (QuickLook Preview)

- **Delete a specific screenshot directly:** Click the small `X` badge in the top-right corner of any numbered thumbnail (`1`–`10`) in the bottom dock to remove that exact screenshot.
- **Full-screen Preview (`macOS Preview`-style):** Press `Ctrl+Shift+P` (or click any thumbnail tile in the bottom dock) to open the nonactivating full-screen QuickLook lightbox:
  - **`<` / `>` (`Prev` / `Next`)**, **`Left` / `Right` arrow keys**, or **numbered pills (`1..N`)**: Cycle through captured screenshots.
  - **`Delete`** button or **`Backspace`** key: Removes the screenshot currently displayed and steps to the adjacent shot (or closes Preview if none remain).
  - **`Send All`**: Closes Preview and sends all remaining screenshots immediately.
  - **`Close` (`X`)**, **`Escape`**, or click the dark backdrop: Returns to the notch card.

### Footer Toolbar & Settings

- **Left `X` (`Hide`):** Hides the overlay immediately with zero animation (same as `Shift+Option+X`).
- **Center icons:** **New Session**, **Scroll / Click-through toggle**, **Morph Menu** (quick toggles for Mock mode, Window vs Fullscreen bounds, Cursor Cue, Hover-Notch auto-expand, Settings, Quit), and **4-pane Settings** (`General`, `Appearance` with **Glass opacity** `5%–100%`, **Transparent mode**, and **Reset defaults** to restore `14px` font, `82%` opacity, and cues, `Shortcuts`, `Privacy` — edits persist to `config.json`).

## Common workflows

### Capturing multiple screenshots, reviewing, and sending manually

1. Press `Ctrl+Shift+Space` at the top of the problem — the notch pill briefly shows `Shot 1 captured` and stays collapsed.
2. Scroll the browser and press `Ctrl+Shift+Space` for each next part (up to 10 shots; identical consecutive shots are skipped).
3. Press `Ctrl+Shift+P` (or click the collapsed notch pill -> click any thumbnail) to review shots in full-screen Preview. Cycle with `Left`/`Right` arrows or `Ctrl+Alt+H`/`L`, delete unwanted shots with `Backspace` or thumbnail `X`, and press `Esc` to close.
4. Press `Ctrl+Shift+Enter` or click the **`Send`** button (in the header or Preview) when ready.

### Instant stealth hide & restore

- Press `Shift+Option+X` (or click bottom-left `X`) to disappear immediately (`0 ms`, no collapse animation) while keeping your shots and answer in memory.
- Press `Shift+Option+X` again to bring the panel back without stealing focus.

### Scrolling a long answer without leaving the browser

- By default, `lens` starts in **Scroll mode** (`click_through = false`), so hovering the expanded card and scrolling with your trackpad or mouse works immediately.
- Press `Ctrl+Shift+C` (or click the scroll/cursor icon in the footer) whenever you want clicks and scrolls to pass straight through the panel to the app underneath.

### Adjusting glass transparency on the fly

- Press `Ctrl+Shift+O` (or toggle **Transparent mode** in **Settings → Appearance**) to switch instantly between `10%` ultra-transparent stealth glass and your normal opacity level (`82%` by default).
- Press `Ctrl+Shift+Minus` to step opacity down by `5%` (all the way to `5%`) or `Ctrl+Shift+Equal` to step up by `5%` (up to `100%`). Text stays crisp while the glass background becomes nearly clear over underlying code or pages.

## Customizing shortcuts

Edit the `hotkeys` section of `config.json` beside the `lens` executable (for development builds, `target/debug/config.json`) and restart `lens`.

- Supported modifiers: `Ctrl` (`Control`), `Shift`, `Alt` (`Option`), `Cmd` (`Command`).
- Supported keys: `Space`, `Enter` (`Return`), `Backspace`, `Delete`, `Tab`, `Escape` (`Esc`), `Left`, `Right`, `Down`, `Up`, `Minus` (`-`), `Equal` (`=` / `Plus`), `LeftBracket` (`[`), `RightBracket` (`]`), `A`-`Z`, and `0`-`9`.
- Shortcuts are registered exclusively on macOS. If another app or an already-running `lens` process holds a shortcut, startup reports `macOS status -9878` for that shortcut; quit the other instance or change the key in `config.json`.
- Key remapping tools (such as Karabiner-Elements) can intercept physical `Control+Shift` combinations before macOS delivers them. If a default shortcut does not fire from your keyboard, rebind it in `config.json` to an unused combination such as `Cmd+Alt+...` or `Ctrl+Alt+...`.

## Linux (`experiment/wayland-port` / `finalsight-dev`)

The Linux port on branch `experiment/wayland-port` (`finalsight` / `finalsight-dev`) shares the same shortcuts, using `Alt` where macOS uses `Option`, plus `Ctrl+Shift+V` for GNOME stealth peek:

| Default | Action | Control socket / CLI command | Config key |
| --- | --- | --- | --- |
| `Ctrl+Shift+Space` | Capture screenshot | `capture` | `hotkeys.capture` |
| `Ctrl+Shift+Enter` | Send manually | `send` | `hotkeys.send` |
| `Ctrl+Shift+P` | Toggle screenshot preview | `preview` | `hotkeys.preview` |
| `Ctrl+Shift+Backspace` | Drop last shot | `drop-last` | `hotkeys.dropLast` |
| `Ctrl+Shift+N` | Reset session | `reset` | `hotkeys.newSession` |
| `Shift+Alt+X` | Hide / show immediately | `hide` (also `show`, `dismiss`) | `hotkeys.hide` |
| `Ctrl+Shift+C` | Toggle scroll / click-through | `click-through` | `hotkeys.toggleClickThrough` |
| `Ctrl+Shift+O` | Toggle 10% transparent mode | `opacity-toggle` | `hotkeys.toggleOpacity` |
| `Ctrl+Shift+Minus` | Decrease opacity by 5% | `opacity-dec` | `hotkeys.opacityDec` |
| `Ctrl+Shift+Equal` | Increase opacity by 5% | `opacity-inc` | `hotkeys.opacityInc` |
| `Ctrl+Shift+V` | Peek for 5 s during GNOME monitor share | `peek` | `hotkeys.peek` |
| `Ctrl+Shift+A` | Copy code | `copy` | `hotkeys.copy` |
| `Ctrl+Alt+H` / `J` / `K` / `L` | Vim navigation / scroll | `nav-left` / `nav-down` / `nav-up` / `nav-right` | `hotkeys.vim*` |
| `Ctrl+Shift+Q` | Quit | `quit` | `hotkeys.quit` |

Extra socket/CLI commands on Linux (`finalsight-dev <command>`): `cancel`, `settings`, `scroll-up`, `scroll-down`, `preview-prev`, `preview-next`, `preview-delete`, `set-key`, `clear-key`.

- **GNOME Wayland & X11:** `finalsight-dev` requests bindings through the GNOME GlobalShortcuts portal (active bindings appear in **Settings → Shortcuts**). On older GNOME versions without the portal, bind Ubuntu/Fedora Custom Shortcuts to `finalsight-dev <command>`. On GNOME, **Auto-hide on share** (`Layer 1`, ON by default) hides the bar and cursor cue when a monitor share starts, and `Ctrl+Shift+V` (`peek`) reveals them for `5 s`.
- **niri Wayland:** Bind keys in `~/.config/niri/config.kdl` using `spawn "/path/to/finalsight" "<command>";`.
