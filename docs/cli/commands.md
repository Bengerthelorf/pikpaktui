---
title: Command Reference
section: cli
order: 2
---


Cloud queries require a valid session. Run `pikpaktui` (TUI) to log in first, or use [`login`](#login).

---

## ls

List files and folders in your PikPak drive.

```
pikpaktui ls [options] [path]
```

| Flag | Description |
|------|-------------|
| `-1`, `--one-per-line` | Full names, one per line. Incompatible with `-l`, `-J` and tree output. |
| `-l`, `--long` | Long format — shows ID, size, date, and name |
| `-J`, `--json` | Output as JSON array |
| `-s`, `--sort <field>` | Sort by `name`, `size`, `created`, `modified`, `content-modified`, `type`, `extension`, `none` |
| `--folder-stats` | Include recursive sizes and content modification times in long and JSON output. |
| `--no-folder-stats` | Disable statistics for this invocation, overriding `cli_folder_stats = true` in `config.toml`. Conflicts with `--sort=content-modified`. |
| `-r`, `--reverse` | Reverse sort order |
| `--tree` | Recursive tree view |
| `--depth=N` | Limit tree depth to N levels |

Short listings use a grid in the terminal and one full name per line in a pipe. Control characters are replaced for display. Use `-J` for exact names. `--depth` takes a positive integer and implies `--tree`. Tree output does not support `-J`.

The `size` sort uses recursive folder sizes with `--folder-stats`. The `content-modified` sort enables folder statistics automatically and orders by the newest descendant file. Ordinary files use their own size and modification time. The `modified` sort uses each entry’s own modification time. With folder statistics, `-l` shows the recursive size and content time (own time with `--sort=modified`) and `-J` adds a `folder_stats` object to directory entries.

**Examples:**

```bash
pikpaktui ls                               # list root (/)
pikpaktui ls "/My Pack"                   # list a folder
pikpaktui ls -l /Movies                   # long format
pikpaktui ls --sort=size -r /             # sort by size, largest first
pikpaktui ls -s created "/My Pack"        # sort by creation time
pikpaktui ls --tree /                     # full recursive tree
pikpaktui ls --tree --depth=2 "/My Pack"  # tree, max 2 levels
pikpaktui ls --tree -l /Movies            # tree with sizes and dates
pikpaktui ls /Movies --json               # JSON output
pikpaktui ls -l --folder-stats --sort=size /Movies
pikpaktui ls --sort=content-modified -J /Movies
pikpaktui ls /Movies --json | jq '.[] | select(.size > 1073741824)'
```

---

## search

Search the account’s filenames. Matches ignore case. Use `--in` to search below a folder and `--type file|folder` to select the kind. The minimum and maximum sizes are inclusive byte counts. Folder sizes include their descendants. Each result contains the stable ID and full path. The default limit is 100. Use `--cached` to search the last complete snapshot offline.

```sh
pikpaktui search 模型 --in /Research --type file --min-size 1024 --limit 50 -J
```

## stats

Query one folder by path or PikPak ID. Omit the target for the drive root. The default query synchronizes the account index, using a complete scan the first time and deltas on subsequent queries. Accounts or services that cannot supply an index use a normal recursive listing.

`--cached` reads the last committed local result offline and accepts a folder ID or the root. A missing result exits with an error. `--refresh` rebuilds the full account index before returning the requested folder.

`-J` returns `total_size_bytes` as an unsigned decimal string, `latest_modified_time` as an RFC 3339 string or `null`, and `is_empty` as a boolean. An empty folder has zero bytes, no time and `is_empty=true`. A folder containing a zero-byte file has `is_empty=false`.

```bash
pikpaktui stats /Movies
pikpaktui stats --cached --folder-id ID -J
pikpaktui stats --refresh --json /
```

---

## mv

Move files or folders to a destination folder.

```
pikpaktui mv [options] <src> <dst>
pikpaktui mv [options] -t <dst> <src...>
```

| Flag | Description |
|------|-------------|
| `-t <dst>` | Batch mode — move multiple sources into `<dst>` |
| `-n`, `--dry-run` | Preview without executing |

**Examples:**

```bash
pikpaktui mv "/My Pack/file.txt" /Archive
pikpaktui mv -t /Archive /a.txt /b.txt /c.txt   # batch
pikpaktui mv -n "/My Pack/a.txt" /Archive        # dry run
```

---

## cp

Copy files or folders to a destination folder.

```
pikpaktui cp [options] <src> <dst>
pikpaktui cp [options] -t <dst> <src...>
```

| Flag | Description |
|------|-------------|
| `-t <dst>` | Batch mode — copy multiple sources into `<dst>` |
| `-n`, `--dry-run` | Preview without executing |

**Examples:**

```bash
pikpaktui cp "/My Pack/file.txt" /Backup
pikpaktui cp -t /Backup /a.txt /b.txt            # batch
pikpaktui cp -n -t /Backup /a.txt /b.txt         # dry run
```

---

## rename

Rename a file or folder in place (stays in its current directory).

```
pikpaktui rename [options] <path> <new_name>
```

| Flag | Description |
|------|-------------|
| `-n`, `--dry-run` | Preview without executing |

**Examples:**

```bash
pikpaktui rename "/My Pack/old.txt" new.txt
pikpaktui rename -n "/My Pack/old.txt" new.txt   # dry run
```

---

## rm

Remove files or folders. By default, moves to trash (recoverable). Use `-f` for permanent deletion.

```
pikpaktui rm [options] <path...>
```

| Flag | Description |
|------|-------------|
| `-r`, `--recursive` | Required to remove folders |
| `-f`, `--force` | Permanently delete (bypass trash) |
| `-rf`, `-fr` | Remove folder permanently |
| `-n`, `--dry-run` | Preview without executing |

**Examples:**

```bash
pikpaktui rm "/My Pack/file.txt"             # move to trash
pikpaktui rm /a.txt /b.txt /c.txt            # batch trash
pikpaktui rm -r "/My Pack/folder"            # folder to trash
pikpaktui rm -rf "/My Pack/old-folder"       # permanent delete
pikpaktui rm -n "/My Pack/file.txt"          # dry run
pikpaktui rm -n -rf "/My Pack/folder"        # dry run permanent
```

:::callout[warning]{kind="warn"}
`-f` deletes permanently. There is no recovery. Use dry-run first.
:::

---

## mkdir

Create a new folder or a nested folder path.

```
pikpaktui mkdir [options] <parent_path> <folder_name>
pikpaktui mkdir [options] -p <full_path>
```

| Flag | Description |
|------|-------------|
| `-p` | Create all intermediate directories in `<full_path>` |
| `-n`, `--dry-run` | Preview without executing |

**Examples:**

```bash
pikpaktui mkdir "/My Pack" NewFolder          # create one folder
pikpaktui mkdir -p "/My Pack/a/b/c"           # create nested path
pikpaktui mkdir -n "/My Pack" NewFolder       # dry run
pikpaktui mkdir -n -p "/My Pack/a/b/c"        # dry run nested
```

:::callout[tip]{kind="info"}
Without `-p`, the syntax is `<parent_path> <folder_name>` — two arguments.  
With `-p`, pass the full path as a single argument.
:::

---

## info

Show detailed metadata for a file or folder, including media tracks for video files.

```
pikpaktui info [options] <path>
```

| Flag | Description |
|------|-------------|
| `-J`, `--json` | JSON output (includes hash, download links, media tracks) |

**Examples:**

```bash
pikpaktui info "/My Pack/video.mp4"
pikpaktui info "/My Pack/video.mp4" --json
```

---

## link

Print the direct download URL for a file, optionally including video stream URLs.

```
pikpaktui link [options] <path>
```

| Flag | Description |
|------|-------------|
| `-m`, `--media` | Also show transcoded video stream URLs |
| `-c`, `--copy` | Copy the URL to clipboard |
| `-J`, `--json` | JSON output: `{name, url, size}` |

**Examples:**

```bash
pikpaktui link "/My Pack/file.zip"
pikpaktui link "/My Pack/file.zip" --copy       # copy to clipboard
pikpaktui link "/My Pack/video.mp4" -m          # include stream URLs
pikpaktui link "/My Pack/file.zip" --json
pikpaktui link -mc "/My Pack/video.mp4"         # media + copy
```

---

## cat

Print the text content of a file to stdout. Useful for previewing small text files or configs stored in PikPak.

```
pikpaktui cat <path>
```

**Example:**

```bash
pikpaktui cat "/My Pack/notes.txt"
```

---

## play

Stream a video file using an external player. Lists available quality options if no quality is specified.

```
pikpaktui play <path> [quality]
```

| Argument | Description |
|----------|-------------|
| `quality` | Stream quality: `720`, `1080`, `original`, or a stream index number |

**Examples:**

```bash
pikpaktui play "/My Pack/video.mp4"           # list available streams
pikpaktui play "/My Pack/video.mp4" 1080      # play 1080p
pikpaktui play "/My Pack/video.mp4" original  # play original file
pikpaktui play "/My Pack/video.mp4" 2         # play stream #2 by index
```

:::callout[Player configuration]{kind="info"}
Set your player in `config.toml` (`player = "mpv"`) or via the TUI Settings panel. Any command-line video player works: `mpv`, `vlc`, `iina`, `celluloid`, etc.
:::

Player titles and wrapper context can be configured with [`player_args`](/configuration#player-arguments-and-wrappers).

---

## download

Download files or entire folders recursively to local storage.

```
pikpaktui download [options] <path>
pikpaktui download [options] -t <local_dir> <path...>
```

Single-file downloads show a transient progress line in an interactive terminal. Speed and ETA appear when data and space permit. JSON output and pipes omit the animation. Put `--` before a path starting with `-`.

| Flag | Description |
|------|-------------|
| `-o`, `--output <file>` | Custom output filename (single file only) |
| `-t <local_dir>` | Batch mode — download multiple items into `<local_dir>` |
| `-J`, `--json` | Print a JSON object with a `files` array and a failure count. Each file reports its status, destination and verification result. A failed download produces a nonzero exit status. |
| `--verify` | Verify each file against its GCID before publishing the download. A missing GCID is reported. |
| `-j`, `--jobs <n>` | Concurrent files within recursive folder downloads (1–16; default: 1) |
| `-n`, `--dry-run` | Preview without downloading |

**Examples:**

```bash
pikpaktui download "/My Pack/file.txt"                  # to current dir
pikpaktui download "/My Pack/file.txt" /tmp/file.txt    # to specific path
pikpaktui download -o output.mp4 "/My Pack/video.mp4"   # custom name
pikpaktui download "/My Pack/folder"                    # recursive folder
pikpaktui download -j 4 "/My Pack/folder"              # up to 4 concurrent files in the folder
pikpaktui download -n "/My Pack/folder"                 # dry run
```

:::callout[Concurrent downloads]{kind="info"}
`-j` / `--jobs` applies to files inside recursive folder downloads. Values of 2–4 are typical; the allowed range is 1–16.
:::

---

## archive

List archive members, extract selected paths or a whole archive into PikPak’s default cloud destination, and check a task.

```bash
pikpaktui archive list /backup.zip
pikpaktui archive list /backup.zip --at photos
pikpaktui archive extract /backup.zip --at photos --member photos/image.jpg
pikpaktui archive extract /backup.zip --all
pikpaktui archive progress <task-id>
```

Use the exact member path shown by `list`, repeat `--member` for each selection, and use `--at` to list or select within a directory. Add `--password-stdin` to read an archive password from standard input. All three commands support `-J` for JSON output.

## upload

Upload local files to PikPak. Supports deduplication (instant if file already exists server-side) and resumable uploads.

```
pikpaktui upload [options] <local_path> [remote_path]
pikpaktui upload [options] -t <remote_dir> <local...>
```

The terminal shows separate hashing, preparation and transfer stages. For a batch, use `-t`. All inputs are checked for regular files before the first upload. Use `--` before names starting with `-`.

| Flag | Description |
|------|-------------|
| `[remote_path]` | Optional destination folder (positional, single file only) |
| `-t <remote_dir>` | Batch mode — upload multiple files into `<remote_dir>` |
| `-n`, `--dry-run` | Preview without uploading |

**Examples:**

```bash
pikpaktui upload ./file.txt                      # upload to root (/)
pikpaktui upload ./file.txt "/My Pack"           # upload to specific folder
pikpaktui upload -t "/My Pack" ./a.txt ./b.txt   # batch upload
pikpaktui upload -n ./file.txt "/My Pack"        # dry run
```

:::callout[Deduplication]{kind="info"}
If you upload a file that already exists on PikPak (matching hash), the upload completes instantly — no data transfer occurs.
:::

---

## share

Create, browse, list, save, and delete share links.

```
pikpaktui share [options] <path...>      # create
pikpaktui share -b <url> [path]          # browse a share
pikpaktui share -l                       # list your shares
pikpaktui share -S <url>                 # save a share to your drive
pikpaktui share -D <id...>               # delete share(s)
```

**Create options:**

| Flag | Description |
|------|-------------|
| `-p`, `--password` | Auto-generate a password for the share |
| `-d`, `--days <n>` | Expiry in days; `-1` = permanent (default) |
| `--separate` | Create one link for each path. JSON output is an array with the source path for each link. |
| `--view <layout>`, `--order <sort>` | Set how the recipient sees the link. Layouts are list, grid and flow. Sort by name, mod or size with an _asc or _desc suffix. |
| `-o <file>` | Write share URL to a file |
| `-J`, `--json` | JSON output: `{share_id, share_url, pass_code}` |

Use `pikpaktui share --manage help` for editing, short codes, sharing status, follows and updates.

```sh
pikpaktui share --separate -d 7 --view grid /A /B
pikpaktui share --manage updates SHARE_ID
pikpaktui share --manage save-update SHARE_ID 42 --file-id FILE_ID -t /Saved --dry-run
```

**Save options (with `-S`):**

| Flag | Description |
|------|-------------|
| `-p <code>` | Pass code for a password-protected share |
| `-t <path>` | Destination folder in your drive |
| `-n`, `--dry-run` | Preview without saving |

**Browse options (with `-b` / `--browse`):**

| Flag | Description |
|------|-------------|
| `-p`, `--pass-code <code>` | Pass code for a protected share |
| `-J`, `--json` | JSON output |

**Examples:**

```bash
pikpaktui share "/My Pack/file.txt"               # create plain share
pikpaktui share -p "/My Pack/file.txt"            # password-protected
pikpaktui share -d 7 "/My Pack/file.txt"          # expires in 7 days
pikpaktui share -p -d 7 /a.txt /b.txt             # multiple files, password, 7 days
pikpaktui share -J "/My Pack/file.txt"            # JSON output

pikpaktui share -l                                # list all your shares
pikpaktui share -l -J                             # JSON list

pikpaktui share -b "https://mypikpak.com/s/XXXX"             # browse share root
pikpaktui share -b -p PO "https://mypikpak.com/s/XXXX" Movies # browse a folder

pikpaktui share -D abc123                         # delete one share
pikpaktui share -D abc123 def456                  # delete multiple

pikpaktui share -S "https://mypikpak.com/s/XXXX"              # save to /
pikpaktui share -S -p PO -t "/My Pack" "https://..."          # with password + destination
pikpaktui share -S -n "https://mypikpak.com/s/XXXX"           # dry run
```

**Selecting shared files:**

`--parent-id <id>` selects the source folder for browse or save. `--file-id <id>` selects an immediate entry in that folder for save; repeat it to select several. Obtain IDs from browse JSON. Missing or ambiguous IDs fail before saving. Repeated IDs are saved once. Without `--file-id`, all entries in the selected source folder are saved; without `--parent-id`, the URL selects the source folder. A browse name path and `--parent-id` cannot be combined.

```bash
pikpaktui share -b -J "https://mypikpak.com/s/XXXX"
pikpaktui share -b -J --parent-id FOLDER_ID "https://mypikpak.com/s/XXXX"
pikpaktui share -S --parent-id FOLDER_ID --file-id FILE_ID -n -J "https://mypikpak.com/s/XXXX"
pikpaktui share -S --parent-id FOLDER_ID --file-id FILE_ID -t /Downloads "https://mypikpak.com/s/XXXX"
```

A successful save confirms that restoration has completed and the selected files have been placed in `--to` (the drive root by default). If completion or placement cannot be confirmed, the command reports an error with the available task/file IDs. Check those results before retrying: files may already have been restored.

Paste a folder link copied from PikPak Web directly. Each folder in the URL is verified against its parent. Run `share --preview --file-id FILE_ID -J <url>` for file metadata, duration and stream availability. `-n -J` returns a JSON preview with `dry_run`, `would_save`, `to`, and `files`; it performs no save. Recursive traversal and save/download/delete workflows can be composed in scripts.


---

## offline

Read independent links from standard input, one per line. JSON records each unique input, including individual errors. A failure sets a nonzero exit status after processing the batch.

```sh
pikpaktui offline --stdin --preview -J < links.txt
pikpaktui offline --stdin --to /Downloads -J < links.txt
```

Submit a URL or magnet link for server-side (cloud) downloading. The download runs on PikPak's servers.

```
pikpaktui offline [options] <url>
```

| Flag | Description |
|------|-------------|
| `--to`, `-t <path>` | Destination folder in PikPak |
| `--name <name>` | Override the task/file name |
| `-p`, `--preview` | Show URL/magnet contents without creating a task |
| `-n`, `--dry-run` | Preview without creating the task |

**Examples:**

```bash
pikpaktui offline "magnet:?xt=urn:btih:abc123..."
pikpaktui offline --to "/Downloads" "https://example.com/file.zip"
pikpaktui offline --to "/Downloads" --name "myvideo.mp4" "https://..."
pikpaktui offline -p "magnet:?xt=..."             # inspect contents
pikpaktui offline --dry-run "magnet:?xt=..."
```

---

## tasks

`pikpaktui tasks statuses <id> -J` — Show individual statuses returned by the service across all pages.

Manage offline download tasks.

```
pikpaktui tasks [subcommand] [options] [limit]
```

**Subcommands:**

| Subcommand | Description |
|------------|-------------|
| `list`, `ls` | List tasks (default when no subcommand given) |
| `show <id>` | Poll and show one task's latest state |
| `retry <id>` | Retry a failed task |
| `delete <id...>`, `rm <id...>` | Delete task(s) |

**Options:**

| Flag | Description |
|------|-------------|
| `-J`, `--json` | JSON output for `list` |
| `-n`, `--dry-run` | Preview for `delete` |
| `<number>` | Limit number of results (default: 50) |

**Examples:**

```bash
pikpaktui tasks                             # list up to 50 tasks
pikpaktui tasks list 10                    # list 10 tasks
pikpaktui tasks list --json                # JSON output
pikpaktui tasks show abc12345              # show latest task state
pikpaktui tasks retry abc12345             # retry a failed task
pikpaktui tasks delete abc12345            # delete a task
pikpaktui tasks rm abc12345 def67890       # delete multiple tasks
```

---

## trash

List files currently in the trash.

```
pikpaktui trash [options] [limit]
```

| Flag / Arg | Description |
|------------|-------------|
| `-l`, `--long` | Long format — shows ID, size, date |
| `-J`, `--json` | JSON output |
| `<number>` | Max number of results (default: 100) |

**Examples:**

```bash
pikpaktui trash                  # list up to 100 trashed files
pikpaktui trash 50               # limit to 50
pikpaktui trash -l               # long format
pikpaktui trash --json           # JSON output
```

---

## untrash

Restore one or more files from trash by exact filename.

```
pikpaktui untrash [options] <name...>
```

| Flag | Description |
|------|-------------|
| `-n`, `--dry-run` | Preview without restoring |

**Examples:**

```bash
pikpaktui untrash "file.txt"
pikpaktui untrash "a.txt" "b.mp4"       # restore multiple
pikpaktui untrash -n "file.txt"         # dry run
```

:::callout[tip]{kind="info"}
Match is by exact filename, not by path. If multiple trashed files share the same name, the first match is restored.
:::

---

## empty

Permanently delete selected trash items, or empty the entire trash.

```
pikpaktui empty [-n] [-f] <name...>
pikpaktui empty [-n] [-f] --all
```

| Flag | Description |
|------|-------------|
| `--all`, `-r`, `--recursive`, `/` | Empty the entire trash |
| `-f`, `--force` | Skip confirmation when emptying all trash |
| `-n`, `--dry-run` | Preview without deleting |

---

## star

Star (bookmark) one or more files.

```
pikpaktui star <path...>
```

**Examples:**

```bash
pikpaktui star "/My Pack/video.mp4"
pikpaktui star "/My Pack/a.txt" "/My Pack/b.txt"
```

---

## unstar

Remove the star from one or more files.

```
pikpaktui unstar <path...>
```

**Example:**

```bash
pikpaktui unstar "/My Pack/video.mp4"
```

---

## starred

List all starred files.

```
pikpaktui starred [options] [limit]
```

| Flag / Arg | Description |
|------------|-------------|
| `-l`, `--long` | Long format |
| `-J`, `--json` | JSON output |
| `<number>` | Max results (default: 100) |

**Examples:**

```bash
pikpaktui starred
pikpaktui starred 50
pikpaktui starred -l
pikpaktui starred --json
```

---

## events

Run `pikpaktui events --play -J 50` to read up to 50 `TYPE_PLAY` records from PikPak’s cloud history as JSON. In the TUI, press uppercase `P` to open **Recently watched**.

List recent file activity (uploads, downloads, deletions, etc.).

```
pikpaktui events [options] [limit]
```

| Flag / Arg | Description |
|------------|-------------|
| `-J`, `--json` | JSON output |
| `--play` | Only playback events (`TYPE_PLAY`) |
| `<number>` | Max results (default: 20) |

**Examples:**

```bash
pikpaktui events
pikpaktui events 50
pikpaktui events --json
```

### Remote resume and progress reporting

| Command | Standard output on success |
|---------|----------------------------|
| `pikpaktui events owner` | The signed-in account’s playback owner ID as plain text. |
| `pikpaktui events progress FILE_ID --owner OWNER` | A JSON event with `position_ms` and `duration_ms`, or `null` if the file has no playback event. |
| `pikpaktui events report FILE_ID POSITION_MS DURATION_MS --owner OWNER` | `true` when PikPak accepts the request. |

Capture the owner when starting playback and keep it with the cloud file ID for that player session. Pass that pair to every lookup and delayed report. If the account changes, discard queued reports for the old session. Look up progress before starting the player and seek to `position_ms` when present.

For an external player, configure a hook that reads its actual position and duration. The CLI and TUI pass the owner captured when resolving the playback link in `PIKPAKTUI_PLAY_OWNER` and the cloud file ID in `PIKPAKTUI_PLAY_ID`. Keep both with the hook. When the launch account has no stable ID, the owner variable is absent and the hook should skip reporting. Wrappers also receive `PIKPAKTUI_PLAY_NAME` and `PIKPAKTUI_PLAY_PATH`. The `player_args` placeholders are `{id}`, `{name}`, and `{path}`.

Run the following command from the hook once the player supplies both times as integer milliseconds of at least 1000.

```sh
if [ -n "${PIKPAKTUI_PLAY_OWNER:-}" ]; then
    pikpaktui events report "$PIKPAKTUI_PLAY_ID" "$position_ms" "$duration_ms" --owner "$PIKPAKTUI_PLAY_OWNER"
fi
```

For each owner and file, send one report at a time. Keep the latest position, including backward seeks, and wait at least 6.5 seconds after a successful report before sending another. During PikPak’s cooldown a successful request can leave the previous cloud position in place.

---

## login

Log in to PikPak and save credentials to `~/.config/pikpaktui/login.toml`.

```
pikpaktui login [options]
```

| Flag | Description |
|------|-------------|
| `-u`, `--user <email>` | PikPak account email |
| `-p`, `--password <pass>` | PikPak account password |

Environment variable fallbacks (lower priority than flags):

| Variable | Description |
|----------|-------------|
| `PIKPAK_USER` | Account email |
| `PIKPAK_PASS` | Account password |

**Examples:**

```bash
pikpaktui login                                         # interactive prompt
pikpaktui login -u user@example.com -p mypassword
PIKPAK_USER=user@example.com PIKPAK_PASS=pass pikpaktui login
```

---

## quota

Show your storage quota and bandwidth usage.

```
pikpaktui quota [options]
```

| Flag | Description |
|------|-------------|
| `-J`, `--json` | JSON output |

**Examples:**

```bash
pikpaktui quota
pikpaktui quota --json
```

---

## vip

Show VIP membership status, invite code, and transfer quota.

```
pikpaktui vip
```

---

## whoami

Show the identity associated with the current session.

```
pikpaktui whoami [-J|--json]
```

---

## hash

Compute the PikPak GCID of one local regular file. This command works offline, without login, and does not read account settings or check for updates.

```bash
pikpaktui hash ./movie.mkv
pikpaktui hash -J "./local file.bin"
pikpaktui hash -- -local-file
```

Default output is the uppercase GCID and a newline. `-J` / `--json` returns `{path, algorithm, hash}`, with `algorithm` set to `pikpak-gcid`. `--` ends option parsing. Directories and non-regular files are rejected.

Compare this value with the original cloud file's `hash` from `pikpaktui info -J <path>`. GCID is not an ordinary whole-file SHA-1; transcoded streams may differ from the original file.

---

## update

Check for updates and self-update the binary from GitHub releases.

```bash
pikpaktui update
```

Downloads the latest release for your platform and replaces the current binary in-place.

---

## completions

Generate shell completion scripts for Bash, Zsh, Fish, and PowerShell.

```
pikpaktui completions <shell>
```

**Examples:**

```bash
pikpaktui completions zsh                            # print to stdout
pikpaktui completions zsh > ~/.zfunc/_pikpaktui      # save to file
eval "$(pikpaktui completions zsh)"                  # load in current shell
pikpaktui completions bash > ~/.local/share/bash-completion/completions/pikpaktui
pikpaktui completions fish > ~/.config/fish/completions/pikpaktui.fish
pikpaktui completions powershell | Out-String | Invoke-Expression
```

See [Shell Completions](/guide/shell-completions) for full setup instructions.
