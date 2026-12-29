//! Live snapshot parity probe: writes JSON lines for 5 rounds of tw::collect.
use std::fs;
use std::thread;
use std::time::{Duration, Instant};

use teams_caption_recorder::element::Element;
use teams_caption_recorder::teams_windows as tw;
use teams_caption_recorder::uia::UiaBackend;

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn main() {
    let out_path = std::env::args().nth(1).expect("out jsonl path");
    let backend = UiaBackend::new().expect("backend");
    let mut buf = String::new();
    for r in 0..5 {
        let t0 = Instant::now();
        let children = backend.desktop_children().unwrap();
        let cands = tw::iter_candidate_windows(children);
        for w in &cands {
            let res = tw::collect(w);
            let lines_json: Vec<String> = res
                .lines
                .iter()
                .map(|l| format!("\"{}\"", esc(l)))
                .collect();
            buf.push_str(&format!(
                "{{\"round\":{},\"name\":\"{}\",\"has_caps\":{},\"has_call\":{},\"n\":{},\"ms\":{:.2},\"lines\":[{}]}}\n",
                r,
                esc(&w.name()),
                res.has_captions,
                res.has_call,
                res.lines.len(),
                t0.elapsed().as_secs_f64() * 1000.0,
                lines_json.join(",")
            ));
        }
        thread::sleep(Duration::from_millis(200));
    }
    fs::write(out_path, buf).unwrap();
}
