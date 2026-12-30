//! Resizable GDI+ self-drawn Win11-style panel with compact status banner and full scrollable transcript.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::gui_model::{
    auto_scroll_after_wheel, compute_layout, find_matches, gui_headline, gui_subline, hit_button,
    PanelButton, Rect4, DEFAULT_H, DEFAULT_W, MIN_H, MIN_W,
};
use crate::tray_model::{pause_menu_text, TrayStatus};
use crate::tray_win::{
    wide, CMD_AUTOSTART, CMD_CHANGE_DIR, CMD_EXIT, CMD_OPEN_DIR, CMD_OPEN_LATEST, CMD_OPEN_PANEL,
    CMD_PAUSE,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush,
    DeleteDC, DeleteObject, EndPaint, GetDC, GetDeviceCaps, InvalidateRect, RedrawWindow,
    ReleaseDC, SelectObject, PAINTSTRUCT, RDW_ERASE, RDW_INVALIDATE, SRCCOPY,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_CONTROL, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, BringWindowToTop, CallWindowProcW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, FindWindowW, GetClientRect, GetSystemMetrics, HideCaret, IsIconic,
    IsWindowVisible, KillTimer, LoadCursorW, PostMessageW, RegisterClassW, SendMessageW, SetCursor,
    SetForegroundWindow, SetProcessDPIAware, SetTimer, SetWindowLongPtrW, SetWindowPos,
    SetWindowTextW, ShowWindow, GWLP_WNDPROC, HICON, HTCLIENT, IDC_ARROW, SM_CXSCREEN, SM_CYSCREEN,
    SW_HIDE, SW_RESTORE, SW_SHOW, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SETICON, WM_SIZE, WM_TIMER, WNDCLASSW,
    WNDPROC, WS_CAPTION, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};

use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

const WINDOW_CLASS: &str = "TcrRustMainWindow";
const WM_MOUSELEAVE: u32 = 0x02A3;

// --- GDI+ flat API bindings (system DLL shipped with Windows) ---
#[repr(C)]
struct GdiplusStartupInput {
    gdiplus_version: u32,
    debug_event_callback: *mut c_void,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RectF {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[link(name = "gdiplus")]
extern "system" {
    fn GdiplusStartup(
        token: *mut usize,
        input: *const GdiplusStartupInput,
        output: *mut c_void,
    ) -> u32;
    fn GdipCreateFromHDC(hdc: *mut c_void, graphics: *mut *mut c_void) -> u32;
    fn GdipDeleteGraphics(graphics: *mut c_void) -> u32;
    fn GdipSetSmoothingMode(graphics: *mut c_void, mode: i32) -> u32;
    fn GdipSetTextRenderingHint(graphics: *mut c_void, hint: i32) -> u32;
    fn GdipGraphicsClear(graphics: *mut c_void, color: u32) -> u32;
    fn GdipCreateSolidFill(color: u32, brush: *mut *mut c_void) -> u32;
    fn GdipDeleteBrush(brush: *mut c_void) -> u32;
    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut *mut c_void) -> u32;
    fn GdipDeletePen(pen: *mut c_void) -> u32;
    fn GdipDrawLine(
        graphics: *mut c_void,
        pen: *mut c_void,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
    ) -> u32;
    fn GdipFillEllipse(
        graphics: *mut c_void,
        brush: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) -> u32;
    fn GdipCreatePath(fillmode: i32, path: *mut *mut c_void) -> u32;
    fn GdipAddPathArc(
        path: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        start: f32,
        sweep: f32,
    ) -> u32;
    fn GdipClosePathFigure(path: *mut c_void) -> u32;
    fn GdipFillPath(graphics: *mut c_void, brush: *mut c_void, path: *mut c_void) -> u32;
    fn GdipDrawPath(graphics: *mut c_void, pen: *mut c_void, path: *mut c_void) -> u32;
    fn GdipDeletePath(path: *mut c_void) -> u32;
    fn GdipCreateFontFamilyFromName(
        name: *const u16,
        fc: *mut c_void,
        family: *mut *mut c_void,
    ) -> u32;
    fn GdipDeleteFontFamily(family: *mut c_void) -> u32;
    fn GdipCreateFont(
        family: *mut c_void,
        size: f32,
        style: i32,
        unit: i32,
        font: *mut *mut c_void,
    ) -> u32;
    fn GdipDeleteFont(font: *mut c_void) -> u32;
    fn GdipCreateStringFormat(flags: i32, langid: u32, format: *mut *mut c_void) -> u32;
    fn GdipDeleteStringFormat(format: *mut c_void) -> u32;
    fn GdipSetStringFormatFlags(format: *mut c_void, flags: u32) -> u32;
    fn GdipSetStringFormatAlign(format: *mut c_void, align: i32) -> u32;
    fn GdipSetStringFormatLineAlign(format: *mut c_void, align: i32) -> u32;
    fn GdipSetStringFormatTrimming(format: *mut c_void, trimming: i32) -> u32;
    fn GdipDrawString(
        graphics: *mut c_void,
        text: *const u16,
        length: i32,
        font: *mut c_void,
        rect: *const RectF,
        format: *mut c_void,
        brush: *mut c_void,
    ) -> u32;
}

#[link(name = "dwmapi")]
extern "system" {
    fn DwmSetWindowAttribute(hwnd: HWND, attr: u32, val: *const c_void, size: u32) -> i32;
}

const fn argb(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

fn colorref(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

// Palette (Fluent light theme)
const C_BG: u32 = argb(0xF4, 0xF6, 0xFA);
const C_CARD: u32 = argb(0xFF, 0xFF, 0xFF);
const C_BORDER: u32 = argb(0xE5, 0xE8, 0xF0);
const C_DIVIDER: u32 = argb(0xEF, 0xF2, 0xF7);
const C_TEXT: u32 = argb(0x11, 0x18, 0x27);
const C_TEXT2: u32 = argb(0x37, 0x41, 0x51);
const C_MUTED: u32 = argb(0x6B, 0x72, 0x80);
const C_FAINT: u32 = argb(0x94, 0xA3, 0xB8);
const C_BLUE: u32 = argb(0x25, 0x63, 0xEB);
const C_BLUE_HOVER: u32 = argb(0x1D, 0x4E, 0xD8);
const C_BLUE_PRESS: u32 = argb(0x1E, 0x40, 0xAF);
const C_BLUE_SOFT: u32 = argb(0xEF, 0xF6, 0xFF);
const C_GREEN: u32 = argb(0x16, 0xA3, 0x4A);
const C_GREEN_HOVER: u32 = argb(0x15, 0x80, 0x3D);

static GDIP_TOKEN: OnceLock<usize> = OnceLock::new();

fn ensure_gdiplus() {
    GDIP_TOKEN.get_or_init(|| unsafe {
        let mut tok: usize = 0;
        let input = GdiplusStartupInput {
            gdiplus_version: 1,
            debug_event_callback: ptr::null_mut(),
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        GdiplusStartup(&mut tok, &input, ptr::null_mut());
        tok
    });
}

struct GdipFonts {
    family: *mut c_void,
    f26b: *mut c_void,
    f22b: *mut c_void,
    f15b: *mut c_void,
    f14r: *mut c_void,
    f14b: *mut c_void,
    f13r: *mut c_void,
    f12r: *mut c_void,
    fmt_left: *mut c_void,
    fmt_center: *mut c_void,
    fmt_right: *mut c_void,
    fmt_path: *mut c_void,
}

impl GdipFonts {
    fn create(scale: f32) -> Self {
        unsafe {
            let mut family = ptr::null_mut();
            GdipCreateFontFamilyFromName(
                wide("Microsoft YaHei UI").as_ptr(),
                ptr::null_mut(),
                &mut family,
            );
            let mk = |sz: f32, bold: bool| {
                let mut f = ptr::null_mut();
                GdipCreateFont(family, sz * scale, if bold { 1 } else { 0 }, 2, &mut f);
                f
            };
            let mk_fmt = |align: i32, lalign: i32| {
                let mut fmt = ptr::null_mut();
                GdipCreateStringFormat(0, 0x0804, &mut fmt);
                GdipSetStringFormatFlags(fmt, 0x1000); // NoWrap
                GdipSetStringFormatAlign(fmt, align);
                GdipSetStringFormatLineAlign(fmt, lalign);
                GdipSetStringFormatTrimming(fmt, 3); // EllipsisCharacter
                fmt
            };
            Self {
                family,
                f26b: mk(26.0, true),
                f22b: mk(22.0, true),
                f15b: mk(15.0, true),
                f14r: mk(14.0, false),
                f14b: mk(14.0, true),
                f13r: mk(13.0, false),
                f12r: mk(12.0, false),
                fmt_left: mk_fmt(0, 1),   // Near, CenterVertical
                fmt_center: mk_fmt(1, 1), // Center, CenterVertical
                fmt_right: mk_fmt(2, 1),  // Far, CenterVertical
                fmt_path: {
                    let fmt = mk_fmt(0, 1);
                    GdipSetStringFormatTrimming(fmt, 5); // EllipsisPath (middle ellipsis)
                    fmt
                },
            }
        }
    }

    fn destroy(&self) {
        unsafe {
            for f in [
                self.f26b, self.f22b, self.f15b, self.f14r, self.f14b, self.f13r, self.f12r,
            ] {
                if !f.is_null() {
                    GdipDeleteFont(f);
                }
            }
            for fmt in [
                self.fmt_left,
                self.fmt_center,
                self.fmt_right,
                self.fmt_path,
            ] {
                if !fmt.is_null() {
                    GdipDeleteStringFormat(fmt);
                }
            }
            if !self.family.is_null() {
                GdipDeleteFontFamily(self.family);
            }
        }
    }
}

// --- View state, child EDIT controls and responsive GDI+ layout ---

#[derive(Clone, PartialEq)]
struct ViewState {
    status: TrayStatus,
    paused: bool,
    autostart: bool,
    has_child: bool,
    detail: Option<String>,
    preview: String,
    dir_text: String,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            status: TrayStatus::Idle,
            paused: false,
            autostart: true,
            has_child: false,
            detail: None,
            preview: String::new(),
            dir_text: String::new(),
        }
    }
}

const COPY_TIMER_ID: usize = 88;
const EM_SETSEL_MSG: u32 = 0x00B1;
const EM_LINESCROLL_MSG: u32 = 0x00B6;
const EM_SCROLLCARET_MSG: u32 = 0x00B7;
const EM_GETFIRSTVISIBLELINE_MSG: u32 = 0x00CE;
const WM_VSCROLL_MSG: u32 = 0x0115;

static WHITE_BRUSH_HANDLE: OnceLock<usize> = OnceLock::new();
static ORIG_EDIT_PROC: OnceLock<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT> =
    OnceLock::new();

fn white_brush() -> *mut c_void {
    *WHITE_BRUSH_HANDLE
        .get_or_init(|| unsafe { CreateSolidBrush(colorref(255, 255, 255)) as usize })
        as *mut c_void
}

fn orig_edit_proc() -> WNDPROC {
    ORIG_EDIT_PROC.get().copied()
}

thread_local! {
    static SCALE: Cell<f32> = const { Cell::new(1.0) };
    static HOVER_BTN: Cell<Option<PanelButton>> = const { Cell::new(None) };
    static PRESS_BTN: Cell<Option<PanelButton>> = const { Cell::new(None) };
    static VIEW: RefCell<ViewState> = RefCell::new(ViewState {
        status: TrayStatus::Idle,
        paused: false,
        autostart: true,
        has_child: false,
        detail: None,
        preview: String::new(),
        dir_text: String::new(),
    });
    static FONTS: RefCell<Option<(u32, GdipFonts)>> = const { RefCell::new(None) };
    static MAIN_HWND: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static EDIT_FONT_H: Cell<isize> = const { Cell::new(0) };
    static EDIT_FULL: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static EDIT_SEARCH: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    static SEARCH_OPEN: Cell<bool> = const { Cell::new(false) };
    static AUTO_SCROLL: Cell<bool> = const { Cell::new(true) };
    static SEARCH_MATCHES: RefCell<Vec<(usize, usize)>> = const { RefCell::new(Vec::new()) };
    static SEARCH_CUR: Cell<usize> = const { Cell::new(0) };
    static SEARCH_LABEL: RefCell<String> = const { RefCell::new(String::new()) };
    static LAST_TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    static COPY_OK_UNTIL: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub struct GuiWindowHandles {
    pub hwnd: HWND,
}

fn cursor_logical_xy(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam as u16 as i16) as f32;
    let y = ((lparam >> 16) as u16 as i16) as f32;
    let s = SCALE.with(|c| c.get());
    (x / s, y / s)
}

fn logical_client_size(hwnd: HWND) -> (f32, f32) {
    unsafe {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        GetClientRect(hwnd, &mut rc);
        let s = SCALE.with(|c| c.get());
        (
            (rc.right - rc.left) as f32 / s,
            (rc.bottom - rc.top) as f32 / s,
        )
    }
}

fn ctrl_pressed() -> bool {
    unsafe { (GetKeyState(VK_CONTROL as i32) as u16 & 0x8000) != 0 }
}

fn scroll_preview_bottom(edit: HWND) {
    unsafe {
        if !edit.is_null() {
            SendMessageW(edit, WM_VSCROLL_MSG, 7 /* SB_BOTTOM */, 0);
            HideCaret(edit);
        }
    }
}

/// Reposition child EDITs to match current client size and search bar state.
fn sync_child_layout(hwnd: HWND) {
    unsafe {
        let edit = EDIT_FULL.with(|c| c.get());
        let sed = EDIT_SEARCH.with(|c| c.get());
        if edit.is_null() {
            return;
        }
        let (lw, lh) = logical_client_size(hwnd);
        if lw < 200.0 || lh < 200.0 {
            return; // minimized
        }
        let s = SCALE.with(|c| c.get());
        let so = SEARCH_OPEN.with(|c| c.get());
        let l = compute_layout(lw, lh, so);
        let flags = 0x0010 | 0x0004; // SWP_NOACTIVATE | SWP_NOZORDER
        SetWindowPos(
            edit,
            ptr::null_mut(),
            (l.edit_rect.0 * s).round() as i32,
            (l.edit_rect.1 * s).round() as i32,
            (l.edit_rect.2 * s).round() as i32,
            (l.edit_rect.3 * s).round() as i32,
            flags,
        );
        HideCaret(edit);
        if !sed.is_null() {
            if so {
                ShowWindow(sed, SW_SHOW);
                SetWindowPos(
                    sed,
                    ptr::null_mut(),
                    (l.search_input.0 * s).round() as i32,
                    (l.search_input.1 * s).round() as i32,
                    (l.search_input.2 * s).round() as i32,
                    (l.search_input.3 * s).round() as i32,
                    flags,
                );
            } else {
                ShowWindow(sed, SW_HIDE);
            }
        }
    }
}

fn get_search_query() -> String {
    unsafe {
        let sed = EDIT_SEARCH.with(|c| c.get());
        if sed.is_null() {
            return String::new();
        }
        // WM_GETTEXTLENGTH (0x000E) + WM_GETTEXT (0x000D)
        let len = SendMessageW(sed, 0x000E, 0, 0) as usize;
        if len == 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len + 2];
        SendMessageW(sed, 0x000D, buf.len(), buf.as_mut_ptr() as isize);
        let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..n])
    }
}

fn update_search_label_and_invalidate(hwnd: HWND, label: String) {
    SEARCH_LABEL.with(|l| *l.borrow_mut() = label);
    invalidate(hwnd);
}

fn highlight_match_index(hwnd: HWND, scroll_to: bool) {
    let (s_pos, e_pos) = SEARCH_MATCHES.with(|m| {
        let m = m.borrow();
        if m.is_empty() {
            (0usize, 0usize)
        } else {
            let idx = SEARCH_CUR.with(|c| c.get()).min(m.len() - 1);
            m[idx]
        }
    });
    let has = SEARCH_MATCHES.with(|m| !m.borrow().is_empty());
    unsafe {
        let edit = EDIT_FULL.with(|c| c.get());
        if edit.is_null() {
            return;
        }
        if has {
            SendMessageW(edit, EM_SETSEL_MSG, s_pos as WPARAM, e_pos as isize);
            if scroll_to {
                SendMessageW(edit, EM_SCROLLCARET_MSG, 0, 0);
            }
            // Give focus back to preview? Keep focus in search box for typing; ES_NOHIDESEL keeps highlight visible.
            HideCaret(edit);
        }
    }
    let _ = hwnd;
}

fn refresh_search_matches(hwnd: HWND, reset_cursor: bool, scroll_to: bool) {
    let query = get_search_query();
    let text = LAST_TEXT.with(|t| t.borrow().clone());
    let matches = find_matches(&text, &query);
    let n = matches.len();
    SEARCH_MATCHES.with(|m| *m.borrow_mut() = matches);
    if n == 0 {
        SEARCH_CUR.with(|c| c.set(0));
        if query.trim().is_empty() {
            update_search_label_and_invalidate(hwnd, String::new());
        } else {
            update_search_label_and_invalidate(hwnd, "无匹配".to_string());
        }
        if !scroll_to {
            return;
        }
        return;
    }
    let idx = if reset_cursor {
        // Find first match at or after current first visible line position (approximate via start offset 0 -> match 0).
        0
    } else {
        SEARCH_CUR.with(|c| c.get()).min(n - 1)
    };
    SEARCH_CUR.with(|c| c.set(idx));
    update_search_label_and_invalidate(hwnd, format!("{}/{}", idx + 1, n));
    highlight_match_index(hwnd, scroll_to);
}

fn search_step(hwnd: HWND, dir: isize) {
    let len = SEARCH_MATCHES.with(|m| m.borrow().len());
    if len == 0 {
        return;
    }
    SEARCH_CUR.with(|c| {
        let next = (c.get() as isize + dir).rem_euclid(len as isize) as usize;
        c.set(next);
        update_search_label_and_invalidate(hwnd, format!("{}/{}", next + 1, len));
    });
    highlight_match_index(hwnd, true);
    unsafe {
        HideCaret(EDIT_FULL.with(|c| c.get()));
    }
}

fn open_search_panel(hwnd: HWND) {
    SEARCH_OPEN.with(|c| c.set(true));
    sync_child_layout(hwnd);
    invalidate(hwnd);
    unsafe {
        let sed = EDIT_SEARCH.with(|c| c.get());
        if !sed.is_null() {
            SetForegroundWindow(hwnd);
            SetFocus(sed);
            SendMessageW(sed, EM_SETSEL_MSG, 0, -1);
        }
    }
    refresh_search_matches(hwnd, false, false);
}

fn close_search_panel(hwnd: HWND) {
    clear_search_highlight(EDIT_FULL.with(|c| c.get()));
    SEARCH_OPEN.with(|c| c.set(false));
    SEARCH_MATCHES.with(|m| m.borrow_mut().clear());
    SEARCH_LABEL.with(|l| l.borrow_mut().clear());
    sync_child_layout(hwnd);
    unsafe {
        let edit = EDIT_FULL.with(|c| c.get());
        if !edit.is_null() {
            // Collapse selection without showing caret.
            let cur = SendMessageW(edit, EM_GETFIRSTVISIBLELINE_MSG, 0, 0);
            let _ = cur;
            SetFocus(hwnd);
            HideCaret(edit);
        }
    }
    invalidate(hwnd);
}

fn clear_search_highlight(edit: HWND) {
    unsafe {
        if !edit.is_null() {
            // Set collapsed selection at current first line start (line index -> char index via EM_LINEINDEX 0x00BB).
            let line0 = SendMessageW(edit, EM_GETFIRSTVISIBLELINE_MSG, 0, 0);
            let char_idx = SendMessageW(edit, 0x00BB, line0 as WPARAM, 0);
            if char_idx >= 0 {
                SendMessageW(edit, EM_SETSEL_MSG, char_idx as WPARAM, char_idx as isize);
            }
            HideCaret(edit);
        }
    }
}

fn do_copy_full(hwnd: HWND) {
    let text = LAST_TEXT.with(|t| t.borrow().clone());
    if text.trim().is_empty() || text.starts_with('（') {
        return;
    }
    if crate::win32::set_clipboard_text(hwnd, &text) {
        COPY_OK_UNTIL.with(|c| c.set(Some(Instant::now() + Duration::from_millis(1800))));
        unsafe {
            SetTimer(hwnd, COPY_TIMER_ID, 1800, None);
        }
        invalidate(hwnd);
    }
}

/// Subclass proc for the read-only full-transcript view: never shows caret,
/// only allows copy/navigation keys, and disables auto-follow on upward wheel scroll.
unsafe extern "system" fn preview_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let parent = MAIN_HWND.with(|c| c.get());
    if !parent.is_null() && msg == WM_KEYDOWN {
        let key = wparam as u32;
        if ctrl_pressed() && key == b'f' as u32 {
            open_search_panel(parent);
            return 0;
        }
        if ctrl_pressed() && key == b'c' as u32 {
            let r = CallWindowProcW(orig_edit_proc(), hwnd, msg, wparam, lparam);
            HideCaret(hwnd);
            return r;
        }
        if ctrl_pressed() && key == b'a' as u32 {
            SendMessageW(hwnd, EM_SETSEL_MSG, 0, -1);
            HideCaret(hwnd);
            return 0;
        }
        // Allow navigation keys only (plus wheel/mouse selection for copying); swallow typing.
        let nav = matches!(key, 0x21 | 0x22 | 0x23 | 0x24 | 0x25 | 0x26 | 0x27 | 0x28);
        if !nav {
            HideCaret(hwnd);
            return 0;
        }
    }
    if msg == WM_MOUSEWHEEL {
        let delta = (((wparam >> 16) & 0xFFFF) as u16 as i16) as i32;
        let new_auto = auto_scroll_after_wheel(AUTO_SCROLL.with(|c| c.get()), delta);
        if new_auto != AUTO_SCROLL.with(|c| c.get()) {
            AUTO_SCROLL.with(|c| c.set(new_auto));
            if !parent.is_null() {
                invalidate(parent);
            }
        }
    }
    let r = CallWindowProcW(orig_edit_proc(), hwnd, msg, wparam, lparam);
    // Keep caret invisible no matter what focus/click/scroll did.
    HideCaret(hwnd);
    r
}

/// Subclass proc for search input box: Enter = next, Shift+Enter = prev, Esc = close, Ctrl+F = select all.
unsafe extern "system" fn search_subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_KEYDOWN {
        let key = wparam as u32;
        let parent = MAIN_HWND.with(|c| c.get());
        if !parent.is_null() {
            if key == 0x1B {
                close_search_panel(parent);
                return 0;
            }
            if key == 0x0D {
                let shift = unsafe { (GetKeyState(VK_SHIFT as i32) as u16 & 0x8000) != 0 };
                if shift {
                    search_step(parent, -1);
                } else {
                    search_step(parent, 1);
                }
                return 0;
            }
            if key == b'f' as u32 && ctrl_pressed() {
                SendMessageW(hwnd, EM_SETSEL_MSG, 0, -1);
                return 0;
            }
        }
    }
    CallWindowProcW(orig_edit_proc(), hwnd, msg, wparam, lparam)
}

fn subclass_edit(
    edit: HWND,
    proc_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
) {
    unsafe {
        let new_addr = (proc_fn as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT)
            as usize as isize;
        let prev = SetWindowLongPtrW(edit, GWLP_WNDPROC, new_addr);
        if prev != 0 && ORIG_EDIT_PROC.get().is_none() {
            let typed: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                std::mem::transmute(prev as usize);
            let _ = ORIG_EDIT_PROC.set(typed);
        }
    }
}

fn create_edit_child(
    parent: HWND,
    hinst: HWND,
    style: u32,
    font: isize,
    cue_banner: Option<&str>,
) -> HWND {
    unsafe {
        let h = CreateWindowExW(
            0,
            wide("EDIT").as_ptr(),
            ptr::null(),
            style,
            0,
            0,
            100,
            30,
            parent,
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if !h.is_null() {
            SendMessageW(h, 0x0030, font as WPARAM, 1); // WM_SETFONT
            SendMessageW(h, 0x00C5, 4 * 1024 * 1024, 0); // EM_SETLIMITTEXT = 4M chars
            SendMessageW(h, 0x00D3, 3, (8isize) | ((8isize) << 16)); // EM_SETMARGINS 8px
            if let Some(cb) = cue_banner {
                let w = wide(cb);
                SendMessageW(h, 0x1501, 0, w.as_ptr() as isize); // EM_SETCUEBANNER
            }
        }
        h
    }
}

// --- GDI+ drawing primitives (logical coordinates multiplied by scale) ---

fn round_rect(
    g: *mut c_void,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    fill: u32,
    border: u32,
    border_w: f32,
    s: f32,
) {
    unsafe {
        let (x, y, w, h, r) = (
            x * s,
            y * s,
            w * s,
            h * s,
            (r * s).min(w * s / 2.0).min(h * s / 2.0),
        );
        let d = r * 2.0;
        let mut path = ptr::null_mut();
        if GdipCreatePath(0, &mut path) != 0 || path.is_null() {
            return;
        }
        if r > 0.5 {
            GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
            GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
            GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
            GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        }
        GdipClosePathFigure(path);

        if fill != 0 {
            let mut b = ptr::null_mut();
            GdipCreateSolidFill(fill, &mut b);
            GdipFillPath(g, b, path);
            GdipDeleteBrush(b);
        }
        if border != 0 {
            let mut p = ptr::null_mut();
            GdipCreatePen1(border, (border_w * s).max(1.0), 2, &mut p);
            GdipDrawPath(g, p, path);
            GdipDeletePen(p);
        }
        GdipDeletePath(path);
    }
}

fn circle(g: *mut c_void, cx: f32, cy: f32, radius: f32, color: u32, s: f32) {
    unsafe {
        let r = radius * s;
        let mut b = ptr::null_mut();
        GdipCreateSolidFill(color, &mut b);
        GdipFillEllipse(g, b, cx * s - r, cy * s - r, r * 2.0, r * 2.0);
        GdipDeleteBrush(b);
    }
}

fn text(
    g: *mut c_void,
    content: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    font: *mut c_void,
    fmt: *mut c_void,
    color: u32,
    s: f32,
) {
    if content.is_empty() {
        return;
    }
    unsafe {
        let mut b = ptr::null_mut();
        GdipCreateSolidFill(color, &mut b);
        let rf = RectF {
            x: x * s,
            y: y * s,
            width: w * s,
            height: h * s,
        };
        let w16 = wide(content);
        let len = (w16.len() - 1) as i32;
        GdipDrawString(g, w16.as_ptr(), len, font, &rf, fmt, b);
        GdipDeleteBrush(b);
    }
}

fn line(g: *mut c_void, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, s: f32) {
    unsafe {
        let mut p = ptr::null_mut();
        GdipCreatePen1(color, (s).max(1.0), 2, &mut p);
        GdipDrawLine(g, p, x1 * s, y1 * s, x2 * s, y2 * s);
        GdipDeletePen(p);
    }
}

// --- Rendering ---

fn draw_toggle(g: *mut c_void, r: Rect4, on: bool, s: f32) {
    let (x, y, w, h) = r;
    let (track_fill, track_border, knob_x) = if on {
        (C_BLUE, C_BLUE, x + w - h + (h - w + h) * 0.0 + (w - h))
    } else {
        (argb(0xE2, 0xE8, 0xF0), argb(0xCB, 0xD5, 0xE1), x + 3.0)
    };
    let _ = knob_x;
    let kx = if on { x + w - (h - 4.0) - 2.0 } else { x + 2.0 };
    round_rect(
        g,
        x,
        y,
        w,
        h,
        h / 2.0,
        track_fill,
        track_border,
        if on { 0.0 } else { 1.0 },
        s,
    );
    circle(
        g,
        kx + (h - 4.0) / 2.0,
        y + h / 2.0,
        (h - 4.0) / 2.0,
        C_CARD,
        s,
    );
}

fn draw_primary_btn(
    g: *mut c_void,
    f: &GdipFonts,
    r: Rect4,
    label: &str,
    is_paused: bool,
    hovered: bool,
    pressed: bool,
    s: f32,
) {
    let (x, y, w, h) = r;
    let base = if is_paused { C_GREEN } else { C_BLUE };
    let fill = if pressed {
        C_BLUE_PRESS
    } else if hovered {
        if is_paused {
            C_GREEN_HOVER
        } else {
            C_BLUE_HOVER
        }
    } else {
        base
    };
    round_rect(g, x, y, w, h, 10.0, fill, 0, 0.0, s);
    text(g, label, x, y, w, h, f.f15b, f.fmt_center, C_CARD, s);
}

fn draw_sec_btn(
    g: *mut c_void,
    f: &GdipFonts,
    r: Rect4,
    label: &str,
    active: bool,
    good: bool,
    hovered: bool,
    pressed: bool,
    s: f32,
) {
    let (x, y, w, h) = r;
    let (fill, border, fg) = if good {
        (
            argb(0xDC, 0xFC, 0xE7),
            argb(0x86, 0xEF, 0xAC),
            argb(0x15, 0x80, 0x3D),
        )
    } else if pressed {
        (argb(0xDB, 0xEA, 0xFE), argb(0x60, 0xA5, 0xFA), C_BLUE_PRESS)
    } else if active || hovered {
        (C_BLUE_SOFT, argb(0x93, 0xC5, 0xFD), C_BLUE)
    } else {
        (C_CARD, argb(0xD5, 0xDC, 0xE8), C_TEXT2)
    };
    round_rect(g, x, y, w, h, 7.0, fill, border, 1.0, s);
    text(g, label, x, y, w, h, f.f12r, f.fmt_center, fg, s);
}

fn render_to_dc(hdc: *mut c_void, client_w: i32, client_h: i32) {
    unsafe {
        let mut g: *mut c_void = ptr::null_mut();
        if GdipCreateFromHDC(hdc, &mut g) != 0 || g.is_null() {
            return;
        }
        GdipSetSmoothingMode(g, 4); // AntiAlias
        GdipSetTextRenderingHint(g, 5); // ClearTypeGridFit
        GdipGraphicsClear(g, C_BG);
        let s = SCALE.with(|c| c.get());
        let lw = client_w as f32 / s;
        let lh = client_h as f32 / s;
        let search_open = SEARCH_OPEN.with(|c| c.get());
        let auto_scroll = AUTO_SCROLL.with(|c| c.get());
        let l = compute_layout(lw, lh, search_open);
        let hover = HOVER_BTN.with(|c| c.get());
        let press = PRESS_BTN.with(|c| c.get());

        let scale_key = (s * 100.0).round() as u32;
        FONTS.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.is_none() {
                *slot = Some((scale_key, GdipFonts::create(s)));
            }
            let f = &slot.as_ref().unwrap().1;

            // --- Compact status banner (merged header + status) ---
            round_rect(
                g, l.banner.0, l.banner.1, l.banner.2, l.banner.3, 14.0, C_CARD, C_BORDER, 1.0, s,
            );
            let (dot_col, head_txt_col) = match st_status() {
                TrayStatus::Idle => (argb(0x64, 0x74, 0x8B), C_TEXT),
                TrayStatus::Recording => (C_GREEN, C_TEXT),
                TrayStatus::PausedIdle | TrayStatus::PausedRecording => {
                    (argb(0xD9, 0x77, 0x06), C_TEXT)
                }
            };
            circle(g, l.banner.0 + 28.0, l.banner.1 + 28.0, 6.0, dot_col, s);
            text(
                g,
                gui_headline(st_status()),
                l.banner.0 + 44.0,
                l.banner.1 + 10.0,
                300.0,
                34.0,
                f.f22b,
                f.fmt_left,
                head_txt_col,
                s,
            );
            let detail_now = VIEW.with(|v| v.borrow().detail.clone());
            let subline = gui_subline(st_status(), detail_now.as_deref());
            let sub_w = (l.pause_btn.0 - 20.0) - (l.banner.0 + 44.0);
            text(
                g,
                &subline,
                l.banner.0 + 44.0,
                l.banner.1 + 45.0,
                sub_w,
                24.0,
                f.f13r,
                f.fmt_left,
                C_MUTED,
                s,
            );
            let paused = VIEW.with(|v| v.borrow().paused);
            draw_primary_btn(
                g,
                f,
                l.pause_btn,
                pause_menu_text(paused),
                paused,
                hover == Some(PanelButton::Pause),
                press == Some(PanelButton::Pause),
                s,
            );

            // --- Save location line ---
            text(
                g,
                "保存位置",
                l.save_label.0,
                l.save_label.1,
                l.save_label.2,
                l.save_label.3,
                f.f13r,
                f.fmt_left,
                C_MUTED,
                s,
            );
            let dir_str = VIEW.with(|v| v.borrow().dir_text.clone());
            text(
                g,
                &dir_str,
                l.save_path.0,
                l.save_path.1,
                l.save_path.2,
                l.save_path.3,
                f.f13r,
                f.fmt_path,
                C_TEXT2,
                s,
            );
            draw_sec_btn(
                g,
                f,
                l.change_dir_btn,
                "更改位置",
                false,
                false,
                hover == Some(PanelButton::ChangeDir),
                press == Some(PanelButton::ChangeDir),
                s,
            );
            draw_sec_btn(
                g,
                f,
                l.open_dir_btn,
                "打开文件夹",
                false,
                false,
                hover == Some(PanelButton::OpenDir),
                press == Some(PanelButton::OpenDir),
                s,
            );

            // --- Full transcript card ---
            round_rect(
                g, l.card.0, l.card.1, l.card.2, l.card.3, 14.0, C_CARD, C_BORDER, 1.0, s,
            );
            text(
                g,
                "完整字幕",
                l.title_rect.0,
                l.title_rect.1,
                l.title_rect.2,
                l.title_rect.3,
                f.f15b,
                f.fmt_left,
                C_TEXT,
                s,
            );
            let pv = VIEW.with(|v| v.borrow().preview.clone());
            let info = if pv.is_empty() || pv.starts_with('（') {
                String::new()
            } else {
                format!("共 {} 行", pv.matches("\r\n").count() + 1)
            };
            text(
                g,
                &info,
                l.lines_info_rect.0,
                l.lines_info_rect.1,
                l.lines_info_rect.2,
                l.lines_info_rect.3,
                f.f12r,
                f.fmt_left,
                C_FAINT,
                s,
            );

            // Toolbar buttons (compact secondary buttons, right-aligned in card header)
            draw_sec_btn(
                g,
                f,
                l.search_btn,
                "搜索 (Ctrl+F)",
                search_open,
                false,
                hover == Some(PanelButton::Search),
                press == Some(PanelButton::Search),
                s,
            );
            let copied_now =
                COPY_OK_UNTIL.with(|c| c.get().map(|t| Instant::now() < t).unwrap_or(false));
            draw_sec_btn(
                g,
                f,
                l.copy_btn,
                if copied_now {
                    "已复制"
                } else {
                    "复制全文"
                },
                false,
                copied_now,
                hover == Some(PanelButton::CopyFull),
                press == Some(PanelButton::CopyFull),
                s,
            );
            // Auto-scroll toggle button (text + mini switch)
            let as_hovered = hover == Some(PanelButton::ToggleAutoScroll)
                || press == Some(PanelButton::ToggleAutoScroll);
            if as_hovered {
                round_rect(
                    g,
                    l.auto_scroll_btn.0 - 4.0,
                    l.auto_scroll_btn.1,
                    l.auto_scroll_btn.2 + 4.0,
                    l.auto_scroll_btn.3,
                    7.0,
                    C_BLUE_SOFT,
                    0,
                    0.0,
                    s,
                );
            }
            text(
                g,
                "自动滚到底部",
                l.auto_scroll_btn.0,
                l.auto_scroll_btn.1,
                80.0,
                l.auto_scroll_btn.3,
                f.f12r,
                f.fmt_left,
                if auto_scroll { C_BLUE } else { C_MUTED },
                s,
            );
            draw_toggle(g, l.auto_scroll_track, auto_scroll, s);
            draw_sec_btn(
                g,
                f,
                l.latest_btn,
                "打开文件",
                false,
                false,
                hover == Some(PanelButton::Latest),
                press == Some(PanelButton::Latest),
                s,
            );

            // Divider & optional search bar
            line(
                g,
                l.card.0 + 14.0,
                l.card.1 + 44.0,
                l.card.0 + l.card.2 - 14.0,
                l.card.1 + 44.0,
                C_DIVIDER,
                s,
            );
            if search_open {
                draw_sec_btn(
                    g,
                    f,
                    l.search_prev_btn,
                    "上一个",
                    false,
                    false,
                    hover == Some(PanelButton::SearchPrev),
                    press == Some(PanelButton::SearchPrev),
                    s,
                );
                draw_sec_btn(
                    g,
                    f,
                    l.search_next_btn,
                    "下一个",
                    false,
                    false,
                    hover == Some(PanelButton::SearchNext),
                    press == Some(PanelButton::SearchNext),
                    s,
                );
                let slabel = SEARCH_LABEL.with(|s| s.borrow().clone());
                text(
                    g,
                    &slabel,
                    l.search_count_text.0,
                    l.search_count_text.1,
                    l.search_count_text.2,
                    l.search_count_text.3,
                    f.f12r,
                    f.fmt_center,
                    C_MUTED,
                    s,
                );
                draw_sec_btn(
                    g,
                    f,
                    l.search_close_btn,
                    "关闭",
                    false,
                    false,
                    hover == Some(PanelButton::SearchClose),
                    press == Some(PanelButton::SearchClose),
                    s,
                );
                line(
                    g,
                    l.card.0 + 14.0,
                    l.search_input.1 + l.search_input.3 + 6.0,
                    l.card.0 + l.card.2 - 14.0,
                    l.search_input.1 + l.search_input.3 + 6.0,
                    C_DIVIDER,
                    s,
                );
            }

            // --- Footer: lightweight autostart Toggle Switch + hint ---
            draw_toggle(g, l.autostart_track, VIEW.with(|v| v.borrow().autostart), s);
            text(
                g,
                "开机自动启动",
                l.autostart_label.0,
                l.autostart_label.1,
                l.autostart_label.2,
                l.autostart_label.3,
                f.f13r,
                f.fmt_left,
                C_TEXT2,
                s,
            );
            text(
                g,
                "点 X 收进托盘后台继续监听",
                l.footer_hint.0,
                l.footer_hint.1,
                l.footer_hint.2,
                l.footer_hint.3,
                f.f12r,
                f.fmt_right,
                C_FAINT,
                s,
            );
        });

        GdipDeleteGraphics(g);
    }
}

fn st_status() -> TrayStatus {
    VIEW.with(|v| v.borrow().status)
}

#[repr(C)]
struct MinMaxInfo {
    pt_reserved: POINT,
    pt_max_size: POINT,
    pt_max_position: POINT,
    pt_min_track_size: POINT,
    pt_max_track_size: POINT,
}

unsafe extern "system" fn gui_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            GetClientRect(hwnd, &mut rc);
            let cw = rc.right - rc.left;
            let ch = rc.bottom - rc.top;
            if cw > 0 && ch > 0 {
                let mem = CreateCompatibleDC(hdc);
                let bmp = CreateCompatibleBitmap(hdc, cw, ch);
                let old = SelectObject(mem, bmp);
                render_to_dc(mem, cw, ch);
                BitBlt(hdc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
                SelectObject(mem, old);
                DeleteObject(bmp);
                DeleteDC(mem);
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_GETMINMAXINFO => {
            unsafe {
                if lparam != 0 {
                    let s = SCALE.with(|c| c.get());
                    let style = WS_OVERLAPPED
                        | WS_CAPTION
                        | WS_SYSMENU
                        | WS_MINIMIZEBOX
                        | WS_MAXIMIZEBOX
                        | WS_THICKFRAME;
                    let mut r = RECT {
                        left: 0,
                        top: 0,
                        right: (MIN_W * s) as i32,
                        bottom: (MIN_H * s) as i32,
                    };
                    AdjustWindowRectEx(&mut r, style, 0, 0);
                    let mmi = &mut *(lparam as *mut MinMaxInfo);
                    mmi.pt_min_track_size.x = (r.right - r.left).max((MIN_W * s) as i32);
                    mmi.pt_min_track_size.y = (r.bottom - r.top).max((MIN_H * s) as i32);
                }
            }
            0
        }
        WM_SIZE => {
            if wparam != 1 {
                // SIZE_MINIMIZED = 1: skip reflow when minimized
                sync_child_layout(hwnd);
            }
            invalidate(hwnd);
            0
        }
        WM_TIMER => {
            if wparam == COPY_TIMER_ID {
                unsafe {
                    KillTimer(hwnd, COPY_TIMER_ID);
                }
                COPY_OK_UNTIL.with(|c| c.set(None));
                invalidate(hwnd);
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            let (lx, ly) = cursor_logical_xy(lparam);
            let (lw, lh) = logical_client_size(hwnd);
            let so = SEARCH_OPEN.with(|c| c.get());
            let cmd = hit_button(lx, ly, lw, lh, so);
            if HOVER_BTN.with(|c| c.get()) != cmd {
                HOVER_BTN.with(|c| c.set(cmd));
                unsafe {
                    let mut tm = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tm);
                }
                invalidate(hwnd);
            }
            0
        }
        WM_MOUSELEAVE => {
            HOVER_BTN.with(|c| c.set(None));
            invalidate(hwnd);
            0
        }
        WM_LBUTTONDOWN => {
            let (lx, ly) = cursor_logical_xy(lparam);
            let (lw, lh) = logical_client_size(hwnd);
            let so = SEARCH_OPEN.with(|c| c.get());
            let btn = hit_button(lx, ly, lw, lh, so);
            PRESS_BTN.with(|c| c.set(btn));
            if btn.is_some() {
                unsafe { SetCapture(hwnd) };
            }
            invalidate(hwnd);
            0
        }
        WM_LBUTTONUP => {
            let (lx, ly) = cursor_logical_xy(lparam);
            let (lw, lh) = logical_client_size(hwnd);
            let so = SEARCH_OPEN.with(|c| c.get());
            let released_on = hit_button(lx, ly, lw, lh, so);
            let pressed = PRESS_BTN.with(|c| c.replace(None));
            unsafe {
                ReleaseCapture();
            }
            if pressed.is_some() && pressed == released_on {
                if let Some(b) = released_on {
                    trigger_button(hwnd, b);
                }
            }
            invalidate(hwnd);
            0
        }
        WM_SETCURSOR => {
            unsafe {
                if (lparam & 0xFFFF) as i32 == HTCLIENT as i32 {
                    SetCursor(LoadCursorW(ptr::null_mut(), IDC_ARROW));
                    return 1;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_COMMAND => {
            // Search box EN_CHANGE notification
            let sed = EDIT_SEARCH.with(|c| c.get());
            if lparam != 0 && lparam as HWND == sed && ((wparam >> 16) & 0xFFFF) == 0x0300 {
                refresh_search_matches(hwnd, true, true);
                return 0;
            }
            if (wparam >> 16) & 0xFFFF == 0 {
                let id = (wparam & 0xFFFF) as u32;
                if matches!(
                    id,
                    CMD_PAUSE
                        | CMD_AUTOSTART
                        | CMD_CHANGE_DIR
                        | CMD_OPEN_DIR
                        | CMD_OPEN_LATEST
                        | CMD_OPEN_PANEL
                        | CMD_EXIT
                ) {
                    crate::tray_win::push_menu_event(id);
                    return 0;
                }
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_KEYDOWN => {
            if wparam as u32 == b'f' as u32 && ctrl_pressed() {
                open_search_panel(hwnd);
                return 0;
            }
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => unsafe {
            use windows_sys::Win32::Graphics::Gdi::{SetBkColor, SetBkMode, SetTextColor};
            let hdc = wparam as *mut c_void;
            let _ = SetBkMode(hdc, 2);
            let _ = SetBkColor(hdc, colorref(255, 255, 255));
            let _ = SetTextColor(hdc, colorref(0x1F, 0x29, 0x37));
            white_brush() as LRESULT
        },
        WM_CLOSE => {
            hide_main_window(hwnd);
            0
        }
        WM_DESTROY => {
            FONTS.with(|slot| {
                if let Some((_, f)) = slot.borrow_mut().take() {
                    f.destroy();
                }
            });
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn trigger_button(hwnd: HWND, b: PanelButton) {
    match b {
        PanelButton::Pause => crate::tray_win::push_menu_event(CMD_PAUSE),
        PanelButton::Autostart => crate::tray_win::push_menu_event(CMD_AUTOSTART),
        PanelButton::ChangeDir => crate::tray_win::push_menu_event(CMD_CHANGE_DIR),
        PanelButton::OpenDir => crate::tray_win::push_menu_event(CMD_OPEN_DIR),
        PanelButton::Latest => crate::tray_win::push_menu_event(CMD_OPEN_LATEST),
        PanelButton::Search => {
            if SEARCH_OPEN.with(|c| c.get()) {
                open_search_panel(hwnd);
            } else {
                open_search_panel(hwnd);
            }
        }
        PanelButton::CopyFull => do_copy_full(hwnd),
        PanelButton::ToggleAutoScroll => {
            let next = !AUTO_SCROLL.with(|c| c.get());
            AUTO_SCROLL.with(|c| c.set(next));
            if next {
                scroll_preview_bottom(EDIT_FULL.with(|c| c.get()));
            }
            invalidate(hwnd);
        }
        PanelButton::SearchPrev => search_step(hwnd, -1),
        PanelButton::SearchNext => search_step(hwnd, 1),
        PanelButton::SearchClose => close_search_panel(hwnd),
    }
}

pub fn create_main_window(captions_dir_str: &str) -> Result<GuiWindowHandles, String> {
    ensure_gdiplus();
    unsafe {
        SetProcessDPIAware();
        let s = system_scale();
        SCALE.with(|c| c.set(s));
        VIEW.with(|v| v.borrow_mut().dir_text = captions_dir_str.to_string());

        let hinst = GetModuleHandleW(ptr::null());
        let cls = wide(WINDOW_CLASS);
        // Resizable top-level window (thick frame + maximize box), child area clipped from parent paint.
        let win_style = WS_OVERLAPPED
            | WS_CAPTION
            | WS_SYSMENU
            | WS_MINIMIZEBOX
            | WS_MAXIMIZEBOX
            | WS_THICKFRAME
            | 0x0200_0000;
        let wc = WNDCLASSW {
            style: 3,
            lpfnWndProc: Some(gui_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: ptr::null_mut(),
            hCursor: LoadCursorW(ptr::null_mut(), IDC_ARROW),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: cls.as_ptr(),
        };
        RegisterClassW(&wc);

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: (DEFAULT_W * s).round() as i32,
            bottom: (DEFAULT_H * s).round() as i32,
        };
        AdjustWindowRectEx(&mut rc, win_style, 0, 0);
        let ow = rc.right - rc.left;
        let oh = rc.bottom - rc.top;
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let pos_x = ((sw - ow) / 2).max(0);
        let pos_y = ((sh - oh) / 2).max(0);

        let hwnd = CreateWindowExW(
            0,
            cls.as_ptr(),
            wide("Teams 字幕助手").as_ptr(),
            win_style,
            pos_x,
            pos_y,
            ow,
            oh,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return Err("CreateWindowExW main window failed".into());
        }

        let dark = 0i32;
        let _ = DwmSetWindowAttribute(hwnd, 20, &dark as *const i32 as *const c_void, 4);
        let corner = 2i32;
        let _ = DwmSetWindowAttribute(hwnd, 33, &corner as *const i32 as *const c_void, 4);
        let cap_col = colorref(0xF4, 0xF6, 0xFA);
        let _ = DwmSetWindowAttribute(hwnd, 35, &cap_col as *const u32 as *const c_void, 4);
        let txt_col = colorref(0x11, 0x18, 0x27);
        let _ = DwmSetWindowAttribute(hwnd, 36, &txt_col as *const u32 as *const c_void, 4);

        let edit_font = CreateFontW(
            -((13.5 * s).round() as i32),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        );
        if edit_font.is_null() {
            return Err("CreateFontW failed".into());
        }

        MAIN_HWND.with(|c| c.set(hwnd));
        EDIT_FONT_H.with(|c| c.set(edit_font as isize));
        // ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY | ES_NOHIDESEL | WS_VSCROLL | WS_CHILD | WS_VISIBLE
        let preview_style: u32 =
            0x4 | 0x40 | 0x800 | 0x100 | 0x0020_0000 | 0x4000_0000 | 0x1000_0000;
        let edit_full = create_edit_child(hwnd, hinst, preview_style, edit_font as isize, None);
        // Single-line search input with thin border: ES_AUTOHSCROLL | WS_BORDER | WS_CHILD (hidden by default)
        let search_style: u32 = 0x80 | 0x0080_0000 | 0x4000_0000;
        let edit_search = create_edit_child(
            hwnd,
            hinst,
            search_style,
            edit_font as isize,
            Some("输入关键词搜索字幕"),
        );
        if edit_full.is_null() || edit_search.is_null() {
            DestroyWindow(hwnd);
            DeleteObject(edit_font as *mut c_void);
            return Err("Create EDIT child failed".into());
        }

        EDIT_FULL.with(|c| c.set(edit_full));
        EDIT_SEARCH.with(|c| c.set(edit_search));
        subclass_edit(edit_full, preview_subclass_proc);
        subclass_edit(edit_search, search_subclass_proc);

        sync_child_layout(hwnd);
        ShowWindow(edit_search, SW_HIDE);
        ShowWindow(hwnd, SW_HIDE); // start hidden in tray

        Ok(GuiWindowHandles { hwnd })
    }
}

fn system_scale() -> f32 {
    unsafe {
        let dc = GetDC(ptr::null_mut());
        let dpi = if !dc.is_null() {
            let v = GetDeviceCaps(dc, 90);
            ReleaseDC(ptr::null_mut(), dc);
            v
        } else {
            96
        };
        (dpi as f32 / 96.0).max(1.0)
    }
}

pub fn update_main_window(
    gui: &GuiWindowHandles,
    status: TrayStatus,
    detail: Option<&str>,
    paused: bool,
    preview: &str,
    autostart_on: bool,
    save_dir_display: &str,
) {
    let text_changed = LAST_TEXT.with(|c| {
        let mut c = c.borrow_mut();
        if c.as_str() != preview {
            c.clear();
            c.push_str(preview);
            true
        } else {
            false
        }
    });
    let state_changed = VIEW.with(|v| {
        let mut v = v.borrow_mut();
        let next = ViewState {
            status,
            paused,
            autostart: autostart_on,
            has_child: matches!(status, TrayStatus::Recording | TrayStatus::PausedRecording),
            detail: detail.map(|s| s.to_string()),
            preview: preview.to_string(),
            dir_text: save_dir_display.to_string(),
        };
        if *v != next {
            *v = next;
            true
        } else {
            false
        }
    });

    let edit = EDIT_FULL.with(|c| c.get());
    if text_changed && !edit.is_null() {
        unsafe {
            let old_first = SendMessageW(edit, EM_GETFIRSTVISIBLELINE_MSG, 0, 0);
            let had_text =
                windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextLengthW(edit) > 0;
            SendMessageW(edit, 0x000B, 0, 0); // WM_SETREDRAW false
            let w = wide(preview);
            SetWindowTextW(edit, w.as_ptr());
            SendMessageW(edit, 0x000B, 1, 0); // WM_SETREDRAW true
            RedrawWindow(
                edit,
                ptr::null(),
                ptr::null_mut(),
                RDW_INVALIDATE | RDW_ERASE,
            );
            if AUTO_SCROLL.with(|c| c.get()) {
                scroll_preview_bottom(edit);
            } else if had_text {
                let cur_first = SendMessageW(edit, EM_GETFIRSTVISIBLELINE_MSG, 0, 0);
                SendMessageW(edit, EM_LINESCROLL_MSG, 0, old_first - cur_first);
            } else {
                // First load while auto-scroll off: start at top, never move caret.
                SendMessageW(edit, WM_VSCROLL_MSG, 0 /* SB_TOP */, 0);
            }
            HideCaret(edit);
            if SEARCH_OPEN.with(|c| c.get()) {
                refresh_search_matches(gui.hwnd, false, false);
            }
        }
    }

    if state_changed || text_changed {
        unsafe {
            InvalidateRect(gui.hwnd, ptr::null(), 0);
        }
    }
}

pub fn set_window_icon(gui: &GuiWindowHandles, small: HICON, big: HICON) {
    unsafe {
        SendMessageW(gui.hwnd, WM_SETICON, 0, small as isize);
        SendMessageW(gui.hwnd, WM_SETICON, 1, big as isize);
    }
}

pub fn show_main_window(gui: &GuiWindowHandles) {
    unsafe {
        if IsIconic(gui.hwnd) != 0 {
            ShowWindow(gui.hwnd, SW_RESTORE);
        } else {
            ShowWindow(gui.hwnd, SW_SHOW);
        }
        BringWindowToTop(gui.hwnd);
        SetForegroundWindow(gui.hwnd);
        HideCaret(EDIT_FULL.with(|c| c.get()));
    }
}

/// Called by a second instance when the user double-clicks the exe again while an instance is running:
/// finds the existing main window and asks it to open/foreground its panel.
pub fn notify_existing_panel_to_show() -> bool {
    const ASFW_ANY: u32 = 0xFFFF_FFFF;
    unsafe {
        // Hand foreground-set privilege to the existing instance before asking it to pop up,
        // so Windows foreground-lock rules still let SetForegroundWindow succeed after we exit.
        AllowSetForegroundWindow(ASFW_ANY);
        let cls = wide(WINDOW_CLASS);
        let hwnd = FindWindowW(cls.as_ptr(), ptr::null());
        if hwnd.is_null() {
            return false;
        }
        PostMessageW(hwnd, WM_COMMAND, CMD_OPEN_PANEL as WPARAM, 0) != 0
    }
}

pub fn is_main_window_visible(gui: &GuiWindowHandles) -> bool {
    unsafe { IsWindowVisible(gui.hwnd) != 0 }
}

pub fn hide_main_window(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn destroy_main_window(gui: &GuiWindowHandles) {
    unsafe {
        if !gui.hwnd.is_null() {
            DestroyWindow(gui.hwnd);
        }
        let fh = EDIT_FONT_H.with(|c| c.replace(0));
        if fh != 0 {
            DeleteObject(fh as *mut c_void);
        }
    }
}

fn invalidate(hwnd: HWND) {
    unsafe {
        InvalidateRect(hwnd, ptr::null(), 0);
    }
}
