---
title: 指令參考
section: cli
order: 2
locale: zh-Hant
---


雲端查詢需要有效工作階段，請先執行 `pikpaktui`（TUI）登入，或使用 [`login`](#login)。

---

## ls

列出 PikPak 網盤中的檔案與資料夾。

```
pikpaktui ls [選項] [路徑]
```

| 參數 | 說明 |
|------|------|
| `-1`, `--one-per-line` | 每行顯示一個完整檔名。無法與 `-l`、`-J` 或樹狀輸出合用。 |
| `-l`, `--long` | 長格式——顯示 ID、大小、日期與檔案名稱 |
| `-J`, `--json` | 輸出 JSON 陣列 |
| `-s`, `--sort <欄位>` | 按欄位排序：`name`、`size`、`created`、`modified`、`content-modified`、`type`、`extension`、`none` |
| `--folder-stats` | 長格式和 JSON 輸出包含資料夾遞迴大小與內容修改時間。 |
| `--no-folder-stats` | 本次關閉統計，覆寫 `config.toml` 中的 `cli_folder_stats = true`。與 `--sort=content-modified` 衝突。 |
| `-r`, `--reverse` | 反向排序 |
| `--tree` | 遞迴樹狀檢視 |
| `--depth=N` | 限制樹深度為 N 層 |

在終端機中，一般清單會依可用寬度排版。重新導向時每行一個完整名稱，控制字元會被取代。若要保留原始名稱請用 `-J`。`--depth` 接受正整數並啟用 `--tree`，樹狀輸出不支援 `-J`。

`--folder-stats --sort=size` 按資料夾遞迴大小排序。使用 `--sort=content-modified` 會自動啟用統計，按資料夾內最新檔案的修改時間排序。一般檔案使用自身的大小和修改時間。`modified` 按項目自身的修改時間排序。啟用統計後，`-l` 顯示遞迴大小與內容時間（`--sort=modified` 顯示自身時間），`-J` 會在資料夾項目中加入 `folder_stats` 物件。

**範例：**

```bash
pikpaktui ls                                # 列出根目錄
pikpaktui ls "/My Pack"                    # 列出指定資料夾
pikpaktui ls -l /Movies                    # 長格式
pikpaktui ls --sort=size -r /              # 按大小倒序
pikpaktui ls --tree --depth=2 "/My Pack"   # 樹狀，最多 2 層
pikpaktui ls -l --folder-stats --sort=size /Movies
pikpaktui ls --sort=content-modified -J /Movies
pikpaktui ls /Movies --json | jq '.[] | select(.size > 1073741824)'
```

---

## search

依名稱搜尋帳戶內的檔案和資料夾，忽略大小寫。用 `--in` 限制搜尋範圍，用 `--type file|folder` 限制類型。大小上下限均包含邊界，以位元組計；資料夾大小包含所有子項目。結果含穩定 ID 和完整路徑，預設最多 100 筆。 使用 `--cached` 可離線搜尋最近一次完整同步的索引。

```sh
pikpaktui search 模型 --in /Research --type file --min-size 1024 --limit 50 -J
```

## stats

按路徑或 PikPak 資料夾 ID 查詢單一資料夾，省略目標時查詢根目錄。預設先同步帳戶索引，首次完整掃描，後續使用增量更新。帳戶或服務無法提供索引時，預設查詢改用一般遞迴清單。

`--cached` 離線讀取上次提交的本機統計，只接受資料夾 ID 或根目錄。找不到時指令會以錯誤結束。`--refresh` 先完整重建帳戶索引，再傳回指定資料夾的結果。

`-J` 傳回十進位無號位元組數字串 `total_size_bytes`、RFC 3339 時間字串或 `null` 的 `latest_modified_time`，以及布林值 `is_empty`。空資料夾為 0 位元組、無時間且 `is_empty=true`。僅含零位元組檔案的資料夾為 `is_empty=false`。

```bash
pikpaktui stats /Movies
pikpaktui stats --cached --folder-id ID -J
pikpaktui stats --refresh --json /
```

---

## mv

將檔案或資料夾移動至目標資料夾。

```
pikpaktui mv [選項] <來源路徑> <目標路徑>
pikpaktui mv [選項] -t <目標> <來源路徑...>
```

| 參數 | 說明 |
|------|------|
| `-t <目標>` | 批次模式——將多個來源移入目標資料夾 |
| `-n`, `--dry-run` | 預覽，不執行 |

**範例：**

```bash
pikpaktui mv "/My Pack/file.txt" /Archive
pikpaktui mv -t /Archive /a.txt /b.txt /c.txt
pikpaktui mv -n "/My Pack/a.txt" /Archive
```

---

## cp

將檔案或資料夾複製至目標資料夾。

```
pikpaktui cp [選項] <來源路徑> <目標路徑>
pikpaktui cp [選項] -t <目標> <來源路徑...>
```

| 參數 | 說明 |
|------|------|
| `-t <目標>` | 批次模式 |
| `-n`, `--dry-run` | 預覽，不執行 |

**範例：**

```bash
pikpaktui cp "/My Pack/file.txt" /Backup
pikpaktui cp -t /Backup /a.txt /b.txt
```

---

## rename

原地重新命名檔案或資料夾（保持在目前目錄）。

```
pikpaktui rename [選項] <路徑> <新檔案名稱>
```

| 參數 | 說明 |
|------|------|
| `-n`, `--dry-run` | 預覽，不執行 |

**範例：**

```bash
pikpaktui rename "/My Pack/old.txt" new.txt
pikpaktui rename -n "/My Pack/old.txt" new.txt
```

---

## rm

刪除檔案或資料夾。預設移至回收桶，加 `-f` 則永久刪除。

```
pikpaktui rm [選項] <路徑...>
```

| 參數 | 說明 |
|------|------|
| `-r`, `--recursive` | 刪除資料夾時必須加此參數 |
| `-f`, `--force` | 永久刪除（略過回收桶） |
| `-rf`, `-fr` | 遞迴永久刪除資料夾 |
| `-n`, `--dry-run` | 預覽，不執行 |

**範例：**

```bash
pikpaktui rm "/My Pack/file.txt"             # 移至回收桶
pikpaktui rm /a.txt /b.txt /c.txt            # 批次刪除
pikpaktui rm -r "/My Pack/folder"            # 資料夾移至回收桶
pikpaktui rm -rf "/My Pack/old-folder"       # 永久刪除資料夾
pikpaktui rm -n -rf "/My Pack/folder"        # 預覽永久刪除
```

:::callout[warning]{kind="warn"}
`-f` 會永久刪除，無法復原。建議先以 dry-run 確認。
:::

---

## mkdir

建立資料夾或巢狀路徑。

```
pikpaktui mkdir [選項] <父路徑> <資料夾名稱>
pikpaktui mkdir [選項] -p <完整路徑>
```

| 參數 | 說明 |
|------|------|
| `-p` | 遞迴建立 `<完整路徑>` 中所有不存在的中間目錄 |
| `-n`, `--dry-run` | 預覽，不執行 |

**範例：**

```bash
pikpaktui mkdir "/My Pack" NewFolder           # 建立單一資料夾
pikpaktui mkdir -p "/My Pack/a/b/c"            # 遞迴建立巢狀路徑
pikpaktui mkdir -n "/My Pack" NewFolder        # 預覽
```

:::callout[tip]{kind="info"}
不帶 `-p` 時語法為 `<父路徑> <資料夾名稱>`（兩個參數）；帶 `-p` 時傳完整路徑一個參數。
:::

---

## info

顯示檔案或資料夾的詳細元資料，影片檔案還包含媒體軌道資訊。

```
pikpaktui info [選項] <路徑>
```

| 參數 | 說明 |
|------|------|
| `-J`, `--json` | JSON 輸出（含 hash、下載連結、媒體軌道） |

**範例：**

```bash
pikpaktui info "/My Pack/video.mp4"
pikpaktui info "/My Pack/video.mp4" --json
```

---

## link

顯示檔案的直連下載網址，可選附帶影片串流網址。

```
pikpaktui link [選項] <路徑>
```

| 參數 | 說明 |
|------|------|
| `-m`, `--media` | 同時顯示轉碼影片串流網址 |
| `-c`, `--copy` | 複製網址至剪貼簿 |
| `-J`, `--json` | JSON 輸出：`{name, url, size}` |

**範例：**

```bash
pikpaktui link "/My Pack/file.zip"
pikpaktui link "/My Pack/file.zip" --copy
pikpaktui link "/My Pack/video.mp4" -m
pikpaktui link -mc "/My Pack/video.mp4"
```

---

## cat

將文字檔案內容輸出至標準輸出。

```
pikpaktui cat <路徑>
```

**範例：**

```bash
pikpaktui cat "/My Pack/notes.txt"
```

---

## play

以外部播放器播放影片串流。不指定畫質則列出可用選項。

```
pikpaktui play <路徑> [畫質]
```

| 參數 | 說明 |
|------|------|
| `畫質` | 串流畫質：`720`、`1080`、`original`，或按編號選擇 |

**範例：**

```bash
pikpaktui play "/My Pack/video.mp4"            # 列出可用串流
pikpaktui play "/My Pack/video.mp4" 1080       # 播放 1080p
pikpaktui play "/My Pack/video.mp4" original   # 播放原始檔案
pikpaktui play "/My Pack/video.mp4" 2          # 按編號播放第 2 條串流
```

可在[播放器設定](/zh-Hant/configuration#播放器參數與包裝腳本)中設定 `player_args`，傳遞標題與包裝腳本所需的檔案資訊。

---

## download

下載檔案或遞迴下載整個資料夾至本機。

```
pikpaktui download [選項] <路徑>
pikpaktui download [選項] -t <本機目錄> <路徑...>
```

單檔下載會在互動式終端機顯示一行暫時進度。資料和寬度足夠時顯示速度與預估剩餘時間。JSON 與管線輸出不含動畫。路徑以 `-` 開頭時，請在路徑前加上 `--`。

| 參數 | 說明 |
|------|------|
| `-o`, `--output <檔案>` | 自訂輸出檔案名稱（僅單一檔案） |
| `-t <本機目錄>` | 批次模式——將多個檔案下載至指定目錄 |
| `-J`, `--json` | 輸出包含每個檔案的狀態、儲存位置、驗證結果與總失敗數的 JSON。有任何失敗時傳回非零結束碼。 |
| `--verify` | 依 GCID 驗證每個下載檔案，再寫入最終路徑。缺少 GCID 時另行提示。 |
| `-j`, `--jobs <n>` | 遞迴下載資料夾時的檔案並行數（1–16，預設 1） |
| `-n`, `--dry-run` | 預覽，不下載 |

**範例：**

```bash
pikpaktui download "/My Pack/file.txt"
pikpaktui download -o output.mp4 "/My Pack/video.mp4"
pikpaktui download "/My Pack/folder"                      # 遞迴下載
pikpaktui download -j 4 "/My Pack/folder"                # 資料夾內最多 4 個檔案並行
pikpaktui download -n "/My Pack/folder"
```

---

## archive

檢視雲端壓縮檔目錄，將所選項目或整個壓縮檔解壓縮到 PikPak 預設雲端位置，並查閱工作進度。

```bash
pikpaktui archive list /backup.zip
pikpaktui archive list /backup.zip --at photos
pikpaktui archive extract /backup.zip --at photos --member photos/image.jpg
pikpaktui archive extract /backup.zip --all
pikpaktui archive progress <task-id>
```

`--member` 使用 `list` 傳回的完整項目路徑，可多次指定。`--at` 指定要瀏覽或選取項目的壓縮檔內目錄。`--password-stdin` 從標準輸入讀取密碼。三個指令皆支援 `-J` 輸出 JSON。

## upload

上傳本機檔案至 PikPak，支援秒傳（相同 hash 已存在）與斷點續傳。

```
pikpaktui upload [選項] <本機路徑> [遠端路徑]
pikpaktui upload [選項] -t <遠端目錄> <本機檔案...>
```

進度列會區分雜湊計算、上傳準備和傳輸。批次上傳請用 `-t`。開始前會檢查所有輸入是否皆為一般檔案。名稱以 `-` 開頭時，請在名稱前加上 `--`。

| 參數 | 說明 |
|------|------|
| `[遠端路徑]` | 可選目標資料夾（單一檔案時的位置參數） |
| `-t <遠端目錄>` | 批次模式——上傳多個檔案至指定目錄 |
| `-n`, `--dry-run` | 預覽，不上傳 |

**範例：**

```bash
pikpaktui upload ./file.txt                        # 上傳至根目錄
pikpaktui upload ./file.txt "/My Pack"             # 上傳至指定資料夾
pikpaktui upload -t "/My Pack" ./a.txt ./b.txt     # 批次上傳
pikpaktui upload -n ./file.txt "/My Pack"          # 預覽
```

---

## share

建立、瀏覽、列出、儲存和刪除分享連結。

```
pikpaktui share [選項] <路徑...>      # 建立
pikpaktui share -b <URL> [路徑]       # 瀏覽分享
pikpaktui share -l                    # 列出我的分享
pikpaktui share -S <URL>              # 儲存他人分享至網盤
pikpaktui share -D <ID...>            # 刪除分享
```

**建立選項：**

| 參數 | 說明 |
|------|------|
| `-p`, `--password` | 自動產生存取密碼 |
| `-d`, `--days <n>` | 有效期（天）；`-1` 表示永久（預設） |
| `--separate` | 為每個路徑分別建立連結。JSON 陣列會列出各連結的來源路徑。 |
| `--view <版面>`、`--order <排序>` | 版面支援 list、grid、flow。排序支援 name、mod、size，後接 _asc 或 _desc。 |
| `-o <檔案>` | 將分享網址寫入檔案 |
| `-J`, `--json` | JSON 輸出：`{share_id, share_url, pass_code}` |

使用 `pikpaktui share --manage help` 查看編輯分享、短碼、分享狀態、追蹤和更新等操作。

```sh
pikpaktui share --separate -d 7 --view grid /A /B
pikpaktui share --manage updates SHARE_ID
pikpaktui share --manage save-update SHARE_ID 42 --file-id FILE_ID -t /Saved --dry-run
```

**儲存選項（與 `-S` 搭配）：**

| 參數 | 說明 |
|------|------|
| `-p <密碼>` | 加密分享的存取碼 |
| `-t <路徑>` | 儲存目標資料夾 |
| `-n`, `--dry-run` | 預覽，不儲存 |

**瀏覽選項（與 `-b` / `--browse` 搭配）：**

| 參數 | 說明 |
|------|------|
| `-p`, `--pass-code <密碼>` | 加密分享的存取碼 |
| `-J`, `--json` | JSON 輸出 |

**範例：**

```bash
pikpaktui share "/My Pack/file.txt"              # 建立一般分享
pikpaktui share -p "/My Pack/file.txt"           # 加密分享
pikpaktui share -d 7 -p /a.txt /b.txt            # 多檔案+加密+7天

pikpaktui share -l                               # 列出我的分享
pikpaktui share -b "https://mypikpak.com/s/XXXX"             # 瀏覽分享根目錄
pikpaktui share -b -p PO "https://mypikpak.com/s/XXXX" Movies # 瀏覽子目錄
pikpaktui share -D abc123                        # 刪除指定分享

pikpaktui share -S "https://mypikpak.com/s/XXXX"
pikpaktui share -S -p PO -t "/My Pack" "https://..."
pikpaktui share -S -n "https://mypikpak.com/s/XXXX"   # 預覽
```

**選擇分享內的檔案：**

`--parent-id <ID>` 指定瀏覽或轉存的來源目錄。`--file-id <ID>` 選擇該目錄下的直接子項用於轉存，可重複指定多個。透過瀏覽的 JSON 輸出取得 ID。缺少或不明確的 ID 會在轉存前報錯，重複 ID 只儲存一次。不指定 `--file-id` 時儲存來源目錄下的所有項目；不指定 `--parent-id` 時以連結指向的目錄為來源目錄。瀏覽時不能同時提供名稱路徑與 `--parent-id`。

```bash
pikpaktui share -b -J "https://mypikpak.com/s/XXXX"
pikpaktui share -b -J --parent-id FOLDER_ID "https://mypikpak.com/s/XXXX"
pikpaktui share -S --parent-id FOLDER_ID --file-id FILE_ID -n -J "https://mypikpak.com/s/XXXX"
pikpaktui share -S --parent-id FOLDER_ID --file-id FILE_ID -t /Downloads "https://mypikpak.com/s/XXXX"
```

轉存成功表示伺服器已完成轉存，且選取的檔案已放入 `--to` 指定目錄（預設網盤根目錄）。如果無法確認轉存完成或目標位置，命令會報錯並附上可用的任務或檔案 ID。重試前請先核對這些結果，因為檔案可能已經轉存。

支援直接貼上 PikPak 網頁版的目錄連結，用戶端會逐層核對目錄。執行 `share --preview --file-id FILE_ID -J <url>` 可查看檔案詳情、影片長度與可用畫質。`-n -J` 輸出含 `dry_run`、`would_save`、`to`、`files` 的 JSON 預覽，不執行儲存。遞迴遍歷及轉存、下載、刪除流程可透過腳本組合。


---

## offline

從標準輸入逐行讀取獨立連結。JSON 依去重後的連結回傳結果與錯誤，整批處理後若有失敗則回傳非零結束碼。

```sh
pikpaktui offline --stdin --preview -J < links.txt
pikpaktui offline --stdin --to /Downloads -J < links.txt
```

提交 URL 或磁力連結進行伺服器端（雲端）下載。

```
pikpaktui offline [選項] <URL>
```

| 參數 | 說明 |
|------|------|
| `--to`, `-t <路徑>` | PikPak 中的目標資料夾 |
| `--name <名稱>` | 覆寫任務/檔案名稱 |
| `-p`, `--preview` | 顯示 URL/磁力連結內容，不建立任務 |
| `-n`, `--dry-run` | 預覽，不建立任務 |

**範例：**

```bash
pikpaktui offline "magnet:?xt=urn:btih:abc123..."
pikpaktui offline --to "/Downloads" "https://example.com/file.zip"
pikpaktui offline --to "/Downloads" --name "myvideo.mp4" "https://..."
pikpaktui offline -p "magnet:?xt=..."              # 檢視內容
pikpaktui offline --dry-run "magnet:?xt=..."
```

---

## tasks

`pikpaktui tasks statuses <id> -J` — 逐頁列出伺服器回傳的子任務狀態。

管理離線下載任務。

```
pikpaktui tasks [子指令] [選項] [數量]
```

**子指令：**

| 子指令 | 說明 |
|--------|------|
| `list`、`ls` | 列出任務（不指定時的預設行為） |
| `show <ID>` | 取得並顯示單一任務的最新狀態 |
| `retry <ID>` | 重試失敗的任務 |
| `delete <ID...>`、`rm <ID...>` | 刪除任務 |

**選項：**

| 參數 | 說明 |
|------|------|
| `-J`, `--json` | JSON 輸出（用於 `list`） |
| `-n`, `--dry-run` | 預覽（用於 `delete`） |
| `<數字>` | 限制結果數量（預設 50） |

**範例：**

```bash
pikpaktui tasks
pikpaktui tasks list 10
pikpaktui tasks list --json
pikpaktui tasks show abc12345
pikpaktui tasks retry abc12345
pikpaktui tasks delete abc12345
pikpaktui tasks rm abc12345 def67890
```

---

## trash

列出回收桶中的檔案。

```
pikpaktui trash [選項] [數量]
```

| 參數 | 說明 |
|------|------|
| `-l`, `--long` | 長格式 |
| `-J`, `--json` | JSON 輸出 |
| `<數字>` | 最大結果數（預設 100） |

**範例：**

```bash
pikpaktui trash
pikpaktui trash 50
pikpaktui trash -l
pikpaktui trash --json
```

---

## untrash

依精確檔案名稱從回收桶復原檔案。

```
pikpaktui untrash [選項] <檔案名稱...>
```

| 參數 | 說明 |
|------|------|
| `-n`, `--dry-run` | 預覽，不復原 |

**範例：**

```bash
pikpaktui untrash "file.txt"
pikpaktui untrash "a.txt" "b.mp4"
pikpaktui untrash -n "file.txt"
```

---

## empty

永久刪除指定回收桶項目，或清空整個回收桶。

```
pikpaktui empty [-n] [-f] <檔案名稱...>
pikpaktui empty [-n] [-f] --all
```

| 參數 | 說明 |
|------|------|
| `--all`、`-r`、`--recursive`、`/` | 清空整個回收桶 |
| `-f`, `--force` | 清空全部項目時略過確認 |
| `-n`, `--dry-run` | 預覽，不刪除 |

---

## star / unstar / starred

```bash
pikpaktui star "/My Pack/video.mp4"            # 加星號
pikpaktui star "/My Pack/a.txt" "/My Pack/b.txt"
pikpaktui unstar "/My Pack/video.mp4"          # 取消加星號

pikpaktui starred                              # 列出全部（最多 100 筆）
pikpaktui starred 50                           # 最多 50 筆
pikpaktui starred -l                           # 長格式
pikpaktui starred --json                       # JSON 輸出
```

---

## events

執行 `pikpaktui events --play -J 50` 可讀取最多 50 筆 PikPak 雲端播放紀錄（`TYPE_PLAY`），並以 JSON 輸出。在 TUI 按大寫 `P` 可開啟 **Recently watched**（最近觀看）。

列出最近的檔案操作記錄。

```
pikpaktui events [選項] [數量]
```

| 參數 | 說明 |
|------|------|
| `-J`, `--json` | JSON 輸出 |
| `--play` | 只列出播放紀錄（`TYPE_PLAY`） |
| `<數字>` | 最大結果數（預設 20） |

**範例：**

```bash
pikpaktui events
pikpaktui events 50
pikpaktui events --json
```

### 雲端續播與進度回報

| 指令 | 成功時的標準輸出 |
|------|------------------|
| `pikpaktui events owner` | 目前登入帳號的播放擁有者 ID，以純文字輸出。 |
| `pikpaktui events progress FILE_ID --owner OWNER` | 含有 `position_ms` 和 `duration_ms` 的 JSON 播放紀錄。找不到該檔案的播放紀錄時傳回 `null`。 |
| `pikpaktui events report FILE_ID POSITION_MS DURATION_MS --owner OWNER` | PikPak 接受請求後輸出 `true`。 |

開始播放時，保存當時的擁有者 ID（`OWNER`）和雲端檔案 ID（`FILE_ID`）。查詢與後續回報都使用這一對 ID。切換帳號後，捨棄舊播放工作階段尚未送出的回報。續播時先查詢進度，有 `position_ms` 時讓播放器跳到該位置。

使用外部播放器時，需要設定掛鉤來讀取實際播放位置與總長度。CLI 和 TUI 會透過 `PIKPAKTUI_PLAY_OWNER` 傳入取得播放連結時的帳號，並透過 `PIKPAKTUI_PLAY_ID` 傳入雲端檔案 ID。掛鉤應保留這一對值。工作階段缺少穩定帳號 ID 時，擁有者變數不會設定，此時應略過回報。包裝腳本也能讀取 `PIKPAKTUI_PLAY_NAME` 和 `PIKPAKTUI_PLAY_PATH`。`player_args` 支援 `{id}`、`{name}` 和 `{path}` 三個預留位置。

從播放器取得位置與總長度，換算為整數毫秒。兩個值皆已知且至少為 1000 毫秒時，掛鉤可執行下列指令。

```sh
if [ -n "${PIKPAKTUI_PLAY_OWNER:-}" ]; then
    pikpaktui events report "$PIKPAKTUI_PLAY_ID" "$position_ms" "$duration_ms" --owner "$PIKPAKTUI_PLAY_OWNER"
fi
```

同一帳號、同一檔案的請求應依序送出。回報成功後至少等候 6.5 秒，期間只保留最新的播放位置，包括往回拖曳後的位置。在伺服器的冷卻期間，即使請求成功，雲端仍可能保留上一次的進度。

---

## login

登入 PikPak 並將憑證儲存至 `~/.config/pikpaktui/login.toml`。

```
pikpaktui login [選項]
```

| 參數 | 說明 |
|------|------|
| `-u`, `--user <電子郵件>` | PikPak 帳號電子郵件 |
| `-p`, `--password <密碼>` | PikPak 帳號密碼 |

環境變數（優先順序低於指令行參數）：

| 變數 | 說明 |
|------|------|
| `PIKPAK_USER` | 帳號電子郵件 |
| `PIKPAK_PASS` | 帳號密碼 |

**範例：**

```bash
pikpaktui login
pikpaktui login -u user@example.com -p mypassword
PIKPAK_USER=user@example.com PIKPAK_PASS=pass pikpaktui login
```

---

## quota

顯示儲存空間與頻寬配額。

```
pikpaktui quota [選項]
```

| 參數 | 說明 |
|------|------|
| `-J`, `--json` | JSON 輸出 |

**範例：**

```bash
pikpaktui quota
pikpaktui quota --json
```

---

## vip

顯示 VIP 會員狀態、邀請碼與傳輸配額。

```
pikpaktui vip
```

---

## whoami

顯示目前工作階段對應的帳戶身分。

```
pikpaktui whoami [-J|--json]
```

---

## hash

計算一個本機一般檔案的 PikPak GCID。此指令完全離線執行，無需登入，不讀取帳號設定，也不檢查更新。

```bash
pikpaktui hash ./movie.mkv
pikpaktui hash -J "./local file.bin"
pikpaktui hash -- -local-file
```

預設輸出大寫 GCID 與換行。`-J` / `--json` 輸出 `{path, algorithm, hash}`，其中 `algorithm` 為 `pikpak-gcid`。`--` 結束選項解析。目錄與非一般檔案會被拒絕。

可與 `pikpaktui info -J <路徑>` 回傳的原始雲端檔案 `hash` 比較。GCID 並非普通的整檔 SHA-1；轉碼串流可能與原始檔案不同。

---

## update

檢查更新並從 GitHub Releases 自動更新二進位檔案。

```bash
pikpaktui update
```

下載適合當前平台的最新版本並就地替換當前二進位檔案。

---

## completions

產生 Bash、Zsh、Fish 與 PowerShell 的 Shell 補全腳本。

```
pikpaktui completions <shell>
```

**範例：**

```bash
pikpaktui completions zsh
pikpaktui completions zsh > ~/.zfunc/_pikpaktui
eval "$(pikpaktui completions zsh)"
pikpaktui completions bash > ~/.local/share/bash-completion/completions/pikpaktui
pikpaktui completions fish > ~/.config/fish/completions/pikpaktui.fish
pikpaktui completions powershell | Out-String | Invoke-Expression
```

詳見 [Shell 補全](/zh-Hant/guide/shell-completions)。
