//! Shared recorder entry point used both by the standalone CLI binary (`src/main.rs`)
//! and by the single-file watchdog binary running in `--recorder-child` mode.
//!
//! Keeping one implementation guarantees single-file deployment (`TeamsCaptionAssistant.exe`
//! spawning itself) and the standalone `teams-caption-recorder.exe` behave identically.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::thread;
use std::time::{Duration, Instant};

use crate::element::Element;
use crate::paths;
use crate::recorder::{write_session_header, RecorderConfig, RecorderEngine};
use crate::teams_windows as tw;
use crate::uia::UiaBackend;

macro_rules! say {
    ($wc:expr, $($arg:tt)*) => {
        if $wc {
            println!($($arg)*);
            io::stdout().flush().ok();
        }
    };
}

pub fn run_recorder_with_args(args: Vec<String>, write_console: bool) -> Result<u8, String> {
    let mut mode = String::from("record");
    let mut explicit_out: Option<String> = None;

    for a in &args {
        match a.as_str() {
            "-h" | "--help" | "help" => {
                print_usage(write_console);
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
        say!(
            write_console,
            "desktop top-level windows: {}",
            children.len()
        );
        let candidates = tw::iter_candidate_windows(children);
        say!(
            write_console,
            "teams candidate windows: {}",
            candidates.len()
        );
        for w in &candidates {
            let name = w.name();
            say!(
                write_console,
                "handle={:?} class={:?} caption_title={} popout_title={} name={:?}",
                w.native_handle(),
                w.class_name(),
                tw::is_caption_title(&name),
                tw::is_popout_title(&name),
                name
            );
            let r = tw::collect(w);
            let sample: Vec<&str> = r.lines.iter().take(5).map(|s| s.as_str()).collect();
            say!(
                write_console,
                "  has_captions={} has_call={} lines={} sample={:?}",
                r.has_captions,
                r.has_call,
                r.lines.len(),
                sample
            );
        }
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
        say!(write_console, "未找到 Teams 会议或字幕窗口，程序退出。");
        paths::note("recorder child found no Teams meeting/caption window; exited");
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

    say!(
        write_console,
        "正在记录字幕，文件保存到：{}",
        outfile.display()
    );
    write_session_header(&mut f, &paths::now_full()).map_err(|e| e.to_string())?;
    if !write_console {
        paths::note(&format!(
            "recorder child (self-hosted) started -> {}",
            outfile.display()
        ));
    }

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
            say!(write_console, "{m}");
        }
        for line in &res.stdout_lines {
            say!(write_console, "{line}");
        }
        if res.exit {
            if !write_console {
                paths::note(&format!(
                    "recorder child exited (meeting ended or captions inactive) after {:.1}s -> {}",
                    start.elapsed().as_secs_f64(),
                    outfile.display()
                ));
            }
            return Ok(0);
        }
        thread::sleep(poll);
    }
}

fn print_usage(wc: bool) {
    say!(
        wc,
        "Teams 字幕记录工具\n\
         单文件主程序（TeamsCaptionAssistant.exe）直接双击即可运行托盘与面板；\n\
         手动诊断用法：\n\
         \x20 teams-caption-recorder.exe [保存路径.txt]   手动记录当前会议字幕\n\
         \x20 teams-caption-recorder.exe probe            检测当前是否有 Teams 窗口"
    );
}
