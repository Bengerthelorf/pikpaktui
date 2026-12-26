---
title: CLI 概览
section: cli
order: 1
locale: zh
---


pikpaktui 提供 CLI 子命令，适合脚本和自动化。云端操作需要有效会话，可使用 `pikpaktui login` 或 TUI 登录。`hash` 完全离线运行；帮助、补全和自更新无需 PikPak 会话。

`pikpaktui -h` 显示简短的命令清单，`pikpaktui --help` 显示各命令的用途。
`pikpaktui help ls` 和 `pikpaktui ls --help` 均可离线查看示例。
文件列表重定向时自动去掉颜色和图标。在终端中可用 `NO_COLOR=1` 关闭颜色。
`ls -1` 每行输出一个文件名。若需保留文件名中的控制字符，请用 `ls -J`。

## 命令分组

### 文件管理

| 命令 | 说明 |
|------|------|
| [`ls`](/zh/cli/commands#ls) | 列出文件和文件夹 |
| [`search`](/zh/cli/commands#search) | 按目录、类型和大小搜索文件名 |
| [`stats`](/zh/cli/commands#stats) | 查询单个目录的递归统计 |
| [`mv`](/zh/cli/commands#mv) | 移动文件或文件夹 |
| [`cp`](/zh/cli/commands#cp) | 复制文件或文件夹 |
| [`rename`](/zh/cli/commands#rename) | 重命名文件或文件夹 |
| [`rm`](/zh/cli/commands#rm) | 删除到回收站（`-f` 永久删除） |
| [`mkdir`](/zh/cli/commands#mkdir) | 创建文件夹 |
| [`info`](/zh/cli/commands#info) | 查看文件/文件夹详细元数据 |
| [`link`](/zh/cli/commands#link) | 获取直链地址 |
| [`cat`](/zh/cli/commands#cat) | 预览文本文件内容 |

### 播放

| 命令 | 说明 |
|------|------|
| [`play`](/zh/cli/commands#play) | 用外部播放器在线播放视频 |

### 传输

| 命令 | 说明 |
|------|------|
| [`download`](/zh/cli/commands#download) | 下载文件或文件夹 |
| [`archive`](/zh/cli/commands#archive) | 浏览压缩包并在云端解压 |
| [`upload`](/zh/cli/commands#upload) | 上传文件到 PikPak |
| [`share`](/zh/cli/commands#share) | 创建、浏览、列出、保存或删除分享链接 |

### 离线下载

| 命令 | 说明 |
|------|------|
| [`offline`](/zh/cli/commands#offline) | 提交 URL 或磁力链接进行云端下载 |
| [`tasks`](/zh/cli/commands#tasks) | 管理离线下载任务 |

### 回收站

| 命令 | 说明 |
|------|------|
| [`trash`](/zh/cli/commands#trash) | 列出回收站中的文件 |
| [`untrash`](/zh/cli/commands#untrash) | 按文件名从回收站恢复文件 |
| [`empty`](/zh/cli/commands#empty) | 永久删除指定或全部回收站项目 |

### 收藏与动态

| 命令 | 说明 |
|------|------|
| [`star`](/zh/cli/commands#star) | 收藏文件 |
| [`unstar`](/zh/cli/commands#unstar) | 取消收藏 |
| [`starred`](/zh/cli/commands#starred) | 列出收藏的文件 |
| [`events`](/zh/cli/commands#events) | 最近文件操作记录 |

### 认证

| 命令 | 说明 |
|------|------|
| [`login`](/zh/cli/commands#login) | 登录并保存凭据 |

### 账户

| 命令 | 说明 |
|------|------|
| [`quota`](/zh/cli/commands#quota) | 存储空间和带宽配额 |
| [`vip`](/zh/cli/commands#vip) | VIP 状态和账户信息 |
| [`whoami`](/zh/cli/commands#whoami) | 显示当前登录账户身份 |

### 工具

| 命令 | 说明 |
|------|------|
| [`hash`](/zh/cli/commands#hash) | 离线计算本地文件的 PikPak GCID |
| [`update`](/zh/cli/commands#update) | 检查更新并自动更新二进制文件 |
| [`completions`](/zh/cli/commands#completions) | 生成 Shell 补全脚本 |

## 常用参数

### JSON 输出

大多数列表类命令支持 `-J` / `--json`，输出机器可读格式，便于管道传给 `jq`：

```bash
pikpaktui ls /Movies --json | jq '.[] | select(.size > 1073741824)'
pikpaktui info "/My Pack/video.mp4" --json
pikpaktui quota --json
```

### Dry run 预览

参数说明中列出 `-n` / `--dry-run` 的命令会解析路径并打印操作计划，不做实际修改：

```bash
pikpaktui rm -n "/My Pack/file.txt"
pikpaktui mv -n "/My Pack/a.txt" /Archive
pikpaktui download -n "/My Pack/folder"
pikpaktui upload -n ./file.txt "/My Pack"
```

### 批量模式（`-t`）

`mv`、`cp`、`download`、`upload` 支持 `-t <目标>` 对多个文件批量操作：

```bash
pikpaktui mv -t /Archive /a.txt /b.txt /c.txt
pikpaktui download -t ./local/ /a.mp4 /b.mp4
pikpaktui upload -t "/My Pack" ./a.txt ./b.txt
```
