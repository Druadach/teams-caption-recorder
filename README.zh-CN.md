# Teams 字幕助手（Teams Caption Recorder）

[English](README.md) | 中文说明

一款轻量、**单文件**的 Windows 小工具，把 **Teams 实时字幕**自动保存成你电脑上的本地 `.txt` 文件。
通过 Windows 界面自动化（UIA）读取你自己屏幕上的 Teams 字幕面板——**不进会机器人、不抓音频、不上传任何内容到云端**。

> 独立社区项目，与微软公司无隶属或背书关系。Microsoft Teams 为微软公司商标。

## 下载与运行（零脚本、零环境依赖）

1. 到 [Releases 最新版本](https://github.com/Druadach/teams-caption-recorder/releases/latest)（v0.2.0 及以上）下载 **`TeamsCaptionAssistant.exe`**。
2. **双击运行**即可：出现托盘图标并弹出控制面板。
3. 在 Teams 会议里开启「实时字幕」，检测到字幕后就会自动开始记录。

启动与窗口行为：
- **双击 `TeamsCaptionAssistant.exe` 会立即弹出控制面板**并置于前台，不会只缩在托盘里。
- **如果程序已经在后台托盘运行**，再次双击这个 exe 会把**已有的控制面板重新弹出并拉到最前面**，不会重复开多个后台进程。
- **开机自动登录启动**带有 `--background` 参数，默认安静驻留托盘、不打扰桌面；点托盘图标或再双击 exe 即可打开面板。

为什么不需要任何脚本或环境：
- **一个 exe 就是全部**：字幕记录引擎已内嵌在主程序里（`--recorder-child` 由主程序拉起自己执行），**不需要旁边再放第二个 exe**，也不需要装 Python 或 Rust。
- **不碰 PowerShell**：开机自启、计划任务同步、安装与卸载全部在 exe 内通过 Windows 原生接口和系统自带 `schtasks.exe` 完成，**没有 `.ps1` 脚本，也不会遇到 PowerShell 执行策略拦截**。

## 日常使用

### 控制面板
- 状态横幅：正在记录（`记录字幕`）、暂停监听、空闲（`Teams字幕未开启`）。
- 暂停/恢复监听、打开最新文件、打开保存目录、修改保存位置。
- **完整字幕全文预览**：
  - 只读正文、无光标闪烁，可直接选中复制。
  - `复制全文` 一键复制；`搜索 (Ctrl+F)` 支持匹配计数、上一处/下一处跳转并自动滚动高亮。
  - `自动滚到底部` 开关：向上滚浏览历史时自动关闭跟随防拉回；滚回最底部自动恢复开启。
- 左下角 **`开机自动启动`** 开关：一键开关当前用户的开机自启（无需管理员权限）。

### 托盘右键菜单（安装 / 恢复 / 卸载都在这里）
- 常用项：`打开面板`、`暂停/恢复监听`、`打开最新文件`、`打开保存目录`、`开机自动启动` 勾选、`退出字幕助手`。
- **`安装到本机（设为开机自启）…`**：自动把当前 exe 复制到 `文档\TeamsCaptions\tools-rust\TeamsCaptionAssistant.exe`；若原来有非本程序的自启配置（如旧 Python 版的计划任务 XML 和注册表 `Run` 值）会先备份到 `backup-日期时间\`（不覆盖已有的干净旧版备份），配好自启并重启为安装版（自动弹一次面板确认）。已在此目录运行时显示灰色不可点的 `已安装到本机固定目录`。
- **`恢复之前的版本…`**：仅当本机存在安装时的备份时可点击（无备份时显示灰色「恢复之前的版本（无备份）」）。确认后把备份的 `Run` 值与计划任务 XML 写回系统，停止 Rust 版并启动恢复后的任务。**恢复旧 Python 版需本机仍装有 Python。** 字幕文件全部保留。
- **`卸载并移除开机自启…`**：弹窗确认（默认按钮为「否」防误点）。确认后立即清除注册表自启值和计划任务并退出后台；若程序在固定安装目录 `tools-rust` 内，退出后还会自动删除程序文件并清空该程序目录。**你的所有字幕 `.txt` 和日志永远保留在 `文档\TeamsCaptions` 下。** 若你是直接把 exe 放在「下载」或「桌面」里运行（未装入固定目录），卸载只移除自启和退出后台，**不擅自删除你下载目录里的 exe 文件**，不需要时手动删除即可。

## 字幕文件保存在哪里

- 默认目录：`文档\TeamsCaptions`（完整路径 `%USERPROFILE%\Documents\TeamsCaptions`），每次会话生成 `captions_年月日_时分秒.txt`。
- 修改位置：面板点 `保存位置 → 修改…`（**对之后新起的记录生效**，不会搬动已有文件）。
- 配置文件：`%APPDATA%\TeamsCaptionRecorder\settings.ini`
- 后台日志：`文档\TeamsCaptions\watchdog_log.txt`

格式示例：

```text
=== session 2026-12-25 09:30:12 ===
[09:30:15] 各位早上好，我们先看一下本周的进度。
[09:30:22]
--- 张三 (1234) ---
[09:30:23] 好的，我补充一下数据部分。
=== window closed 2026-12-25 10:05:41 ===
```

## 从源码编译（开发者）

依赖：Rust（目标 `x86_64-pc-windows-gnu`）和 MinGW-w64（`build.rs` 用 `x86_64-w64-mingw32-windres` 嵌入多尺寸图标）。

```bash
./build-cross.sh
# 输出 target/x86_64-pc-windows-gnu/release/teams-caption-watchdog.exe
# 它本身就是单文件自包含程序，拷到 Windows 10/11 双击即可，可自行改名为 TeamsCaptionAssistant.exe。
```

测试：
- `cargo test`：45 个单元测试（纯逻辑在 Linux 也可运行）。
- `PY_SRC_DIR=<含旧版 caption_recorder.py 的目录> python3 scripts/diff_test.py`：与 Python 引擎做输出差分测试（当前 300/300 一致）。

## 旧版 Python 代码

最初的 Python 完整实现保留在 [`python` 分支](https://github.com/Druadach/teams-caption-recorder/tree/python) 和完整 git 历史中。

## 隐私与图标说明

- 字幕与设置仅存本机，`.gitignore` 默认忽略字幕和日志文件防止误传。
- 图标为紫色 `CC` 方框配 Teams 风格双人轮廓，内嵌 16–256 共 8 档原生位图，按系统缩放倍率（DPI）加载原生像素，小尺寸清晰不发虚。图标仅作风格识别，不代表微软官方出品。
