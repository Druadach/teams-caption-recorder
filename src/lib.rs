pub mod autostart;
pub mod element;
pub mod gui_model;
pub mod install_ops;
pub mod paths;
pub mod recorder;
pub mod teams_windows;
pub mod tray_model;
pub mod watchdog;

#[cfg(windows)]
pub mod gui_win;
#[cfg(windows)]
pub mod recorder_cli;
#[cfg(windows)]
pub mod tray_win;
#[cfg(windows)]
pub mod uia;
#[cfg(windows)]
pub mod watchdog_runner;
#[cfg(windows)]
pub mod win32;

#[cfg(test)]
pub mod test_support {
    use crate::element::Element;
    use std::rc::Rc;

    #[derive(Clone)]
    pub struct FakeControl {
        inner: Rc<FakeInner>,
    }

    pub struct FakeInner {
        name: String,
        text: bool,
        aid: String,
        class: String,
        handle: Option<i64>,
        children: std::cell::RefCell<Vec<FakeControl>>,
    }

    impl FakeControl {
        pub fn pane(name: &str) -> Self {
            Self::build(name, false, "", vec![])
        }

        pub fn text(name: &str) -> Self {
            Self::build(name, true, "", vec![])
        }

        pub fn with_aid(name: &str, text: bool, aid: &str) -> Self {
            Self::build(name, text, aid, vec![])
        }

        pub fn build(name: &str, text: bool, aid: &str, children: Vec<FakeControl>) -> Self {
            Self {
                inner: Rc::new(FakeInner {
                    name: name.to_string(),
                    text,
                    aid: aid.to_string(),
                    class: "PaneClass".into(),
                    handle: None,
                    children: std::cell::RefCell::new(children),
                }),
            }
        }
    }

    #[derive(Clone)]
    pub struct FakeWindow(FakeControl);

    impl FakeWindow {
        pub fn new(title: &str, children: Vec<FakeControl>, handle: i64) -> Self {
            Self::with_class(title, "TeamsWebView", children, handle)
        }

        pub fn with_class(
            title: &str,
            class: &str,
            children: Vec<FakeControl>,
            handle: i64,
        ) -> Self {
            Self(FakeControl {
                inner: Rc::new(FakeInner {
                    name: title.to_string(),
                    text: false,
                    aid: String::new(),
                    class: class.to_string(),
                    handle: Some(handle),
                    children: std::cell::RefCell::new(children),
                }),
            })
        }

        /// Mutate the window's live subtree in place (simulates a live HWND whose
        /// content changes while the tracked UIA element reference stays the same).
        pub fn set_children(&self, children: Vec<FakeControl>) {
            *self.0.inner.children.borrow_mut() = children;
        }
    }

    impl Element for FakeControl {
        fn name(&self) -> String {
            self.inner.name.clone()
        }
        fn class_name(&self) -> String {
            self.inner.class.clone()
        }
        fn automation_id(&self) -> String {
            self.inner.aid.clone()
        }
        fn is_text(&self) -> bool {
            self.inner.text
        }
        fn native_handle(&self) -> Option<i64> {
            self.inner.handle
        }
        fn children(&self) -> Vec<Self> {
            self.inner.children.borrow().clone()
        }
    }

    impl Element for FakeWindow {
        fn name(&self) -> String {
            self.0.name()
        }
        fn class_name(&self) -> String {
            self.0.class_name()
        }
        fn automation_id(&self) -> String {
            self.0.automation_id()
        }
        fn is_text(&self) -> bool {
            self.0.is_text()
        }
        fn native_handle(&self) -> Option<i64> {
            self.0.native_handle()
        }
        fn children(&self) -> Vec<Self> {
            self.0
                .children()
                .into_iter()
                .map(|c| FakeWindow(FakeControl { inner: c.inner }))
                .collect()
        }
    }

    pub fn caption_group(n: usize) -> Vec<FakeControl> {
        let mut kids = vec![
            FakeControl::text("Live Captions"),
            FakeControl::with_aid(
                "",
                false,
                "captions-settings-menu-trigger-button-non-overflow",
            ),
        ];
        for i in 0..n {
            kids.push(FakeControl::text(&format!("line {i}")));
        }
        vec![FakeControl::build("Live Captions", false, "", kids)]
    }

    pub fn caption_group_lines(lines: &[&str]) -> Vec<FakeControl> {
        let mut kids = vec![
            FakeControl::text("Live Captions"),
            FakeControl::with_aid(
                "",
                false,
                "captions-settings-menu-trigger-button-non-overflow",
            ),
        ];
        for l in lines {
            kids.push(FakeControl::text(l));
        }
        vec![FakeControl::build("Live Captions", false, "", kids)]
    }

    pub fn call_bar() -> Vec<FakeControl> {
        vec![
            FakeControl::with_aid("", false, "hangup-button"),
            FakeControl::with_aid("", false, "roster-button"),
            FakeControl::with_aid("", false, "microphone-button"),
        ]
    }
}

#[cfg(test)]
mod icon_asset_tests {
    /// Embedded 32x32 premultiplied BGRA fallback icon: crisp binary 'CC' strokes with no grey AA halo.
    /// BGRA layout: byte0=B, byte1=G, byte2=R, byte3=A.
    #[test]
    fn embedded_cc_icon_is_crisp_white_strokes_with_clean_blue_gap() {
        let b = include_bytes!("../assets/teams_32.bgra");
        assert_eq!(b.len(), 32 * 32 * 4);
        assert_eq!(b[3], 0);
        let px = |x: usize, y: usize| -> (u8, u8, u8, u8) {
            let i = (y * 32 + x) * 4;
            (b[i], b[i + 1], b[i + 2], b[i + 3])
        };
        assert_eq!(px(2, 21), (255, 255, 255, 255));
        assert_eq!(px(7, 21), (255, 255, 255, 255));
        let (bl, gr, r, a) = px(3, 21);
        assert_eq!(a, 255);
        assert!(
            bl > 180 && r < 120 && gr < 140,
            "gap pixel BGR=({bl},{gr},{r}) not clean blue"
        );
    }
}
