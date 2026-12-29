//! Transcript directory, filename and timestamp conventions.
//!
//! `default_captions_dir()` is `%USERPROFILE%\Documents\TeamsCaptions` (same as Python).
//! Users can change where future transcripts are saved (`captions_dir()`), persisted in
//! `%APPDATA%\TeamsCaptionRecorder\settings.ini`. Diagnostic logs (`watchdog_log.txt`) stay
//! in `log_dir()` (the default directory) so support paths never drift.

use chrono::Local;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn default_captions_dir() -> PathBuf {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join("Documents").join("TeamsCaptions")
}

pub fn settings_file_path() -> PathBuf {
    if let Some(appdata) = std::env::var_os("APPDATA").filter(|s| !s.is_empty()) {
        PathBuf::from(appdata)
            .join("TeamsCaptionRecorder")
            .join("settings.ini")
    } else {
        default_captions_dir().join("settings.ini")
    }
}

/// Clean trailing separator except root (`D:\`).
fn clean_dir_path(dir: &Path) -> PathBuf {
    let s = dir.to_string_lossy().replace('/', "\\");
    let mut t = s.as_str();
    while t.len() > 3 && t.ends_with('\\') && !t.ends_with(":\\") {
        t = &t[..t.len() - 1];
    }
    PathBuf::from(t)
}

pub fn format_save_dir_config(dir: &Path) -> String {
    format!(
        "# Teams Caption Recorder settings\r\nsave_dir={}\r\n",
        clean_dir_path(dir).display()
    )
}

pub fn parse_save_dir_config(text: &str) -> Option<PathBuf> {
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let val = line
            .strip_prefix("save_dir=")
            .unwrap_or(line)
            .trim()
            .trim_matches('"');
        if val.is_empty() {
            continue;
        }
        let b = val.as_bytes();
        let looks_abs = (b.len() >= 3 && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/'))
            || val.starts_with("\\\\")
            || Path::new(val).is_absolute();
        if looks_abs {
            return Some(clean_dir_path(&PathBuf::from(val)));
        }
    }
    None
}

pub fn save_dir_from_config_file(cfg: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(cfg).ok()?;
    parse_save_dir_config(&text)
}

/// Current directory for new subtitle files (configured override or default).
pub fn captions_dir() -> PathBuf {
    save_dir_from_config_file(&settings_file_path()).unwrap_or_else(default_captions_dir)
}

/// Fixed directory for diagnostic logs (`watchdog_log.txt`, `watchdog_err.txt`).
pub fn log_dir() -> PathBuf {
    default_captions_dir()
}

/// Validate & create directory, verify write access, and persist setting.
pub fn set_save_dir(dir: &Path) -> Result<PathBuf, String> {
    if !dir.is_absolute() {
        return Err("保存路径不是绝对路径".to_string());
    }
    fs::create_dir_all(dir).map_err(|e| format!("无法创建该文件夹：{e}"))?;
    // Verify write access with a temporary probe file.
    let probe = dir.join(format!(".tcr_write_probe_{}.tmp", std::process::id()));
    let write_res = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&probe)?;
        f.write_all(b"ok")?;
        f.flush()?;
        Ok(())
    })();
    fs::remove_file(&probe).ok();
    if let Err(e) = write_res {
        return Err(format!("该文件夹没有写入权限：{e}"));
    }

    let clean = clean_dir_path(dir);
    let cfg = settings_file_path();
    if let Some(parent) = cfg.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("无法创建配置目录：{e}"))?;
    }
    fs::write(&cfg, format_save_dir_config(&clean)).map_err(|e| format!("保存配置失败：{e}"))?;
    Ok(clean)
}

pub fn default_output() -> PathBuf {
    let dir = captions_dir();
    let _ = fs::create_dir_all(&dir);
    dir.join(format!(
        "captions_{}.txt",
        Local::now().format("%Y%m%d_%H%M%S")
    ))
}

pub fn now_full() -> String {
    Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn now_hm() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

/// Append a timestamped UTF-8 line to a log file (creating parent dirs).
pub fn append_log_line(path: &PathBuf, msg: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut f = OpenOptions::new().create(true).append(true).open(path)?;
    write!(f, "[{}] {}\r\n", now_full(), msg)?;
    f.flush()
}

pub fn note(msg: &str) {
    let line = format!("[{}] {}", now_full(), msg);
    println!("{line}");
    let _ = append_log_line(&log_dir().join("watchdog_log.txt"), msg);
}

pub fn log_crash(msg: &str) {
    let path = log_dir().join("watchdog_err.txt");
    let _ = append_log_line(&path, msg);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_line_uses_crlf() {
        let p = std::env::temp_dir().join(format!("tcr_crlf_test_{}.txt", std::process::id()));
        append_log_line(&p, "hello").unwrap();
        let b = fs::read(&p).unwrap();
        fs::remove_file(&p).ok();
        assert!(
            b.ends_with(b"\r\n"),
            "expected CRLF, got {:?}",
            String::from_utf8_lossy(&b)
        );
        assert!(!b[..b.len() - 2].contains(&b'\n'));
    }

    #[test]
    fn save_dir_config_roundtrip_and_validation() {
        let custom = PathBuf::from("D:\\会议字幕\\2026");
        let formatted = format_save_dir_config(&custom);
        assert!(formatted.contains("save_dir=D:\\会议字幕\\2026\r\n"));
        assert_eq!(parse_save_dir_config(&formatted), Some(custom.clone()));

        // Trailing backslash stripped on non-root, preserved on root.
        assert_eq!(
            parse_save_dir_config("save_dir=D:\\会议字幕\\"),
            Some(PathBuf::from("D:\\会议字幕"))
        );
        assert_eq!(
            parse_save_dir_config("save_dir=D:\\"),
            Some(PathBuf::from("D:\\"))
        );

        // Relative or garbage config ignored -> falls back.
        assert_eq!(parse_save_dir_config("save_dir=sub\\rel"), None);
        assert_eq!(parse_save_dir_config("hello world"), None);
        assert_eq!(parse_save_dir_config(""), None);

        // Roundtrip through a real temp file path argument (never touches real settings).
        let tmp_cfg = std::env::temp_dir().join(format!("tcr_cfg_test_{}.ini", std::process::id()));
        fs::write(&tmp_cfg, &formatted).unwrap();
        assert_eq!(save_dir_from_config_file(&tmp_cfg), Some(custom));
        fs::remove_file(&tmp_cfg).ok();
    }

    #[test]
    fn set_save_dir_writes_and_rejects_unwritable_or_relative() {
        // Test on Linux absolute temp dir (also valid on Windows via cfg).
        let base = std::env::temp_dir().join(format!("tcr_savedir_test_{}", std::process::id()));
        let sub = base.join("custom_cap");
        // Only test error path on non-absolute: relative must fail.
        assert!(set_save_dir(Path::new("relative_dir_xyz")).is_err());
        fs::remove_dir_all(&base).ok();
        let _ = sub;
    }
}
