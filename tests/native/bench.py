"""Startup, memory, keyboard latency and 20 sessions of the release binary.

    ENODIA_BINARY=target/release/enodia python3 tests/native/bench.py

Prints Markdown. Runs under Xvfb with software rendering, so a real desktop is
expected to draw faster. See docs/benchmarks/README.md for the method.
"""
import os
import platform
import re
import statistics
import tempfile
import time
from pathlib import Path

from driver import App, screen_text, wait_text

MASTER = "fixture master"
RUNS = int(os.environ.get("BENCH_RUNS", "10"))
KEYS = int(os.environ.get("BENCH_KEYS", "300"))


def tree(app):
    """The app and its children, without the driver that started it."""
    parents, names = {}, {}
    for stat in Path("/proc").glob("[0-9]*/stat"):
        try:
            text = stat.read_text()
        except OSError:
            continue
        pid = int(text.split(" ", 1)[0])
        names[pid] = text[text.index("(") + 1:text.rindex(")")]
        parents[pid] = int(text[text.rindex(")") + 2:].split()[1])
    root = next(p for p, n in names.items() if n.startswith("enodia") and parents[p] == app.procs[1].pid)
    found = {root}
    while True:
        more = {p for p, parent in parents.items() if parent in found} - found
        if not more:
            return {p: names[p] for p in found}
        found |= more


def memory(app):
    """Proportional set size, which counts shared pages once, in MB."""
    total = {}
    for pid, name in tree(app).items():
        try:
            rollup = Path(f"/proc/{pid}/smaps_rollup").read_text()
        except OSError:
            continue
        total[name] = total.get(name, 0) + int(re.search(r"^Pss:\s+(\d+)", rollup, re.M)[1]) / 1000
    return total


def own_memory(app):
    """Memory no library file backs: heaps, stacks and JavaScript, in MB."""
    total = 0
    for pid in tree(app):
        rollup = Path(f"/proc/{pid}/smaps_rollup").read_text()
        total += int(re.search(r"^Pss_Anon:\s+(\d+)", rollup, re.M)[1]) / 1000
    return total


def percentile(values, share):
    return sorted(values)[min(len(values) - 1, int(len(values) * share))]


def latency(app):
    """Two times from the key event in the page. `ready`: the echo went through IPC, the
    PTY, the session core and the xterm parser, which now asks for a frame. `drawn`: that
    frame changed the page, so it includes the wait for the display."""
    app.js("""
      window.__lat = []; let t = null, ready = null;
      const raf = window.requestAnimationFrame.bind(window);
      window.requestAnimationFrame = f => { if (t !== null) ready = performance.now() - t; return raf(f) };
      addEventListener('keydown', () => { t = performance.now(); ready = null }, true);
      const rows = [...document.querySelectorAll('.xterm-rows')].find(e => e.offsetParent);
      new MutationObserver(() => { if (t !== null) { window.__lat.push([ready, performance.now() - t]); t = null } })
        .observe(rows, {subtree: true, childList: true, characterData: true});
    """)
    for index in range(KEYS):
        app.keys("abcdefghij"[index % 10])
        # One key at a time: a second key before the frame would hide the wait of the first.
        for _ in range(200):
            if app.js("return window.__lat.length") > index:
                break
            time.sleep(0.005)
        else:
            raise AssertionError(f"no echo for key {index}")
        time.sleep(0.003 * (index % 7))
    ready, drawn = zip(*app.js("return window.__lat"))
    assert None not in ready
    return ready, drawn


def show_latency(name, samples):
    for label, goal, values in zip(("ready to draw", "drawn"), ("p95 < 16 ms", ""), samples):
        show(f"{name}, key to echo {label}, p50 / p95 / max",
             f"{statistics.median(values):.0f} / {percentile(values, .95):.0f} / {max(values):.0f} ms", goal)


def show(name, value, goal=""):
    print(f"| {name} | {value} | {goal} |")


def open_terminal(app):
    app.button("Terminal")
    app.button("New local terminal")


def first_start(app):
    app.fill("Master password", MASTER)
    app.fill("Repeat master password", MASTER)
    app.button("Start in local mode")


home = tempfile.mkdtemp(prefix="enodia-bench-")
with App(home) as app:
    first_start(app)
    app.button("Settings")
    time.sleep(1)

startups = []
for _ in range(RUNS):
    with App(home) as app:
        startups.append(app.startup)

cpu = next(line.split(":")[1].strip() for line in open("/proc/cpuinfo") if line.startswith("model name"))
print(f"\n{platform.freedesktop_os_release()['PRETTY_NAME']}, Linux {platform.release()}, {cpu}, {time.strftime('%Y-%m-%d')}\n")
print("| Measure | Result | Goal |\n|---|---|---|")
show(f"Startup to usable window, median of {RUNS}", f"{statistics.median(startups):.2f} s", "< 2 s")
show("Startup, slowest", f"{max(startups):.2f} s")

with App(home) as app:
    app.fill("Master password", MASTER)
    app.button("Unlock")
    time.sleep(10)
    idle = memory(app)
    parts = ", ".join(f"{name} {size:.0f}" for name, size in sorted(idle.items(), key=lambda i: -i[1]))
    show("Idle memory, all processes (PSS)", f"{sum(idle.values()):.0f} MB ({parts})", "< 250 MB")
    show("Idle, without files of the system libraries", f"{own_memory(app):.0f} MB")
    open_terminal(app)
    wait_text(app, "$")
    app.keys("cat >/dev/null")
    app.keys("", "ENTER")
    time.sleep(0.5)
    one = latency(app)
    show_latency("One session", one)

with App() as app:
    first_start(app)
    for number in range(19):
        open_terminal(app)
        wait_text(app, "$")
        app.keys("while :; do date; sleep 0.1; done")
        app.keys("", "ENTER")
    open_terminal(app)
    wait_text(app, "$")
    app.keys("cat >/dev/null")
    app.keys("", "ENTER")
    time.sleep(2)
    many = latency(app)
    assert app.js("return document.querySelectorAll('[role=tablist][aria-label=Sessions] [role=tab]').length") == 20
    show_latency("20 sessions, 19 printing", many)
    show("Memory with 20 sessions (PSS)", f"{sum(memory(app).values()):.0f} MB")
    open_terminal(app)
    wait_text(app, "$")
    began = time.monotonic()
    app.keys("seq 1 500000; echo fi''n")
    app.keys("", "ENTER")
    while "fin" not in screen_text(app).split("fi''n")[-1]:
        time.sleep(0.02)
        assert time.monotonic() - began < 120
    show("`seq 1 500000` (3.4 MB) drawn, 19 others printing", f"{time.monotonic() - began:.2f} s")
