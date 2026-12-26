---
title: 命令参考
section: cli
order: 2
locale: zh
---


云端查询需要有效会话，请先运行 `pikpaktui`（TUI）登录，或使用 [`login`](#login)。

---

## ls

列出 PikPak 网盘中的文件和文件夹。

```
pikpaktui ls [选项] [路径]
```

| 参数 | 说明 |
|------|------|
| `-1`, `--one-per-line` | 每行显示一个完整文件名。不能与 `-l`、`-J` 或树状输出合用。 |
| `-l`, `--long` | 长格式——显示 ID、大小、日期和文件名 |
| `-J`, `--json` | 输出 JSON 数组 |
| `-s`, `--sort <字段>` | 按字段排序：`name`、`size`、`created`、`modified`、`content-modified`、`type`、`extension`、`none` |
| `--folder-stats` | 长格式和 JSON 输出包含目录递归大小与内容修改时间。 |
| `--no-folder-stats` | 本次关闭统计，覆盖 `config.toml` 中的 `cli_folder_stats = true`。与 `--sort=content-modified` 冲突。 |
| `-r`, `--reverse` | 反向排序 |
| `--tree` | 递归树状视图 |
| `--depth=N` | 限制树深度为 N 层 |

在终端中，普通列表会按可用宽度排版。重定向时每行一个完整名称，控制字符会被替换。要保留原始名称请用 `-J`。`--depth` 接受正整数并启用 `--tree`，树状输出不支持 `-J`。

`--folder-stats --sort=size` 按目录递归大小排序。使用 `--sort=content-modified` 会自动启用统计，按目录内最新文件的修改时间排序。普通文件使用自身的大小和修改时间。`modified` 按条目自身的修改时间排序。启用统计后，`-l` 显示递归大小及内容时间（`--sort=modified` 显示自身时间），`-J` 在目录条目中添加 `folder_stats` 对象。

**示例：**

```bash
pikpaktui ls                                # 列出根目录
pikpaktui ls "/My Pack"                    # 列出指定文件夹
pikpaktui ls -l /Movies                    # 长格式
pikpaktui ls --sort=size -r /              # 按大小倒序
pikpaktui ls --tree --depth=2 "/My Pack"   # 树状，最多 2 层
pikpaktui ls -l --folder-stats --sort=size /Movies
pikpaktui ls --sort=content-modified -J /Movies
pikpaktui ls /Movies --json | jq '.[] | select(.size > 1073741824)'
```

---

## search

按名称搜索账号内的文件和目录，忽略大小写。用 `--in` 限制到指定目录之下，用 `--type file|folder` 限制类型。大小上下限均包含边界，以字节计；目录大小包含全部后代。结果包含稳定的 ID 和完整路径，默认最多 100 条。 使用 `--cached` 可离线搜索最近一次完整同步的索引。

```sh
pikpaktui search 模型 --in /Research --type file --min-size 1024 --limit 50 -J
```

## stats

按路径或 PikPak 文件夹 ID 查询单个目录，省略目标时查询根目录。默认先同步账户索引，首次完整扫描，后续使用增量更新。账户或服务无法提供索引时，默认查询改用普通递归列表。

`--cached` 离线读取上次提交的本地统计，只接受文件夹 ID 或根目录。未命中时命令以错误退出。`--refresh` 先完整重建账户索引，再返回指定目录的结果。

`-J` 返回十进制无符号字节数字符串 `total_size_bytes`、RFC 3339 时间字符串或 `null` 的 `latest_modified_time`，以及布尔值 `is_empty`。空目录为 0 字节、无时间且 `is_empty=true`。仅含零字节文件的目录为 `is_empty=false`。

```bash
pikpaktui stats /Movies
pikpaktui stats --cached --folder-id ID -J
pikpaktui stats --refresh --json /
```

---

## mv

将文件或文件夹移动到目标文件夹。

```
pikpaktui mv [选项] <源路径> <目标路径>
pikpaktui mv [选项] -t <目标> <源路径...>
```

| 参数 | 说明 |
|------|------|
| `-t <目标>` | 批量模式——将多个源文件移入目标文件夹 |
| `-n`, `--dry-run` | 预览，不执行 |

**示例：**

```bash
pikpaktui mv "/My Pack/file.txt" /Archive
pikpaktui mv -t /Archive /a.txt /b.txt /c.txt   # 批量
pikpaktui mv -n "/My Pack/a.txt" /Archive        # 预览
```

---

## cp

将文件或文件夹复制到目标文件夹。

```
pikpaktui cp [选项] <源路径> <目标路径>
pikpaktui cp [选项] -t <目标> <源路径...>
```

| 参数 | 说明 |
|------|------|
| `-t <目标>` | 批量模式 |
| `-n`, `--dry-run` | 预览，不执行 |

**示例：**

```bash
pikpaktui cp "/My Pack/file.txt" /Backup
pikpaktui cp -t /Backup /a.txt /b.txt
pikpaktui cp -n -t /Backup /a.txt /b.txt
```

---

## rename

原地重命名文件或文件夹（保持在当前目录）。

```
pikpaktui rename [选项] <路径> <新文件名>
```

| 参数 | 说明 |
|------|------|
| `-n`, `--dry-run` | 预览，不执行 |

**示例：**

```bash
pikpaktui rename "/My Pack/old.txt" new.txt
pikpaktui rename -n "/My Pack/old.txt" new.txt
```

---

## rm

删除文件或文件夹。默认移入回收站，加 `-f` 则永久删除。

```
pikpaktui rm [选项] <路径...>
```

| 参数 | 说明 |
|------|------|
| `-r`, `--recursive` | 删除文件夹时必须加此参数 |
| `-f`, `--force` | 永久删除（跳过回收站） |
| `-rf`, `-fr` | 递归永久删除文件夹 |
| `-n`, `--dry-run` | 预览，不执行 |

**示例：**

```bash
pikpaktui rm "/My Pack/file.txt"             # 移入回收站
pikpaktui rm /a.txt /b.txt /c.txt            # 批量删除
pikpaktui rm -r "/My Pack/folder"            # 文件夹移入回收站
pikpaktui rm -rf "/My Pack/old-folder"       # 永久删除文件夹
pikpaktui rm -n -rf "/My Pack/folder"        # 预览永久删除
```

:::callout[warning]{kind="warn"}
`-f` 会永久删除，无法恢复。建议先用 dry-run 确认。
:::

---

## mkdir

创建文件夹或嵌套路径。

```
pikpaktui mkdir [选项] <父路径> <文件夹名>
pikpaktui mkdir [选项] -p <完整路径>
```

| 参数 | 说明 |
|------|------|
| `-p` | 递归创建 `<完整路径>` 中所有不存在的中间目录 |
| `-n`, `--dry-run` | 预览，不执行 |

**示例：**

```bash
pikpaktui mkdir "/My Pack" NewFolder           # 创建单个文件夹
pikpaktui mkdir -p "/My Pack/a/b/c"            # 递归创建嵌套路径
pikpaktui mkdir -n "/My Pack" NewFolder        # 预览
pikpaktui mkdir -n -p "/My Pack/a/b/c"         # 预览嵌套创建
```

:::callout[tip]{kind="info"}
不带 `-p` 时语法为 `<父路径> <文件夹名>`（两个参数）；带 `-p` 时传完整路径一个参数。
:::

---

## info

显示文件或文件夹的详细元数据，视频文件还会包含媒体轨道信息。

```
pikpaktui info [选项] <路径>
```

| 参数 | 说明 |
|------|------|
| `-J`, `--json` | JSON 输出（含 hash、下载链接、媒体轨道） |

**示例：**

```bash
pikpaktui info "/My Pack/video.mp4"
pikpaktui info "/My Pack/video.mp4" --json
```

---

## link

打印文件的直链下载地址，可选附带视频流地址。

```
pikpaktui link [选项] <路径>
```

| 参数 | 说明 |
|------|------|
| `-m`, `--media` | 同时显示转码视频流地址 |
| `-c`, `--copy` | 复制 URL 到剪贴板 |
| `-J`, `--json` | JSON 输出：`{name, url, size}` |

**示例：**

```bash
pikpaktui link "/My Pack/file.zip"
pikpaktui link "/My Pack/file.zip" --copy
pikpaktui link "/My Pack/video.mp4" -m
pikpaktui link -mc "/My Pack/video.mp4"    # 媒体 + 复制
```

---

## cat

将文本文件内容输出到标准输出，适合预览存在 PikPak 上的小型文本或配置文件。

```
pikpaktui cat <路径>
```

**示例：**

```bash
pikpaktui cat "/My Pack/notes.txt"
```

---

## play

用外部播放器播放视频流。不指定画质则列出可用选项。

```
pikpaktui play <路径> [画质]
```

| 参数 | 说明 |
|------|------|
| `画质` | 流画质：`720`、`1080`、`original`，或按编号选择 |

**示例：**

```bash
pikpaktui play "/My Pack/video.mp4"            # 列出可用流
pikpaktui play "/My Pack/video.mp4" 1080       # 播放 1080p
pikpaktui play "/My Pack/video.mp4" original   # 播放原始文件
pikpaktui play "/My Pack/video.mp4" 2          # 按编号播放第 2 条流
```

:::callout[播放器配置]{kind="info"}
在 `config.toml` 中设置 `player = "mpv"`，或在 TUI 设置面板中配置。支持任意命令行视频播放器：`mpv`、`vlc`、`iina`、`celluloid` 等。
:::

可在[播放器配置](/zh/configuration#播放器参数与包装脚本)中设置 `player_args`，传递标题及包装脚本所需的文件信息。

---

## download

下载文件或递归下载整个文件夹到本地。

```
pikpaktui download [选项] <路径>
pikpaktui download [选项] -t <本地目录> <路径...>
```

单文件下载在交互终端显示一行临时进度。数据和宽度足够时显示速度与预计剩余时间。JSON 和管道输出不含动画。路径以 `-` 开头时，在路径前加 `--`。

| 参数 | 说明 |
|------|------|
| `-o`, `--output <文件>` | 自定义输出文件名（仅单文件） |
| `-t <本地目录>` | 批量模式——将多个文件下载到指定目录 |
| `-J`, `--json` | 输出包含每个文件的状态、保存位置、校验结果和总失败数的 JSON。存在失败时返回非零退出码。 |
| `--verify` | 按 GCID 校验每个下载文件，再写入最终路径。缺少 GCID 时单独提示。 |
| `-j`, `--jobs <n>` | 递归下载文件夹时的文件并发数（1–16，默认 1） |
| `-n`, `--dry-run` | 预览，不下载 |

**示例：**

```bash
pikpaktui download "/My Pack/file.txt"                  # 下载到当前目录
pikpaktui download "/My Pack/file.txt" /tmp/file.txt    # 下载到指定路径
pikpaktui download -o output.mp4 "/My Pack/video.mp4"   # 自定义文件名
pikpaktui download "/My Pack/folder"                    # 递归下载文件夹
pikpaktui download -j 4 "/My Pack/folder"              # 文件夹内最多 4 个文件并发
pikpaktui download -n "/My Pack/folder"                 # 预览
```

---

## archive

查看云端压缩包目录、把所选条目或整个压缩包解压到 PikPak 默认云端位置，并查询任务进度。

```bash
pikpaktui archive list /backup.zip
pikpaktui archive list /backup.zip --at photos
pikpaktui archive extract /backup.zip --at photos --member photos/image.jpg
pikpaktui archive extract /backup.zip --all
pikpaktui archive progress <task-id>
```

`--member` 使用 `list` 返回的完整条目路径，可多次指定。`--at` 指定要浏览或选取条目的包内目录。`--password-stdin` 从标准输入读取密码。三个命令均支持 `-J` 输出 JSON。

## upload

上传本地文件到 PikPak，支持秒传（已存在相同 hash）和断点续传。

```
pikpaktui upload [选项] <本地路径> [远程路径]
pikpaktui upload [选项] -t <远程目录> <本地文件...>
```

进度行区分哈希计算、上传准备和传输。批量上传请用 `-t`。开始前会检查所有输入是否均为常规文件。名称以 `-` 开头时，在名称前加 `--`。

| 参数 | 说明 |
|------|------|
| `[远程路径]` | 可选目标文件夹（单文件时位置参数） |
| `-t <远程目录>` | 批量模式——上传多个文件到指定目录 |
| `-n`, `--dry-run` | 预览，不上传 |

**示例：**

```bash
pikpaktui upload ./file.txt                        # 上传到根目录
pikpaktui upload ./file.txt "/My Pack"             # 上传到指定文件夹
pikpaktui upload -t "/My Pack" ./a.txt ./b.txt     # 批量上传
pikpaktui upload -n ./file.txt "/My Pack"          # 预览
```

:::callout[秒传]{kind="info"}
如果 PikPak 服务器上已存在相同 hash 的文件，上传瞬间完成，不传输任何数据。
:::

---

## share

创建、浏览、列出、保存和删除分享链接。

```
pikpaktui share [选项] <路径...>      # 创建
pikpaktui share -b <URL> [路径]       # 浏览分享
pikpaktui share -l                    # 列出我的分享
pikpaktui share -S <URL>              # 保存他人分享到网盘
pikpaktui share -D <ID...>            # 删除分享
```

**创建选项：**

| 参数 | 说明 |
|------|------|
| `-p`, `--password` | 自动生成访问密码 |
| `-d`, `--days <n>` | 有效期（天）；`-1` 表示永久（默认） |
| `--separate` | 为每个路径分别生成链接。JSON 数组中包含每条链接的原路径。 |
| `--view <布局>`、`--order <排序>` | 布局支持 list、grid、flow。排序支持 name、mod、size，后接 _asc 或 _desc。 |
| `-o <文件>` | 将分享 URL 写入文件 |
| `-J`, `--json` | JSON 输出：`{share_id, share_url, pass_code}` |

使用 `pikpaktui share --manage help` 查看分享编辑、短码、分享状态、关注和更新等操作。

```sh
pikpaktui share --separate -d 7 --view grid /A /B
pikpaktui share --manage updates SHARE_ID
pikpaktui share --manage save-update SHARE_ID 42 --file-id FILE_ID -t /Saved --dry-run
```

**保存选项（与 `-S` 配合）：**

| 参数 | 说明 |
|------|------|
| `-p <密码>` | 加密分享的访问码 |
| `-t <路径>` | 保存目标文件夹 |
| `-n`, `--dry-run` | 预览，不保存 |

**浏览选项（与 `-b` / `--browse` 配合）：**

| 参数 | 说明 |
|------|------|
| `-p`, `--pass-code <密码>` | 加密分享的访问码 |
| `-J`, `--json` | JSON 输出 |

**示例：**

```bash
pikpaktui share "/My Pack/file.txt"              # 创建普通分享
pikpaktui share -p "/My Pack/file.txt"           # 加密分享
pikpaktui share -d 7 "/My Pack/file.txt"         # 7 天有效期
pikpaktui share -p -d 7 /a.txt /b.txt            # 多文件+加密+7天

pikpaktui share -l                               # 列出我的分享
pikpaktui share -l -J                            # JSON 格式

pikpaktui share -b "https://mypikpak.com/s/XXXX"             # 浏览分享根目录
pikpaktui share -b -p PO "https://mypikpak.com/s/XXXX" Movies # 浏览子目录

pikpaktui share -D abc123                        # 删除指定分享
pikpaktui share -D abc123 def456                 # 删除多个

pikpaktui share -S "https://mypikpak.com/s/XXXX"              # 保存到根目录
pikpaktui share -S -p PO -t "/My Pack" "https://..."          # 含密码+指定目标
pikpaktui share -S -n "https://mypikpak.com/s/XXXX"           # 预览
```

**选择分享内的文件：**

`--parent-id <ID>` 指定浏览或转存的源目录。`--file-id <ID>` 选择该目录下的直接子项用于转存，可重复指定多个。通过浏览的 JSON 输出获取 ID。缺失或不明确的 ID 会在转存前报错，重复 ID 只保存一次。不指定 `--file-id` 时保存源目录下的所有条目；不指定 `--parent-id` 时以链接指向的目录为源目录。浏览时不能同时提供名称路径和 `--parent-id`。

```bash
pikpaktui share -b -J "https://mypikpak.com/s/XXXX"
pikpaktui share -b -J --parent-id FOLDER_ID "https://mypikpak.com/s/XXXX"
pikpaktui share -S --parent-id FOLDER_ID --file-id FILE_ID -n -J "https://mypikpak.com/s/XXXX"
pikpaktui share -S --parent-id FOLDER_ID --file-id FILE_ID -t /Downloads "https://mypikpak.com/s/XXXX"
```

转存成功表示服务端已完成转存，且选中文件已放入 `--to` 指定目录（默认网盘根目录）。如果无法确认转存完成或目标位置，命令会报错并附上可用的任务或文件 ID。重试前请先核对这些结果，因为文件可能已经转存。

支持直接粘贴 PikPak 网页版的目录链接，客户端会逐级核对目录。运行 `share --preview --file-id FILE_ID -J <url>` 可查看文件详情、视频时长和可用清晰度。`-n -J` 输出含 `dry_run`、`would_save`、`to`、`files` 的 JSON 预览，不执行保存。递归遍历及转存、下载、删除流程可通过脚本组合。


---

## offline

从标准输入逐行读取独立链接。JSON 按去重后的链接返回结果和错误，整批处理完后若有失败则返回非零退出码。

```sh
pikpaktui offline --stdin --preview -J < links.txt
pikpaktui offline --stdin --to /Downloads -J < links.txt
```

提交 URL 或磁力链接进行服务器端（云端）下载，下载在 PikPak 服务器上执行。

```
pikpaktui offline [选项] <URL>
```

| 参数 | 说明 |
|------|------|
| `--to`, `-t <路径>` | PikPak 中的目标文件夹 |
| `--name <名称>` | 覆盖任务/文件名 |
| `-p`, `--preview` | 显示 URL/磁力链接内容，不创建任务 |
| `-n`, `--dry-run` | 预览，不创建任务 |

**示例：**

```bash
pikpaktui offline "magnet:?xt=urn:btih:abc123..."
pikpaktui offline --to "/Downloads" "https://example.com/file.zip"
pikpaktui offline --to "/Downloads" --name "myvideo.mp4" "https://..."
pikpaktui offline -p "magnet:?xt=..."              # 查看内容
pikpaktui offline --dry-run "magnet:?xt=..."
```

---

## tasks

`pikpaktui tasks statuses <id> -J` — 逐页列出服务端返回的子任务状态。

管理离线下载任务。

```
pikpaktui tasks [子命令] [选项] [数量]
```

**子命令：**

| 子命令 | 说明 |
|--------|------|
| `list`、`ls` | 列出任务（不指定子命令时的默认行为） |
| `show <ID>` | 获取并显示单个任务的最新状态 |
| `retry <ID>` | 重试失败的任务 |
| `delete <ID...>`、`rm <ID...>` | 删除任务 |

**选项：**

| 参数 | 说明 |
|------|------|
| `-J`, `--json` | JSON 输出（用于 `list`） |
| `-n`, `--dry-run` | 预览（用于 `delete`） |
| `<数字>` | 限制结果数量（默认 50） |

**示例：**

```bash
pikpaktui tasks                              # 列出最多 50 条任务
pikpaktui tasks list 10                     # 列出 10 条
pikpaktui tasks list --json                 # JSON 输出
pikpaktui tasks show abc12345               # 显示任务最新状态
pikpaktui tasks retry abc12345              # 重试失败任务
pikpaktui tasks delete abc12345             # 删除任务
pikpaktui tasks rm abc12345 def67890        # 删除多个任务
```

---

## trash

列出回收站中的文件。

```
pikpaktui trash [选项] [数量]
```

| 参数 | 说明 |
|------|------|
| `-l`, `--long` | 长格式——显示 ID、大小、日期 |
| `-J`, `--json` | JSON 输出 |
| `<数字>` | 最大结果数（默认 100） |

**示例：**

```bash
pikpaktui trash              # 列出最多 100 条
pikpaktui trash 50           # 最多 50 条
pikpaktui trash -l           # 长格式
pikpaktui trash --json       # JSON 输出
```

---

## untrash

按精确文件名从回收站恢复文件。

```
pikpaktui untrash [选项] <文件名...>
```

| 参数 | 说明 |
|------|------|
| `-n`, `--dry-run` | 预览，不恢复 |

**示例：**

```bash
pikpaktui untrash "file.txt"
pikpaktui untrash "a.txt" "b.mp4"      # 恢复多个
pikpaktui untrash -n "file.txt"        # 预览
```

:::callout[tip]{kind="info"}
按精确文件名匹配，不是路径。若多个已删除文件同名，恢复第一个匹配项。
:::

---

## empty

永久删除指定回收站项目，或清空整个回收站。

```
pikpaktui empty [-n] [-f] <文件名...>
pikpaktui empty [-n] [-f] --all
```

| 参数 | 说明 |
|------|------|
| `--all`、`-r`、`--recursive`、`/` | 清空整个回收站 |
| `-f`, `--force` | 清空全部项目时跳过确认 |
| `-n`, `--dry-run` | 预览，不删除 |

---

## star

收藏一个或多个文件。

```
pikpaktui star <路径...>
```

**示例：**

```bash
pikpaktui star "/My Pack/video.mp4"
pikpaktui star "/My Pack/a.txt" "/My Pack/b.txt"
```

---

## unstar

取消收藏一个或多个文件。

```
pikpaktui unstar <路径...>
```

**示例：**

```bash
pikpaktui unstar "/My Pack/video.mp4"
```

---

## starred

列出所有收藏的文件。

```
pikpaktui starred [选项] [数量]
```

| 参数 | 说明 |
|------|------|
| `-l`, `--long` | 长格式 |
| `-J`, `--json` | JSON 输出 |
| `<数字>` | 最大结果数（默认 100） |

**示例：**

```bash
pikpaktui starred
pikpaktui starred 50
pikpaktui starred -l
pikpaktui starred --json
```

---

## events

运行 `pikpaktui events --play -J 50` 可以 JSON 格式读取最多 50 条 PikPak 云端播放记录（`TYPE_PLAY`）。在 TUI 按大写 `P` 可打开 **Recently watched**（最近观看）。

列出最近的文件操作记录（上传、下载、删除等）。

```
pikpaktui events [选项] [数量]
```

| 参数 | 说明 |
|------|------|
| `-J`, `--json` | JSON 输出 |
| `--play` | 只列播放记录（`TYPE_PLAY`） |
| `<数字>` | 最大结果数（默认 20） |

**示例：**

```bash
pikpaktui events
pikpaktui events 50
pikpaktui events --json
```

### 云端续播与进度上报

| 命令 | 成功时的标准输出 |
|------|------------------|
| `pikpaktui events owner` | 当前登录账号的播放所有者 ID，以纯文本输出。 |
| `pikpaktui events progress FILE_ID --owner OWNER` | 包含 `position_ms` 和 `duration_ms` 的 JSON 播放记录。找不到该文件的播放记录时返回 `null`。 |
| `pikpaktui events report FILE_ID POSITION_MS DURATION_MS --owner OWNER` | PikPak 接受请求后输出 `true`。 |

启动播放时，保存当时的所有者 ID（`OWNER`）和云端文件 ID（`FILE_ID`）。查询和后续上报都使用这一对 ID。切换账号后丢弃旧会话的待上报记录。续播时先查询进度，有 `position_ms` 时让播放器跳转到这个位置。

使用外部播放器时，需要配置一个钩子来读取实际播放位置和总时长。CLI 和 TUI 将获取播放链接时的账号保存到 `PIKPAKTUI_PLAY_OWNER`，将云端文件 ID 保存到 `PIKPAKTUI_PLAY_ID`。钩子应保留这一对值。会话缺少稳定账号 ID 时，所有者变量未设置，此时跳过上报。包装脚本还可读取 `PIKPAKTUI_PLAY_NAME` 和 `PIKPAKTUI_PLAY_PATH`。`player_args` 支持 `{id}`、`{name}` 和 `{path}` 三个占位符。

从播放器读取位置和时长，转换成整数毫秒。两个值都已知且至少为 1000 毫秒时，钩子可以执行下面的命令。

```sh
if [ -n "${PIKPAKTUI_PLAY_OWNER:-}" ]; then
    pikpaktui events report "$PIKPAKTUI_PLAY_ID" "$position_ms" "$duration_ms" --owner "$PIKPAKTUI_PLAY_OWNER"
fi
```

同一账号、同一文件的请求应串行发送。上报成功后至少等待 6.5 秒，期间只保留最近一次进度，包括向后拖动后的位置。服务端处于冷却期时，即使请求成功，云端也可能保留上一次进度。

---

## login

登录 PikPak 并将凭据保存到 `~/.config/pikpaktui/login.toml`。

```
pikpaktui login [选项]
```

| 参数 | 说明 |
|------|------|
| `-u`, `--user <邮箱>` | PikPak 账号邮箱 |
| `-p`, `--password <密码>` | PikPak 账号密码 |

环境变量（优先级低于命令行参数）：

| 变量 | 说明 |
|------|------|
| `PIKPAK_USER` | 账号邮箱 |
| `PIKPAK_PASS` | 账号密码 |

**示例：**

```bash
pikpaktui login                                          # 交互式提示
pikpaktui login -u user@example.com -p mypassword
PIKPAK_USER=user@example.com PIKPAK_PASS=pass pikpaktui login
```

---

## quota

显示存储空间和带宽配额。

```
pikpaktui quota [选项]
```

| 参数 | 说明 |
|------|------|
| `-J`, `--json` | JSON 输出 |

**示例：**

```bash
pikpaktui quota
pikpaktui quota --json
```

---

## vip

显示 VIP 会员状态、邀请码和传输配额。

```
pikpaktui vip
```

---

## whoami

显示当前会话对应的账户身份。

```
pikpaktui whoami [-J|--json]
```

---

## hash

计算一个本地普通文件的 PikPak GCID。此命令完全离线运行，无需登录，不读取账号设置，也不检查更新。

```bash
pikpaktui hash ./movie.mkv
pikpaktui hash -J "./local file.bin"
pikpaktui hash -- -local-file
```

默认输出大写 GCID 和换行。`-J` / `--json` 输出 `{path, algorithm, hash}`，其中 `algorithm` 为 `pikpak-gcid`。`--` 结束选项解析。目录和非普通文件会被拒绝。

可与 `pikpaktui info -J <路径>` 返回的原始云端文件 `hash` 比较。GCID 并非普通的整文件 SHA-1；转码视频流可能与原始文件不同。

---

## update

检查更新并从 GitHub Releases 自动更新二进制文件。

```bash
pikpaktui update
```

下载适合当前平台的最新版本并就地替换当前二进制文件。

---

## completions

生成 Bash、Zsh、Fish 和 PowerShell 的 Shell 补全脚本。

```
pikpaktui completions <shell>
```

**示例：**

```bash
pikpaktui completions zsh                            # 输出到标准输出
pikpaktui completions zsh > ~/.zfunc/_pikpaktui      # 保存到文件
eval "$(pikpaktui completions zsh)"                  # 在当前 shell 中加载
pikpaktui completions bash > ~/.local/share/bash-completion/completions/pikpaktui
pikpaktui completions fish > ~/.config/fish/completions/pikpaktui.fish
pikpaktui completions powershell | Out-String | Invoke-Expression
```

详见 [Shell 补全](/zh/guide/shell-completions)。
