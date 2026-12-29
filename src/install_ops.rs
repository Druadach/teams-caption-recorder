//! Local installation / rollback / uninstall logic (all inside the single exe, no `.ps1` scripts).
//!
//! Pure path/menu/backup helpers are cross-platform for Linux unit tests; Windows file/process
//! actions are behind `#[cfg(windows)]` and use only Win32 + native `schtasks.exe` (never PowerShell).

use std::path::{Path, PathBuf};

pub const DEFAULT_INSTALLED_EXE_NAME: &str = "TeamsCaptionAssistant.exe";
pub const LEGACY_WATCHDOG_EXE_NAME: &str = "teams-caption-watchdog.exe";

/// Fixed installation directory. `TCR_INSTALL_DIR` allows isolated test runs.
pub fn default_install_dir() -> PathBuf {
    if let Ok(p) = std::env::var("TCR_INSTALL_DIR") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    let profile = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".to_string());
    PathBuf::from(profile)
        .join("Documents")
        .join("TeamsCaptions")
        .join("tools-rust")
}

pub fn is_in_dir(exe: &Path, dir: &Path) -> bool {
    let ep = exe.to_string_lossy().replace('/', "\\").to_lowercase();
    let dp = dir.to_string_lossy().replace('/', "\\").to_lowercase();
    let dp_trim = dp.trim_end_matches('\\');
    ep.starts_with(&format!("{dp_trim}\\"))
}

/// Menu label + enabled flag for "install to fixed directory".
pub fn install_menu_state(current_exe: &Path, install_dir: &Path) -> (&'static str, bool) {
    if is_in_dir(current_exe, install_dir) {
        ("已安装到本机固定目录", false)
    } else {
        ("安装到本机（设为开机自启）…", true)
    }
}

pub fn rollback_menu_state(has_backup: bool) -> (&'static str, bool) {
    if has_backup {
        ("恢复之前的版本…", true)
    } else {
        ("恢复之前的版本（无备份）", false)
    }
}

pub fn uninstall_menu_text() -> &'static str {
    "卸载并移除开机自启…"
}

/// Shared marker file so an instance launched via Scheduled Task right after an install
/// opens its main panel once (gives non-technical users immediate visual feedback).
pub fn mark_open_panel_once() {
    let _ = std::fs::write(open_panel_marker_path_shared(), b"1");
}

pub fn take_open_panel_once() -> bool {
    let p = open_panel_marker_path_shared();
    if p.exists() {
        let _ = std::fs::remove_file(&p);
        return true;
    }
    false
}

pub fn open_panel_marker_path_shared() -> PathBuf {
    std::env::temp_dir().join("tcr_open_panel_once.flag")
}

/// Find a usable install backup directory (`latest-backup.txt` -> backup folder with metadata).
pub fn find_valid_backup(install_dir: &Path) -> Option<PathBuf> {
    let marker = install_dir.join("latest-backup.txt");
    let raw = std::fs::read_to_string(marker).ok()?;
    let cand = PathBuf::from(raw.trim());
    if cand.join("run-value-existed.txt").exists() {
        Some(cand)
    } else {
        None
    }
}

/// Whether a backup still points to a non-Rust (e.g. Python) autostart configuration.
pub fn backup_is_python_config(bak: &Path) -> bool {
    let run = std::fs::read_to_string(bak.join("run-value.txt")).unwrap_or_default();
    let xml = std::fs::read_to_string(bak.join("task.xml")).unwrap_or_default();
    !run.contains("tools-rust") && !xml.contains("teams-caption-watchdog.exe")
}

#[cfg(windows)]
mod win_impl {
    use super::*;
    use crate::autostart;
    use crate::paths;
    use std::fs;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn run_schtasks_capture(args: &[&str]) -> Result<String, String> {
        let out = Command::new("schtasks.exe")
            .args(args)
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("启动 schtasks.exe 失败：{e}"))?;
        if !out.status.success() {
            return Err(format!("schtasks 返回错误码 {:?}", out.status.code()));
        }
        // schtasks /XML emits UTF-16LE (possibly with BOM); decode either UTF-16LE or UTF-8.
        let b = &out.stdout;
        if b.len() >= 2 && ((b[0] == 0xFF && b[1] == 0xFE) || b[1] == 0) {
            let start = if b[0] == 0xFF && b[1] == 0xFE { 2 } else { 0 };
            let u16s: Vec<u16> = b[start..]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .take_while(|&u| u != 0)
                .collect();
            Ok(String::from_utf16_lossy(&u16s))
        } else {
            Ok(String::from_utf8_lossy(b).trim_matches('\0').to_string())
        }
    }

    fn write_utf16_bom(path: &Path, text: &str) -> Result<(), String> {
        let mut bytes = vec![0xFFu8, 0xFEu8];
        for u in text.encode_utf16() {
            bytes.extend_from_slice(&u.to_le_bytes());
        }
        fs::write(path, bytes).map_err(|e| format!("写入 {} 失败：{e}", path.display()))
    }

    /// Back up an existing non-Rust autostart setup before switching (never overwrites a clean Python backup).
    pub fn backup_existing_autostart(install_dir: &Path) -> Result<(), String> {
        if let Some(prev) = find_valid_backup(install_dir) {
            if backup_is_python_config(&prev) {
                paths::note(&format!(
                    "keeping existing Python backup at {}",
                    prev.display()
                ));
                return Ok(());
            }
        }
        let run_val = unsafe { autostart::read_run_value() }.unwrap_or_default();
        let xml = run_schtasks_capture(&["/Query", "/TN", &autostart::task_name(), "/XML"])
            .unwrap_or_default();
        if run_val.is_empty() && xml.trim().is_empty() {
            return Ok(()); // Nothing previous to back up.
        }
        let stamp = {
            use chrono::Local;
            Local::now().format("%Y%m%d-%H%M%S").to_string()
        };
        let bak = install_dir.join(format!("backup-{stamp}"));
        fs::create_dir_all(&bak).map_err(|e| format!("创建备份目录失败：{e}"))?;
        if !run_val.is_empty() {
            fs::write(bak.join("run-value.txt"), &run_val)
                .map_err(|e| format!("写备份 Run 值失败：{e}"))?;
        }
        fs::write(
            bak.join("run-value-existed.txt"),
            if run_val.is_empty() { "0" } else { "1" },
        )
        .map_err(|e| format!("写备份标记失败：{e}"))?;
        if !xml.trim().is_empty() {
            write_utf16_bom(&bak.join("task.xml"), &xml)?;
        }
        fs::write(
            install_dir.join("latest-backup.txt"),
            bak.to_string_lossy().as_bytes(),
        )
        .map_err(|e| format!("写 latest-backup.txt 失败：{e}"))?;
        Ok(())
    }

    pub fn install_dir_exe_path() -> PathBuf {
        default_install_dir().join(DEFAULT_INSTALLED_EXE_NAME)
    }

    pub fn install_to_local() -> Result<PathBuf, String> {
        let current = std::env::current_exe().map_err(|e| format!("获取当前程序路径失败：{e}"))?;
        let dir = default_install_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("无法创建安装目录 {}：{e}", dir.display()))?;
        backup_existing_autostart(&dir)?;

        let dest = install_dir_exe_path();
        let same_file =
            current.to_string_lossy().to_lowercase() == dest.to_string_lossy().to_lowercase();
        if !same_file {
            fs::copy(&current, &dest)
                .map_err(|e| format!("复制程序到 {} 失败：{e}", dest.display()))?;
        }
        autostart::set_enabled(true, &dest)?;
        paths::note(&format!("installed single exe to {}", dest.display()));
        Ok(dest)
    }

    /// Restore Run value + Scheduled Task from a backup directory (using schtasks /XML, no PowerShell).
    fn run_st(args: &[&str]) -> Result<std::process::ExitStatus, String> {
        autostart::run_schtasks(args).map_err(|e| format!("调用 schtasks 失败：{e}"))
    }

    pub fn rollback_to_backup(bak: &Path) -> Result<(), String> {
        let existed = fs::read_to_string(bak.join("run-value-existed.txt")).unwrap_or_default();
        let existed = existed.trim() == "1";
        let run_val = fs::read_to_string(bak.join("run-value.txt")).unwrap_or_default();
        unsafe {
            autostart::write_run_value_raw(if existed && !run_val.trim().is_empty() {
                Some(&run_val)
            } else {
                None
            })?
        };

        let task_xml = bak.join("task.xml");
        if task_xml.exists() {
            let p = task_xml.to_string_lossy().to_string();
            let st = run_st(&["/Create", "/TN", &autostart::task_name(), "/XML", &p, "/F"])?;
            if !st.success() {
                return Err("恢复计划任务失败（备份 XML 无法导入）".to_string());
            }
            let _ = run_st(&["/Change", "/TN", &autostart::task_name(), "/ENABLE"]);
        } else {
            // Only Run value existed: run the backed-up command via schtasks fallback task.
            if existed && !run_val.trim().is_empty() {
                let st = run_st(&[
                    "/Create",
                    "/TN",
                    &autostart::task_name(),
                    "/TR",
                    run_val.trim(),
                    "/SC",
                    "ONLOGON",
                    "/F",
                ])?;
                if !st.success() {
                    paths::note("rollback: task recreation failed but HKCU Run value was restored");
                }
            }
        }
        paths::note(&format!(
            "restored previous autostart from backup {}",
            bak.display()
        ));
        Ok(())
    }

    /// Spawn a detached hidden cmd script that waits ~2s (`ping` works with null stdin unlike `timeout`)
    /// so this Rust process can exit and release its single-instance mutex before follow-up actions run.
    pub fn run_delayed_hidden(script_after_wait: &str) {
        use std::os::windows::process::CommandExt as _;
        let full = format!("/c ping -n 3 127.0.0.1 >nul & {script_after_wait}");
        let _ = Command::new("cmd.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .raw_arg(full)
            .spawn();
    }

    pub fn schedule_run_task_delayed() {
        run_delayed_hidden(&format!(
            "schtasks /Run /TN {} >nul 2>&1",
            autostart::task_name()
        ));
    }

    pub fn schedule_run_raw_delayed(raw_cmd: &str) {
        run_delayed_hidden(&format!("start \"\" {raw_cmd}"));
    }

    /// Remove autostart + delete scheduled task. Returns whether program files were scheduled for deletion.
    pub fn uninstall_now() -> Result<(bool, String), String> {
        let current = std::env::current_exe().map_err(|e| format!("获取程序路径失败：{e}"))?;
        let dir = default_install_dir();
        autostart::clear_autostart()?;
        let in_fixed = is_in_dir(&current, &dir);
        if in_fixed {
            let exe_s = current.to_string_lossy().to_string();
            // Delete exe and then remove now-empty program directory (keep caption files in parent!).
            run_delayed_hidden(&format!(
                "del /f /q \"{exe_s}\" >nul 2>&1 & rd /s /q \"{}\" >nul 2>&1",
                dir.to_string_lossy()
            ));
            Ok((true, dir.to_string_lossy().to_string()))
        } else {
            Ok((false, current.to_string_lossy().to_string()))
        }
    }
}

#[cfg(windows)]
pub use win_impl::*;

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn install_location_case_insensitive_and_menu_states() {
        let dir = PathBuf::from(r"C:\Users\Alice\Documents\TeamsCaptions\tools-rust");
        let inside = PathBuf::from(
            r"c:\users\alice\documents\teamscaptions\tools-rust\TeamsCaptionAssistant.exe",
        );
        let outside = PathBuf::from(r"C:\Users\Alice\Downloads\TeamsCaptionAssistant.exe");
        assert!(is_in_dir(&inside, &dir));
        assert!(!is_in_dir(&outside, &dir));

        let (t1, en1) = install_menu_state(&outside, &dir);
        assert!(en1 && t1.contains("安装到本机"));
        let (t2, en2) = install_menu_state(&inside, &dir);
        assert!(!en2 && t2.contains("已安装"));

        assert_eq!(rollback_menu_state(true), ("恢复之前的版本…", true));
        assert!(!rollback_menu_state(false).1);
        assert!(uninstall_menu_text().contains("保留") || uninstall_menu_text().contains("卸载"));
        // Disallowed jargon must not appear in new menu labels
        for t in [t1, t2, uninstall_menu_text(), rollback_menu_state(true).0] {
            for bad in ["watchdog", "->", "转录", "录制器"] {
                assert!(!t.contains(bad), "label {t} contains {bad}");
            }
        }
    }

    #[test]
    fn backup_detection_and_python_config_check() {
        let base = std::env::temp_dir().join(format!("tcr_bak_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let bak = base.join("backup-20260101-120000");
        fs::create_dir_all(&bak).unwrap();
        assert!(find_valid_backup(&base).is_none());
        fs::write(
            base.join("latest-backup.txt"),
            bak.to_string_lossy().as_bytes(),
        )
        .unwrap();
        assert!(find_valid_backup(&base).is_none()); // metadata file still missing
        fs::write(bak.join("run-value-existed.txt"), "1").unwrap();
        fs::write(
            bak.join("run-value.txt"),
            r#""C:\Python314\pythonw.exe" "C:\cap\caption_watchdog.py""#,
        )
        .unwrap();
        assert!(find_valid_backup(&base).is_some());
        assert!(backup_is_python_config(&bak));
        // Polluted backup pointing to rust exe is not a clean Python config
        fs::write(
            bak.join("task.xml"),
            "<Command>C:\\tools-rust\\teams-caption-watchdog.exe</Command>",
        )
        .unwrap();
        assert!(!backup_is_python_config(&bak));
        let _ = fs::remove_dir_all(&base);
    }
}
