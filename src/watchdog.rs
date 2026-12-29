//! Watchdog probe throttling and single-instance / child-lifecycle logic.
//!
//! Port of `caption_watchdog.py` (including the uncommitted single-instance
//! mutex and crash-log additions present in the reference Python script).

use crate::element::Element;
use crate::teams_windows as tw;
use std::collections::{HashMap, HashSet};

pub const MUTEX_NAME: &str = r"Local\TeamsCaptionWatchdog";
pub const DEFAULT_POLL_INTERVAL_SECS: u64 = 3;
pub const DEFAULT_PROBE_INTERVAL_SECS: f64 = 12.0;
const NONE_HANDLE_KEY: i64 = i64::MIN;

#[derive(Default)]
pub struct ProbeCache {
    last_probe: HashMap<i64, f64>,
    pub probe_interval: f64,
}

impl ProbeCache {
    pub fn new(probe_interval: f64) -> Self {
        Self {
            last_probe: HashMap::new(),
            probe_interval,
        }
    }

    /// Description of a window worth recording (`"<title> [<reason>]"`), or None.
    pub fn find_window<E: Element>(&mut self, children: Vec<E>, now: f64) -> Option<String> {
        let active = {
            let last_probe = &mut self.last_probe;
            let interval = self.probe_interval;
            let mut probe = |h: Option<i64>| -> bool {
                // Match Python _probe_due(None): None is a normal cache key throttled
                // every `interval` seconds, not a bypass.
                let key = h.unwrap_or(NONE_HANDLE_KEY);
                match last_probe.get(&key) {
                    Some(t) if now - *t < interval => false,
                    _ => {
                        last_probe.insert(key, now);
                        true
                    }
                }
            };
            tw::find_active(children.clone(), Some(&mut probe))
        };

        let Some((win, reason)) = active else {
            // Only prune when nothing active was found (mirrors Python), so the
            // probe cache cannot grow unbounded after windows close.
            let mut live: HashSet<i64> =
                children.iter().filter_map(|w| w.native_handle()).collect();
            if children.iter().any(|w| w.native_handle().is_none()) {
                live.insert(NONE_HANDLE_KEY);
            }
            self.last_probe.retain(|h, _| live.contains(h));
            return None;
        };

        let mut name = win.name();
        if name.is_empty() {
            name = "Teams".to_string();
        }
        Some(format!("{name} [{reason}]"))
    }
}

/// What the watchdog loop should do after checking child status and title.
#[derive(Debug, PartialEq, Eq)]
pub enum WatchdogStep {
    Idle,
    /// Log `log` and clear the dead child handle (meeting is gone).
    ClearExited {
        log: String,
    },
    /// Optionally log `prior_log` first, then spawn a fresh recorder.
    Spawn {
        prior_log: Option<String>,
    },
}

/// Pure transition matching `caption_watchdog.py` main loop order:
/// 1) if child exited: log restart/ended and clear `proc`;
/// 2) if `title` is Some and no child: spawn a fresh recorder.
pub fn next_action(child_exited: bool, has_child: bool, has_title: bool) -> WatchdogStep {
    match (has_child, child_exited, has_title) {
        (true, true, true) => WatchdogStep::Spawn {
            prior_log: Some("recorder exited unexpectedly, restarting".to_string()),
        },
        (true, true, false) => WatchdogStep::ClearExited {
            log: "meeting ended, recorder exited".to_string(),
        },
        (false, _, true) => WatchdogStep::Spawn { prior_log: None },
        _ => WatchdogStep::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{call_bar, caption_group, FakeWindow};

    #[test]
    fn probe_cache_throttles_repeated_walks() {
        let mut cache = ProbeCache::new(12.0);
        let w = FakeWindow::new("Meeting | Microsoft Teams", call_bar(), 1);
        assert!(cache.find_window(vec![w.clone()], 100.0).is_some());
        // Inside 12s window: probe skipped -> no title match -> None.
        assert!(cache.find_window(vec![w.clone()], 105.0).is_none());
        // After 12s: probed again -> found.
        assert!(cache.find_window(vec![w.clone()], 112.5).is_some());
    }

    #[test]
    fn title_keyword_fast_path_bypasses_throttle() {
        let mut cache = ProbeCache::new(12.0);
        let w = FakeWindow::new("辅助字幕 | Microsoft Teams", caption_group(3), 1);
        assert!(cache.find_window(vec![w.clone()], 100.0).is_some());
        assert!(cache.find_window(vec![w], 100.5).is_some());
    }

    #[test]
    fn prune_forgets_closed_handles() {
        let mut cache = ProbeCache::new(12.0);
        let w = FakeWindow::new("Meeting | Microsoft Teams", call_bar(), 1);
        assert!(cache.find_window(vec![w], 100.0).is_some());
        assert!(cache.find_window(Vec::<FakeWindow>::new(), 101.0).is_none());
        assert!(!cache.last_probe.contains_key(&1));
    }

    #[test]
    fn probe_cache_none_handle_is_throttled() {
        #[derive(Clone)]
        struct NoHandleWin {
            aid: String,
            kids: Vec<NoHandleWin>,
        }
        impl Element for NoHandleWin {
            fn name(&self) -> String {
                if self.aid.is_empty() {
                    "Meeting | Microsoft Teams".into()
                } else {
                    String::new()
                }
            }
            fn class_name(&self) -> String {
                "TeamsWebView".into()
            }
            fn automation_id(&self) -> String {
                self.aid.clone()
            }
            fn is_text(&self) -> bool {
                false
            }
            fn native_handle(&self) -> Option<i64> {
                None
            }
            fn children(&self) -> Vec<Self> {
                self.kids.clone()
            }
        }
        let make = || {
            vec![NoHandleWin {
                aid: String::new(),
                kids: vec![NoHandleWin {
                    aid: "hangup-button".into(),
                    kids: vec![],
                }],
            }]
        };
        let mut cache = ProbeCache::new(12.0);
        assert!(cache.find_window(make(), 100.0).is_some());
        assert!(
            cache.find_window(make(), 101.0).is_none(),
            "None handle must throttle within 12s"
        );
        assert!(cache.find_window(make(), 112.5).is_some());
    }

    #[test]
    fn lifecycle_action_matrix() {
        assert_eq!(next_action(false, false, false), WatchdogStep::Idle);
        assert_eq!(
            next_action(false, false, true),
            WatchdogStep::Spawn { prior_log: None }
        );
        assert_eq!(
            next_action(true, true, false),
            WatchdogStep::ClearExited {
                log: "meeting ended, recorder exited".into()
            }
        );
        assert_eq!(
            next_action(true, true, true),
            WatchdogStep::Spawn {
                prior_log: Some("recorder exited unexpectedly, restarting".into())
            }
        );
    }
}
