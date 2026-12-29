//! `teams-caption-watchdog` — single-file tray daemon and recorder host.
//!
//! Everyday deployment is ONE executable (`TeamsCaptionAssistant.exe`):
//!  - Default start: tray icon, panel and automatic caption recording.
//!  - Internal `--recorder-child <outfile>` mode: runs the recording engine itself as a
//!    headless child process spawned from `current_exe`, so no sibling recorder exe is required.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("teams-caption-watchdog runs only on Windows.");
    ExitCode::from(1)
}

#[cfg(windows)]
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(|s| s.as_str()) == Some("--recorder-child") {
        return match teams_caption_recorder::recorder_cli::run_recorder_with_args(
            args[1..].to_vec(),
            false,
        ) {
            Ok(code) => ExitCode::from(code),
            Err(e) => {
                teams_caption_recorder::paths::note(&format!("recorder child fatal error: {e}"));
                ExitCode::from(2)
            }
        };
    }
    // Optional non-interactive CLI pass-through (also used for isolated automated testing).
    // Menu actions in the tray remain the primary user interface.
    if args.len() == 1 {
        match args[0].as_str() {
            "--install-local" => {
                return match teams_caption_recorder::install_ops::install_to_local() {
                    Ok(_) => ExitCode::from(0),
                    Err(e) => {
                        teams_caption_recorder::paths::note(&format!("cli install failed: {e}"));
                        ExitCode::from(1)
                    }
                };
            }
            "--rollback-local" => {
                let idir = teams_caption_recorder::install_ops::default_install_dir();
                let Some(bak) = teams_caption_recorder::install_ops::find_valid_backup(&idir)
                else {
                    return ExitCode::from(3);
                };
                return match teams_caption_recorder::install_ops::rollback_to_backup(&bak) {
                    Ok(()) => ExitCode::from(0),
                    Err(e) => {
                        teams_caption_recorder::paths::note(&format!("cli rollback failed: {e}"));
                        ExitCode::from(1)
                    }
                };
            }
            "--uninstall-local" => {
                return match teams_caption_recorder::install_ops::uninstall_now() {
                    Ok(_) => ExitCode::from(0),
                    Err(_) => ExitCode::from(1),
                };
            }
            _ => {}
        }
    }
    ExitCode::from(teams_caption_recorder::watchdog_runner::run() as u8)
}
