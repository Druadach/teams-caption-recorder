//! `teams-caption-recorder` CLI: foreground recorder + UIA probe utility.
//!
//! Usage:
//!   teams-caption-recorder.exe [output_file]     Record current meeting to output_file
//!   teams-caption-recorder.exe record [out]      Same as above
//!   teams-caption-recorder.exe probe             List Teams candidate windows & UIA markers

use std::process::ExitCode;

#[cfg(windows)]
use std::thread;
#[cfg(windows)]
use std::time::Duration;

#[cfg(windows)]
use std::fs::OpenOptions;
#[cfg(windows)]
use std::io::{self, Write};
#[cfg(windows)]
use std::time::Instant;

#[cfg(windows)]
use teams_caption_recorder::paths;
#[cfg(windows)]
use teams_caption_recorder::recorder::{write_session_header, RecorderConfig, RecorderEngine};
#[cfg(windows)]
use teams_caption_recorder::teams_windows as tw;

#[cfg(windows)]
fn main() -> ExitCode {
    match run_recorder_cli() {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("teams-caption-recorder runs only on Windows (UI Automation).");
    ExitCode::from(1)
}

#[cfg(windows)]
fn run_recorder_cli() -> Result<u8, String> {
    use teams_caption_recorder::element::Element;
    use teams_caption_recorder::uia::UiaBackend;

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = String::from("record");
    let mut explicit_out: Option<String> = None;

    for a in &args {
        match a.as_str() {
            "-h" | "--help" | "help" => {
                print_usage();
                return Ok(0);
            }
            "record" | "--record" => mode = "record".into(),
            "probe" | "--probe" => mode = "probe".into(),
            s if !s.starts_with('-') && explicit_out.is_none() => {
                explicit_out = Some(s.to_string())
            }
            other => return Err(format!("unknown argument: {other} (try --help)")),
        }
    }

    let backend = UiaBackend::new()?;

    if mode == "probe" {
        let children = backend.desktop_children()?;
        println!("desktop top-level windows: {}", children.len());
        let candidates = tw::iter_candidate_windows(children);
        println!("teams candidate windows: {}", candidates.len());
        for w in &candidates {
            let name = w.name();
            println!(
                "handle={:?} class={:?} caption_title={} popout_title={} name={:?}",
                w.native_handle(),
                w.class_name(),
                tw::is_caption_title(&name),
                tw::is_popout_title(&name),
                name
            );
            let r = tw::collect(w);
            let sample: Vec<&str> = r.lines.iter().take(5).map(|s| s.as_str()).collect();
            println!(
                "  has_captions={} has_call={} lines={} sample={:?}",
                r.has_captions,
                r.has_call,
                r.lines.len(),
                sample
            );
        }
        io::stdout().flush().ok();
        return Ok(0);
    }

    let outfile = match explicit_out {
        Some(p) => std::path::PathBuf::from(p),
        None => paths::default_output(),
    };

    // Initial check before creating/opening the transcript (matches Python).
    let first = backend.desktop_children().ok();
    let has_any = first
        .as_ref()
        .map(|c| !tw::iter_candidate_windows(c.clone()).is_empty())
        .unwrap_or(false);
    if !has_any {
        println!("未找到 Teams 会议或字幕窗口，程序退出。");
        io::stdout().flush().ok();
        return Ok(1);
    }

    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&outfile)
        .map_err(|e| format!("open {}: {e}", outfile.display()))?;

    let cfg = RecorderConfig::default();
    let poll = Duration::from_secs_f64(cfg.poll_interval);
    let mut engine: RecorderEngine<_> = RecorderEngine::new(cfg);
    let start = Instant::now();
    let mut first_snapshot = first;

    println!("正在记录字幕，文件保存到：{}", outfile.display());
    io::stdout().flush().ok();
    write_session_header(&mut f, &paths::now_full()).map_err(|e| e.to_string())?;

    let mut last_err_log: Option<Instant> = None;
    loop {
        let now = start.elapsed().as_secs_f64();
        let snapshot = match first_snapshot.take() {
            Some(s) => Some(s),
            None => backend.desktop_children().ok(),
        };
        let res = match engine.tick(snapshot, now, &paths::now_hm(), &mut f) {
            Ok(r) => r,
            Err(e) => {
                // Match Python's outer try/except: log and keep recording into the same file.
                let should_log = last_err_log
                    .map(|t: Instant| t.elapsed() >= Duration::from_secs(30))
                    .unwrap_or(true);
                if should_log {
                    let _ = paths::append_log_line(
                        &paths::log_dir().join("watchdog_log.txt"),
                        &format!("recorder write error (will keep retrying): {e}"),
                    );
                    last_err_log = Some(Instant::now());
                }
                thread::sleep(poll);
                continue;
            }
        };
        for m in &res.messages {
            println!("{m}");
        }
        for line in &res.stdout_lines {
            println!("{line}");
        }
        io::stdout().flush().ok();
        if res.exit {
            return Ok(0);
        }
        thread::sleep(poll);
    }
}

#[cfg(windows)]
fn print_usage() {
    println!(
        "Teams 字幕记录工具（手动版）\n\
         用法：\n\
         \x20 teams-caption-recorder.exe [保存路径.txt]   手动记录当前会议字幕\n\
         \x20 teams-caption-recorder.exe probe            检测当前是否有 Teams 窗口\n\
         说明：日常使用无需双击本文件，托盘的「字幕助手」会在开会时自动记录。"
    );
}
