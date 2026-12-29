//! One-process UIA benchmark for comparing against the Python implementation.
//! Usage: probe_bench.exe <done_marker_path>
//! Writes marker right after measured rounds (then sleeps 4s so external sampler
//! can read steady RSS and total CPU delta), printing a single JSON summary.

use std::fs;
use std::io::Write;
use std::thread;
use std::time::{Duration, Instant};

use teams_caption_recorder::teams_windows as tw;
use teams_caption_recorder::uia::UiaBackend;

fn main() {
    let marker = std::env::args().nth(1).expect("marker path arg");
    let t_init = Instant::now();
    let backend = UiaBackend::new().expect("UiaBackend init");
    let init_ms = t_init.elapsed().as_secs_f64() * 1000.0;

    let mut rounds = Vec::new();
    let mut last_cands = 0usize;
    let mut last_lines = 0usize;
    for _ in 0..15 {
        let t0 = Instant::now();
        let children = backend.desktop_children().expect("desktop children");
        let cands = tw::iter_candidate_windows(children);
        let mut lines = 0usize;
        for w in &cands {
            let r = tw::collect(w);
            lines += r.lines.len();
        }
        let dt = t0.elapsed().as_secs_f64() * 1000.0;
        rounds.push(dt);
        last_cands = cands.len();
        last_lines = lines;
        thread::sleep(Duration::from_millis(200));
    }

    let mut sorted = rounds.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let min = sorted[0];
    let median = sorted[sorted.len() / 2];
    let mean = rounds.iter().sum::<f64>() / rounds.len() as f64;
    let max = sorted[sorted.len() - 1];

    fs::write(&marker, b"done").unwrap();
    thread::sleep(Duration::from_millis(4000));

    println!(
        "{{\"init_ms\":{:.3},\"min_ms\":{:.3},\"median_ms\":{:.3},\"mean_ms\":{:.3},\"max_ms\":{:.3},\"cands\":{},\"lines\":{}}}",
        init_ms, min, median, mean, max, last_cands, last_lines
    );
    let _ = std::io::stdout().flush();
}
