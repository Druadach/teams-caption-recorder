"""Differential test: original Python caption_recorder.py vs Rust RecorderEngine.

Drives BOTH implementations with identical randomized timelines of fake UIA
windows (with a fake monotonic clock and fixed wall clock), then compares the
resulting transcript content line by line.

Uses caption_recorder.py + teams_windows.py from PY_SRC_DIR (e.g. a checkout of branch `python`).
"""
import datetime
import importlib.util
import io
import os
import random
import sys
import tempfile
import types

PROJECT_ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SCRATCH = os.environ.get("PY_SRC_DIR", os.environ.get("PY_SRC_DIR", os.path.join(os.path.dirname(PROJECT_ROOT), "python-ref")))
REPLAY_BIN = os.environ.get(
    "REPLAY_BIN",
    os.path.join(PROJECT_ROOT, "target", "debug", "examples", "replay"),
)

# Stub `uiautomation` module so teams_windows / caption_recorder import cleanly on Linux.
fake_auto_mod = types.ModuleType("uiautomation")
fake_auto_mod.GetRootControl = lambda: None
sys.modules["uiautomation"] = fake_auto_mod

sys.path.insert(0, SCRATCH)
import teams_windows as tw  # noqa: E402


def load_recorder():
    spec = importlib.util.spec_from_file_location(
        "caption_recorder", os.path.join(SCRATCH, "caption_recorder.py")
    )
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


class FakeControl:
    def __init__(self, name="", ctrl_type="PaneControl", aid="", children=()):
        self.Name = name
        self.ControlTypeName = ctrl_type
        self.AutomationId = aid
        self._children = list(children)

    def GetChildren(self):
        return self._children


class FakeWindow(FakeControl):
    def __init__(self, title, cls, children, handle):
        super().__init__(name=title, ctrl_type="WindowControl", children=children)
        self.ClassName = cls
        self.NativeWindowHandle = handle


class FakeClock:
    def __init__(self):
        self.t = 0.0

    def monotonic(self):
        return self.t

    def sleep(self, dt):
        self.t += dt


class FixedDatetime(datetime.datetime):
    @classmethod
    def now(cls, tz=None):
        return cls(2026, 12, 25, 12, 0, 5)


TITLES = [
    "Contoso Planning | Microsoft Teams",
    "辅助字幕 | Foo | Microsoft Teams",
    "Captions | Microsoft Teams",
    "字幕",
    "Contoso Planning | Microsoft Teams | Pinned window",
    "固定窗口 | Microsoft Teams",
    "Meeting join | Contoso Planning | Microsoft Teams",
    "Microsoft Teams",
]
CLASSES = ["TeamsWebView", "TeamsWebView", "TeamsWebView", "OtherClass"]
SPEAKERS = ["Alice (12)", "陈明 (88)", "Bob Smith (12345678)", "Too (1)", "Long " + "x" * 50 + " (99)"]
PHRASES = [
    "alpha line",
    "beta line",
    "gamma line",
    "OK.",
    "Let's start.",
    "zh 中文测试",
    "x",  # length < 2 -> excluded
    "Captions",  # NOISE_LINES -> excluded
    "Live Captions",  # NOISE_LINES -> excluded
    "Untitled",
]
AIDS = [
    "captions-settings-menu-trigger-button-non-overflow",
    "closed-captions-container",
    "hangup-button",
    "roster-button",
    "microphone-button",
    "other-button",
]


def rand_tree(rng, h):
    # Sometimes choose a non-Teams top-level window to test filtering.
    if rng.random() < 0.12:
        return FakeWindow("File Explorer", "CabinetWClass", [], h), ("File Explorer", "CabinetWClass")
    title = rng.choice(TITLES)
    cls = rng.choice(CLASSES)
    kids = []
    # Optional group buttons with aids
    for _ in range(rng.randint(0, 3)):
        kids.append(FakeControl("", "ButtonControl", rng.choice(AIDS)))
    if rng.random() < 0.65:
        n = rng.randint(0, 7)
        c_kids = [FakeControl("Live Captions", "TextControl")]
        c_kids.append(FakeControl("", "ButtonControl", "captions-settings-menu-trigger-button"))
        pool = SPEAKERS + PHRASES + [f"unique_{rng.randint(0, 20)} 字" for _ in range(5)]
        for _ in range(n):
            c_kids.append(FakeControl(rng.choice(pool), "TextControl"))
        kids.append(FakeControl("Live Captions", "GroupControl", children=c_kids))
    else:
        for _ in range(rng.randint(0, 2)):
            kids.append(FakeControl(rng.choice(PHRASES), "TextControl"))
    return FakeWindow(title, cls, kids, h), None


def serialize_window(fwin):
    out = []
    out.append(f"W|{fwin.NativeWindowHandle}|{fwin.Name.encode('utf-8').hex()}|{fwin.ClassName.encode('utf-8').hex()}")

    def emit(c, depth):
        name_hex = (c.Name or "").encode("utf-8").hex()
        aid_hex = (c.AutomationId or "").encode("utf-8").hex()
        is_text = 1 if c.ControlTypeName == "TextControl" else 0
        out.append(f"N|{depth}|{is_text}|{name_hex}|{aid_hex}")
        if is_text == 0:
            for ch in c._children:
                emit(ch, depth + 1)

    for ch in fwin._children:
        emit(ch, 1)
    return out


def run_one(scenario_idx, rng):
    poll = rng.choice([0.5, 1.0])
    reprobe = rng.choice([2.0, 5.0])
    empty_before = rng.choice([2, 3, 4])
    max_ticks = 120

    # Build timeline of (t, snapshot_or_ERR). Poll k runs at t = k*poll.
    windows_by_h = {}
    t = 0.0
    script = []
    total_dur = 0.0
    while total_dur < 28.0:
        dur = rng.choice([poll * k for k in range(1, 8)])
        mode = 0.5 if total_dur == 0.0 else rng.random()
        if mode < 0.12:
            snap = "ERR"
        else:
            # mutate existing handles: random subset open, sometimes regenerate content
            open_h = [h for h in range(1, 6) if rng.random() < 0.45]
            wins = []
            for h in open_h:
                if h not in windows_by_h or rng.random() < 0.35:
                    windows_by_h[h] = rand_tree(rng, h)[0]
                wins.append(windows_by_h[h])
            if total_dur == 0.0 and not any("microsoft teams" in w.Name.lower() or w.ClassName == "TeamsWebView" for w in wins):
                wins.append(FakeWindow("Guaranteed | Microsoft Teams", "TeamsWebView", [FakeControl("", "ButtonControl", "hangup-button")], 99))
            snap = wins
        script.append((total_dur, dur, snap))
        total_dur += dur
    # Guaranteed terminal window-close segment so recorder exits.
    script.append((total_dur, 30.0, []))

    def current_snap(now):
        s = script[0][2]
        for st, dur, sn in script:
            if now >= st - 1e-9:
                s = sn
        return s

    # --- Run Python ---
    rec = load_recorder()
    clock = FakeClock()
    rec.POLL_INTERVAL = poll
    rec.REPROBE_INTERVAL = reprobe
    rec.EMPTY_POLLS_BEFORE_EXIT = empty_before
    rec.datetime.datetime = FixedDatetime
    rec.time.monotonic = clock.monotonic
    rec.time.sleep = clock.sleep

    class FakeRoot:
        def GetChildren(self):
            s = current_snap(clock.monotonic())
            if s == "ERR":
                raise RuntimeError("simulated UIA failure")
            return s

    rec.auto.GetRootControl = lambda: FakeRoot()
    old_sleep, old_mono, old_dt = rec.time.sleep, rec.time.monotonic, rec.datetime.datetime
    old_stdout, buf = sys.stdout, io.StringIO()
    sys.stdout = buf
    with tempfile.TemporaryDirectory() as d:
        py_out = os.path.join(d, "out.txt")
        rec.sys.argv = ["caption_recorder.py", py_out]
        exit_code = 0
        try:
            rec.main()
        except SystemExit as e:
            exit_code = e.code or 0
        sys.stdout = old_stdout
        py_text = open(py_out, encoding="utf-8").read().replace("\r\n", "\n") if os.path.exists(py_out) else ""

    # --- Build Rust script & run replay binary ---
    lines = [f"CFG|{poll}|{reprobe}|{empty_before}"]
    for k in range(max_ticks):
        now = k * poll
        s = current_snap(now)
        lines.append(f"P|{now:.9f}")
        if s == "ERR":
            lines.append("ERR")
        else:
            for fw in s:
                lines.extend(serialize_window(fw))
        # Stop emitting polls once Python has clearly exited (clock advanced past exit)
    script_txt = "\n".join(lines) + "\n"

    import subprocess
    if not os.path.exists(REPLAY_BIN):
        raise SystemExit(f"Build replay example first: cargo build --example replay (missing {REPLAY_BIN})")
    proc = subprocess.run([REPLAY_BIN], input=script_txt.encode("utf-8"), capture_output=True, timeout=10)
    assert proc.returncode == 0, proc.stderr.decode()
    rs_text = proc.stdout.decode("utf-8").replace("\r\n", "\n")

    # Compare on the prefix up to and including Python's window-closed footer
    # (replay runs fixed max_ticks which may keep polling empty afterwards, though
    # empty_polls exit stops it too).
    py_norm = py_text
    assert exit_code == 0 and "=== window closed " in py_norm, f"python did not exit cleanly (code={exit_code}):\nstdout={buf.getvalue()[:500]}\nfile={py_norm[:500]}"
    if py_norm == rs_text:
        return True, exit_code, py_text, rs_text
    # Allow trailing difference ONLY after Python closed marker if replay saw identical prefix:
    if rs_text.startswith(py_norm) and rs_text[len(py_norm):].strip() == "":
        return True, exit_code, py_text, rs_text
    return False, exit_code, py_text, rs_text


def main():
    rng = random.Random(20261225)
    fails = 0
    exits = {0: 0, 1: 0}
    for i in range(300):
        ok, code, py_text, rs_text = run_one(i, rng)
        exits[code] = exits.get(code, 0) + 1
        if not ok:
            fails += 1
            if fails <= 2:
                print(f"=== MISMATCH scenario {i} (exit={code}) ===")
                print("--- PYTHON ---")
                print(py_text[:2000])
                print("--- RUST ---")
                print(rs_text[:2000])
    print(f"Differential scenarios: {300 - fails}/300 identical, failures={fails}, python exit codes={exits}")
    sys.exit(1 if fails else 0)


if __name__ == "__main__":
    main()
