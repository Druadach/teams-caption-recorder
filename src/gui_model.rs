//! Pure view-model strings and transcript preview helpers for the GUI panel.

use crate::tray_model::TrayStatus;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// Status headline shown in the compact top banner.
pub fn gui_headline(status: TrayStatus) -> &'static str {
    match status {
        TrayStatus::Idle => "Teams字幕未开启",
        TrayStatus::Recording => "正在记录字幕",
        TrayStatus::PausedIdle => "监听已暂停",
        TrayStatus::PausedRecording => "本次记录中，散会后暂停",
    }
}

/// One-line hint beside/below the banner headline.
pub fn gui_subline(status: TrayStatus, detail: Option<&str>) -> String {
    match status {
        TrayStatus::Idle => {
            "在 Teams 会议里开启「实时字幕」后，会自动开始记录到字幕文件。".to_string()
        }
        TrayStatus::Recording => match detail {
            Some(d) if !d.is_empty() => format!("正在写入：{d}"),
            _ => "正在将字幕实时写入字幕文件。".to_string(),
        },
        TrayStatus::PausedIdle => {
            "已暂停监听，开会时不会自动开始；需要时点右侧「恢复监听」。".to_string()
        }
        TrayStatus::PausedRecording => {
            "本次正在写的文件继续到会议结束，后续开会暂停监听；点右侧「恢复监听」取消暂停。"
                .to_string()
        }
    }
}

/// Read the last `max_lines` non-empty lines from the end of a transcript file.
/// Seeks near EOF and reads at most `max_bytes` bytes, so huge files stay cheap.
pub fn read_transcript_tail(path: &Path, max_lines: usize, max_bytes: u64) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len == 0 {
        return None;
    }
    let start = len.saturating_sub(max_bytes);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.take(max_bytes).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let body = if start > 0 {
        // Drop leading partial line when we seeked mid-file.
        match text.find('\n') {
            Some(i) => &text[i + 1..],
            None => &text[..],
        }
    } else {
        &text[..]
    };
    let lines: Vec<&str> = body
        .lines()
        .map(|l| l.trim_end_matches('\r').trim())
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return None;
    }
    let skip = lines.len().saturating_sub(max_lines);
    Some(lines[skip..].join("\r\n"))
}

pub const DEFAULT_W: f32 = 880.0;
pub const DEFAULT_H: f32 = 660.0;
pub const MIN_W: f32 = 700.0;
pub const MIN_H: f32 = 470.0;

/// Logical rect (x, y, width, height).
pub type Rect4 = (f32, f32, f32, f32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanelLayout {
    pub banner: Rect4,
    pub pause_btn: Rect4,
    pub save_label: Rect4,
    pub save_path: Rect4,
    pub change_dir_btn: Rect4,
    pub open_dir_btn: Rect4,
    pub card: Rect4,
    pub title_rect: Rect4,
    pub lines_info_rect: Rect4,
    pub search_btn: Rect4,
    pub copy_btn: Rect4,
    pub auto_scroll_btn: Rect4,
    pub auto_scroll_track: Rect4,
    pub latest_btn: Rect4,
    pub search_input: Rect4,
    pub search_prev_btn: Rect4,
    pub search_next_btn: Rect4,
    pub search_count_text: Rect4,
    pub search_close_btn: Rect4,
    pub edit_rect: Rect4,
    pub autostart_track: Rect4,
    pub autostart_label: Rect4,
    pub autostart_hit: Rect4,
    pub footer_hint: Rect4,
}

/// Compute responsive layout for logical client size `(lw, lh)` (pixels / DPI scale).
/// Preview edit rect absorbs all extra width and height when the window is resized.
pub fn compute_layout(lw: f32, lh: f32, search_open: bool) -> PanelLayout {
    let lw = lw.max(600.0);
    let lh = lh.max(420.0);

    // Compact status banner (merged header + status card).
    let banner: Rect4 = (20.0, 14.0, lw - 40.0, 76.0);
    let pause_btn: Rect4 = (
        banner.0 + banner.2 - 18.0 - 132.0,
        banner.1 + 18.0,
        132.0,
        40.0,
    );

    // Lightweight save-directory line (no thick card).
    let open_dir_btn: Rect4 = (lw - 20.0 - 96.0, 100.0, 96.0, 26.0);
    let change_dir_btn: Rect4 = (open_dir_btn.0 - 8.0 - 84.0, 100.0, 84.0, 26.0);
    let save_label: Rect4 = (20.0, 98.0, 64.0, 30.0);
    let save_path: Rect4 = (88.0, 98.0, (change_dir_btn.0 - 14.0 - 88.0).max(80.0), 30.0);

    // Full transcript card takes every remaining vertical pixel above footer.
    let card_y = 134.0;
    let card_h = (lh - card_y - 48.0).max(170.0);
    let card: Rect4 = (20.0, card_y, lw - 40.0, card_h);
    let title_rect: Rect4 = (card.0 + 14.0, card_y + 9.0, 78.0, 28.0);
    let lines_info_rect: Rect4 = (
        title_rect.0 + title_rect.2 + 4.0,
        card_y + 11.0,
        104.0,
        26.0,
    );

    // Header toolbar on the right of card header (from right to left).
    let ty = card_y + 11.0;
    let inner_right = card.0 + card.2 - 14.0;
    let latest_btn: Rect4 = (inner_right - 78.0, ty, 78.0, 26.0);
    let auto_scroll_btn: Rect4 = (latest_btn.0 - 8.0 - 118.0, ty, 118.0, 26.0);
    let auto_scroll_track: Rect4 = (auto_scroll_btn.0 + 82.0, ty + 4.0, 30.0, 18.0);
    let copy_btn: Rect4 = (auto_scroll_btn.0 - 8.0 - 78.0, ty, 78.0, 26.0);
    let search_btn: Rect4 = (copy_btn.0 - 8.0 - 108.0, ty, 108.0, 26.0);

    // Optional search bar directly below card header.
    let bar_y = card_y + 48.0;
    let sx = card.0 + 14.0;
    let sw_total = card.2 - 28.0;
    let search_input: Rect4 = (sx, bar_y + 4.0, sw_total - 306.0, 26.0);
    let prev_x = search_input.0 + search_input.2 + 8.0;
    let search_prev_btn: Rect4 = (prev_x, bar_y + 4.0, 62.0, 26.0);
    let search_next_btn: Rect4 = (prev_x + 68.0, bar_y + 4.0, 62.0, 26.0);
    let search_count_text: Rect4 = (prev_x + 68.0 + 68.0 + 6.0, bar_y, 60.0, 34.0);
    let search_close_btn: Rect4 = (search_count_text.0 + 66.0, bar_y + 4.0, 56.0, 26.0);

    // Multiline preview EDIT position: expands by 34px when search closed, shrinks cleanly when open.
    let edit_top = if search_open {
        bar_y + 38.0
    } else {
        card_y + 48.0
    };
    let edit_bottom = card_y + card_h - 10.0;
    let edit_rect: Rect4 = (sx, edit_top, sw_total, (edit_bottom - edit_top).max(60.0));

    // Footer: lightweight toggle switch for autostart on left, hint on right.
    let autostart_track: Rect4 = (24.0, lh - 31.0, 34.0, 20.0);
    let autostart_label: Rect4 = (66.0, lh - 35.0, 104.0, 28.0);
    let autostart_hit: Rect4 = (18.0, lh - 36.0, 156.0, 30.0);
    let footer_hint: Rect4 = (lw - 300.0, lh - 35.0, 280.0, 28.0);

    PanelLayout {
        banner,
        pause_btn,
        save_label,
        save_path,
        change_dir_btn,
        open_dir_btn,
        card,
        title_rect,
        lines_info_rect,
        search_btn,
        copy_btn,
        auto_scroll_btn,
        auto_scroll_track,
        latest_btn,
        search_input,
        search_prev_btn,
        search_next_btn,
        search_count_text,
        search_close_btn,
        edit_rect,
        autostart_track,
        autostart_label,
        autostart_hit,
        footer_hint,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelButton {
    Pause,
    Autostart,
    ChangeDir,
    OpenDir,
    Latest,
    Search,
    CopyFull,
    ToggleAutoScroll,
    SearchPrev,
    SearchNext,
    SearchClose,
}

fn inside(r: Rect4, x: f32, y: f32) -> bool {
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

pub fn hit_button(lx: f32, ly: f32, lw: f32, lh: f32, search_open: bool) -> Option<PanelButton> {
    let l = compute_layout(lw, lh, search_open);
    if inside(l.pause_btn, lx, ly) {
        Some(PanelButton::Pause)
    } else if inside(l.autostart_hit, lx, ly) {
        Some(PanelButton::Autostart)
    } else if inside(l.change_dir_btn, lx, ly) {
        Some(PanelButton::ChangeDir)
    } else if inside(l.open_dir_btn, lx, ly) {
        Some(PanelButton::OpenDir)
    } else if inside(l.latest_btn, lx, ly) {
        Some(PanelButton::Latest)
    } else if inside(l.search_btn, lx, ly) {
        Some(PanelButton::Search)
    } else if inside(l.copy_btn, lx, ly) {
        Some(PanelButton::CopyFull)
    } else if inside(l.auto_scroll_btn, lx, ly) {
        Some(PanelButton::ToggleAutoScroll)
    } else if search_open {
        if inside(l.search_prev_btn, lx, ly) {
            Some(PanelButton::SearchPrev)
        } else if inside(l.search_next_btn, lx, ly) {
            Some(PanelButton::SearchNext)
        } else if inside(l.search_close_btn, lx, ly) {
            Some(PanelButton::SearchClose)
        } else {
            None
        }
    } else {
        None
    }
}

/// Case-insensitive non-overlapping match spans as UTF-16 `(start, end)` code-unit offsets,
/// directly usable with `EM_SETSEL` (handles Chinese, ASCII case folding, and surrogate pairs).
pub fn find_matches(text: &str, query: &str) -> Vec<(usize, usize)> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let q_lo: Vec<u16> = query.to_lowercase().encode_utf16().collect();
    if q_lo.is_empty() {
        return Vec::new();
    }
    let mut low_units: Vec<u16> = Vec::new();
    let mut starts: Vec<usize> = Vec::new();
    let mut ends: Vec<usize> = Vec::new();
    let mut orig_pos = 0usize;
    for ch in text.chars() {
        let next_pos = orig_pos + ch.len_utf16();
        for u in ch.to_lowercase().to_string().encode_utf16() {
            low_units.push(u);
            starts.push(orig_pos);
            ends.push(next_pos);
        }
        orig_pos = next_pos;
    }
    let mut out = Vec::new();
    let qlen = q_lo.len();
    if qlen > low_units.len() {
        return out;
    }
    let mut i = 0usize;
    while i + qlen <= low_units.len() {
        if low_units[i..i + qlen] == q_lo[..] {
            out.push((starts[i], ends[i + qlen - 1]));
            i += qlen;
        } else {
            i += 1;
        }
    }
    out
}

/// Pure policy: user pushing wheel away from themselves (positive delta = scrolling up to read
/// earlier lines) turns off auto-scroll-to-bottom so new captions don't yank view back down.
pub fn auto_scroll_after_wheel(current: bool, wheel_delta: i32) -> bool {
    if wheel_delta > 0 {
        false
    } else {
        current
    }
}

/// Read the entire transcript file (up to `max_bytes` from EOF) and normalize to CRLF
/// for Win32 multiline EDIT rendering. Preserves session headers and blank separators.
pub fn read_transcript_full(path: &Path, max_bytes: u64) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len == 0 || max_bytes == 0 {
        return None;
    }
    let start = len.saturating_sub(max_bytes);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut buf = Vec::new();
    f.take(max_bytes).read_to_end(&mut buf).ok()?;
    let raw = String::from_utf8_lossy(&buf);
    let body = if start > 0 {
        match raw.find('\n') {
            Some(i) => &raw[i + 1..],
            None => &raw[..],
        }
    } else {
        &raw[..]
    };
    let trimmed = body.trim_end_matches(['\r', '\n']);
    if trimmed.trim().is_empty() {
        return None;
    }
    Some(trimmed.replace("\r\n", "\n").replace('\n', "\r\n"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn responsive_layout_expands_preview_and_never_overlaps() {
        let base = compute_layout(DEFAULT_W, DEFAULT_H, false);
        let taller = compute_layout(DEFAULT_W, DEFAULT_H + 300.0, false);
        // Preview edit absorbs 100% of added vertical height.
        assert!(((taller.edit_rect.3 - base.edit_rect.3) - 300.0).abs() < 0.01);
        let wider = compute_layout(DEFAULT_W + 200.0, DEFAULT_H, false);
        assert!(((wider.edit_rect.2 - base.edit_rect.2) - 200.0).abs() < 0.01);
        // Search open reduces edit height and stays inside card.
        let with_s = compute_layout(DEFAULT_W, DEFAULT_H, true);
        assert!(with_s.edit_rect.3 < base.edit_rect.3);
        assert!(with_s.edit_rect.1 + with_s.edit_rect.3 <= with_s.card.1 + with_s.card.3);
        // Search controls do not collide and stay inside card.
        assert!(with_s.search_input.0 + with_s.search_input.2 < with_s.search_prev_btn.0);
        assert!(
            with_s.search_close_btn.0 + with_s.search_close_btn.3
                <= with_s.card.0 + with_s.card.2 - 10.0
        );
        // Header tools do not collide with title even at minimum width.
        for (w, h) in [(MIN_W, MIN_H), (DEFAULT_W, DEFAULT_H), (1400.0, 1000.0)] {
            for so in [false, true] {
                let l = compute_layout(w, h, so);
                assert!(l.lines_info_rect.0 + l.lines_info_rect.2 <= l.search_btn.0);
                assert!(l.auto_scroll_btn.0 + l.auto_scroll_btn.2 <= l.latest_btn.0);
                assert!(l.copy_btn.0 + l.copy_btn.2 <= l.auto_scroll_btn.0);
                assert!(l.change_dir_btn.0 + l.change_dir_btn.2 <= l.open_dir_btn.0);
                assert!(l.save_path.0 + l.save_path.2 <= l.change_dir_btn.0);
                assert!(l.pause_btn.0 + l.pause_btn.2 <= l.banner.0 + l.banner.2);
            }
        }
        let l = compute_layout(DEFAULT_W, DEFAULT_H, false);
        let cx = l.pause_btn.0 + l.pause_btn.2 / 2.0;
        let cy = l.pause_btn.1 + l.pause_btn.3 / 2.0;
        assert_eq!(
            hit_button(cx, cy, DEFAULT_W, DEFAULT_H, false),
            Some(PanelButton::Pause)
        );
        assert_eq!(hit_button(700.0, 1010.0, DEFAULT_W, DEFAULT_H, false), None);
    }

    #[test]
    fn search_matches_utf16_offsets_case_and_surrogates() {
        // "😀abc中文abc" with emoji surrogate pair (2 UTF-16 units) and case-insensitive 'ABC'
        let s = "😀abc中文abc";
        let m = find_matches(s, "ABC");
        assert_eq!(m.len(), 2);
        // First match starts after emoji (2 UTF-16 units) -> (2, 5), second after 2+3+2(中文各1单元)=7 -> (7, 10)
        assert_eq!(m, vec![(2, 5), (7, 10)]);
        assert_eq!(find_matches("你好世界你好", "你好"), vec![(0, 2), (4, 6)]);
        assert_eq!(find_matches("aaaa", "aa").len(), 2); // non-overlapping
        assert!(find_matches("abc", "   ").is_empty());
        assert!(find_matches("短", "更长关键词").is_empty());
    }

    #[test]
    fn idle_banner_shows_captions_not_enabled_and_no_meeting_not_open_state() {
        assert_eq!(gui_headline(TrayStatus::Idle), "Teams字幕未开启");
        assert_eq!(gui_headline(TrayStatus::Recording), "正在记录字幕");
        assert_eq!(gui_headline(TrayStatus::PausedIdle), "监听已暂停");
        assert_eq!(
            gui_headline(TrayStatus::PausedRecording),
            "本次记录中，散会后暂停"
        );
        for st in [
            TrayStatus::Idle,
            TrayStatus::Recording,
            TrayStatus::PausedIdle,
            TrayStatus::PausedRecording,
        ] {
            assert!(!gui_headline(st).contains("会议未打开"));
            assert!(!gui_subline(st, None).contains("会议未打开"));
        }
        assert!(gui_subline(TrayStatus::Idle, None).contains("实时字幕"));
    }

    #[test]
    fn auto_scroll_policy_wheel_up_disables_follow() {
        assert!(!auto_scroll_after_wheel(true, 120)); // push wheel away = scroll up to read earlier
        assert!(auto_scroll_after_wheel(true, -120)); // wheel toward user = scroll down: state unchanged
        assert!(!auto_scroll_after_wheel(false, -120)); // never re-enable by itself
    }

    #[test]
    fn headline_and_subline_cover_all_states() {
        for (paused, child) in [(false, false), (false, true), (true, false), (true, true)] {
            let st = TrayStatus::compute(paused, child);
            assert!(!gui_headline(st).is_empty());
            assert!(!gui_subline(st, Some("captions_test.txt")).is_empty());
        }
    }

    #[test]
    fn full_transcript_reads_all_lines_crlf_and_untruncated() {
        let p = std::env::temp_dir().join(format!("tcr_full_test_{}.txt", std::process::id()));
        {
            let mut f = File::create(&p).unwrap();
            write!(f, "=== session 2026-12-28 09:00:00 ===\n").unwrap();
            for i in 0..120 {
                writeln!(f, "[09:00:{i:02}] 第 {i} 行完整字幕内容不会被省略").unwrap();
                if i % 20 == 0 {
                    write!(f, "\n[{i:02}] --- 张三 (100) ---\n\n").unwrap();
                }
            }
        }
        let full = read_transcript_full(&p, 4 * 1024 * 1024).unwrap();
        assert!(full.starts_with("=== session 2026-12-28 09:00:00 ==="));
        assert!(full.contains("第 0 行完整字幕内容"));
        assert!(full.contains("第 119 行完整字幕内容"));
        assert!(full.contains("张三 (100)"));
        assert!(!full.contains("…"), "must not ellipsize lines");
        // No bare LF (Win32 multiline EDIT requires CRLF).
        assert!(!full.replace("\r\n", "").contains('\n'));
        // Byte budget truncation still drops partial first line and ends with last line.
        let part = read_transcript_full(&p, 600).unwrap();
        assert!(part.contains("第 119 行完整字幕内容"));
        assert!(!part.starts_with("=== session"));
        std::fs::remove_file(&p).ok();
    }

    #[test]
    fn transcript_tail_reads_last_lines() {
        let p = std::env::temp_dir().join(format!("tcr_tail_test_{}.txt", std::process::id()));
        {
            let mut f = File::create(&p).unwrap();
            for i in 0..20 {
                writeln!(f, "[10:00:{i:02}] 第 {i} 行字幕内容").unwrap();
            }
            f.flush().unwrap();
        }
        let tail = read_transcript_tail(&p, 3, 120).unwrap();
        let got: Vec<&str> = tail.lines().collect();
        assert_eq!(got.len(), 3, "expected 3 lines, got: {got:?}");
        assert!(
            got[0].contains("第 17 行") || got[0].contains("第 16 行"),
            "unexpected: {tail}"
        );
        assert!(got[2].contains("第 19 行"), "last line mismatch: {tail}");
        std::fs::remove_file(&p).ok();
    }
}
