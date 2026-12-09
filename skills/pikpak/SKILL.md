---
name: pikpak
description: Manage PikPak cloud storage with the pikpaktui CLI. Use for browsing and inspecting files, organizing folders, trash operations, uploads and downloads, offline download tasks, shares, streaming, account information, or JSON-based automation.
metadata: {"openclaw":{"emoji":"☁️","homepage":"https://app.snaix.homes/pikpaktui/","requires":{"bins":["pikpaktui"]}}}
---

# PikPak Cloud Storage

Use `pikpaktui` to work with PikPak. Check `pikpaktui <command> --help`
for the flags supported by the installed version.

## Operating rules

1. Start with `pikpaktui --version`. For authenticated work, check the active
   account with `pikpaktui whoami -J`.
2. If authentication is missing or expired, ask the user to log in directly
   in the TUI (`pikpaktui`). Never ask the user to put a password in chat, and
   never echo, log, or construct a command containing their password.
3. Prefer `-J` / `--json` where the command supports it. Do not assume every
   command supports JSON or dry-run; consult its help when uncertain.
4. Use `-n` / `--dry-run` before broad or ambiguous mutations when supported.
   A dry-run may still authenticate and resolve cloud paths, but it must not
   perform the requested mutation.
5. Prefer recoverable deletion with `rm` (moves items to trash). Never use
   `rm -f`, `rm -rf`, `empty`, `share -D`, `tasks delete`, or `update` unless
   the user explicitly authorized that exact state-changing action and scope.
6. Creating a share exposes cloud content through a URL. Confirm the selected
   paths, expiration, and password-protection intent before creating one.
7. Cloud paths normally start with `/`. Upload sources and download
   destinations are local filesystem paths; do not confuse them with cloud
   paths.
8. Quote paths containing spaces and magnet URLs containing shell metacharacters.
   Use separate short flags such as `-m -c` and `-j 4`.

## Inspect files and account state

```bash
pikpaktui ls /
pikpaktui ls -l /Movies
pikpaktui ls --tree --depth=2 /
pikpaktui ls -J /Movies
pikpaktui ls -s size -r /Movies

pikpaktui info -J /Movies/movie.mkv
pikpaktui cat /notes.txt
pikpaktui link -J /Movies/movie.mkv
pikpaktui link -m -c /Movies/movie.mkv

pikpaktui whoami -J
pikpaktui quota -J
pikpaktui vip
pikpaktui events -J 20
```

`ls` sort fields are `name`, `size`, `created`, `modified`,
`content-modified`, `type`, `extension`, and `none`. Sorting by
`content-modified` enables recursive folder statistics.

## Organize files

Preview changes first when the scope is not already explicit:

```bash
pikpaktui mv -n /file.txt /Archive/
pikpaktui mv -n -t /Archive /a.txt /b.txt
pikpaktui cp -n /file.txt /Backup/
pikpaktui cp -n -t /Backup /a.txt /b.txt
pikpaktui rename -n /old.txt new.txt

pikpaktui mkdir -n / NewFolder
pikpaktui mkdir -n -p /path/to/deep/folder
```

Repeat the same command without `-n` only after the target and scope are
correct.

Preview star changes with `-n`:

```bash
pikpaktui star -n /movie.mkv /photo.jpg
pikpaktui unstar -n /movie.mkv
pikpaktui starred -J 100
```

## Trash and permanent deletion

`rm` without `-f` moves items to trash. A folder also requires `-r`.

```bash
pikpaktui rm -n /file.txt
pikpaktui rm -n -r /old-folder
pikpaktui rm /file.txt
pikpaktui rm -r /old-folder

pikpaktui trash -J 100
pikpaktui untrash -n file.txt
pikpaktui untrash file.txt
```

Permanent deletion is not recoverable. Preview the exact scope first:

```bash
pikpaktui rm -n -f /file.txt
pikpaktui rm -n -rf /old-folder
pikpaktui empty -n "old movie.mkv"
pikpaktui empty -n --all
```

Run the corresponding permanent command without `-n` only after explicit
authorization. `empty` prompts for confirmation unless `-f` is supplied.
Keep the confirmation prompt in normal use. The `--all` preview shows the
batch fetched from the trash.

## Download and upload

Remote sources are cloud paths. Download outputs are local paths:

```bash
pikpaktui download -n /movie.mkv
pikpaktui download -o output.mkv /movie.mkv
pikpaktui download -n -j 4 -t ./local /Movies /Photos
pikpaktui download -j 4 -t ./local /Movies /Photos
```

Cloud folders download recursively. Use `-j` to set 1–16 concurrent file
downloads within each folder.

Upload sources are local files. Destinations are cloud paths:

```bash
pikpaktui upload -n ./file.txt /Remote
pikpaktui upload ./file.txt /Remote
pikpaktui upload -n -t /Remote ./a.txt ./b.txt
pikpaktui upload -t /Remote ./a.txt ./b.txt
```

## Offline downloads and tasks

Preview a URL or magnet without creating a task:

```bash
pikpaktui offline -p 'magnet:?xt=urn:btih:...'
pikpaktui offline -n 'https://example.com/file.zip' --to /Downloads
pikpaktui offline -n 'magnet:?xt=urn:btih:...' --to /Downloads --name Example
```

Remove `-n` only when the user wants the server-side task created.

Inspect tasks:

```bash
pikpaktui tasks -J 50
pikpaktui tasks show -J TASK_ID
```

Retry and delete are state-changing. Preview when supported:

```bash
pikpaktui tasks retry -n TASK_ID
pikpaktui tasks delete -n TASK_ID
```

Run without `-n` only after authorization.

## Shares

Read-only share operations:

```bash
pikpaktui share -l -J
pikpaktui share -b 'https://mypikpak.com/s/SHARE_ID'
pikpaktui share -b 'https://mypikpak.com/s/SHARE_ID' /Folder -p PASS_CODE -J
```

Create a share only after confirming exposure, expiration, and password
protection:

```bash
pikpaktui share -d 7 -J /movie.mkv
pikpaktui share -p -d 7 -J /folder
```

Preview saving someone else's share into the drive:

```bash
pikpaktui share -S -n 'https://mypikpak.com/s/SHARE_ID' -t /Dest
pikpaktui share -S -n 'https://mypikpak.com/s/SHARE_ID' -p PASS_CODE -t /Dest
```

Remove `-n` only after verifying the listed contents and destination.
Deleting an owned share with `share -D SHARE_ID` has no dry-run; require
explicit authorization.

## Playback

Set the top-level `player` key in `~/.config/pikpaktui/config.toml` or in
the config directory selected by `PIKPAKTUI_CONFIG_DIR`.

```bash
pikpaktui play /movie.mkv
pikpaktui play /movie.mkv original
pikpaktui play /movie.mkv 1080p
```

Omit the quality argument to list available streams. Pass a quality name or
a displayed stream number to launch the configured player.

## Utilities

```bash
pikpaktui completions bash
pikpaktui completions zsh
pikpaktui completions fish
pikpaktui completions powershell
```

Running `pikpaktui` without a command launches the interactive TUI.
`pikpaktui update` replaces the installed binary and therefore requires the
user's explicit authorization.
