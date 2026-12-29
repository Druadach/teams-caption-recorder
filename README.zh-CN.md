# Teams 字幕助手（Teams Caption Recorder）

> 🌐 [English README](README.md)

把 **Microsoft Teams 会议实时字幕**自动保存为带时间戳的本地文本文件——**不需要会议录制权限，也不依赖 Teams 官方转录功能**。现在仓库主分支为 **Rust 实现**：原生单文件可执行程序（无需安装 Python 或第三方运行时），带托盘图标和原生图形面板。原 Python 完整实现保留在 [`python` 分支](../../tree/python)。

```
[17:00:54] --- 张三 ---
[17:00:54] 我们确认一下下周发布会的议程和时间安排。
[17:00:57] 预算表的新数据已经准备好可以同步了吗？
[17:01:03] --- 李四 ---
[17:01:03] 好了，散会后我马上把初稿文档发给大家。
```

## 工作原理

新版 Teams 客户端通过原生媒体引擎渲染字幕，文字不会出现在网页 DOM 或磁盘文件里，但会通过 Windows 的 **UI Automation（UIA，辅助功能树）**接口暴露出来（与读屏软件同一接口）。本工具定时轮询字幕控件，把新出现的行去重、过滤噪声后实时追加写入本地文本文件。

由两个程序配合：

- **`teams-caption-watchdog.exe`**（GUI 子系统，不弹黑框）：登录 Windows 自启，负责探测 Teams 会议/字幕窗口并自动拉起、结束录制器；同时提供托盘图标与图形面板。
- **`teams-caption-recorder.exe`**：按约 0.8 秒间隔轮询 UIA 字幕行，实时写入并刷盘到 `captions_<日期>_<时间>.txt`（默认保存在 `文档\TeamsCaptions` 或你指定的目录）。字幕窗口关闭后自动收尾结束。

## 安装

支持 64 位 Windows 10/11，只依赖系统自带 DLL。

### 方式 A：下载预编译包（无需安装 Rust）

1. 从 [Releases](../../releases) 下载 `teams-caption-recorder-rust-<版本>.zip` 并解压（内含 `dist\teams-caption-watchdog.exe`、`dist\teams-caption-recorder.exe` 与安装/回滚/卸载脚本）。
2. 在解压目录打开 PowerShell 执行：
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install.ps1
   ```

安装脚本会把二进制复制到 `%USERPROFILE%\Documents\TeamsCaptions\tools-rust`，自动备份原有的 `TeamsCaptionWatchdog` 计划任务和 HKCU 开机启动项，然后把自启切到 Rust 版守护进程。若检测到原 Python 备份，会保留不覆盖，方便用 `rollback-to-python.ps1` 一键回滚。

### 方式 B：从源码编译

需要稳定版 Rust 工具链（`cargo`）：

```powershell
cargo build --release
powershell -ExecutionPolicy Bypass -File .\install.ps1
# 或者一步完成编译+安装：
powershell -ExecutionPolicy Bypass -File .\install.ps1 -BuildFromSource
```

编译产物位于 `target\release\teams-caption-watchdog.exe` 和 `target\release\teams-caption-recorder.exe`。

## 面板与托盘功能说明

- **托盘图标**：以 Teams 图标为底定制的 `CC` 字幕图标（未记录时纯图标；记录中右下角带绿点；暂停监听时右下角带琥珀点）。
  - **左键**：打开（或唤起）主面板。
  - **右键菜单**：打开面板、打开字幕文件夹、更改保存位置、打开本次/最新字幕文件、暂停/恢复监听、切换开机自动启动、退出字幕助手（退出会同时停止本次记录）。
- **主面板**（支持自由拖拽缩放；点 `X` 只收进托盘继续后台记录，真正退出走托盘右键）：
  - **顶部状态横幅**：左侧状态点 + 状态标题（未记录为 `Teams字幕未开启`、记录中为 `正在记录字幕`、暂停为 `监听已暂停`），右侧为 **`暂停监听` / `恢复监听`** 按钮。注意：在已有会议记录中点击暂停会停止后续新探测，但**本次正在进行的记录会继续到会议自然结束**。
  - **保存位置行**：`更改位置`（弹出系统目录选择框修改之后新记录的字幕保存目录，重启有效，配置保存在 `%APPDATA%\TeamsCaptionRecorder\settings.ini`；正在写的会议不切换文件、已有文件不搬动）和 `打开文件夹`。
  - **完整字幕卡片**：显示完整字幕全文（原生只读多行控件，隐藏输入光标，支持滚轮和选中复制）：
    - `搜索 (Ctrl+F)`：展开内嵌搜索栏，实时不区分大小写匹配、高亮并计数，支持 `上一个`/`下一个`、`Enter` 下一个、`Shift+Enter` 上一个、`Esc` 关闭。
    - `复制全文`：一键复制全部字幕到剪贴板，按钮短暂显示绿色 `已复制`。
    - `自动滚到底部`：开启时新字幕自动跟随滚到底部；**向上推滚轮翻看前文时开关会自动切为关闭**，防止翻看被新字幕强行拉回底部；再点开启立即滚回底部。
    - `打开文件`：用默认程序打开当前或最新一次的字幕文件。
  - **底部开关**：`开机自动启动` 拨动开关（同时同步 HKCU Run 键和计划任务 `TeamsCaptionWatchdog`，与托盘右键菜单双向一致）。

## 输出文件格式

```
=== session 2026-12-28 10:05:31 ===
[10:05:32] 第一条字幕内容……
[10:05:35] --- Speaker Name (12345) ---
[10:05:35] 带说话人名字的字幕内容……
=== window closed 10:42:10 ===
```

- 每段记录以 `=== session ... ===` 开始，结束（或窗口关闭）时写入 `=== window closed ... ===` 标记。
- 字幕行实时写入并 flush，关会议或退出工具都不会丢刚收到的字幕。
- 后台诊断日志 `watchdog_log.txt` 固定在 `Documents\TeamsCaptions` 下（修改字幕保存目录不会改变诊断日志位置）。

## 自启、回滚与卸载

- **开机自启**：由 HKCU `Run` 键 `TeamsCaptionWatchdog` 与计划任务 `TeamsCaptionWatchdog` 双重保障（开关同时改两处）。关闭自启只影响下次登录，不影响当前已运行进程。
- **回滚到 Python 版**：若安装 Rust 前机器上有 Python 版安装备份，执行 `powershell -ExecutionPolicy Bypass -File .\rollback-to-python.ps1` 即可恢复；完整 Python 源码与脚本也可在 [`python` 分支](../../tree/python)获取。
- **卸载 Rust 版**：
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\uninstall.ps1
  ```
  会删除开机启动项、计划任务、运行中的 Rust 进程和 `Documents\TeamsCaptions\tools-rust` 程序目录。**你的所有字幕 `.txt` 文件和日志都会保留在 `Documents\TeamsCaptions` 不会被删除**（设置文件默认也保留，传 `-RemoveSettings` 才一并删除）。

## 测试与一致性验证

- `cargo test`：离线单元测试，覆盖字幕行过滤、说话人识别、录制状态机、守护探测、自启命令行引号转义、面板响应式布局与搜索匹配逻辑。
- 与 Python 版差分测试：`scripts/diff_test.py` 用完全相同的随机 UIA 时间线同时驱动原 Python `caption_recorder.py` 和 Rust `RecorderEngine`（经 `examples/replay.rs`），逐字节比对生成的字幕文件。

  对 `python` 分支的代码跑差分：
  ```bash
  git worktree add ../python-ref python
  cargo build --example replay
  PY_SRC_DIR=../python-ref python3 scripts/diff_test.py
  ```
  其中 `PY_SRC_DIR` 指向包含 `caption_recorder.py` 和 `teams_windows.py` 的目录。

## 从 Linux 交叉编译（可选）

在装有 `x86_64-pc-windows-gnu` target 和 mingw 工具链（含 `windres`，`build.rs` 用它编译内嵌多尺寸图标）的 Linux 机器上：

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# 产物位于 target/x86_64-pc-windows-gnu/release/
```

## 隐私说明

- 字幕与日志**只写入本机磁盘**，程序不会向任何远端上传会议内容。
- `.gitignore` 已忽略 `captions_*.txt`、`recorder_log.txt`、`recorder_err.txt`、`watchdog_log.txt`、`target/` 及 `dist/` 下的二进制，避免误把字幕内容或编译产物提交到仓库。
- 字幕抓取依赖 Teams 实时字幕的 UIA 暴露；只有 Teams 内已开启「实时字幕」时才能读到内容。

## 商标说明

本项目为独立开源工具，与 Microsoft 无关联或官方背书。Microsoft Teams 及其图标为 Microsoft 商标；定制后的程序图标仅用于表示本工具与 Teams 字幕功能兼容。

## 许可证

MIT，见 [LICENSE](LICENSE)。
