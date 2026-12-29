//! Replay driver for differential testing against the Python recorder.
//! Reads a simple hex-encoded script on stdin and prints transcript to stdout
//! (normalized to LF for cross-platform comparison).

use std::io::{self, Read, Write};
use std::rc::Rc;

use teams_caption_recorder::element::Element;
use teams_caption_recorder::recorder::{write_session_header, RecorderConfig, RecorderEngine};

#[derive(Default)]
struct RawNode {
    name: String,
    aid: String,
    class: String,
    handle: Option<i64>,
    text: bool,
    children: Vec<usize>,
}

#[derive(Clone)]
struct TreeEl(Rc<RawNodeTree>);

struct RawNodeTree {
    name: String,
    aid: String,
    class: String,
    handle: Option<i64>,
    text: bool,
    children: Vec<TreeEl>,
}

impl TreeEl {
    fn build(nodes: &[RawNode], idx: usize) -> Self {
        let n = &nodes[idx];
        let children = n.children.iter().map(|&c| Self::build(nodes, c)).collect();
        TreeEl(Rc::new(RawNodeTree {
            name: n.name.clone(),
            aid: n.aid.clone(),
            class: n.class.clone(),
            handle: n.handle,
            text: n.text,
            children,
        }))
    }
}

impl Element for TreeEl {
    fn name(&self) -> String {
        self.0.name.clone()
    }
    fn class_name(&self) -> String {
        self.0.class.clone()
    }
    fn automation_id(&self) -> String {
        self.0.aid.clone()
    }
    fn is_text(&self) -> bool {
        self.0.text
    }
    fn native_handle(&self) -> Option<i64> {
        self.0.handle
    }
    fn children(&self) -> Vec<Self> {
        self.0.children.clone()
    }
}

fn unhex(s: &str) -> String {
    if s.is_empty() {
        return String::new();
    }
    let bytes: Vec<u8> = (0..s.len() / 2)
        .map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap())
        .collect();
    String::from_utf8(bytes).unwrap()
}

fn main() {
    let mut input = String::new();
    io::stdin().read_to_string(&mut input).unwrap();

    let mut cfg = RecorderConfig::default();
    let mut polls: Vec<(f64, Option<Vec<TreeEl>>)> = Vec::new();

    let mut cur_now = 0.0_f64;
    let mut cur_err = false;
    let mut in_poll = false;
    let mut nodes: Vec<RawNode> = Vec::new();
    let mut roots: Vec<usize> = Vec::new();
    let mut stack: Vec<(usize, usize)> = Vec::new(); // (depth, node_idx)

    let flush_poll = |polls: &mut Vec<(f64, Option<Vec<TreeEl>>)>,
                      in_poll: &mut bool,
                      nodes: &mut Vec<RawNode>,
                      roots: &mut Vec<usize>,
                      cur_now: f64,
                      cur_err: &mut bool| {
        if *in_poll {
            if *cur_err {
                polls.push((cur_now, None));
            } else {
                let els = roots.iter().map(|&r| TreeEl::build(nodes, r)).collect();
                polls.push((cur_now, Some(els)));
            }
            *in_poll = false;
            nodes.clear();
            roots.clear();
            *cur_err = false;
        }
    };

    for line in input.lines() {
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        match parts[0] {
            "CFG" => {
                cfg.poll_interval = parts[1].parse().unwrap();
                cfg.reprobe_interval = parts[2].parse().unwrap();
                cfg.empty_polls_before_exit = parts[3].parse().unwrap();
            }
            "P" => {
                flush_poll(
                    &mut polls,
                    &mut in_poll,
                    &mut nodes,
                    &mut roots,
                    cur_now,
                    &mut cur_err,
                );
                cur_now = parts[1].parse().unwrap();
                in_poll = true;
            }
            "ERR" => cur_err = true,
            "W" => {
                // W|handle|name_hex|class_hex
                let idx = nodes.len();
                let h: i64 = parts[1].parse().unwrap();
                nodes.push(RawNode {
                    name: unhex(parts[2]),
                    aid: String::new(),
                    class: unhex(parts[3]),
                    handle: Some(h),
                    text: false,
                    children: Vec::new(),
                });
                roots.push(idx);
                stack.push((0, idx));
            }
            "N" => {
                // N|depth|is_text|name_hex|aid_hex
                let depth: usize = parts[1].parse().unwrap();
                while let Some((d, _)) = stack.last() {
                    if *d >= depth {
                        stack.pop();
                    } else {
                        break;
                    }
                }
                let parent = stack.last().map(|(_, i)| *i).unwrap();
                let idx = nodes.len();
                nodes.push(RawNode {
                    name: unhex(parts[3]),
                    aid: unhex(parts[4]),
                    class: "PaneClass".into(),
                    handle: None,
                    text: parts[2] == "1",
                    children: Vec::new(),
                });
                nodes[parent].children.push(idx);
                stack.push((depth, idx));
            }
            _ => panic!("unknown directive {line}"),
        }
    }
    flush_poll(
        &mut polls,
        &mut in_poll,
        &mut nodes,
        &mut roots,
        cur_now,
        &mut cur_err,
    );

    let mut engine: RecorderEngine<TreeEl> = RecorderEngine::new(cfg);
    let mut out: Vec<u8> = Vec::new();
    write_session_header(&mut out, "2026-12-25 12:00:05").unwrap();

    let mut first = true;
    for (now, snap) in polls {
        // Match Python main(): initial non-empty candidate check before loop.
        if first {
            first = false;
        }
        let res = engine.tick(snap, now, "12:00:05", &mut out).unwrap();
        if res.exit {
            break;
        }
    }

    let text = String::from_utf8(out).unwrap().replace("\r\n", "\n");
    io::stdout().write_all(text.as_bytes()).unwrap();
}
