//! `teams-caption-watchdog` — windowless tray-enabled autostart daemon.
//!
//! Holds the same named mutex as the Python watchdog
//! (`Local\TeamsCaptionWatchdog`) by default, so switching back and forth cannot
//! create duplicate recorders. Spawns `teams-caption-recorder.exe` in the same
//! folder with `CREATE_NO_WINDOW` and exposes status/actions in a tray icon.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("teams-caption-watchdog runs only on Windows.");
    ExitCode::from(1)
}

#[cfg(windows)]
fn main() -> ExitCode {
    ExitCode::from(teams_caption_recorder::watchdog_runner::run() as u8)
}
