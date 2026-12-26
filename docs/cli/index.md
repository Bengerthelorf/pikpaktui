---
title: CLI Overview
section: cli
order: 1
---


pikpaktui provides CLI subcommands for scripting and automation. Cloud operations require a valid session; use `pikpaktui login` or the TUI to log in. `hash` works entirely offline. Help, completions, and self-update do not require a PikPak session.

Use `pikpaktui -h` for a short command list or `pikpaktui --help` for descriptions.
`pikpaktui help ls` and `pikpaktui ls --help` show the same examples offline.
Redirecting a listing removes colors and icons. Set `NO_COLOR=1` to suppress
colors in the terminal. Use `ls -1` for one name per line and `ls -J` to preserve
control characters in names.

## Command Groups

### File Management

| Command | Description |
|---------|-------------|
| [`ls`](/cli/commands#ls) | List files and folders |
| [`search`](/cli/commands#search) | Search filenames by scope, kind and size |
| [`stats`](/cli/commands#stats) | Look up recursive folder statistics |
| [`mv`](/cli/commands#mv) | Move files or folders |
| [`cp`](/cli/commands#cp) | Copy files or folders |
| [`rename`](/cli/commands#rename) | Rename a file or folder |
| [`rm`](/cli/commands#rm) | Remove to trash (or permanently with `-f`) |
| [`mkdir`](/cli/commands#mkdir) | Create folders |
| [`info`](/cli/commands#info) | Detailed file/folder metadata |
| [`link`](/cli/commands#link) | Get direct download URL |
| [`cat`](/cli/commands#cat) | Preview text file contents |

### Playback

| Command | Description |
|---------|-------------|
| [`play`](/cli/commands#play) | Stream video with external player |

### Transfer

| Command | Description |
|---------|-------------|
| [`download`](/cli/commands#download) | Download files or folders |
| [`archive`](/cli/commands#archive) | Browse and extract cloud archives |
| [`upload`](/cli/commands#upload) | Upload files to PikPak |
| [`share`](/cli/commands#share) | Create, browse, list, save, or delete share links |

### Cloud Download

| Command | Description |
|---------|-------------|
| [`offline`](/cli/commands#offline) | Submit URL or magnet for server-side download |
| [`tasks`](/cli/commands#tasks) | Manage offline download tasks |

### Trash

| Command | Description |
|---------|-------------|
| [`trash`](/cli/commands#trash) | List trashed files |
| [`untrash`](/cli/commands#untrash) | Restore files from trash by name |
| [`empty`](/cli/commands#empty) | Permanently delete selected or all trash items |

### Starred & Activity

| Command | Description |
|---------|-------------|
| [`star`](/cli/commands#star) | Star files |
| [`unstar`](/cli/commands#unstar) | Unstar files |
| [`starred`](/cli/commands#starred) | List starred files |
| [`events`](/cli/commands#events) | Recent file activity |

### Auth

| Command | Description |
|---------|-------------|
| [`login`](/cli/commands#login) | Log in and save credentials |

### Account

| Command | Description |
|---------|-------------|
| [`quota`](/cli/commands#quota) | Storage and bandwidth quota |
| [`vip`](/cli/commands#vip) | VIP status and account info |
| [`whoami`](/cli/commands#whoami) | Show the logged-in account identity |

### Utility

| Command | Description |
|---------|-------------|
| [`hash`](/cli/commands#hash) | Compute a local PikPak GCID (offline) |
| [`update`](/cli/commands#update) | Check for updates and self-update |
| [`completions`](/cli/commands#completions) | Generate shell completions |

## Common Flags

### JSON output

Most commands that list data support `-J` / `--json` for machine-readable output — pipe to `jq` for filtering:

```bash
pikpaktui ls /Movies --json | jq '.[] | select(.size > 1073741824)'
pikpaktui info "/My Pack/video.mp4" --json
pikpaktui quota --json
```

### Dry run

Commands that document `-n` / `--dry-run` resolve paths and print a detailed plan without making changes:

```bash
pikpaktui rm -n "/My Pack/file.txt"
pikpaktui mv -n "/My Pack/a.txt" /Archive
pikpaktui download -n "/My Pack/folder"
pikpaktui upload -n ./file.txt "/My Pack"
```

### Batch mode (`-t`)

`mv`, `cp`, `download`, and `upload` support `-t <destination>` for operating on multiple items at once:

```bash
pikpaktui mv -t /Archive /a.txt /b.txt /c.txt
pikpaktui download -t ./local/ /a.mp4 /b.mp4
pikpaktui upload -t "/My Pack" ./a.txt ./b.txt
```
