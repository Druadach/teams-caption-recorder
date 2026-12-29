//! Minimal Win32 FFI helpers (named mutex + console attach) without extra crates.

use std::ffi::c_void;

type Handle = *mut c_void;

const ERROR_ALREADY_EXISTS: u32 = 183;
const ATTACH_PARENT_PROCESS: u32 = 0xFFFF_FFFF;

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(attrs: *const c_void, initial_owner: i32, name: *const u16) -> Handle;
    fn GetLastError() -> u32;
    fn CloseHandle(handle: Handle) -> i32;
    fn AttachConsole(process_id: u32) -> i32;
}

pub struct MutexGuard(Handle);

impl Drop for MutexGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

pub enum SingleInstance {
    Guarded(MutexGuard),
    /// CreateMutexW itself failed: proceed anyway (matches Python fallback).
    Unavailable,
    AlreadyExists,
}

pub fn acquire_named_mutex(name: &str) -> SingleInstance {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let h = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    if h.is_null() {
        return SingleInstance::Unavailable;
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            CloseHandle(h);
        }
        return SingleInstance::AlreadyExists;
    }
    SingleInstance::Guarded(MutexGuard(h))
}

/// Best-effort attach to parent console for GUI-subsystem helper binaries.
pub fn attach_parent_console() {
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

/// Windows CREATE_NO_WINDOW creation flag for `CommandExt::creation_flags`.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::UI::Shell::{
    SHBrowseForFolderW, SHGetPathFromIDListW, BFFM_INITIALIZED, BFFM_SETSELECTIONW, BIF_EDITBOX,
    BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, SendMessageW, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_YESNO,
};

#[link(name = "ole32")]
extern "system" {
    fn CoTaskMemFree(pv: *mut c_void);
    fn OleInitialize(pv_reserved: *const c_void) -> i32;
    fn OleUninitialize();
}

unsafe extern "system" fn browse_callback(
    hwnd: HWND,
    msg: u32,
    _lp: LPARAM,
    lpdata: LPARAM,
) -> i32 {
    if msg == BFFM_INITIALIZED && lpdata != 0 {
        // Preselect current save directory so picker opens right where subtitles live now.
        SendMessageW(hwnd, BFFM_SETSELECTIONW, 1, lpdata as isize);
    }
    0
}

/// Show native "Pick folder" dialog (with path edit box, preselected current folder).
/// Returns None if cancelled.
pub fn pick_folder(owner: HWND, initial_dir: &Path, title: &str) -> Option<PathBuf> {
    // Must run in an STA thread: OleInitialize sets STA + OLE clipboard support.
    let ole_ok = unsafe { OleInitialize(std::ptr::null()) >= 0 };
    let result = (|| -> Option<PathBuf> {
        unsafe {
            let init_wide: Vec<u16> = initial_dir
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let title_wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
            let mut disp = [0u16; 260];
            let mut bi: BROWSEINFOW = std::mem::zeroed();
            bi.hwndOwner = owner;
            bi.pidlRoot = std::ptr::null_mut();
            bi.pszDisplayName = disp.as_mut_ptr();
            bi.lpszTitle = title_wide.as_ptr();
            bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX;
            bi.lpfn = Some(browse_callback);
            bi.lParam = init_wide.as_ptr() as isize;
            bi.iImage = 0;

            let pidl = SHBrowseForFolderW(&bi);
            if pidl.is_null() {
                return None;
            }
            let mut buf = [0u16; 260];
            let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr());
            CoTaskMemFree(pidl as *mut c_void);
            if ok == 0 {
                return None;
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..len]);
            if s.trim().is_empty() {
                None
            } else {
                Some(PathBuf::from(s))
            }
        }
    })();
    if ole_ok {
        unsafe { OleUninitialize() };
    }
    result
}

/// User-facing error box only when a user-initiated action fails (never on normal flow).
pub fn show_error_message(owner: HWND, msg: &str) {
    show_message_with_flags(
        owner,
        "字幕助手 - 保存位置修改失败",
        msg,
        MB_OK | MB_ICONWARNING,
    );
}

pub fn show_message(owner: HWND, title: &str, msg: &str) {
    show_message_with_flags(owner, title, msg, MB_OK | MB_ICONINFORMATION);
}

pub fn show_warning(owner: HWND, title: &str, msg: &str) {
    show_message_with_flags(owner, title, msg, MB_OK | MB_ICONWARNING);
}

fn show_message_with_flags(owner: HWND, title: &str, msg: &str, flags: u32) {
    unsafe {
        let body: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
        let cap: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        MessageBoxW(owner, body.as_ptr(), cap.as_ptr(), flags);
    }
}

/// Native Yes/No confirmation box. Default button is "No" (MB_DEFBUTTON2) for safety.
pub fn confirm_message(owner: HWND, title: &str, msg: &str) -> bool {
    const MB_DEFBUTTON2: u32 = 0x0000_0100;
    const IDYES: i32 = 6;
    unsafe {
        let body: Vec<u16> = msg.encode_utf16().chain(std::iter::once(0)).collect();
        let cap: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        MessageBoxW(
            owner,
            body.as_ptr(),
            cap.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) == IDYES
    }
}

#[link(name = "user32")]
extern "system" {
    fn OpenClipboard(h_wnd: HWND) -> i32;
    fn CloseClipboard() -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, hmem: *mut c_void) -> *mut c_void;
}

#[link(name = "kernel32")]
extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> *mut c_void;
    fn GlobalLock(hmem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(hmem: *mut c_void) -> i32;
    fn GlobalFree(hmem: *mut c_void) -> *mut c_void;
}

/// Copy UTF-16 text to the Windows clipboard (`CF_UNICODETEXT`). Returns true on success.
pub fn set_clipboard_text(owner: HWND, text: &str) -> bool {
    unsafe {
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes = wide.len() * 2;
        for _ in 0..20 {
            if OpenClipboard(owner) != 0 {
                if EmptyClipboard() == 0 {
                    CloseClipboard();
                    return false;
                }
                let h = GlobalAlloc(0x0042, bytes); // GMEM_MOVEABLE
                if h.is_null() {
                    CloseClipboard();
                    return false;
                }
                let dst = GlobalLock(h);
                if dst.is_null() {
                    GlobalFree(h);
                    CloseClipboard();
                    return false;
                }
                std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, dst as *mut u8, bytes);
                GlobalUnlock(h);
                if SetClipboardData(13, h).is_null() {
                    GlobalFree(h);
                    CloseClipboard();
                    return false;
                }
                CloseClipboard();
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        false
    }
}
