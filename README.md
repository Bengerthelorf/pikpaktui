<div align="center">

<img src="assets/icon.svg" width="128" height="128" alt="pikpaktui icon">

# pikpaktui

**A TUI and CLI client for [PikPak](https://mypikpak.com) cloud storage — written in pure Rust.**

[![Crates.io](https://img.shields.io/crates/v/pikpaktui?style=for-the-badge&color=blue)](https://crates.io/crates/pikpaktui)
&nbsp;
[![Documentation](https://img.shields.io/badge/Documentation-Visit_→-2ea44f?style=for-the-badge)](https://app.snaix.homes/pikpaktui/)
&nbsp;
[![Homebrew](https://img.shields.io/badge/Homebrew-Available-orange?style=for-the-badge)](https://github.com/Bengerthelorf/pikpaktui#install)

<br>

| ![main](assets/main.jpeg) | ![settings](assets/settings.png) | ![help](assets/help.png) |
| --- | --- | --- |
| ![cart](assets/cart.png) | ![downloads](assets/downloads.jpeg) | ![downloads](assets/downloads_mian.png) |
| ![copy](assets/copy.png) | ![trash](assets/trash.png) | ![play](assets/play.png) |

<br>

### [📖 Read the Full Documentation →](https://app.snaix.homes/pikpaktui/)

CLI reference, TUI guide, configuration, shell completions, and more.

</div>

---

## Highlights

- 🖥️ **Interactive TUI** — Configurable multi-column browser with sibling previews and inline image thumbnails, syntax highlighting, and keyboard-driven navigation
- ⌨️ **Full CLI** — Commands such as `ls`, `stats`, `download`, `upload` and `share` with colored output, JSON mode, and dry-run support
- 🎬 **Video Streaming** — Stream videos directly from PikPak to your local player (IINA, mpv, VLC)
- 📥 **Cloud Downloads** — Add magnet links and URLs for offline downloading
- 🔗 **Share Management** — Create, list, save, and delete share links with optional password protection
- 🐚 **Shell Completions** — Zsh completions with dynamic cloud path completion via Tab
- 🤖 **AI Agent Friendly** — Non-interactive `login`, `--json` output, dry-run support, and clear exit codes make it easy for [OpenClaw](https://github.com/openclaw/openclaw) and other AI agents to drive. [OpenClaw skill included](skills/pikpak/SKILL.md)
- 🔄 **Self-Updating** — Built-in `update` command downloads the latest release and replaces the binary in-place
- 🦀 **Pure Rust** — Built on `ratatui` + `crossterm` + `reqwest` (rustls-tls). No OpenSSL, no C dependencies
- 💚 **Open Source** — Apache-2.0 licensed, contributions welcome

## Install

### Install Script (macOS / Linux / FreeBSD)

```bash
curl -fsSL https://app.snaix.homes/pikpaktui/install.sh | bash
```

### Homebrew (macOS / Linux)

```bash
brew install Bengerthelorf/tap/pikpaktui
```

### Cargo

```bash
cargo install --locked pikpaktui
```

`--locked` uses the dependency versions tested for the release. For v0.0.72,
resolving newer dependencies can hide filenames beside native Kitty thumbnails
when a pane redraws.

### Pre-built Binaries

Download from [Releases](https://github.com/Bengerthelorf/pikpaktui/releases/latest) — available for Linux (x86_64/ARM64), macOS (Intel/Apple Silicon), Windows (x86_64/ARM64), and FreeBSD.

Android clients can download the standalone arm64 JNI library from the same release. [Android JNI API v1 and build instructions](android/README.md)

### From Source

```bash
git clone https://github.com/Bengerthelorf/pikpaktui.git
cd pikpaktui
cargo build --release --locked
./target/release/pikpaktui
```

## Quick Start

Launch the TUI — on first run a login form will appear:

```bash
pikpaktui
```

The browser adjusts to the terminal width, up to three panes by default.
Use `-` and `+` (or `=`) to change the count for this session and `0` to
restore automatic sizing. Press `Ctrl+F` to find a name in the current folder.

The `login` command also supports non-interactive use in scripts.

```bash
pikpaktui login -u user@example.com -p yourpassword
```

Use CLI subcommands directly:

```bash
pikpaktui ls /
pikpaktui stats --json /Movies
pikpaktui download "/My Pack/video.mp4"
pikpaktui upload ./local.txt "/My Pack"
pikpaktui share -p -d 7 /movie.mkv
```

Press `,` for settings, `h` for help, `q` to quit.

> **Need help?** Check the [Getting Started](https://app.snaix.homes/pikpaktui/docs/getting-started) guide, or browse the full [Documentation](https://app.snaix.homes/pikpaktui/).

## Environment Variables

| Variable | Description |
|----------|-------------|
| `PIKPAK_USER` | Account email (for `login` command fallback) |
| `PIKPAK_PASS` | Account password (for `login` command fallback) |
| `PIKPAK_DRIVE_BASE_URL` | Override PikPak drive API endpoint |
| `PIKPAK_AUTH_BASE_URL` | Override PikPak auth API endpoint |
| `PIKPAK_CLIENT_ID` | Override OAuth client ID |
| `PIKPAK_CLIENT_SECRET` | Override OAuth client secret |
| `PIKPAK_CAPTCHA_TOKEN` | Provide CAPTCHA token for login |

## Contributing

Issues and PRs welcome! See [GitHub Issues](https://github.com/Bengerthelorf/pikpaktui/issues).

## License

[Apache-2.0](LICENSE)
