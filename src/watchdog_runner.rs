//! Watchdog runner combining the UIA polling loop, child supervision, tray icon and GUI panel.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;

use crate::autostart;
use crate::gui_model;
use crate::gui_win::{self, GuiWindowHandles};
use crate::install_ops;
use crate::paths;
use crate::tray_model::{self, TrayStatus};
use crate::tray_win::{
    self, TrayWindowHandles, CMD_AUTOSTART, CMD_CHANGE_DIR, CMD_EXIT, CMD_INSTALL_APP,
    CMD_OPEN_DIR, CMD_OPEN_LATEST, CMD_OPEN_PANEL, CMD_PAUSE, CMD_ROLLBACK_APP, CMD_UNINSTALL_APP,
};
use crate::uia::UiaBackend;
use crate::watchdog::{
    next_action, ProbeCache, WatchdogStep, DEFAULT_POLL_INTERVAL_SECS, DEFAULT_PROBE_INTERVAL_SECS,
    MUTEX_NAME,
};
use crate::win32::{acquire_named_mutex, SingleInstance, CREATE_NO_WINDOW};

struct Runner {
    backend: UiaBackend,
    probe_cache: ProbeCache,
    start: Instant,
    child: Option<Child>,
    current_outfile: Option<PathBuf>,
    paused: bool,
    last_tray_key: String,
    last_left_click: Option<Instant>,
    preview_cache: Option<(PathBuf, u64, SystemTime, String)>,
}

impl Runner {
    fn tick_plain(&mut self) {
        if self.paused {
            if let Some(c) = self.child.as_mut() {
                if matches!(c.try_wait(), Ok(Some(_))) {
                    paths::note("paused: current recorder exited");
                    self.child = None;
                    self.current_outfile = None;
                }
            }
            return;
        }

        let now = self.start.elapsed().as_secs_f64();
        let title = self
            .backend
            .desktop_children()
            .ok()
            .and_then(|c| self.probe_cache.find_window(c, now));

        let has_child = self.child.is_some();
        let child_exited = self
            .child
            .as_mut()
            .map(|c| matches!(c.try_wait(), Ok(Some(_))))
            .unwrap_or(false);

        match next_action(child_exited, has_child, title.is_some()) {
            WatchdogStep::Idle => {}
            WatchdogStep::ClearExited { log } => {
                paths::note(&log);
                self.child = None;
                self.current_outfile = None;
            }
            WatchdogStep::Spawn { prior_log } => {
                if let Some(m) = prior_log {
                    paths::note(&m);
                }
                self.child = None;
                let outfile = paths::default_output();
                match spawn_recorder(&outfile) {
                    Ok(c) => {
                        let t = title.as_deref().unwrap_or("Teams");
                        let short: String = t.chars().take(60).collect();
                        let fname = file_name_str(&outfile);
                        paths::note(&format!(
                            "meeting detected ({short}) -> recording to {fname} [pid {}]",
                            c.id()
                        ));
                        self.current_outfile = Some(outfile);
                        self.child = Some(c);
                    }
                    Err(e) => {
                        self.current_outfile = None;
                        paths::note(&format!(
                            "failed to spawn recorder {}: {e}",
                            std::env::current_exe()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default()
                        ));
                    }
                }
            }
        }
    }

    fn refresh_tray(&mut self, handles: &TrayWindowHandles, force: bool) {
        let has_child = self.child.is_some();
        let status = TrayStatus::compute(self.paused, has_child);
        let detail = self.current_outfile.as_deref().map(file_name_str);
        let autostart_on = autostart::is_enabled();
        let key = format!("{status:?}|{detail:?}|{autostart_on}");
        if !force && key == self.last_tray_key {
            return;
        }
        self.last_tray_key = key;
        let label = tray_model::status_label(status, detail.as_deref());
        let tip = tray_model::tooltip_text(status, &label);
        let icon = handles.icons.for_status(has_child, self.paused);
        tray_win::update_tray(
            handles,
            &label,
            &tip,
            icon,
            self.paused,
            has_child,
            autostart_on,
        );
    }

    fn reinit_tray(&mut self, handles: &TrayWindowHandles) {
        let has_child = self.child.is_some();
        let status = TrayStatus::compute(self.paused, has_child);
        let detail = self.current_outfile.as_deref().map(file_name_str);
        let label = tray_model::status_label(status, detail.as_deref());
        let tip = tray_model::tooltip_text(status, &label);
        let icon = handles.icons.for_status(has_child, self.paused);
        tray_win::readd_tray_icon(handles, &tip, icon);
        self.refresh_tray(handles, true);
    }

    fn preview_text(&mut self) -> String {
        let target = if self.child.is_some() {
            self.current_outfile.clone()
        } else {
            latest_transcript()
        };
        if let Some(path) = target {
            if let Ok(meta) = fs::metadata(&path) {
                let len = meta.len();
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                if let Some((cp, cl, cm, txt)) = &self.preview_cache {
                    if *cp == path && *cl == len && *cm == mtime {
                        return txt.clone();
                    }
                }
                if let Some(tail) = gui_model::read_transcript_full(&path, 4 * 1024 * 1024) {
                    self.preview_cache = Some((path, len, mtime, tail.clone()));
                    return tail;
                }
            }
        }
        if paths::save_dir_from_config_file(&paths::settings_file_path()).is_some() {
            "（当前文件夹还没有字幕）\r\n开会并开启 Teams 实时字幕后，新记录的字幕会保存在上面这个位置。"
                .to_string()
        } else {
            "（暂无字幕内容）\r\n\r\n开会并在 Teams 里打开「实时字幕」后，这里会自动显示最新几行字幕。"
                .to_string()
        }
    }

    fn refresh_gui(&mut self, gui: &GuiWindowHandles, force: bool) {
        if !force && !gui_win::is_main_window_visible(gui) {
            return;
        }
        let has_child = self.child.is_some();
        let status = TrayStatus::compute(self.paused, has_child);
        let detail = self.current_outfile.as_deref().map(file_name_str);
        let preview = self.preview_text();
        gui_win::update_main_window(
            gui,
            status,
            detail.as_deref(),
            self.paused,
            &preview,
            autostart::is_enabled(),
            &paths::captions_dir().to_string_lossy(),
        );
    }

    fn handle_menu(
        &mut self,
        cmd: u32,
        handles: &TrayWindowHandles,
        gui: Option<&GuiWindowHandles>,
    ) -> bool {
        match cmd {
            CMD_OPEN_PANEL => {
                if let Some(g) = gui {
                    gui_win::show_main_window(g);
                    self.refresh_gui(g, true);
                }
                true
            }
            CMD_OPEN_DIR => {
                open_in_shell(&paths::captions_dir());
                true
            }
            CMD_CHANGE_DIR => {
                use std::sync::atomic::{AtomicBool, Ordering};
                static PICKER_RUNNING: AtomicBool = AtomicBool::new(false);
                if PICKER_RUNNING.swap(true, Ordering::SeqCst) {
                    paths::note("folder picker already open, ignoring duplicate request");
                    return true;
                }
                let initial_dir = paths::captions_dir();
                let owner_raw: isize = match gui {
                    Some(g) if gui_win::is_main_window_visible(g) => g.hwnd as isize,
                    _ => 0,
                };
                let spawned = std::thread::Builder::new()
                    .name("tcr-folder-picker".into())
                    .spawn(move || {
                        let res = crate::win32::pick_folder(
                            owner_raw as _,
                            &initial_dir,
                            "选择字幕保存文件夹（之后新记录的字幕会保存到这里）",
                        );
                        PICKER_RUNNING.store(false, Ordering::SeqCst);
                        crate::tray_win::push_folder_picked(
                            res.map(|p| p.to_string_lossy().into_owned()),
                        );
                    });
                if let Err(e) = spawned {
                    PICKER_RUNNING.store(false, Ordering::SeqCst);
                    paths::note(&format!("failed to spawn folder picker thread: {e}"));
                }
                true
            }
            CMD_OPEN_LATEST => {
                let target = latest_transcript().unwrap_or_else(paths::captions_dir);
                open_in_shell(&target);
                true
            }
            CMD_PAUSE => {
                self.paused = !self.paused;
                paths::note(if self.paused {
                    "auto-record paused via panel/menu (any current recorder keeps running until meeting ends)"
                } else {
                    "auto-record resumed via panel/menu"
                });
                self.refresh_tray(handles, true);
                if let Some(g) = gui {
                    self.refresh_gui(g, true);
                }
                true
            }
            CMD_AUTOSTART => {
                let cur = autostart::is_enabled();
                let target = !cur;
                let exe = std::env::current_exe().ok();
                let res = match &exe {
                    Some(p) => autostart::set_enabled(target, p),
                    None => Err("cannot resolve current exe path".to_string()),
                };
                match res {
                    Ok(()) => paths::note(if target {
                        "auto-start at logon enabled via panel/menu"
                    } else {
                        "auto-start at logon disabled via panel/menu (current session keeps running)"
                    }),
                    Err(e) => paths::note(&format!("failed to toggle auto-start: {e}")),
                }
                self.refresh_tray(handles, true);
                if let Some(g) = gui {
                    self.refresh_gui(g, true);
                }
                true
            }
            CMD_INSTALL_APP => {
                let owner = gui.map(|g| g.hwnd).unwrap_or(std::ptr::null_mut());
                let ok = crate::win32::confirm_message(
                    owner,
                    "安装字幕助手",
                    "要把字幕助手安装到本机固定目录并开启开机自启吗？\r\n\r\n会把当前程序复制到「文档\\TeamsCaptions\\tools-rust」，自动备份原自启设置并重启为安装版（自动打开面板）。字幕文件都会保留。",
                );
                if !ok {
                    return true;
                }
                match install_ops::install_to_local() {
                    Ok(dest) => {
                        paths::note(&format!(
                            "install complete, switching to {}",
                            dest.display()
                        ));
                        install_ops::mark_open_panel_once();
                        install_ops::schedule_run_task_delayed();
                        // Exit loop so current instance releases mutex and recorder child; scheduled task starts new one.
                        return false;
                    }
                    Err(e) => {
                        crate::win32::show_warning(
                            owner,
                            "字幕助手 - 安装失败",
                            &format!("安装未完成，已保持当前状态。\r\n\r\n原因：{e}"),
                        );
                        return true;
                    }
                }
            }
            CMD_ROLLBACK_APP => {
                let idir = install_ops::default_install_dir();
                let Some(bak) = install_ops::find_valid_backup(&idir) else {
                    return true;
                };
                let owner = gui.map(|g| g.hwnd).unwrap_or(std::ptr::null_mut());
                let ok = crate::win32::confirm_message(
                    owner,
                    "恢复之前的版本",
                    "要停止当前字幕助手并恢复安装前的版本/自启设置吗？\r\n\r\n字幕文件都会保留。恢复后当前 Rust 版会退出后台。",
                );
                if !ok {
                    return true;
                }
                match install_ops::rollback_to_backup(&bak) {
                    Ok(()) => {
                        paths::note("rollback applied via tray menu; exiting Rust watchdog");
                        // Start via task scheduler after we release mutex; if task was not restored, use schtasks anyway (created in restore).
                        install_ops::schedule_run_task_delayed();
                        return false;
                    }
                    Err(e) => {
                        crate::win32::show_warning(
                            owner,
                            "字幕助手 - 恢复失败",
                            &format!("恢复未完成。\r\n\r\n原因：{e}"),
                        );
                        return true;
                    }
                }
            }
            CMD_UNINSTALL_APP => {
                let cur = std::env::current_exe().unwrap_or_default();
                let in_fixed = install_ops::is_in_dir(&cur, &install_ops::default_install_dir());
                let msg = if in_fixed {
                    "确定卸载字幕助手吗？\r\n\r\n会停止后台运行、移除开机自启并删除程序文件。\r\n\r\n你保存的所有字幕文件和日志都会完整保留！"
                } else {
                    "当前程序不在固定安装目录中。是否移除开机自启并退出后台？\r\n\r\n字幕文件和当前这个 exe 文件都会保留（不需要的话可以手动删掉它）。"
                };
                let owner = gui.map(|g| g.hwnd).unwrap_or(std::ptr::null_mut());
                if !crate::win32::confirm_message(owner, "卸载字幕助手", msg) {
                    return true;
                }
                match install_ops::uninstall_now() {
                    Ok((removed_files, _)) => {
                        paths::note(if removed_files {
                            "uninstall: autostart removed, program files scheduled for deletion on exit"
                        } else {
                            "uninstall: autostart removed, portable exe left in place and exiting"
                        });
                        return false;
                    }
                    Err(e) => {
                        crate::win32::show_warning(
                            owner,
                            "字幕助手 - 卸载失败",
                            &format!("卸载未完成。\r\n\r\n原因：{e}"),
                        );
                        return true;
                    }
                }
            }
            CMD_EXIT => {
                paths::note("watchdog exiting via tray menu");
                false
            }
            _ => true,
        }
    }

    fn stop_child_on_exit(&mut self) {
        if let Some(mut c) = self.child.take() {
            let pid = c.id();
            let _ = c.kill();
            let _ = c.wait();
            paths::note(&format!(
                "stopped recorder child [pid {pid}] on watchdog exit"
            ));
        }
    }
}

fn file_name_str(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

fn spawn_recorder(outfile: &Path) -> std::io::Result<Child> {
    // Single-exe deployment: spawn ourselves in headless recorder mode (no sibling exe needed).
    Command::new(std::env::current_exe()?)
        .arg("--recorder-child")
        .arg(outfile)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
}

fn open_in_shell(path: &Path) {
    unsafe {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        let op: Vec<u16> = "open".encode_utf16().chain(std::iter::once(0)).collect();
        let target: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        ShellExecuteW(
            std::ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

fn latest_transcript() -> Option<PathBuf> {
    let rd = fs::read_dir(paths::captions_dir()).ok()?;
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("captions_") || !name.ends_with(".txt") {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Ok(mtime) = meta.modified() else {
            continue;
        };
        if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
            best = Some((mtime, entry.path()));
        }
    }
    best.map(|(_, p)| p)
}

/// Run watchdog main logic. Returns process exit code.
pub fn run() -> i32 {
    std::panic::set_hook(Box::new(|info| {
        paths::log_crash(&format!("panic: {info}"));
    }));

    let mutex_name = std::env::var("TCR_WATCHDOG_MUTEX")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| MUTEX_NAME.to_string());

    let has_bg_arg = std::env::args().skip(1).any(|a| a == "--background");
    let _guard = match acquire_named_mutex(&mutex_name) {
        SingleInstance::AlreadyExists => {
            if !has_bg_arg {
                let ok = gui_win::notify_existing_panel_to_show();
                paths::note(&format!(
                    "second manual start: asked existing instance to show panel (posted={ok})"
                ));
            }
            return 0;
        }
        SingleInstance::Guarded(g) => Some(g),
        SingleInstance::Unavailable => None,
    };

    let backend = match UiaBackend::new() {
        Ok(b) => b,
        Err(e) => {
            paths::note(&format!("watchdog UIA init failed: {e}"));
            return 2;
        }
    };

    paths::note("watchdog started (rust, tray)");
    let mut runner = Runner {
        backend,
        probe_cache: ProbeCache::new(DEFAULT_PROBE_INTERVAL_SECS),
        start: Instant::now(),
        child: None,
        current_outfile: None,
        paused: false,
        last_tray_key: String::new(),
        last_left_click: None,
        preview_cache: None,
    };

    match tray_win::create_tray_window() {
        Ok(handles) => {
            let gui = match gui_win::create_main_window(&paths::captions_dir().to_string_lossy()) {
                Ok(g) => Some(g),
                Err(e) => {
                    paths::note(&format!("main panel window unavailable ({e}), tray only"));
                    None
                }
            };
            runner.refresh_tray(&handles, true);
            if let Some(g) = &gui {
                gui_win::set_window_icon(g, handles.icons.idle, handles.icons.big);
                runner.refresh_gui(g, true);
                let has_marker = install_ops::take_open_panel_once();
                if tray_model::should_open_panel_on_start(has_bg_arg, has_marker) {
                    gui_win::show_main_window(g);
                }
            }
            runner.tick_plain();
            runner.refresh_tray(&handles, false);

            let loop_res = tray_win::run_tray_message_loop(&handles, &mut |ev| match ev {
                tray_win::LoopEvent::Tick => {
                    runner.tick_plain();
                    runner.refresh_tray(&handles, false);
                    if let Some(g) = &gui {
                        runner.refresh_gui(g, false);
                    }
                    true
                }
                tray_win::LoopEvent::GuiTick => {
                    if let Some(g) = &gui {
                        runner.refresh_gui(g, false);
                    }
                    true
                }
                tray_win::LoopEvent::ReinitTray => {
                    runner.reinit_tray(&handles);
                    true
                }
                tray_win::LoopEvent::LeftClick => {
                    let now = Instant::now();
                    let ignore = runner
                        .last_left_click
                        .map(|t| now.duration_since(t) < Duration::from_millis(600))
                        .unwrap_or(false);
                    runner.last_left_click = Some(now);
                    if !ignore {
                        if let Some(g) = &gui {
                            gui_win::show_main_window(g);
                            runner.refresh_gui(g, true);
                        } else {
                            open_in_shell(&paths::captions_dir());
                        }
                    }
                    true
                }
                tray_win::LoopEvent::Menu(cmd) => runner.handle_menu(cmd, &handles, gui.as_ref()),
                tray_win::LoopEvent::FolderPicked(opt_path) => {
                    let owner = gui.as_ref().map(|g| g.hwnd).unwrap_or(std::ptr::null_mut());
                    match opt_path {
                        Some(s) => {
                            let dir = PathBuf::from(s);
                            match paths::set_save_dir(&dir) {
                                Ok(new_dir) => {
                                    runner.preview_cache = None;
                                    paths::note(&format!(
                                        "save directory changed to {}",
                                        new_dir.display()
                                    ));
                                }
                                Err(e) => {
                                    paths::note(&format!("failed to change save directory: {e}"));
                                    crate::win32::show_error_message(
                                        owner,
                                        &format!(
                                            "无法使用这个文件夹，已保持原保存位置。\r\n\r\n原因：{e}"
                                        ),
                                    );
                                }
                            }
                        }
                        None => paths::note("save directory change cancelled"),
                    }
                    if let Some(g) = &gui {
                        runner.refresh_gui(g, true);
                        gui_win::show_main_window(g);
                    }
                    true
                }
            });

            if let Some(g) = &gui {
                gui_win::destroy_main_window(g);
            }
            tray_win::destroy_tray_window(&handles);
            runner.stop_child_on_exit();
            if let Err(e) = loop_res {
                paths::note(&format!("watchdog message loop error: {e}"));
                return 2;
            }
            paths::note("watchdog exited cleanly (tray)");
            0
        }
        Err(e) => {
            paths::note(&format!(
                "tray icon unavailable ({e}), running without tray icon"
            ));
            loop {
                runner.tick_plain();
                thread::sleep(Duration::from_secs(DEFAULT_POLL_INTERVAL_SECS));
            }
        }
    }
}
