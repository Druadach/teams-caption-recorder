//! Teams window / live-caption detection shared by the recorder and watchdog.
//!
//! Port of `teams_windows.py`: titles are only a fast-path hint; windows are
//! classified primarily by their UI Automation content (caption controls vs.
//! call controls).

use crate::element::Element;
use std::time::{Duration, Instant};

pub const WALK_TIME_BUDGET_SECS: u64 = 15;

pub const CAPTION_HINTS: [&str; 6] = [
    "caption",
    "captions",
    "subtitle",
    "subtitles",
    "字幕",
    "辅助字幕",
];
pub const POPOUT_HINTS: [&str; 2] = ["pinned window", "固定窗口"];

pub const TEAMS_MARKER: &str = "microsoft teams";
pub const TEAMS_CLASS: &str = "TeamsWebView";

pub const CAPTION_AID_PREFIXES: [&str; 2] = ["captions-", "closed-captions"];
pub const CAPTION_NAME_HINTS: [&str; 3] = ["caption", "subtitle", "字幕"];
pub const CALL_AID_HINTS: [&str; 9] = [
    "hangup-button",
    "call-duration",
    "raisehands-button",
    "roster-button",
    "share-button",
    "microphone-button",
    "video-button",
    "screensharing-control-button",
    "callingbuttons-showmorebtn",
];

pub const NOISE_LINES: [&str; 9] = [
    "Untitled",
    "Open in split screen",
    "Captions",
    "Caption",
    "Live captions",
    "Live Captions",
    "Meeting captions",
    "字幕",
    "辅助字幕",
];

pub fn is_caption_title(name: &str) -> bool {
    let low = name.to_lowercase();
    CAPTION_HINTS.iter().any(|k| low.contains(k))
}

pub fn is_popout_title(name: &str) -> bool {
    let low = name.to_lowercase();
    POPOUT_HINTS.iter().any(|k| low.contains(k))
}

pub fn is_candidate_window<E: Element>(w: &E) -> bool {
    let name = w.name().to_lowercase();
    let cls = w.class_name();
    name.contains(TEAMS_MARKER) || cls == TEAMS_CLASS
}

pub fn iter_candidate_windows<E: Element>(children: Vec<E>) -> Vec<E> {
    children.into_iter().filter(is_candidate_window).collect()
}

/// Result of one tree walk: caption lines + caption/call markers.
pub struct CollectResult {
    pub lines: Vec<String>,
    pub has_captions: bool,
    pub has_call: bool,
}

/// One tree walk returning caption text and caption/call markers.
pub fn collect<E: Element>(win: &E) -> CollectResult {
    let mut out = CollectResult {
        lines: Vec::new(),
        has_captions: false,
        has_call: false,
    };
    let start = Instant::now();
    let budget = Duration::from_secs(WALK_TIME_BUDGET_SECS);
    walk(win, 0, start, budget, &mut out);
    out.lines.retain(|l| !NOISE_LINES.contains(&l.as_str()));
    out
}

fn walk<E: Element>(
    c: &E,
    depth: usize,
    start: Instant,
    budget: Duration,
    out: &mut CollectResult,
) {
    if depth > 30 || start.elapsed() > budget {
        return;
    }
    let kids = c.children();
    for k in kids {
        let aid = k.automation_id().to_lowercase();
        if !out.has_captions {
            if CAPTION_AID_PREFIXES.iter().any(|p| aid.starts_with(p)) {
                out.has_captions = true;
            } else {
                let nm = k.name().trim().to_lowercase();
                if CAPTION_NAME_HINTS.iter().any(|h| nm.contains(h)) {
                    out.has_captions = true;
                }
            }
        }
        if !out.has_call && CALL_AID_HINTS.iter().any(|h| aid.contains(h)) {
            out.has_call = true;
        }
        if k.is_text() {
            let n = k.name();
            let trimmed = n.trim();
            if trimmed.chars().count() >= 2 {
                out.lines.push(trimmed.to_string());
            }
        } else {
            walk(&k, depth + 1, start, budget, out);
        }
    }
}

/// Reason an active window was selected: `"captions"` or `"meeting"`.
pub const REASON_CAPTIONS: &str = "captions";
pub const REASON_MEETING: &str = "meeting";

/// Find a window worth recording: caption title fast path, then pop-out with
/// captions, then first caption-bearing fallback, then a window with call controls.
///
/// `probe(handle)` throttles expensive content walks; `None` probes every time.
pub fn find_active<E: Element>(
    children: Vec<E>,
    mut probe: Option<&mut dyn FnMut(Option<i64>) -> bool>,
) -> Option<(E, &'static str)> {
    let mut caps_fallback: Option<(E, &'static str)> = None;
    for w in iter_candidate_windows(children) {
        let name = w.name();
        if is_caption_title(&name) {
            return Some((w, REASON_CAPTIONS));
        }
        if let Some(p) = probe.as_deref_mut() {
            if !p(w.native_handle()) {
                continue;
            }
        }
        let r = collect(&w);
        if r.has_captions {
            if is_popout_title(&name) {
                return Some((w, REASON_CAPTIONS));
            }
            if caps_fallback.is_none() {
                caps_fallback = Some((w, REASON_CAPTIONS));
            }
        } else if r.has_call && caps_fallback.is_none() {
            caps_fallback = Some((w, REASON_MEETING));
        }
    }
    caps_fallback
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{call_bar, caption_group, FakeWindow};

    #[test]
    fn caption_title_keywords() {
        assert!(is_caption_title("辅助字幕 | Foo | Microsoft Teams"));
        assert!(is_caption_title("Captions | Bar | Microsoft Teams"));
        assert!(!is_caption_title("Contoso Planning | Microsoft Teams"));
        assert!(!is_caption_title(
            "Contoso Planning | Microsoft Teams | Pinned window"
        ));
    }

    #[test]
    fn popout_title_keywords() {
        assert!(is_popout_title("Foo | Microsoft Teams | Pinned window"));
        assert!(is_popout_title("会议 | 固定窗口"));
        assert!(!is_popout_title("Foo | Microsoft Teams"));
    }

    #[test]
    fn docked_captions_detected_by_content() {
        let win = FakeWindow::new(
            "Contoso Planning | Microsoft Teams",
            [call_bar(), caption_group(5)].concat(),
            1,
        );
        let r = collect(&win);
        assert!(r.has_captions && r.has_call);
    }

    #[test]
    fn popout_detected_by_content() {
        let win = FakeWindow::new(
            "Contoso Planning | Microsoft Teams | Pinned window",
            caption_group(5),
            2,
        );
        let r = collect(&win);
        assert!(r.has_captions && !r.has_call);
    }

    #[test]
    fn popout_without_captions_is_not_a_source() {
        let mut children = Vec::new();
        children.push(crate::test_support::FakeControl::text("Untitled"));
        let win = FakeWindow::new("Foo | Microsoft Teams | Pinned window", children, 3);
        let r = collect(&win);
        assert!(!r.has_captions && !r.has_call);
    }

    #[test]
    fn plain_teams_window_ignored() {
        let win = FakeWindow::new(
            "Microsoft Teams",
            vec![crate::test_support::FakeControl::text("Chat")],
            4,
        );
        let r = collect(&win);
        assert!(!r.has_captions && !r.has_call);
    }

    #[test]
    fn caption_source_follows_popout() {
        let meeting_with_caps = FakeWindow::new(
            "Contoso Planning | Microsoft Teams",
            [call_bar(), caption_group(5)].concat(),
            1,
        );
        let popout = FakeWindow::new(
            "Contoso Planning | Microsoft Teams | Pinned window",
            caption_group(5),
            2,
        );
        let meeting_without_caps =
            FakeWindow::new("Contoso Planning | Microsoft Teams", call_bar(), 1);

        let during = vec![meeting_with_caps.clone()];
        let after = vec![meeting_without_caps, popout.clone()];

        let (w, reason) = find_active(during, None).unwrap();
        assert_eq!(reason, REASON_CAPTIONS);
        assert_eq!(w.native_handle(), Some(1));

        let (w, reason) = find_active(after, None).unwrap();
        assert_eq!(reason, REASON_CAPTIONS);
        assert_eq!(w.native_handle(), Some(2));
    }

    #[test]
    fn popout_preferred_over_meeting_captions() {
        let meeting = FakeWindow::new(
            "Contoso Planning | Microsoft Teams",
            [call_bar(), caption_group(5)].concat(),
            1,
        );
        let popout = FakeWindow::new(
            "Contoso Planning | Microsoft Teams | Pinned window",
            caption_group(5),
            2,
        );
        let (w, _) = find_active(vec![meeting, popout], None).unwrap();
        assert_eq!(w.native_handle(), Some(2));
    }

    #[test]
    fn no_source_when_meeting_gone() {
        assert!(find_active(Vec::<FakeWindow>::new(), None).is_none());
    }

    #[test]
    fn meeting_without_captions_yet_still_detected() {
        let win = FakeWindow::new("Join | Microsoft Teams", call_bar(), 1);
        let (w, reason) = find_active(vec![win], None).unwrap();
        assert_eq!(w.native_handle(), Some(1));
        assert_eq!(reason, REASON_MEETING);
    }

    #[test]
    fn join_screen_title_alone_is_not_enough() {
        let win = FakeWindow::new(
            "Meeting join | Contoso Planning | Microsoft Teams",
            vec![crate::test_support::FakeControl::pane("Join now")],
            1,
        );
        assert!(find_active(vec![win], None).is_none());
    }

    #[test]
    fn probe_throttling_skips_content_walk() {
        let win = FakeWindow::new("Join | Microsoft Teams", call_bar(), 1);
        let mut called = 0;
        let mut probe = |h: Option<i64>| {
            assert_eq!(h, Some(1));
            called += 1;
            false
        };
        assert!(find_active(vec![win], Some(&mut probe)).is_none());
        assert_eq!(called, 1);
    }

    #[test]
    fn noise_and_short_lines_filtered() {
        let win = FakeWindow::new(
            "辅助字幕 | X | Microsoft Teams",
            vec![
                crate::test_support::FakeControl::text("字幕"),
                crate::test_support::FakeControl::text("a"),
                crate::test_support::FakeControl::text("  ab  "),
            ],
            1,
        );
        let r = collect(&win);
        assert_eq!(r.lines, vec!["ab".to_string()]);
        // Note: `has_captions` is evaluated on the untrimmed name's lowercased trim too.
        assert!(r.has_captions);
    }
}
