//! Native Win32 tray icon + hidden window message loop + popup menu.
//!
//! Implemented directly on `windows-sys` (~zero extra dependency weight) so
//! `teams-caption-watchdog.exe` stays a tiny single-file binary.
//!
//! Architecture: WNDPROC only pushes lightweight events into a thread-local
//! queue; the main thread's `GetMessageW` loop consumes them. All menu handling,
//! UIA polling and child management run on the main thread (no cross-thread COM).

use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, DrawIconEx,
    GetCursorPos, GetMessageW, IsWindow, KillTimer, LoadImageW, ModifyMenuW, PostMessageW,
    PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    SetProcessDPIAware, SetTimer, ShowWindow, TrackPopupMenu, TranslateMessage, DI_NORMAL, HICON,
    HMENU, ICONINFO, IMAGE_ICON, LR_DEFAULTCOLOR, MF_BYCOMMAND, MF_CHECKED, MF_DISABLED,
    MF_SEPARATOR, MF_STRING, MSG, SM_CXICON, SM_CXSMICON, SW_HIDE, TPM_RETURNCMD, WM_APP, WM_CLOSE,
    WM_COMMAND, WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_QUIT, WM_RBUTTONUP, WM_TIMER,
    WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

pub const WINDOW_CLASS: &str = "TcrRustTrayWindow";
pub const WM_TRAY_CALLBACK: u32 = WM_APP + 1;
pub const TIMER_ID: usize = 1;
pub const GUI_TIMER_ID: usize = 2;

pub const CMD_STATUS: u32 = 1000;
pub const CMD_OPEN_DIR: u32 = 1001;
pub const CMD_OPEN_LATEST: u32 = 1002;
pub const CMD_PAUSE: u32 = 1003;
pub const CMD_EXIT: u32 = 1004;
pub const CMD_OPEN_PANEL: u32 = 1005;
pub const CMD_AUTOSTART: u32 = 1006;
pub const CMD_CHANGE_DIR: u32 = 1007;
pub const CMD_INSTALL_APP: u32 = 1008;
pub const CMD_ROLLBACK_APP: u32 = 1009;
pub const CMD_UNINSTALL_APP: u32 = 1010;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PumpEvent {
    Tick,
    GuiTick,
    ReinitTray,
    LeftClick,
    RightClick,
    Menu(u32),
    FolderPicked(Option<String>),
    Quit,
}

pub enum LoopEvent {
    Tick,
    GuiTick,
    ReinitTray,
    LeftClick,
    FolderPicked(Option<String>),
    Menu(u32),
}

// Global cross-thread queue so worker threads (e.g. STA folder picker) can push results.
static EVENTS: OnceLock<Mutex<VecDeque<PumpEvent>>> = OnceLock::new();
static TRAY_OWNER_HWND: AtomicIsize = AtomicIsize::new(0);

fn event_queue() -> &'static Mutex<VecDeque<PumpEvent>> {
    EVENTS.get_or_init(|| Mutex::new(VecDeque::new()))
}

fn push_event(ev: PumpEvent) {
    let mut q = event_queue().lock().unwrap_or_else(|e| e.into_inner());
    if matches!(
        ev,
        PumpEvent::Tick | PumpEvent::GuiTick | PumpEvent::ReinitTray | PumpEvent::Quit
    ) && q.contains(&ev)
    {
        return;
    }
    q.push_back(ev);
}

pub(crate) fn push_menu_event(cmd: u32) {
    push_event(PumpEvent::Menu(cmd));
}

/// Called from the STA picker worker thread: enqueue result and wake main message loop.
pub fn push_folder_picked(res: Option<String>) {
    push_event(PumpEvent::FolderPicked(res));
    unsafe {
        let h = TRAY_OWNER_HWND.load(Ordering::SeqCst);
        if h != 0 {
            PostMessageW(h as _, 0 /* WM_NULL wake */, 0, 0);
        }
    }
}

fn taskbar_created_message() -> u32 {
    static TASKBAR_MSG: OnceLock<u32> = OnceLock::new();
    *TASKBAR_MSG.get_or_init(|| unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) })
}

fn take_events() -> Vec<PumpEvent> {
    let mut q = event_queue().lock().unwrap_or_else(|e| e.into_inner());
    q.drain(..).collect()
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct TrayIconHandles {
    pub idle: HICON,
    pub recording: HICON,
    pub paused: HICON,
    pub big: HICON,
}

impl TrayIconHandles {
    pub fn for_status(&self, recording: bool, paused: bool) -> HICON {
        if paused {
            self.paused
        } else if recording {
            self.recording
        } else {
            self.idle
        }
    }

    pub fn destroy_all(&self) {
        unsafe {
            DestroyIcon(self.idle);
            DestroyIcon(self.recording);
            DestroyIcon(self.paused);
            DestroyIcon(self.big);
        }
    }
}

pub struct TrayWindowHandles {
    pub hwnd: HWND,
    pub hmenu: HMENU,
    pub icons: TrayIconHandles,
}

/// Embedded premultiplied BGRA 32x32 Microsoft Teams icon (from installed Teams package icon).
static TEAMS_32_BGRA: &[u8] = include_bytes!("../assets/teams_32.bgra");

/// Build Teams icon with optional small status dot badge at bottom-right (None = pure Teams icon).
fn make_teams_icon(badge: Option<(u8, u8, u8)>) -> HICON {
    const N: usize = 32;
    let mut xor_bits = TEAMS_32_BGRA.to_vec(); // already premultiplied BGRA
    assert_eq!(xor_bits.len(), N * N * 4);
    let mut and_mask = vec![0u8; 4 * N]; // 4 bytes per 32px row (1 = transparent)

    for y in 0..N {
        for x in 0..N {
            let idx = (y * N + x) * 4;
            if xor_bits[idx + 3] == 0 {
                and_mask[y * 4 + x / 8] |= 1 << (7 - (x % 8));
            }
        }
    }

    if let Some((br, bg, bb)) = badge {
        // Bottom-right badge: white outer ring (radius 7.6) + colored inner dot (radius 5.4).
        let (cx, cy) = (24.5_f64, 24.5_f64);
        for y in 0..N {
            for x in 0..N {
                let dx = x as f64 - cx;
                let dy = y as f64 - cy;
                let d2 = dx * dx + dy * dy;
                if d2 <= 7.6 * 7.6 {
                    let idx = (y * N + x) * 4;
                    let (r, g, b) = if d2 <= 5.4 * 5.4 {
                        (br, bg, bb)
                    } else {
                        (255u8, 255u8, 255u8)
                    };
                    xor_bits[idx] = b;
                    xor_bits[idx + 1] = g;
                    xor_bits[idx + 2] = r;
                    xor_bits[idx + 3] = 255;
                    // Clear transparency mask bit -> opaque badge pixel.
                    and_mask[y * 4 + x / 8] &= !(1 << (7 - (x % 8)));
                }
            }
        }
    }

    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: N as i32,
                biHeight: -(N as i32), // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [windows_sys::Win32::Graphics::Gdi::RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        let mut bits_ptr: *mut c_void = ptr::null_mut();
        let hbm_color = CreateDIBSection(
            ptr::null_mut(),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            ptr::null_mut(),
            0,
        );
        if hbm_color.is_null() {
            return ptr::null_mut();
        }
        ptr::copy_nonoverlapping(xor_bits.as_ptr(), bits_ptr as *mut u8, xor_bits.len());
        let hbm_mask = CreateBitmap(N as i32, N as i32, 1, 1, and_mask.as_ptr() as *const c_void);
        let mut ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&mut ii);
        DeleteObject(hbm_color);
        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask);
        }
        hicon
    }
}

/// Load a native-resolution HICON from the embedded multi-size .ico resource (ID 1)
/// via LoadImageW so Windows picks the exact native pixel entry with no upscaling blur.
/// Adds optional status dot badge composited onto a 32bpp premultiplied BGRA DIB.
fn make_teams_hicon(size: i32, badge: Option<(u8, u8, u8)>) -> HICON {
    let n = size.clamp(16, 256);
    unsafe {
        let hinst = GetModuleHandleW(ptr::null_mut());
        let res_id = 1usize as *const u16; // MAKEINTRESOURCEW(1)
        let base_hicon = LoadImageW(hinst, res_id, IMAGE_ICON, n, n, LR_DEFAULTCOLOR) as HICON;
        if base_hicon.is_null() {
            return make_teams_icon(badge);
        }
        let Some((br, bg, bb)) = badge else {
            return base_hicon;
        };
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: n,
                biHeight: -n, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [windows_sys::Win32::Graphics::Gdi::RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        let mut bits_ptr: *mut c_void = ptr::null_mut();
        let hbm_color = CreateDIBSection(
            ptr::null_mut(),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            ptr::null_mut(),
            0,
        );
        if hbm_color.is_null() || bits_ptr.is_null() {
            DestroyIcon(base_hicon);
            return make_teams_icon(badge);
        }
        let pixels = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (n * n * 4) as usize);
        pixels.fill(0);
        let hdc = CreateCompatibleDC(ptr::null_mut());
        if hdc.is_null() {
            DeleteObject(hbm_color);
            DestroyIcon(base_hicon);
            return make_teams_icon(badge);
        }
        let old = SelectObject(hdc, hbm_color);
        DrawIconEx(hdc, 0, 0, base_hicon, n, n, 0, ptr::null_mut(), DI_NORMAL);
        SelectObject(hdc, old);
        DeleteDC(hdc);
        DestroyIcon(base_hicon);

        let scale = n as f64 / 32.0;
        let cx = 24.5 * scale;
        let cy = 24.5 * scale;
        let r_out = 7.6 * scale;
        let r_in = 5.4 * scale;
        for y in 0..n as usize {
            for x in 0..n as usize {
                let dx = x as f64 - cx;
                let dy = y as f64 - cy;
                let d2 = dx * dx + dy * dy;
                if d2 <= r_out * r_out {
                    let i = (y * n as usize + x) * 4;
                    if d2 <= r_in * r_in {
                        pixels[i] = bb;
                        pixels[i + 1] = bg;
                        pixels[i + 2] = br;
                    } else {
                        pixels[i] = 255;
                        pixels[i + 1] = 255;
                        pixels[i + 2] = 255;
                    }
                    pixels[i + 3] = 255;
                }
            }
        }

        let and_mask = vec![0u8; ((n as usize + 31) / 32) * 4 * n as usize];
        let hbm_mask = CreateBitmap(n, n, 1, 1, and_mask.as_ptr() as *const c_void);
        let mut ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let out_icon = CreateIconIndirect(&mut ii);
        DeleteObject(hbm_color);
        if !hbm_mask.is_null() {
            DeleteObject(hbm_mask);
        }
        if out_icon.is_null() {
            return make_teams_icon(Some((br, bg, bb)));
        }
        out_icon
    }
}

fn fill_tip(nid: &mut NOTIFYICONDATAW, tooltip: &str) {
    let tip = crate::tray_model::to_wide_truncated(tooltip, 127);
    let n = tip.len(); // includes NUL
    nid.szTip[..n].copy_from_slice(&tip);
}

/// Create hidden owner window, popup menu, and register tray icon.
pub fn create_tray_window() -> Result<TrayWindowHandles, String> {
    // Must be DPI-aware BEFORE creating hwnd so GetDpiForWindow(hwnd) returns real DPI (192 at 200%),
    // avoiding 16x16/32x32 icons being stretched on 200% screens.
    let _ = unsafe { SetProcessDPIAware() };
    unsafe {
        let hinst = GetModuleHandleW(ptr::null());
        let class_name = wide(WINDOW_CLASS);
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst as _,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc); // already-registered failure is harmless in same process

        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            class_name.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null_mut(),
        );
        if hwnd.is_null() {
            return Err("CreateWindowExW failed".into());
        }
        ShowWindow(hwnd, SW_HIDE);
        // Allow tray callback messages to pass UIPI message filter from Explorer / scripts.
        ChangeWindowMessageFilterEx(hwnd, WM_TRAY_CALLBACK, 1, ptr::null_mut());

        let dpi = GetDpiForWindow(hwnd).max(96);
        let small_px = GetSystemMetricsForDpi(SM_CXSMICON, dpi).max(16);
        let big_px = GetSystemMetricsForDpi(SM_CXICON, dpi).max(32);
        let icons = TrayIconHandles {
            idle: make_teams_hicon(small_px, None),
            recording: make_teams_hicon(small_px, Some((34, 197, 94))), // CC icon + green badge
            paused: make_teams_hicon(small_px, Some((245, 158, 11))),   // CC icon + amber badge
            big: make_teams_hicon(big_px, None),                        // taskbar / large icon
        };
        if icons.idle.is_null()
            || icons.recording.is_null()
            || icons.paused.is_null()
            || icons.big.is_null()
        {
            icons.destroy_all();
            DestroyWindow(hwnd);
            return Err("CreateIconIndirect failed".into());
        }

        let hmenu = CreatePopupMenu();
        if hmenu.is_null() {
            icons.destroy_all();
            DestroyWindow(hwnd);
            return Err("CreatePopupMenu failed".into());
        }
        let s0 = wide("当前状态：待命（开会自动记录字幕）");
        AppendMenuW(
            hmenu,
            MF_STRING | MF_DISABLED,
            CMD_STATUS as usize,
            s0.as_ptr(),
        );
        AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null());
        let sp = wide("打开字幕面板");
        AppendMenuW(hmenu, MF_STRING, CMD_OPEN_PANEL as usize, sp.as_ptr());
        let s1 = wide("打开字幕文件夹");
        AppendMenuW(hmenu, MF_STRING, CMD_OPEN_DIR as usize, s1.as_ptr());
        let s1c = wide("更改保存位置…");
        AppendMenuW(hmenu, MF_STRING, CMD_CHANGE_DIR as usize, s1c.as_ptr());
        let s2 = wide("打开最新字幕文件");
        AppendMenuW(hmenu, MF_STRING, CMD_OPEN_LATEST as usize, s2.as_ptr());
        AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null());
        let s3 = wide("暂停自动记录");
        AppendMenuW(hmenu, MF_STRING, CMD_PAUSE as usize, s3.as_ptr());
        let sa = wide(crate::autostart::menu_text());
        AppendMenuW(
            hmenu,
            MF_STRING | MF_CHECKED,
            CMD_AUTOSTART as usize,
            sa.as_ptr(),
        );
        AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null());
        let si = wide(
            crate::install_ops::install_menu_state(
                &std::env::current_exe().unwrap_or_default(),
                &crate::install_ops::default_install_dir(),
            )
            .0,
        );
        AppendMenuW(hmenu, MF_STRING, CMD_INSTALL_APP as usize, si.as_ptr());
        let sr = wide(crate::install_ops::rollback_menu_state(true).0);
        AppendMenuW(
            hmenu,
            MF_STRING | MF_DISABLED,
            CMD_ROLLBACK_APP as usize,
            sr.as_ptr(),
        );
        let su = wide(crate::install_ops::uninstall_menu_text());
        AppendMenuW(hmenu, MF_STRING, CMD_UNINSTALL_APP as usize, su.as_ptr());
        AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null());
        let s4 = wide("退出字幕助手");
        AppendMenuW(hmenu, MF_STRING, CMD_EXIT as usize, s4.as_ptr());

        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_CALLBACK;
        nid.hIcon = icons.idle;
        fill_tip(&mut nid, "Teams 字幕助手：正在待命，开会自动记录字幕");

        if Shell_NotifyIconW(NIM_ADD, &mut nid) == 0 {
            DestroyMenu(hmenu);
            icons.destroy_all();
            DestroyWindow(hwnd);
            return Err("Shell_NotifyIconW(NIM_ADD) failed".into());
        }

        TRAY_OWNER_HWND.store(hwnd as isize, Ordering::SeqCst);
        Ok(TrayWindowHandles { hwnd, hmenu, icons })
    }
}

/// Re-register icon with Explorer from scratch (used after Explorer restarts).
pub fn readd_tray_icon(handles: &TrayWindowHandles, tooltip: &str, icon: HICON) -> bool {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = handles.hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_CALLBACK;
        nid.hIcon = icon;
        fill_tip(&mut nid, tooltip);
        Shell_NotifyIconW(NIM_ADD, &mut nid) != 0
    }
}

pub fn update_tray(
    handles: &TrayWindowHandles,
    status_line: &str,
    tooltip: &str,
    icon: HICON,
    paused: bool,
    has_child: bool,
    autostart: bool,
) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = handles.hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_TIP;
        nid.hIcon = icon;
        fill_tip(&mut nid, tooltip);
        if Shell_NotifyIconW(NIM_MODIFY, &mut nid) == 0 {
            // Icon missing (e.g. Explorer restarted): self-heal by re-adding.
            readd_tray_icon(handles, tooltip, icon);
        }

        let st = wide(status_line);
        ModifyMenuW(
            handles.hmenu,
            CMD_STATUS,
            MF_BYCOMMAND | MF_DISABLED,
            CMD_STATUS as usize,
            st.as_ptr(),
        );
        let ptxt = wide(crate::tray_model::pause_menu_text(paused));
        ModifyMenuW(
            handles.hmenu,
            CMD_PAUSE,
            MF_BYCOMMAND | MF_STRING,
            CMD_PAUSE as usize,
            ptxt.as_ptr(),
        );
        let ltxt = wide(crate::tray_model::latest_file_menu_text(has_child));
        ModifyMenuW(
            handles.hmenu,
            CMD_OPEN_LATEST,
            MF_BYCOMMAND | MF_STRING,
            CMD_OPEN_LATEST as usize,
            ltxt.as_ptr(),
        );
        let atxt = wide(crate::autostart::menu_text());
        ModifyMenuW(
            handles.hmenu,
            CMD_AUTOSTART,
            MF_BYCOMMAND | MF_STRING | if autostart { MF_CHECKED } else { 0 },
            CMD_AUTOSTART as usize,
            atxt.as_ptr(),
        );
        let cur_exe = std::env::current_exe().unwrap_or_default();
        let idir = crate::install_ops::default_install_dir();
        let (itxt_s, ienabled) = crate::install_ops::install_menu_state(&cur_exe, &idir);
        let itxt = wide(itxt_s);
        ModifyMenuW(
            handles.hmenu,
            CMD_INSTALL_APP,
            MF_BYCOMMAND | MF_STRING | if ienabled { 0 } else { MF_DISABLED },
            CMD_INSTALL_APP as usize,
            itxt.as_ptr(),
        );
        let has_bak = crate::install_ops::find_valid_backup(&idir).is_some();
        let (rtxt_s, renabled) = crate::install_ops::rollback_menu_state(has_bak);
        let rtxt = wide(rtxt_s);
        ModifyMenuW(
            handles.hmenu,
            CMD_ROLLBACK_APP,
            MF_BYCOMMAND | MF_STRING | if renabled { 0 } else { MF_DISABLED },
            CMD_ROLLBACK_APP as usize,
            rtxt.as_ptr(),
        );
        let utxt = wide(crate::install_ops::uninstall_menu_text());
        ModifyMenuW(
            handles.hmenu,
            CMD_UNINSTALL_APP,
            MF_BYCOMMAND | MF_STRING,
            CMD_UNINSTALL_APP as usize,
            utxt.as_ptr(),
        );
        let etxt = wide(crate::tray_model::exit_menu_text(has_child));
        ModifyMenuW(
            handles.hmenu,
            CMD_EXIT,
            MF_BYCOMMAND | MF_STRING,
            CMD_EXIT as usize,
            etxt.as_ptr(),
        );
    }
}

/// Remove icon, timer, menu, icon bitmaps and owner window. Safe to call once after loop exit.
pub fn destroy_tray_window(handles: &TrayWindowHandles) {
    unsafe {
        let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = handles.hwnd;
        nid.uID = 1;
        Shell_NotifyIconW(NIM_DELETE, &mut nid);
        TRAY_OWNER_HWND.store(0, Ordering::SeqCst);
        KillTimer(handles.hwnd, TIMER_ID);
        KillTimer(handles.hwnd, GUI_TIMER_ID);
        DestroyMenu(handles.hmenu);
        handles.icons.destroy_all();
        if IsWindow(handles.hwnd) != 0 {
            DestroyWindow(handles.hwnd);
        }
    }
}

fn show_popup_menu(handles: &TrayWindowHandles) -> u32 {
    unsafe {
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(handles.hwnd);
        let cmd = TrackPopupMenu(
            handles.hmenu,
            TPM_RETURNCMD,
            pt.x,
            pt.y,
            0,
            handles.hwnd,
            ptr::null(),
        );
        PostMessageW(handles.hwnd, WM_COMMAND, 0, 0);
        if cmd <= 0 {
            0
        } else {
            cmd as u32
        }
    }
}

/// Run Win32 message pump on current thread until quit requested by Menu/Quit or window close.
pub fn run_tray_message_loop(
    handles: &TrayWindowHandles,
    on_event: &mut dyn FnMut(LoopEvent) -> bool,
) -> Result<(), String> {
    unsafe {
        if SetTimer(handles.hwnd, TIMER_ID, 3000, None) == 0 {
            return Err("SetTimer main poll failed".into());
        }
        if SetTimer(handles.hwnd, GUI_TIMER_ID, 1000, None) == 0 {
            KillTimer(handles.hwnd, TIMER_ID);
            return Err("SetTimer GUI poll failed".into());
        }
        let mut msg: MSG = std::mem::zeroed();

        'outer: loop {
            let r = GetMessageW(&mut msg, ptr::null_mut(), 0, 0);
            if r == 0 || msg.message == WM_QUIT {
                break;
            }
            if r < 0 {
                return Err("GetMessageW failed".into());
            }

            TranslateMessage(&msg);
            DispatchMessageW(&msg);

            for ev in take_events() {
                match ev {
                    PumpEvent::Tick => {
                        if !on_event(LoopEvent::Tick) {
                            break 'outer;
                        }
                    }
                    PumpEvent::GuiTick => {
                        if !on_event(LoopEvent::GuiTick) {
                            break 'outer;
                        }
                    }
                    PumpEvent::ReinitTray => {
                        if !on_event(LoopEvent::ReinitTray) {
                            break 'outer;
                        }
                    }
                    PumpEvent::LeftClick => {
                        if !on_event(LoopEvent::LeftClick) {
                            break 'outer;
                        }
                    }
                    PumpEvent::RightClick => {
                        let cmd = show_popup_menu(handles);
                        if cmd != 0 && !on_event(LoopEvent::Menu(cmd)) {
                            break 'outer;
                        }
                    }
                    PumpEvent::Menu(cmd) => {
                        if !on_event(LoopEvent::Menu(cmd)) {
                            break 'outer;
                        }
                    }
                    PumpEvent::FolderPicked(p) => {
                        if !on_event(LoopEvent::FolderPicked(p)) {
                            break 'outer;
                        }
                    }
                    PumpEvent::Quit => break 'outer,
                }
            }
        }
        Ok(())
    }
}

pub fn post_quit() {
    unsafe {
        PostQuitMessage(0);
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == taskbar_created_message() {
        push_event(PumpEvent::ReinitTray);
        return 0;
    }
    match msg {
        WM_TIMER => {
            if wparam == GUI_TIMER_ID {
                push_event(PumpEvent::GuiTick);
            } else {
                push_event(PumpEvent::Tick);
            }
            0
        }
        WM_TRAY_CALLBACK => match lparam as u32 {
            WM_RBUTTONUP => {
                push_event(PumpEvent::RightClick);
                0
            }
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                push_event(PumpEvent::LeftClick);
                0
            }
            _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
        },
        WM_COMMAND => {
            let id = (wparam & 0xFFFF) as u32;
            if id == CMD_OPEN_PANEL && (wparam >> 16) == 0 {
                push_event(PumpEvent::Menu(CMD_OPEN_PANEL));
                0
            } else {
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
        WM_CLOSE => {
            push_event(PumpEvent::Quit);
            unsafe {
                DestroyWindow(hwnd);
                PostQuitMessage(0);
            }
            0
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
