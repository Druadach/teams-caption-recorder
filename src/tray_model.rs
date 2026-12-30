//! Pure tray status / menu-label formatting (unit-testable without Win32).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayStatus {
    /// Waiting for a meeting/caption window; auto-record active.
    Idle,
    /// Currently supervising a recorder child.
    Recording,
    /// Auto-record paused, no active recorder child.
    PausedIdle,
    /// Auto-record paused, an already-running recorder is finishing its meeting.
    PausedRecording,
}

impl TrayStatus {
    pub fn compute(paused: bool, has_child: bool) -> Self {
        match (paused, has_child) {
            (false, false) => TrayStatus::Idle,
            (false, true) => TrayStatus::Recording,
            (true, false) => TrayStatus::PausedIdle,
            (true, true) => TrayStatus::PausedRecording,
        }
    }
}

/// Disabled top line in the tray menu: plain Chinese, tells the user what happens next.
pub fn status_label(status: TrayStatus, _detail: Option<&str>) -> String {
    match status {
        TrayStatus::Idle => "当前状态：待命（开会自动记录字幕）".to_string(),
        TrayStatus::Recording => "当前状态：正在记录会议字幕".to_string(),
        TrayStatus::PausedIdle => "当前状态：已暂停（开会不会自动记录）".to_string(),
        TrayStatus::PausedRecording => "当前状态：本次仍在记录（已暂停后续自动记录）".to_string(),
    }
}

/// Single-line tooltip shown on hover.
pub fn tooltip_text(status: TrayStatus, _label: &str) -> String {
    let base = match status {
        TrayStatus::Idle => "Teams 字幕助手：正在待命，开会自动记录字幕",
        TrayStatus::Recording => "Teams 字幕助手：正在记录字幕",
        TrayStatus::PausedIdle => "Teams 字幕助手：已暂停（右键可恢复）",
        TrayStatus::PausedRecording => "Teams 字幕助手：本次字幕记录中（后续自动记录已暂停）",
    };
    truncate_utf16(base, 127)
}

pub fn pause_menu_text(paused: bool) -> &'static str {
    if paused {
        "恢复监听"
    } else {
        "暂停监听"
    }
}

/// Second action menu item: points at the file currently being written when recording.
pub fn latest_file_menu_text(has_child: bool) -> &'static str {
    if has_child {
        "打开本次字幕文件"
    } else {
        "打开最新字幕文件"
    }
}

/// Exit menu item: only mentions stopping a recording when one is actually running.
pub fn exit_menu_text(has_child: bool) -> &'static str {
    if has_child {
        "退出字幕助手（停止本次记录）"
    } else {
        "退出字幕助手"
    }
}

/// Convert to a NUL-terminated UTF-16 Vec that never exceeds `max_units` UTF-16
/// code units (never splitting a surrogate pair).
pub fn to_wide_truncated(s: &str, max_units: usize) -> Vec<u16> {
    let mut out = Vec::new();
    for ch in s.chars() {
        let n = ch.len_utf16();
        if out.len() + n > max_units {
            break;
        }
        let mut buf = [0u16; 2];
        out.extend_from_slice(ch.encode_utf16(&mut buf));
    }
    out.push(0);
    out
}

fn truncate_utf16(s: &str, max_units: usize) -> String {
    let w = to_wide_truncated(s, max_units);
    String::from_utf16_lossy(&w[..w.len().saturating_sub(1)])
}

/// Decide whether the main panel should pop up on process start.
/// Manual launches (no `--background`) always open the panel; login autostart passes
/// `--background` so it stays quietly in the tray unless an explicit open marker exists.
pub fn should_open_panel_on_start(has_background_flag: bool, has_open_marker: bool) -> bool {
    !has_background_flag || has_open_marker
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_matrix() {
        assert_eq!(TrayStatus::compute(false, false), TrayStatus::Idle);
        assert_eq!(TrayStatus::compute(false, true), TrayStatus::Recording);
        assert_eq!(TrayStatus::compute(true, false), TrayStatus::PausedIdle);
        assert_eq!(TrayStatus::compute(true, true), TrayStatus::PausedRecording);
    }

    #[test]
    fn labels_and_pause_toggle() {
        assert_eq!(pause_menu_text(false), "暂停监听");
        assert_eq!(pause_menu_text(true), "恢复监听");
        assert_eq!(latest_file_menu_text(true), "打开本次字幕文件");
        assert_eq!(latest_file_menu_text(false), "打开最新字幕文件");
        assert_eq!(exit_menu_text(true), "退出字幕助手（停止本次记录）");
        assert_eq!(exit_menu_text(false), "退出字幕助手");
    }

    #[test]
    fn user_visible_labels_have_no_jargon() {
        for (paused, has_child) in [(false, false), (false, true), (true, false), (true, true)] {
            let st = TrayStatus::compute(paused, has_child);
            let label = status_label(st, Some("captions_20261228_101500.txt"));
            let tip = tooltip_text(st, &label);
            assert!(tip.encode_utf16().count() <= 127);
            for text in [
                label.as_str(),
                tip.as_str(),
                pause_menu_text(paused),
                latest_file_menu_text(has_child),
                exit_menu_text(has_child),
            ] {
                for bad in ["watchdog", "->", "转录", "录制器", "待机中"] {
                    assert!(!text.contains(bad), "jargon {bad} found in: {text}");
                }
            }
        }
    }

    #[test]
    fn wide_truncation_respects_utf16_limit_and_surrogates() {
        let v = to_wide_truncated("ab\u{1F600}c", 4);
        assert_eq!(v.last().copied(), Some(0));
        assert_eq!(v.len(), 5);
        assert_eq!(String::from_utf16(&v[..4]).unwrap(), "ab\u{1F600}");

        let v2 = to_wide_truncated("ab\u{1F600}c", 3);
        assert_eq!(&v2[..], &[97, 98, 0]);
    }

    #[test]
    fn manual_start_opens_panel_background_stays_silent() {
        assert!(super::should_open_panel_on_start(false, false));
        assert!(!super::should_open_panel_on_start(true, false));
        assert!(super::should_open_panel_on_start(true, true));
    }
}
