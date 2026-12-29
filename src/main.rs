//! `teams-caption-recorder` CLI: optional developer/diagnostic wrapper around the shared recorder.
//! Everyday users only need `TeamsCaptionAssistant.exe` (single-file tray + recorder).

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match teams_caption_recorder::recorder_cli::run_recorder_with_args(args, true) {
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
