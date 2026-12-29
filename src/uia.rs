//! Windows UI Automation backend using `uiautomation` crate + RawView walker.
//!
//! NOTE: Python `uiautomation` (2.0.29 `uiautomation.py:66`) sets
//! `self.ViewWalker = self.IUIAutomation.RawViewWalker`, so `GetChildren()` and
//! `GetRootControl().GetChildren()` enumerate **RawView** children (including
//! elements with IsControlElement=false). Matching RawView is required for
//! parity; ControlView silently drops chat/list items.

use crate::element::Element;
use std::rc::Rc;
use uiautomation::types::ControlType;
use uiautomation::{UIAutomation, UIElement, UITreeWalker};

pub struct UiaBackend {
    automation: UIAutomation,
    walker: Rc<UITreeWalker>,
}

#[derive(Clone)]
pub struct UiaElement {
    el: UIElement,
    walker: Rc<UITreeWalker>,
}

impl UiaBackend {
    pub fn new() -> Result<Self, String> {
        let automation = UIAutomation::new().map_err(|e| format!("UIAutomation::new: {e}"))?;
        let walker = automation
            .get_raw_view_walker()
            .map_err(|e| format!("get_raw_view_walker: {e}"))?;
        Ok(Self {
            automation,
            walker: Rc::new(walker),
        })
    }

    /// One snapshot of all top-level desktop windows (RawView, matching Python
    /// `uiautomation`'s `GetRootControl().GetChildren()`).
    pub fn desktop_children(&self) -> Result<Vec<UiaElement>, String> {
        let root = self
            .automation
            .get_root_element()
            .map_err(|e| format!("get_root_element: {e}"))?;
        let kids = self.walker.get_children(&root).unwrap_or_default();
        Ok(kids
            .into_iter()
            .map(|el| UiaElement {
                el,
                walker: self.walker.clone(),
            })
            .collect())
    }
}

impl Element for UiaElement {
    fn name(&self) -> String {
        self.el.get_name().unwrap_or_default()
    }

    fn class_name(&self) -> String {
        self.el.get_classname().unwrap_or_default()
    }

    fn automation_id(&self) -> String {
        self.el.get_automation_id().unwrap_or_default()
    }

    fn is_text(&self) -> bool {
        self.el.get_control_type() == Ok(ControlType::Text)
    }

    fn native_handle(&self) -> Option<i64> {
        self.el.get_native_window_handle().ok().map(|h| {
            let v: isize = h.into();
            v as i64
        })
    }

    fn children(&self) -> Vec<Self> {
        self.walker
            .get_children(&self.el)
            .unwrap_or_default()
            .into_iter()
            .map(|el| UiaElement {
                el,
                walker: self.walker.clone(),
            })
            .collect()
    }
}
