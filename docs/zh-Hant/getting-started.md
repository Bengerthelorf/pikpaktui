---
title: 快速開始
section: guide
order: 1
locale: zh-Hant
---


pikpaktui 是一個 [PikPak](https://mypikpak.com) 雲端儲存的終端機客戶端，提供互動式 TUI 與包含 28 條子指令的完整 CLI。由純 Rust 撰寫，無 OpenSSL，無 C 相依。

## 系統需求

- PikPak 帳號（[立即註冊](https://mypikpak.com)）
- macOS（Intel 或 Apple Silicon）、Linux（x86_64 / ARM64）、Windows（x86_64 / ARM64）或 FreeBSD

## 安裝

:::code-group

```bash [安裝腳本]
curl -fsSL https://app.snaix.homes/pikpaktui/install.sh | bash
```

```bash [Homebrew]
brew install Bengerthelorf/tap/pikpaktui
```

```bash [Cargo]
cargo install --locked pikpaktui
```

```bash [從原始碼建置]
git clone https://github.com/Bengerthelorf/pikpaktui.git
cd pikpaktui
cargo build --release --locked
# 二進位檔位於 ./target/release/pikpaktui
```

:::

`--locked` 會使用發行時測試過的相依套件版本。安裝 v0.0.72 時若讓 Cargo 重新選擇相依套件，Kitty 原生縮圖旁的檔名可能在重繪時消失。

預先編譯的二進位檔（含 Linux musl 靜態版）可至 [Releases 頁面](https://github.com/Bengerthelorf/pikpaktui/releases/latest)下載。

## 首次啟動——TUI

不帶參數執行即可開啟互動式 TUI：

```bash
pikpaktui
```

首次執行會顯示登入表單，輸入 PikPak 電子郵件與密碼。登入成功後，憑證儲存至 `~/.config/pikpaktui/login.toml`，工作階段儲存至 `~/.config/pikpaktui/session.json`，之後無需再次登入（會自動更新）。

![TUI 主畫面](/images/main.jpeg)

:::callout[快捷鍵速查]{kind="info"}
- `,` — 開啟設定
- `h` — 顯示完整快捷鍵說明
- `?` — 開啟易於探索的操作選單
- `q` — 離開
:::

## TUI 導覽

瀏覽器會隨終端機寬度即時重排。預設未滿 80 格時顯示一欄，80–155 格最多兩欄，156 格起最多三欄。寬螢幕會為目前資料夾保留更多空間，空白預覽欄會自動收合。

### 基本導覽

| 按鍵 | 操作 |
|------|------|
| `j` / `k` 或 `↑` / `↓` | 上下移動游標 |
| `-` / `+` 或 `=` | 本次工作階段減少或增加一欄 |
| `0` | 恢復自動分欄 |
| `Ctrl+F` | 在目前資料夾尋找，↑↓ 切換，Enter 保留，Esc 回到原位置 |
| `Enter` | 進入資料夾、開啟播放確認視窗、閱讀文字或檢視檔案詳細資料 |
| `Backspace` | 返回上層目錄 |
| `g` / `Home` | 跳至頂端 |
| `G` / `End` | 跳至底部 |
| `Ctrl+U` / `Ctrl+D` | 半頁捲動 |
| `r` | 重新整理目前目錄 |
| `:` | 輸入路徑跳轉 |

### 檔案操作

| 按鍵 | 操作 |
|------|------|
| `m` | 移動（依 `move_mode` 設定使用資料夾選擇器或文字輸入） |
| `c` | 複製 |
| `n` | 重新命名（內嵌輸入框） |
| `d` | 刪除（確認提示：`y` 移至回收桶，`p` 永久刪除） |
| `f` | 新增資料夾 |
| `s` | 加星號 / 取消加星號 |
| `y` | 複製直連網址至剪貼簿（僅限檔案） |

### 檢視與功能

| 按鍵 | 操作 |
|------|------|
| `a` | 將目前檔案加入/移出購物車 |
| `A` | 開啟購物車（批次下載/移動/複製） |
| `u` | 上傳本機檔案至目前資料夾 |
| `w` | 線上播放影片——開啟畫質選擇器 |
| `o` | 離線下載——輸入 URL 或磁力連結 |
| `O` | 離線任務檢視 |
| `D` | 下載管理檢視 |
| `t` | 回收桶檢視 |
| `M` | 我的分享檢視 |
| `Space` | 檔案/資料夾詳細資訊彈窗 |
| `l` | 切換記錄面板 |
| `?` | 開啟操作選單 |

詳見 [TUI 指南](/zh-Hant/guide/tui)。

## CLI 快速上手

所有 CLI 子指令均需有效工作階段（先執行 `pikpaktui` 登入，或使用 `pikpaktui login`）。

```bash
# 列出檔案
pikpaktui ls /
pikpaktui ls -l "/My Pack"        # 長格式（含大小與日期）
pikpaktui ls --tree --depth=2 /   # 遞迴樹狀檢視

# 檔案操作
pikpaktui mv "/My Pack/file.txt" /Archive
pikpaktui cp "/My Pack/video.mp4" /Backup
pikpaktui rename "/My Pack/old.txt" new.txt
pikpaktui rm "/My Pack/file.txt"           # 移至回收桶
pikpaktui rm -rf "/My Pack/old-folder"    # 永久刪除

# 傳輸
pikpaktui download "/My Pack/video.mp4"
pikpaktui download -j 4 "/My Pack/Movies"  # 資料夾內最多 4 個檔案並行
pikpaktui upload ./notes.txt "/My Pack"

# 離線下載
pikpaktui offline "magnet:?xt=urn:btih:..."
pikpaktui offline --to "/Downloads" "https://example.com/file.zip"
```

:::callout[Dry run 預覽]{kind="info"}
多數檔案與傳輸指令支援 `-n` / `--dry-run`；使用前請查看個別指令的參數說明。
:::

## 透過 CLI 登入

適合腳本或 CI 環境的非互動式登入：

```bash
pikpaktui login -u you@example.com -p yourpassword

# 也可透過環境變數：
PIKPAK_USER=you@example.com PIKPAK_PASS=yourpassword pikpaktui login
```

## 環境變數

| 變數 | 說明 |
|------|------|
| `PIKPAK_USER` | 帳號電子郵件（`login` 指令使用） |
| `PIKPAK_PASS` | 帳號密碼（`login` 指令使用） |
| `PIKPAK_DRIVE_BASE_URL` | 覆寫 PikPak Drive API 位址 |
| `PIKPAK_AUTH_BASE_URL` | 覆寫 PikPak 驗證 API 位址 |
| `PIKPAK_CLIENT_ID` | 覆寫 OAuth Client ID |
| `PIKPAK_CLIENT_SECRET` | 覆寫 OAuth Client Secret |
| `PIKPAK_CAPTCHA_TOKEN` | 登入遭遇驗證碼時提供 token |

## 下一步

- [TUI 指南](/zh-Hant/guide/tui) — 所有檢視的完整快捷鍵參考
- [設定](/zh-Hant/guide/configuration) — 自訂配色、字型、播放器等
- [CLI 指令參考](/zh-Hant/cli/commands) — 全部 28 條指令詳解
- [Shell 補全](/zh-Hant/guide/shell-completions) — 在 zsh 中 Tab 補全雲端路徑
