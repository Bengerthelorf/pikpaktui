---
title: 配置
section: guide
order: 3
locale: zh
---


凭据、设置和会话默认位于 `~/.config/pikpaktui/`。设置 `PIKPAKTUI_CONFIG_DIR` 可在所有平台上指定配置与下载状态的存储目录。空值保留默认位置；已有文件不会自动迁移。

## 账号凭据——`login.toml`

存储 PikPak 账号信息，首次登录（TUI 或 `pikpaktui login`）时自动创建。

```toml
username = "you@example.com"
password = "your-password"
```

也可通过环境变量传入（用于 `login` 命令）：

```bash
PIKPAK_USER=you@example.com PIKPAK_PASS=yourpassword pikpaktui login
```

:::callout[warning]{kind="warn"}
凭据以明文存储，请确保 `~/.config/pikpaktui/` 目录权限为 `chmod 700`。
:::

## TUI 与 CLI 设置——`config.toml`

主配置文件，可手动编辑，也可在 TUI 设置面板（`,`）中修改后按 `s` 保存。
这些标量设置是 TOML 顶层字段，请勿放进 `[tui]` 表。

```toml
# 界面
nerd_font = false           # TUI 中使用 Nerd Font 图标（需要 Nerd Font 终端字体）
border_style = "thick"      # "rounded" | "thick" | "thick-rounded" | "double"
color_scheme = "vibrant"    # "vibrant" | "classic" | "custom"
show_help_bar = true        # 底部快捷键提示栏
quota_bar_style = "bar"     # "bar"（可视化进度条）| "percent"（百分比数字）

# 文件浏览
columns = "auto"           # "auto"（最多三栏）或固定栏数（正整数）
column_min_width = 28       # 每栏最小字符格数，固定模式下限 16，自动模式下限 40
inline_thumbnails = true   # 文件名前的小缩略图；v 开关
inline_thumbnail_size = "tiny"  # "tiny" | "small" | "medium" | "large"；[ / ] 调整
thumbnail_placeholders = true  # 等待或不可用时保留灰色图片占位卡
folder_stats = false        # 递归计算文件夹总大小和内容最新修改时间
cli_folder_stats = false    # 为 CLI 的 ls 默认启用目录统计

# 预览
show_preview = true         # 宽度允许时显示预览；false = 仅文件浏览面板
lazy_preview = false        # 光标停止后自动加载文本预览和文件详情
preview_max_size = 65536    # 文本预览最大加载字节数（默认 64 KB）
thumbnail_mode = "auto"     # "auto" | "off" | "force-color" | "force-grayscale"
thumbnail_size = "medium"   # 服务端图片清晰度，与列表显示尺寸分开设置; "small" | "medium" | "large"

# 排序（在 TUI 中用 S / R 修改时自动保存）
sort_field = "name"         # "name" | "size" | "created" | "modified" | "content-modified" | "type" | "extension" | "none"
sort_reverse = false

# 交互
move_mode = "picker"        # "picker"（双面板图形选择器）| "input"（文本输入 + Tab 补全）
cli_nerd_font = false       # CLI 输出中使用 Nerd Font 图标

# 播放
player = "mpv"              # 外部视频播放器命令；首次播放视频时在 TUI 设置
playback_quality = "original" # TUI 默认播放画质；original | 2160p | 1440p | 1080p | 720p | 480p | 360p

# 下载
download_jobs = 1           # TUI 下载工作线程数（设置界面范围 1–16）
update_check = "notify"     # "notify" | "quiet" | "off"
```

默认播放偏好为 `original`（原画），表示源文件的画质，不固定为 1080p。可在 **Playback Settings → Default Playback Quality** 修改并按 `s` 保存，或设置顶层 `playback_quality`；`4k` 是 `2160p` 的别名。指定分辨率时，优先选择允许播放且不高于目标的最高转码版本，其次选择高于目标的最低版本；没有已知分辨率的可用转码时回退到原画／首个允许播放的链接。播放确认框显示实际选项，偏好不可用时提示回退。下拉框的单次选择不修改默认配置。CLI `play` 仍在省略画质参数时列出版本，提供名称／序号时按该参数播放。

### 播放器参数与包装脚本

CLI 和 TUI 使用相同的播放器配置：

```toml
player = "mpv"
player_args = ["--force-media-title={name}"]
```

`player_args` 的每个元素都是一个独立参数，即使替换值包含空格或引号。`{name}`、`{path}`、`{id}` 分别替换为原始云端文件名、云端文件路径和文件 ID，只替换一次，未知占位符保留原样。视频 URL 追加在 `--` 后，不调用 shell 执行命令。

播放器钩子可用 `PIKPAKTUI_PLAY_ID` 和 `PIKPAKTUI_PLAY_OWNER` 将续播进度绑定到打开链接时的文件和账号。会话缺少稳定账号 ID 时，子进程不会收到所有者变量。[云端播放记录命令](./cli/commands#events)

包装脚本还会收到子进程环境变量 `PIKPAKTUI_PLAY_NAME`、`PIKPAKTUI_PLAY_PATH`、`PIKPAKTUI_PLAY_ID`。无法可靠确定云端路径时（例如部分特殊视图），路径为空，此时使用文件 ID。设置标题的脚本示例：

```sh
#!/bin/sh
exec mpv --force-media-title="$PIKPAKTUI_PLAY_NAME" "$@"
```

将 `player` 设置为脚本可执行文件。传入参数已包含 `--` 和视频 URL。原有 `player` 字符串仍按空白拆分；请使用 `PATH` 中的脚本名称或不含空格的可执行路径，将额外参数放入 `player_args`。字幕选择可由脚本实现；pikpaktui 不自动匹配或下载字幕。


### 文件夹统计

在 **Browser Settings → Folder Statistics** 中打开开关，按 `s` 保存。启用后，`size` 使用各层文件大小之和，还可以选择 `content-modified` 按文件夹内最新的文件修改时间排序。`modified` 始终使用条目自身的修改时间。关闭统计时，当前的 `content-modified` 排序会切换为 `modified`。

在 CLI 中设置 `cli_folder_stats = true` 可让 `ls` 默认使用目录统计。单次开启用 `ls --folder-stats`，单次关闭用 `ls --no-folder-stats`。TUI 和 CLI 在同一配置目录下按账号共用 `folder-index/` 中的 SQLite 索引。两个开关默认均为 `false`。显式运行 `stats` 可直接查询，`stats --cached --folder-id ID` 可以离线读取上次保存的结果。

### 缩略图设置

**Browser Settings** 提供栏目数、最小栏宽、行内缩略图开关、显示尺寸、占位图开关和服务端缩略图尺寸。这些字段都放在 `config.toml` 顶层。

`inline_thumbnail_size` 控制列表图片占多少终端字符格；`thumbnail_size` 控制服务端图片清晰度（`small`、`medium`、`large`）。保存 **Thumbnail Source Size** 后，共享后台任务立即使用新尺寸，并刷新浏览器。

`thumbnail_placeholders = true` 默认开启，旧配置没有这个字段也会开启。未加载时显示低对比度灰色卡片，加载中显示小转动指示，不可用时显示叉号；没有缩略图链接的图片、视频也保留不可用卡片。行高和文件名位置保持稳定。设为 `false` 可恢复普通图标回退。`inline_thumbnails` 控制列表图片，`show_preview` 控制预览面板，`thumbnail_mode` 控制大预览的图片渲染。

播放链接选择、任务完成确认、凭据刷新和过期响应修复自动生效，无需额外兼容开关。

### 图片协议配置

按终端模拟器配置图片渲染协议，键名为 `$TERM_PROGRAM` 环境变量的值。首次使用该终端时自动添加条目。

```toml
[image_protocols]
ghostty = "kitty"
"iTerm.app" = "iterm2"
WezTerm = "auto"
```

可选值：`"auto"`（自动检测）、`"kitty"`、`"iterm2"`、`"sixel"`。

### 自定义颜色

当 `color_scheme = "custom"` 时生效，每个值为 `[R, G, B]` 数组（0–255）。

```toml
[custom_colors]
folder   = [92, 176, 255]   # 浅蓝
archive  = [255, 102, 102]  # 浅红
image    = [255, 102, 255]  # 浅品红
video    = [102, 255, 255]  # 浅青
audio    = [0, 255, 255]    # 青色
document = [102, 255, 102]  # 浅绿
code     = [255, 255, 102]  # 浅黄
default  = [255, 255, 255]  # 白色
```

在 TUI 中编辑自定义颜色：打开设置（`,`）→ 选中 **Color Scheme** → 按 `Enter` 进入颜色编辑器 → 用 `r` / `g` / `b` 分别编辑 RGB 分量。

## 自动管理的文件

以下文件由 pikpaktui 自动维护，无需手动编辑。

| 文件 | 说明 |
|------|------|
| `session.json` | 访问令牌和刷新令牌（自动刷新） |
| `downloads.json` | 未完成的下载状态（重启后可恢复），默认位于系统配置目录的 `pikpaktui/` 下 |

## 环境变量

环境变量优先级高于配置文件，适用于 CI 或临时覆盖。

| 变量 | 说明 |
|------|------|
| `PIKPAKTUI_CONFIG_DIR` | 设置、凭据、会话及下载状态的存储目录；空值使用默认位置 |
| `PIKPAK_USER` | 账号邮箱（`pikpaktui login` 使用） |
| `PIKPAK_PASS` | 账号密码（`pikpaktui login` 使用） |
| `PIKPAK_DRIVE_BASE_URL` | 覆盖 PikPak Drive API 地址 |
| `PIKPAK_AUTH_BASE_URL` | 覆盖 PikPak 认证 API 地址 |
| `PIKPAK_CLIENT_ID` | 覆盖 OAuth Client ID |
| `PIKPAK_CLIENT_SECRET` | 覆盖 OAuth Client Secret |
| `PIKPAK_CAPTCHA_TOKEN` | 登录遭遇验证码时提供 token |

### update_check

控制更新检查行为。

- `"notify"`（默认）— 启动时检查更新，在 TUI 状态栏和 CLI stderr 中持续显示
- `"quiet"` — 静默检查，仅在 TUI 日志中显示
- `"off"` — 完全禁用更新检查

```toml
update_check = "notify"
```

:::callout[并发下载]{kind="info"}
`download_jobs` 仅控制 TUI 下载队列；CLI 递归下载文件夹请使用 `download -j <n>`。通常建议设为 2–4，TUI 设置界面可选 1–16。
:::
