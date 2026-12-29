//! UI element abstraction so the Teams detection and recorder state machine
//! can run against either real Win32 UI Automation elements or test doubles.

/// Minimal surface of a UIA control needed by the recorder.
///
/// Every getter is infallible from the caller's perspective: UIA failures are
/// mapped to empty strings / `false` / `None` / `[]`, mirroring the Python
/// `safe_name` / try-except behaviour of the original implementation.
pub trait Element: Clone {
    fn name(&self) -> String;
    fn class_name(&self) -> String;
    fn automation_id(&self) -> String;
    fn is_text(&self) -> bool;
    fn native_handle(&self) -> Option<i64>;
    fn children(&self) -> Vec<Self>;
}
