---
title: TUI Guide
section: guide
order: 2
---


Launch with `pikpaktui` (no arguments). On first run a login form appears. After login, you're in the responsive file browser. Press `h` for the built-in help sheet, `?` for the discoverable Actions menu, or `,` for settings.

## File Browser

With `columns = "auto"` the browser adjusts as you resize the terminal. By
default it uses one pane below 80 cells, up to two at 80–155 and up to three
at 156 or more. Extra space favors the active directory. Unused previews give
their space back. Increasing `column_min_width` can reduce the count.

Use `-` or `+` (`=` also works) for a fixed count during this session. Press `0`
to return to auto. Save a positive integer in Settings or `config.toml` to keep
a fixed count across launches. The footer shows the visible and requested
counts when the window is too narrow. Widen it to restore the requested count.

The highlighted pane is the directory receiving keyboard commands. Entering
folders moves it to the right; deeper paths shift earlier ancestors off screen
while keeping a preview visible. Right-hand panes continue the selected directory
path: selected folder → its selected child → file preview. Remaining panes show
following siblings in the current sort order. Scrolling a folder preview changes
its selection and the previews to its right. Folder and media previews load
automatically; `lazy_preview` controls automatic text previews and file details.
Clicking an ancestor or descendant preview focuses its directory. Returning
restores its cursor and scroll position.

![TUI main view](/images/main.jpeg)

| Key | Action |
|-----|--------|
| `j` / `k` / `↑` / `↓` | Navigate up/down |
| `g` / `Home` | Jump to top |
| `G` / `End` | Jump to bottom |
| `PageUp` / `PageDown` | Page scroll |
| `Ctrl+U` / `Ctrl+D` | Half-page scroll |
| `Enter` / `→` | Open a folder or confirm video playback. `Enter` also opens text previews or file details. |
| `Backspace` / `←` | Go to parent directory |
| `w` | Stream video — opens quality/resolution picker |
| `r` | Refresh current directory |
| `m` | Move (opens folder picker or text input, per `move_mode` setting) |
| `c` | Copy |
| `n` | Rename (opens inline text input) |
| `d` | Delete — prompts for confirmation |
| `f` | New folder (opens inline text input) |
| `s` | Star / unstar current file |
| `y` | Copy direct download URL to clipboard (files only) |
| `u` | Upload a local file to the current folder |
| `U` | Reopen active upload status |
| `a` | Toggle current item in/out of cart |
| `S` | Cycle sort field: name → size → created → modified → content-modified (with Folder Statistics enabled) → type → extension → none |
| `R` | Toggle reverse sort order |
| `A` | Open cart view |
| `D` | Open downloads view |
| `M` | Open my shares view |
| `-` / `+` / `=` / `0` | Fewer panes / more panes / more panes / auto (session only) |
| `Ctrl+F` | Find a name in this listing without a network request. ↑/↓ or Tab/Shift+Tab cycle matches. Enter keeps the selection, Esc restores it and Ctrl+U clears the query. |
| `/` | Search filenames. Tab switches between the entire drive and the current folder. Use ↑/↓ to enter byte limits and Ctrl+t to cycle file type. Enter locates a match and `a` toggles its cart selection. |
| `F` / `H` / `P` | Browse starred files, recent activity, or recently watched files. Enter locates an item and `n` loads another page. |
| `o` | Paste links, preview them, select with Space and submit with Enter. |
| `O` | Offline tasks. Enter locates a completed file and `i` opens its individual statuses. |
| `t` | Trash view |
| `Space` | File/folder info popup |
| `p` | Load the preview. When no preview pane is visible, open a popup. |
| `v` | Toggle inline image thumbnails |
| `[` / `]` | Shrink / enlarge inline thumbnails |
| `l` | Toggle log overlay |
| `:` | Go to path — type a cloud path and press Enter |
| `,` | Settings panel |
| `h` | Help sheet |
| `?` | Actions menu |
| `q` | Quit (confirms if transfers or file operations are active) |
| `Ctrl+C` | Quit (confirms if transfers or file operations are active) |

Recent operation results appear as a short-lived status message without
opening the log overlay. The same messages remain available in the log.

Uploads run in the background with hashing, transfer and server-finalization status. Press `U` to reopen upload status, `x` in that view to request cancellation, or `Esc` to keep browsing. Cancellation waits for the current blocking network step to return; files already completed remain in the destination. Quitting also checks pending file operations and share creation.

Text preview popups support `j/k`, arrow keys, mouse scrolling, `PageUp/PageDown`, `Home/End` and `Esc/q` to close. Local path completion runs in the background. Empty, loading and failed folders have distinct messages; press `r` to retry a failed listing or preview.

Image resizing and terminal-protocol encoding also run in the background. A loading card stays visible while an image is being prepared; scrolling, navigation and closing the view remain available.

### Folder statistics

Open settings with `,`, turn on **Browser Settings → Folder Statistics**, then press `s` to save. Choose `size` to sort by total file bytes or `content-modified` to sort by the newest file modification anywhere inside each folder. The `modified` sort shows the entry’s own timestamp directly from the listing.

When folder statistics are enabled, the first query builds a local SQLite index of the account’s normal drive by following every page. On later visits the browser displays saved totals immediately, marks them `cached` while checking, and requests changes since the last server sync. Press `r` to check again. A failed check leaves the last committed values available. Moves update both ancestor paths. Deleting the newest file can move a folder’s content time backward. The next sync after 72 hours includes a full listing to catch removals missing from the change feed.

An empty folder has zero bytes and no content timestamp. A folder containing a zero-byte file is nonempty. Sorting uses the last completed value while a refresh is pending or fails. Folders without a completed result sort as unknown.

### Inline thumbnails

Files with an available thumbnail link show a tiny thumbnail before the filename,
including images, videos, and document covers.
`v` toggles them; `[` shrinks and `]` enlarges them. These shortcuts save the setting.
The Settings panel also exposes **Inline Thumbnails** and **Inline Thumbnail Size**:
`tiny` (2×1), `small` (4×2), `medium` (6×3), `large` (8×4) terminal cells.
Larger thumbnails increase row height; the filename can wrap beside the image.
Page navigation and mouse clicks follow those rows. Pending, loading and failed images
keep a grey card of the same size, so row height and filename alignment stay stable.
Images and videos without a thumbnail URL also keep an unavailable card; other files
keep their normal icon. **Thumbnail Placeholders** can disable these cards. Only visible
rows and previews are loaded, and a single image request serves both views.
`p` retries the selected preview and `r` refreshes all previews. Errors remain in
the log. Kitty, iTerm2, and Sixel terminals use native image pixels; other
terminals use colored half blocks. Encodings are reused between frames.
Inline thumbnails have a separate toggle from the large preview pane.

## Actions Menu

Press `?` to browse the available actions with their shortcuts. Use `j` / `k`
or the arrow keys to select an action, `Enter` to run it, and `Esc` or `?` to
close. The menu also supports the mouse wheel, single-click selection, and
double-click activation.

### Delete confirmation

Pressing `d` opens a confirmation prompt:

- `y` — move to trash (recoverable)
- `p` — opens a second prompt asking you to type `yes` and press Enter for permanent deletion
- `n` / `Esc` — cancel

## Folder Picker (Move / Copy)

Appears when `move_mode = "picker"` (default). A two-pane folder navigator.

![Copy picker](/images/copy.png)

| Key | Action |
|-----|--------|
| `j` / `k` | Navigate folders |
| `Enter` | Open folder |
| `Backspace` | Go to parent |
| `Space` | Confirm destination |
| `/` | Switch to text input mode |
| `Esc` | Cancel |

## Text Input

All text fields — login, rename, new folder, paths, URLs, player command, and
local transfer destinations — support cursor-aware editing.

| Key | Action |
|-----|--------|
| `←` / `→` | Move by one Unicode character |
| `Home` / `End` | Move to the start / end |
| `Backspace` / `Delete` | Delete before / at the cursor |
| `Ctrl+A` / `Ctrl+E` | Move to the start / end |
| `Ctrl+W` | Delete the previous word |
| Type | Insert at the cursor |
| `Esc` | Cancel |

Long values scroll horizontally to keep the cursor visible. Cloud path fields
used for move/copy add these controls:

| Key | Action |
|-----|--------|
| `Tab` | Autocomplete cloud path |
| `Enter` | Select completion / confirm destination |
| `Ctrl+B` | Switch back to folder picker |
| `Esc` | Close completions first, then cancel |

## Cloud archives

On an archive file, press `Z` to browse its contents. Open folders with `Enter`, go up with `Backspace`, and mark members in the current directory with `Space`. Press `x` to extract the marked items or current row, or `A` for the whole archive. Confirm with `Enter`. The view prompts for encrypted archives and shows the task ID and progress.

## Cart View

Add multiple files or folders with `a`. Downloads preserve their directory hierarchy. Overlapping selections are downloaded once.

![Cart view](/images/cart.png)

| Key | Action |
|-----|--------|
| `j` / `k` | Navigate |
| `x` / `d` | Remove selected item from cart |
| `C` | Clear all items |
| `v` | Toggle GCID verification for new downloads |
| `Enter` | Download all — prompts for local destination |
| `m` | Move all items (folder picker) |
| `c` | Copy all items (folder picker) |
| `t` | Trash all items |
| `s` | Share all items (prompts: `p` = plain link, `P` = password-protected) |
| `S` | Share all (plain link, no prompt) |
| `Esc` | Close cart view |

## Download View

Press `D` to open the download manager. Active downloads show progress in real time.

![Downloads view](/images/downloads_mian.png)

| Key | Action |
|-----|--------|
| `j` / `k` | Navigate tasks |
| `Enter` | Toggle collapsed / expanded view |
| `p` | Pause / resume selected task |
| `P` / `R` | Pause / resume the entire queue |
| `x` | Cancel and remove selected task |
| `r` | Retry a failed task |
| `Esc` | Close (downloads continue in background) |

## Trash View

Press `t` to open the trash. Files deleted with `d` → `y` land here.

![Trash view](/images/trash.png)

| Key | Action |
|-----|--------|
| `j` / `k` | Navigate |
| `Enter` | Toggle collapsed / expanded |
| `u` | Restore (untrash) selected item |
| `x` | Permanently delete selected item |
| `Space` | Show file info popup |
| `r` | Refresh trash listing |
| `Esc` | Close (or collapse expanded view) |

## Offline Tasks View

Press `O` to view server-side download tasks.

| Key | Action |
|-----|--------|
| `j` / `k` | Navigate |
| `r` | Refresh task list |
| `R` | Retry selected failed task |
| `x` | Delete selected task |
| `Esc` | Close |

## Video Quality Picker

Press `Enter` on a video to open **Play Video**, including its quality dropdown. `w` opens the direct stream picker. Only versions returned for the file are listed; hidden versions are excluded, while links not ready or requiring extra quota are disabled.

| Context | Key | Action |
|---------|-----|--------|
| Play Video | `q` / `Space` / `Tab`, or click Quality | Open quality dropdown |
| Dropdown | `j` / `k`, arrows, or wheel | Navigate permitted versions |
| Dropdown | `Enter` or click an available row | Select quality and return to confirmation |
| Dropdown | `Esc` | Cancel selection and return |
| Play Video | `y` / `Enter` | Play the selected quality |
| Play Video | `n` / `Esc` | Close |
| Direct picker (`w`) | `j` / `k`, `Enter`, `Esc` | Navigate, play, cancel |

Selecting from the dropdown does not start playback; confirm afterward. Original is the default and means source quality. Change the saved preference in **Settings → Playback Settings → Default Playback Quality**, or set `playback_quality` in `config.toml`. A per-file choice does not change the default. The actual selection and any fallback are shown before playback. Long quality lists scroll to keep the selection visible.

:::callout[Player setup]{kind="info"}
If no player is configured, pikpaktui will prompt you to enter a player command (e.g. `mpv`, `vlc`, `iina`). The command is saved to `config.toml` for future use.
:::

## Settings

Press `,` to open settings. Changes stay in a draft until you press `s`, which
applies them and persists them to `config.toml`.

![Settings](/images/settings.png)

| Key | Action |
|-----|--------|
| `j` / `k` | Navigate items |
| `Space` / `Enter` | Edit / toggle selected item |
| `←` / `→` | Cycle through options for multi-value settings |
| `s` | Save changes to `config.toml` |
| `Esc` | Close, or ask before discarding unsaved changes |

At the unsaved-changes prompt, press `y` / `Enter` to discard or `n` / `Esc`
to return to editing.

Settings include: Nerd Font, border style, color scheme (with custom RGB editor), help bar, quota bar style, show preview, lazy preview, preview max size, thumbnail mode, image protocols, sort field, reverse order, move mode, CLI Nerd Font, player command, default playback quality, concurrent download jobs. Also available: column count, minimum column width, inline thumbnails, inline thumbnail size, thumbnail placeholders, and server thumbnail source size (applied after saving).

## Open a share

Press `I` and paste a share link. Use `Tab` to enter an optional pass code and `Enter` to open it. Press `Enter` on a folder to browse or on a file to inspect its details and thumbnail. Video details include duration and available stream qualities. `Space` marks entries in the current folder. Press `s` to save the marked entries (or the highlighted entry) and enter the destination drive path.

## My Shares View

In the file browser, `Y` checks the sharing status of the selected item. In the cart, press `s` to configure sharing. Press `g` to switch between one link per item and one link for the whole cart. Type the expiry in days, then press `p` for a public link or `P` for a password. Leave the expiry blank for a permanent link.

In My Shares, press `e` to change expiration, `b` to allow or forbid follows, `p` to change the password, or `Y` to copy a link with a layout and sort order. Use `c` to resolve a short code, `C` to add, rename or remove its codes with `a`, `e` and `d`, `f` for followed shares and `v` for updates. Open an update with Enter, mark files with Space and press `s` to choose a destination folder and save the selection.

Press `M` to open your share history.

| Key | Action |
|-----|--------|
| `j` / `k` | Navigate |
| `y` | Copy share URL to clipboard |
| `d` / `x` | Delete share (prompts confirmation) |
| `r` | Refresh shares list |
| `l` | Toggle log overlay |
| `Esc` | Close |

## Help Sheet

Press `h` in the file browser to open the built-in help sheet. On short
terminals, use `j` / `k`, arrows, page keys, `Home`, or `End` to scroll; press
`Esc` (or another non-scroll key) to close it.

![Help sheet](/images/help.png)

## Mouse Support

- **Click** — Select entries in file panes and modal lists
- **Double-click** — Run safe primary actions in file panes, cart, trash, and the player picker; destructive actions still require confirmation
- **Scroll wheel** — Navigate file panes, help, Actions, cart, downloads, offline tasks, trash, shares, player choices, color/protocol settings, preview, and logs
