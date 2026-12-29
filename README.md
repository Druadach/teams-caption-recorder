# Teams Caption Recorder

> 🌐 [中文说明](README.zh-CN.md)

Automatically records **Microsoft Teams meeting live captions** to timestamped text transcripts on Windows — no meeting recording permission or Teams official transcription feature required. The Rust rewrite is now the main implementation: single-file native executables, no Python runtime needed, with a tray icon and a native GUI panel.

```
[17:00:54] --- Alice Chen ---
[17:00:54] Let's review the agenda and timeline for next week's release.
[17:00:57] Do we have the updated budget numbers ready to share?
[17:01:03] --- Bob Wilson ---
[17:01:03] Yes, I can send the draft document right after this meeting.
```

## How it works

Teams' new client renders captions through its native media engine, so caption text does not appear in the DOM or on disk. However, it **is** exposed through the **Windows UI Automation (UIA)** accessibility tree (the interface screen readers use). This tool polls that tree and journals new lines with timestamps to a local UTF-8 text file.

Two processes work together:

- **`teams-caption-watchdog.exe`** (GUI subsystem, no console window): runs at Windows logon, watches for Teams meeting/caption windows, and starts/stops `teams-caption-recorder.exe` automatically. Provides the tray icon and the GUI panel.
- **`teams-caption-recorder.exe`** (console subsystem): polls UIA lines (~0.8 s interval), deduplicates and filters noise, and appends timestamped lines to `captions_<yyyyMMdd>_<HHmmss>.txt` under `Documents\TeamsCaptions` (or your chosen save folder). Stops automatically after the caption/meeting window closes.

## Install

Windows 10/11, 64-bit. Only standard Windows system DLLs are used.

### Option A — Prebuilt release binaries (no Rust toolchain needed)

1. Download `teams-caption-recorder-rust-<version>.zip` from [Releases](../../releases) and unzip it (the zip contains `dist/teams-caption-watchdog.exe`, `dist/teams-caption-recorder.exe`, and the install scripts).
2. Right-click PowerShell → Run:
   ```powershell
   powershell -ExecutionPolicy Bypass -File .\install.ps1
   ```

`install.ps1` copies the binaries into `%USERPROFILE%\Documents\TeamsCaptions\tools-rust`, backs up any existing `TeamsCaptionWatchdog` scheduled task and HKCU Run entry, and switches Windows autostart to the Rust watchdog. If a Python backup is found, it is preserved so `rollback-to-python.ps1` can restore it.

### Option B — Build from source

Requires stable Rust (`cargo`).

```powershell
cargo build --release
powershell -ExecutionPolicy Bypass -File .\install.ps1
# or in one step:
powershell -ExecutionPolicy Bypass -File .\install.ps1 -BuildFromSource
```

`cargo build --release` produces `target\release\teams-caption-watchdog.exe` and `target\release\teams-caption-recorder.exe`.

## Using the GUI panel and tray

- **Tray icon**: Teams-style icon customized with `CC` (pure icon when idle; bottom-right green dot badge while recording; amber dot badge while paused).
  - **Left click**: open (or bring up) the main panel.
  - **Right click menu**: open panel, open captions folder, change save location, open current/latest caption file, pause/resume monitoring, toggle launch at startup, quit (stops any ongoing recording).
- **Main panel** (resizable, remembers nothing external; click `X` to hide back to tray):
  - **Compact status banner**: color dot + status headline (`Teams字幕未开启` when idle, `正在记录字幕` while recording, `监听已暂停` when paused) and a right-side **`暂停监听` / `恢复监听`** button. Note: pausing during an active recording stops *new* monitoring; the in-progress meeting keeps recording until it ends naturally.
  - **Save location row**: `更改位置` (pick a new folder via native dialog; applied to newly started recordings, persisted in `%APPDATA%\TeamsCaptionRecorder\settings.ini`) and `打开文件夹`.
  - **Full transcript card**: shows the complete current/most recent transcript (scrollable, selectable, read-only with hidden text cursor):
    - `搜索 (Ctrl+F)`: inline case-insensitive search bar with `上一个` / `下一个`, match count, `Enter` next, `Shift+Enter` previous, `Esc` close.
    - `复制全文`: copy full transcript text to clipboard (brief `已复制` confirmation).
    - `自动滚到底部`: toggle auto-follow of new lines. Scrolling the mouse wheel **up** to read earlier turns this switch **off automatically** so new lines never yank you back to the bottom; switch it back on to jump to the latest.
    - `打开文件`: open the current/latest caption file with its default editor.
  - **Footer**: `开机自动启动` toggle switch (synchronizes both the `HKCU` Run value and the `TeamsCaptionWatchdog` scheduled task).

## Output format

```
=== session 2026-12-28 10:05:31 ===
[10:05:32] First caption line...
[10:05:35] --- Speaker Name (12345) ---
[10:05:35] Caption text attributed to that speaker...
=== window closed 10:42:10 ===
```

- Each session starts with a `=== session ... ===` marker and ends with `=== window closed ... ===` when detected.
- Lines are written and flushed immediately so closing Teams or the tool does not lose recent captions.
- Diagnostic `watchdog_log.txt` stays in `Documents\TeamsCaptions` even if you change the transcript save folder.

## Autostart, rollback, and uninstall

- **Autostart**: controlled by HKCU `Run` value `TeamsCaptionWatchdog` plus Scheduled Task `TeamsCaptionWatchdog` (kept in sync). Turning it off only affects future logins, not the currently running process.
- **Rollback to Python version**: if `install.ps1` backed up a previous Python setup, run `powershell -ExecutionPolicy Bypass -File .\rollback-to-python.ps1`. The complete original Python implementation also remains on branch [`python`](../../tree/python).
- **Uninstall (Rust)**:
  ```powershell
  powershell -ExecutionPolicy Bypass -File .\uninstall.ps1
  ```
  Removes the Run value, scheduled task, running Rust processes, and `%USERPROFILE%\Documents\TeamsCaptions\tools-rust`. **All your transcript `.txt` files and logs in `Documents\TeamsCaptions` are kept** (settings in `%APPDATA%\TeamsCaptionRecorder` are also kept unless `-RemoveSettings` is passed).

## Tests and differential parity

- `cargo test` — offline unit tests covering caption filtering, speaker detection, recording state machine, watchdog probing, autostart quoting, and responsive GUI layout/search helpers.
- Python differential test: `scripts/diff_test.py` drives both the original Python `caption_recorder.py` and the Rust `RecorderEngine` (via `examples/replay.rs`) with identical randomized UIA timelines and compares output transcripts byte-for-byte.

  Run against a checkout of branch `python`:
  ```bash
  git worktree add ../python-ref python
  cargo build --example replay
  PY_SRC_DIR=../python-ref python3 scripts/diff_test.py
  ```
  `PY_SRC_DIR` points to the directory containing `caption_recorder.py` and `teams_windows.py`.

## Cross-compiling from Linux (optional)

A Linux host with the `x86_64-pc-windows-gnu` target and mingw toolchain can cross-build both `.exe` files (with the embedded multi-size icon compiled by `windres` via `build.rs`):

```bash
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
# outputs in target/x86_64-pc-windows-gnu/release/
```

## Privacy and notes

- Transcripts and logs are stored **locally only** and are never uploaded by the tool.
- `.gitignore` excludes `captions_*.txt`, `recorder_log.txt`, `recorder_err.txt`, `watchdog_log.txt`, `target/`, and compiled binaries in `dist/` so meeting content and build artifacts are not committed accidentally.
- Meeting capture accuracy depends on Teams exposing captions through UI Automation; caption text is only available while Teams live captions are turned on.

## Trademark notice

This is an independent open-source project, not affiliated with or endorsed by Microsoft. Microsoft Teams and its icon are trademarks of Microsoft; the customized application icon is used solely to indicate compatibility with Teams captions.

## License

MIT — see [LICENSE](LICENSE).
