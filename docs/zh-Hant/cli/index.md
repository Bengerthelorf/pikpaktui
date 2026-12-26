---
title: CLI 概覽
section: cli
order: 1
locale: zh-Hant
---


pikpaktui 提供 CLI 子指令，適合腳本與自動化。雲端操作需要有效工作階段，可使用 `pikpaktui login` 或 TUI 登入。`hash` 完全離線執行；說明、補全與自動更新無需 PikPak 工作階段。

`pikpaktui -h` 顯示精簡指令清單，`pikpaktui --help` 顯示各指令的用途。
`pikpaktui help ls` 和 `pikpaktui ls --help` 均可離線檢視範例。
重新導向檔案清單時會自動去掉顏色和圖示。在終端機中可用 `NO_COLOR=1` 關閉顏色。
`ls -1` 每行輸出一個檔名。若需保留檔名中的控制字元，請用 `ls -J`。

## 指令分組

### 檔案管理

| 指令 | 說明 |
|------|------|
| [`ls`](/zh-Hant/cli/commands#ls) | 列出檔案與資料夾 |
| [`search`](/zh-Hant/cli/commands#search) | 依目錄、類型及大小搜尋檔名 |
| [`stats`](/zh-Hant/cli/commands#stats) | 查詢單一資料夾的遞迴統計 |
| [`mv`](/zh-Hant/cli/commands#mv) | 移動檔案或資料夾 |
| [`cp`](/zh-Hant/cli/commands#cp) | 複製檔案或資料夾 |
| [`rename`](/zh-Hant/cli/commands#rename) | 重新命名檔案或資料夾 |
| [`rm`](/zh-Hant/cli/commands#rm) | 刪除至回收桶（`-f` 永久刪除） |
| [`mkdir`](/zh-Hant/cli/commands#mkdir) | 建立資料夾 |
| [`info`](/zh-Hant/cli/commands#info) | 檢視檔案/資料夾詳細元資料 |
| [`link`](/zh-Hant/cli/commands#link) | 取得直連網址 |
| [`cat`](/zh-Hant/cli/commands#cat) | 預覽文字檔案內容 |

### 播放

| 指令 | 說明 |
|------|------|
| [`play`](/zh-Hant/cli/commands#play) | 以外部播放器線上播放影片 |

### 傳輸

| 指令 | 說明 |
|------|------|
| [`download`](/zh-Hant/cli/commands#download) | 下載檔案或資料夾 |
| [`archive`](/zh-Hant/cli/commands#archive) | 瀏覽壓縮檔並在雲端解壓縮 |
| [`upload`](/zh-Hant/cli/commands#upload) | 上傳檔案至 PikPak |
| [`share`](/zh-Hant/cli/commands#share) | 建立、瀏覽、列出、儲存或刪除分享連結 |

### 離線下載

| 指令 | 說明 |
|------|------|
| [`offline`](/zh-Hant/cli/commands#offline) | 提交 URL 或磁力連結進行雲端下載 |
| [`tasks`](/zh-Hant/cli/commands#tasks) | 管理離線下載任務 |

### 回收桶

| 指令 | 說明 |
|------|------|
| [`trash`](/zh-Hant/cli/commands#trash) | 列出回收桶中的檔案 |
| [`untrash`](/zh-Hant/cli/commands#untrash) | 依檔案名稱從回收桶復原檔案 |
| [`empty`](/zh-Hant/cli/commands#empty) | 永久刪除指定或全部回收桶項目 |

### 加星號與活動記錄

| 指令 | 說明 |
|------|------|
| [`star`](/zh-Hant/cli/commands#star) | 加星號 |
| [`unstar`](/zh-Hant/cli/commands#unstar) | 取消加星號 |
| [`starred`](/zh-Hant/cli/commands#starred) | 列出已加星號的檔案 |
| [`events`](/zh-Hant/cli/commands#events) | 最近檔案操作記錄 |

### 驗證

| 指令 | 說明 |
|------|------|
| [`login`](/zh-Hant/cli/commands#login) | 登入並儲存憑證 |

### 帳戶

| 指令 | 說明 |
|------|------|
| [`quota`](/zh-Hant/cli/commands#quota) | 儲存空間與頻寬配額 |
| [`vip`](/zh-Hant/cli/commands#vip) | VIP 狀態與帳戶資訊 |
| [`whoami`](/zh-Hant/cli/commands#whoami) | 顯示目前登入帳戶身分 |

### 工具程式

| 指令 | 說明 |
|------|------|
| [`hash`](/zh-Hant/cli/commands#hash) | 離線計算本機檔案的 PikPak GCID |
| [`update`](/zh-Hant/cli/commands#update) | 檢查更新並自動更新二進位檔案 |
| [`completions`](/zh-Hant/cli/commands#completions) | 產生 Shell 補全腳本 |

## 常用參數

### JSON 輸出

大多數清單類指令支援 `-J` / `--json`，輸出機器可讀格式，便於管道傳給 `jq`：

```bash
pikpaktui ls /Movies --json | jq '.[] | select(.size > 1073741824)'
pikpaktui info "/My Pack/video.mp4" --json
pikpaktui quota --json
```

### Dry run 預覽

參數說明中列出 `-n` / `--dry-run` 的指令會解析路徑並顯示操作計畫，不做實際變更：

```bash
pikpaktui rm -n "/My Pack/file.txt"
pikpaktui mv -n "/My Pack/a.txt" /Archive
pikpaktui download -n "/My Pack/folder"
pikpaktui upload -n ./file.txt "/My Pack"
```

### 批次模式（`-t`）

`mv`、`cp`、`download`、`upload` 支援 `-t <目標>` 對多個檔案批次操作：

```bash
pikpaktui mv -t /Archive /a.txt /b.txt /c.txt
pikpaktui download -t ./local/ /a.mp4 /b.mp4
pikpaktui upload -t "/My Pack" ./a.txt ./b.txt
```
