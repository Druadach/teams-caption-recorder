//! Recorder loop / window-tracking state machine.
//!
//! Port of `caption_recorder.py`: tracks Teams windows by native HWND, follows
//! caption movement between the docked meeting window and the caption pop-out,
//! only commits lines outside the last two (still-revising ASR lines), de-dupes
//! finalized lines, and exits after `EMPTY_POLLS_BEFORE_EXIT` empty polls.

use crate::element::Element;
use crate::teams_windows as tw;
use indexmap::IndexMap;
use std::collections::HashSet;
use std::io::{self, Write};

pub const DEFAULT_POLL_INTERVAL_SECS: f64 = 0.8;
pub const DEFAULT_REPROBE_INTERVAL_SECS: f64 = 15.0;
pub const DEFAULT_EMPTY_POLLS_BEFORE_EXIT: u32 = 3;

/// Write a session header (CRLF on disk to match Python text-mode output).
pub fn write_session_header(out: &mut impl Write, ts_full: &str) -> io::Result<()> {
    write!(out, "\r\n=== session {ts_full} ===\r\n")?;
    out.flush()
}

/// Equivalent of Python `re.compile(r'^.{0,45}\(\d{2,8}\)$')`.
pub fn is_speaker_line(line: &str) -> bool {
    if !line.ends_with(')') {
        return false;
    }
    let Some(open_idx) = line.rfind('(') else {
        return false;
    };
    let digits = &line[open_idx + 1..line.len() - 1];
    let n = digits.chars().count();
    if !(2..=8).contains(&n) || !digits.chars().all(|c| c.is_ascii_digit()) {
        return false;
    }
    line[..open_idx].chars().count() <= 45
}

struct WindowState<E> {
    win: E,
    /// Last observed caption state (`None` until read once).
    caps: Option<bool>,
    /// Monotonic seconds of the last full tree walk.
    checked: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct RecorderConfig {
    pub poll_interval: f64,
    pub reprobe_interval: f64,
    pub empty_polls_before_exit: u32,
}

impl Default for RecorderConfig {
    fn default() -> Self {
        Self {
            poll_interval: DEFAULT_POLL_INTERVAL_SECS,
            reprobe_interval: DEFAULT_REPROBE_INTERVAL_SECS,
            empty_polls_before_exit: DEFAULT_EMPTY_POLLS_BEFORE_EXIT,
        }
    }
}

pub struct TickResult {
    pub messages: Vec<String>,
    /// Newly committed transcript lines (without timestamp), like Python `print(line)`.
    pub stdout_lines: Vec<String>,
    pub exit: bool,
}

pub struct RecorderEngine<E: Element> {
    pub cfg: RecorderConfig,
    tracked: IndexMap<i64, WindowState<E>>,
    idle: IndexMap<i64, f64>,
    recorded: HashSet<String>,
    empty_polls: u32,
    had_captions: bool,
}

impl<E: Element> RecorderEngine<E> {
    pub fn new(cfg: RecorderConfig) -> Self {
        Self {
            cfg,
            tracked: IndexMap::new(),
            idle: IndexMap::new(),
            recorded: HashSet::new(),
            empty_polls: 0,
            had_captions: false,
        }
    }

    /// Run one poll iteration against a desktop snapshot.
    ///
    /// `snapshot` is `None` if enumerating top-level windows failed (same as the
    /// Python `except Exception: children = None` branch). `now` is monotonic
    /// seconds. Returns whether the recorder should exit.
    pub fn tick<W: Write>(
        &mut self,
        snapshot: Option<Vec<E>>,
        now: f64,
        ts_hm: &str,
        out: &mut W,
    ) -> io::Result<TickResult> {
        let mut messages = Vec::new();

        if let Some(children) = snapshot {
            let mut candidates: IndexMap<i64, E> = IndexMap::new();
            for w in tw::iter_candidate_windows(children) {
                if let Some(h) = w.native_handle() {
                    candidates.insert(h, w);
                }
            }

            for (h, w) in &candidates {
                if self.tracked.contains_key(h) {
                    continue;
                }
                let name = w.name();
                if tw::is_caption_title(&name) {
                    messages.push(format!("+ window (captions): {name:?}"));
                    self.tracked.insert(
                        *h,
                        WindowState {
                            win: w.clone(),
                            caps: Some(true),
                            checked: now,
                        },
                    );
                    self.idle.shift_remove(h);
                    continue;
                }
                if let Some(last) = self.idle.get(h) {
                    if now - last < self.cfg.reprobe_interval {
                        continue;
                    }
                }
                let r = tw::collect(w);
                if r.has_captions || r.has_call {
                    messages.push(format!(
                        "+ window ({name:?}): captions={} call={}",
                        r.has_captions, r.has_call
                    ));
                    self.tracked.insert(
                        *h,
                        WindowState {
                            win: w.clone(),
                            caps: Some(r.has_captions),
                            checked: now,
                        },
                    );
                    self.idle.shift_remove(h);
                } else {
                    self.idle.insert(*h, now);
                }
            }

            let closed: Vec<i64> = self
                .tracked
                .keys()
                .filter(|h| !candidates.contains_key(*h))
                .copied()
                .collect();
            for h in closed {
                if let Some(st) = self.tracked.shift_remove(&h) {
                    messages.push(format!("- window: {:?}", st.win.name()));
                }
            }
            self.idle.retain(|h, _| candidates.contains_key(h));
        }

        if self.tracked.is_empty() {
            self.empty_polls += 1;
            if self.empty_polls >= self.cfg.empty_polls_before_exit {
                write!(out, "\r\n=== window closed {ts_hm} ===\r\n")?;
                out.flush()?;
                messages.push("window closed, exiting".to_string());
                return Ok(TickResult {
                    messages,
                    stdout_lines: Vec::new(),
                    exit: true,
                });
            }
            return Ok(TickResult {
                messages,
                stdout_lines: Vec::new(),
                exit: false,
            });
        }
        self.empty_polls = 0;

        let mut reads: Vec<(bool, Vec<String>)> = Vec::new();

        // Phase 1: windows that were showing captions (or untested title fast-path).
        let keys: Vec<i64> = self.tracked.keys().copied().collect();
        for h in &keys {
            let should = self
                .tracked
                .get(h)
                .map(|st| st.caps != Some(false))
                .unwrap_or(false);
            if should {
                if let Some(r) = self.read_one(*h, now) {
                    reads.push(r);
                }
            }
        }

        // Captions were flowing but nothing reports them any more: re-probe all.
        let lost = self.had_captions && reads.is_empty();

        // Phase 2: windows last seen without captions (throttled unless moved).
        let keys2: Vec<i64> = self.tracked.keys().copied().collect();
        for h in keys2 {
            let due = self
                .tracked
                .get(&h)
                .map(|st| {
                    st.caps == Some(false)
                        && (lost || now - st.checked >= self.cfg.reprobe_interval)
                })
                .unwrap_or(false);
            if due {
                if let Some(r) = self.read_one(h, now) {
                    reads.push(r);
                }
            }
        }

        self.had_captions = !reads.is_empty();

        // A dedicated caption pop-out is authoritative over other caption sources.
        if reads.iter().any(|(is_popout, _)| *is_popout) {
            reads.retain(|(is_popout, _)| *is_popout);
        }

        let mut stdout_lines = Vec::new();
        for (_, cur) in reads {
            if cur.len() > 2 {
                for line in &cur[..cur.len() - 2] {
                    // Only mark as recorded after the line is actually written & flushed,
                    // so a transient write error never loses the line permanently.
                    if self.recorded.contains(line) {
                        continue;
                    }
                    let row = if is_speaker_line(line) {
                        format!("\r\n[{ts_hm}] --- {line} ---\r\n")
                    } else {
                        format!("[{ts_hm}] {line}\r\n")
                    };
                    out.write_all(row.as_bytes())?;
                    out.flush()?;
                    self.recorded.insert(line.clone());
                    stdout_lines.push(line.clone());
                }
            }
        }

        Ok(TickResult {
            messages,
            stdout_lines,
            exit: false,
        })
    }

    fn read_one(&mut self, h: i64, now: f64) -> Option<(bool, Vec<String>)> {
        let win = self.tracked.get(&h)?.win.clone();
        let r = tw::collect(&win);
        if let Some(st) = self.tracked.get_mut(&h) {
            st.caps = Some(r.has_captions);
            st.checked = now;
        }
        if r.has_captions {
            let name = win.name();
            let dedicated = tw::is_caption_title(&name) || tw::is_popout_title(&name);
            Some((dedicated, r.lines))
        } else if !r.has_call {
            self.tracked.shift_remove(&h);
            self.idle.insert(h, now);
            None
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{call_bar, caption_group_lines, FakeControl, FakeWindow};

    const MEETING_TITLE: &str = "Contoso Planning | Microsoft Teams";
    const POPOUT_TITLE: &str = "Contoso Planning | Microsoft Teams | Pinned window";

    #[test]
    fn failed_write_does_not_mark_line_as_recorded() {
        struct FailOnceWriter {
            fail: bool,
            buf: Vec<u8>,
        }
        impl std::io::Write for FailOnceWriter {
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                if self.fail {
                    Err(io::Error::new(
                        io::ErrorKind::Other,
                        "simulated transient failure",
                    ))
                } else {
                    self.buf.extend_from_slice(b);
                    Ok(b.len())
                }
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let cfg = RecorderConfig {
            poll_interval: 0.8,
            reprobe_interval: 15.0,
            empty_polls_before_exit: 3,
        };
        let mut eng = RecorderEngine::new(cfg);
        let w = FakeWindow::new(
            "辅助字幕 | T | Microsoft Teams",
            crate::test_support::caption_group_lines(&["L1", "L2", "L3", "L4"]),
            42,
        );
        let mut wtr = FailOnceWriter {
            fail: true,
            buf: Vec::new(),
        };
        assert!(eng
            .tick(Some(vec![w.clone()]), 1.0, "12:00:01", &mut wtr)
            .is_err());
        // Retry with healthy writer: failed L1 must be written now (not skipped by dedup).
        wtr.fail = false;
        eng.tick(Some(vec![w]), 2.0, "12:00:02", &mut wtr).unwrap();
        let text = String::from_utf8(wtr.buf).unwrap();
        assert!(text.contains("L1"), "failed line L1 lost on retry: {text}");
        assert!(text.contains("L2"));
    }

    #[test]
    fn speaker_line_regex_equivalence() {
        assert!(is_speaker_line("Alex Chen 陈晓 (1234)"));
        assert!(is_speaker_line("(12)"));
        assert!(is_speaker_line("A (12345678)"));
        assert!(!is_speaker_line("A (1)"));
        assert!(!is_speaker_line("A (123456789)"));
        assert!(!is_speaker_line("A (abcd)"));
        assert!(!is_speaker_line("A (12) extra"));
        assert!(!is_speaker_line(&format!("{} (12)", "x".repeat(45))));
        assert!(is_speaker_line(&format!("{} (12)", "x".repeat(44))));
    }

    #[test]
    fn capture_survives_popout_transition() {
        // Compressed-time port of test_recorder_loop.py's main scenario.
        let mut eng = RecorderEngine::new(RecorderConfig {
            poll_interval: 0.01,
            reprobe_interval: 0.05,
            empty_polls_before_exit: 2,
        });
        let meeting_then = FakeWindow::new(
            MEETING_TITLE,
            [
                call_bar(),
                caption_group_lines(&["speaker one", "alpha line", "beta line", "gamma line"]),
            ]
            .concat(),
            1,
        );
        let meeting_after = FakeWindow::new(MEETING_TITLE, call_bar(), 1);
        let popout = FakeWindow::new(
            POPOUT_TITLE,
            caption_group_lines(&[
                "speaker one",
                "alpha line",
                "beta line",
                "gamma line",
                "delta line",
                "epsilon line",
                "zeta line",
                "tail one",
                "tail two",
            ]),
            2,
        );

        let mut buf: Vec<u8> = Vec::new();
        write_session_header(&mut buf, "2026-12-25 15:00:00").unwrap();
        let mut now = 0.0_f64;
        let mut closed = false;
        // 0.0..0.8 docked, 0.8..3.3 pop-out, 3.3..4.8 closed
        for _ in 0..600 {
            let snap: Vec<FakeWindow> = if now < 0.8 {
                vec![meeting_then.clone()]
            } else if now < 3.3 {
                vec![meeting_after.clone(), popout.clone()]
            } else {
                vec![]
            };
            let res = eng.tick(Some(snap), now, "15:00:05", &mut buf).unwrap();
            now += 0.01;
            if res.exit {
                closed = true;
                break;
            }
        }
        let text = String::from_utf8(buf).unwrap();
        assert!(closed, "recorder should exit when windows are gone");
        assert!(text.contains("alpha line"), "{text}");
        assert!(text.contains("delta line"), "{text}");
        assert!(text.contains("zeta line"), "{text}");
        assert_eq!(text.matches("alpha line").count(), 1, "{text}");
        assert_eq!(text.matches("zeta line").count(), 1, "{text}");
        // Last two live-ASR lines are never committed.
        assert!(!text.contains("tail two"), "{text}");
        assert!(text.contains("=== window closed"), "{text}");
        assert!(text.contains("\r\n"), "CRLF line endings expected");
    }

    #[test]
    fn popout_preferred_avoids_duplicate_lines() {
        let mut eng = RecorderEngine::new(RecorderConfig::default());
        let meeting = FakeWindow::new(
            MEETING_TITLE,
            [
                call_bar(),
                caption_group_lines(&["m_only", "b", "c", "t1", "t2"]),
            ]
            .concat(),
            1,
        );
        let popout = FakeWindow::new(
            POPOUT_TITLE,
            caption_group_lines(&["p_only", "d", "e", "t1", "t2"]),
            2,
        );
        let mut buf = Vec::new();
        eng.tick(Some(vec![meeting, popout]), 1.0, "15:00:00", &mut buf)
            .unwrap();
        let text = String::from_utf8(buf).unwrap();
        assert!(text.contains("p_only"), "popout source used: {text}");
        assert!(
            !text.contains("m_only"),
            "meeting window suppressed by popout: {text}"
        );
    }

    #[test]
    fn non_teams_top_level_windows_are_not_candidates() {
        let mut eng = RecorderEngine::new(RecorderConfig::default());
        let explorer = FakeWindow::with_class("File Explorer", "CabinetWClass", call_bar(), 10);
        let mut buf = Vec::new();
        let r = eng
            .tick(Some(vec![explorer]), 0.0, "15:00:00", &mut buf)
            .unwrap();
        assert!(!r.exit);
        assert_eq!(eng.tracked.len(), 0);
    }

    #[test]
    fn call_without_captions_tracks_until_call_ends() {
        let mut eng = RecorderEngine::new(RecorderConfig::default());
        let meeting = FakeWindow::new(MEETING_TITLE, call_bar(), 1);
        let mut buf = Vec::new();
        eng.tick(Some(vec![meeting.clone()]), 0.0, "15:00:00", &mut buf)
            .unwrap();
        assert_eq!(eng.tracked.len(), 1);

        // Mutate the live window's subtree in place (call controls gone).
        meeting.set_children(vec![FakeControl::text("Chat message")]);
        eng.tick(Some(vec![meeting.clone()]), 20.0, "15:00:20", &mut buf)
            .unwrap();
        assert_eq!(eng.tracked.len(), 0);
        assert_eq!(eng.idle.get(&1).copied(), Some(20.0));
    }
}
