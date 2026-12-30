# Teams Caption Recorder (`TeamsCaptionAssistant`)

English | [中文说明](README.zh-CN.md)

A lightweight, **single-file** Windows app that records **Microsoft Teams live captions** into local `.txt` files.
It uses Windows UI Automation to read the caption panel on your own desktop — no meeting bot joins, no audio capture, and no cloud upload.

> Independent community project. Not affiliated with, endorsed by, or sponsored by Microsoft. Microsoft Teams is a trademark of Microsoft Corporation.

## Download & run (zero scripts)

1. Download **`TeamsCaptionAssistant.exe`** from the [latest Release](https://github.com/Druadach/teams-caption-recorder/releases/latest) (v0.2.0 or newer).
2. Double-click it. The tray icon appears and the control panel opens.
3. Turn on **Live captions** in your Teams meeting. Recording starts automatically.

Startup behavior:
- **Double-clicking `TeamsCaptionAssistant.exe` opens the control panel immediately** in front.
- If the app is **already running in the tray**, double-clicking the exe again **brings the existing panel to the front** (does not start a duplicate).
- **Login autostart** launches with `--background` so it stays quietly in the tray without popping a window at every sign-in.

Everything is inside **one `.exe`** (~741 KB):
- The recorder engine is built into the main exe itself (`--recorder-child` mode spawns itself), so you never need to keep a second program alongside it.
- Autostart uses the native Windows Registry + `schtasks.exe`. **No PowerShell scripts, batch files or script policy changes are used or needed.**

## Everyday controls

### Control panel
- Status banner: recording (`记录字幕`) / paused (`监听已暂停`) / idle (`Teams字幕未开启`).
- Pause/resume monitoring, open latest file, open save folder, change save location.
- **Full transcript preview**:
  - Read-only text with no blinking caret; select and copy normally.
  - `复制全文` (copy all) and `Ctrl+F` search with match count, next/previous buttons and auto-scroll highlight.
  - `自动滚到底部` (auto-scroll) toggle: scrolling up switches it off automatically so you are not pulled back down; scrolling back to the bottom switches it on again.
- Bottom-left **开机自动启动** switch: enables/disables login autostart for the current user (no administrator rights required).

### Tray right-click menu (install / rollback / uninstall — all in the exe)
- `打开面板`, `暂停/恢复监听`, `打开最新文件`, `打开保存目录`, `开机自动启动` (checkbox), `退出字幕助手`.
- `安装到本机（设为开机自启）…` — copies the current exe to `%USERPROFILE%\Documents\TeamsCaptions\tools-rust\TeamsCaptionAssistant.exe`, backs up any existing non-Rust autostart configuration (task XML + `Run` value) to `backup-<timestamp>` (never overwrites an existing clean Python backup), points autostart to the installed copy, and restarts into it (panel opens once). When already in that directory it shows disabled `已安装到本机固定目录`.
- `恢复之前的版本…` — enabled only if a backup exists on this machine. Restores the backed-up HKCU `Run` value and task XML via `schtasks`, stops the Rust version and starts the restored task. **Restoring the legacy Python version still requires Python to be installed on that machine.** When no backup exists it shows disabled `恢复之前的版本（无备份）`.
- `卸载并移除开机自启…` — asks for confirmation (default button is **No**), immediately removes the `Run` value and scheduled task and stops background processes. If running from the fixed install directory (`tools-rust`), it also deletes program files and the `tools-rust` folder after exit. **Your transcript `.txt` files and logs are never deleted.** If you ran the portable exe from another folder (e.g. Downloads), that single exe file is left in place for you to delete yourself.
- `退出字幕助手` — exits the tray daemon. Transcript files remain intact.

## Where files go

- Default transcripts: `%USERPROFILE%\Documents\TeamsCaptions\captions_YYYYMMDD_HHMMSS.txt`
- Change location anytime via `保存位置 → 修改…` (applies to newly started sessions; existing files are not moved).
- Saved setting: `%APPDATA%\TeamsCaptionRecorder\settings.ini`
- Logs: `%USERPROFILE%\Documents\TeamsCaptions\watchdog_log.txt`

Example format:

```text
=== session 2026-12-25 09:30:12 ===
[09:30:15] 各位早上好，我们先看一下本周的进度。
[09:30:22]
--- 张三 (1234) ---
[09:30:23] 好的，我补充一下数据部分。
=== window closed 2026-12-25 10:05:41 ===
```

## Build from source (developers)

Prerequisites: Rust (`x86_64-pc-windows-gnu` target) and MinGW-w64 (`x86_64-w64-mingw32-windres` for the embedded icon).

```bash
./build-cross.sh
# Produces target/x86_64-pc-windows-gnu/release/teams-caption-watchdog.exe
# which is itself a self-contained single-file app (rename to TeamsCaptionAssistant.exe if desired).
```

Tests:
- `cargo test` — 45 unit tests (pure logic runs on Linux too).
- `PY_SRC_DIR=<dir with legacy caption_recorder.py> python3 scripts/diff_test.py` — differential comparison against the legacy Python engine.

## Legacy Python version

The original Python implementation is preserved on the [`python`](https://github.com/Druadach/teams-caption-recorder/tree/python) branch and in full git history.

## Privacy & icon notes

- Transcripts and settings stay locally on your PC; `.gitignore` ignores `captions_*.txt` and logs.
- Tray/titlebar icon: custom purple `CC` tile with Teams-style people artwork and 8 native bitmap sizes (16–256 px) loaded for the actual DPI so icons stay sharp on high-DPI screens. Style inspiration only; no affiliation implied.
