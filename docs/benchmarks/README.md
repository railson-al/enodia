# Benchmarks

Measured with the release binary on Linux. macOS and Windows have not been measured.

## Results

Ubuntu 26.04.1 LTS, Linux 7.0.0-48-generic, 13th Gen Intel(R) Core(TM) i7-1355U, 2026-12-14

| Measure | Result | Goal |
|---|---|---|
| Startup to usable window, median of 10 | 1.00 s | < 2 s |
| Startup, slowest | 1.15 s |  |
| Idle memory, all processes (PSS) | 225 MB (WebKitWebProces 118, enodia 89, WebKitNetworkPr 18) | < 150 MB |
| Idle, without files of the system libraries | 79 MB |  |
| One session, key to echo ready to draw, p50 / p95 / max | 1 / 2 / 6 ms | p95 < 16 ms |
| One session, key to echo drawn, p50 / p95 / max | 9 / 17 / 18 ms |  |
| 20 sessions, 19 printing, key to echo ready to draw, p50 / p95 / max | 2 / 11 / 16 ms | p95 < 16 ms |
| 20 sessions, 19 printing, key to echo drawn, p50 / p95 / max | 12 / 30 / 57 ms |  |
| Memory with 20 sessions (PSS) | 397 MB |  |
| `seq 1 500000` (3.4 MB) drawn, 19 others printing | 2.76 s |  |

## What they mean

- **Startup: met.**
- **Idle memory: not met**, about 225 MB against a goal of 150 MB. Some 145 MB are program
  files: WebKitGTK, its JavaScript engine and LLVM for software drawing, which a Tauri app
  loads here, and about 20 MB of our own. The other 80 MB are the heaps of three processes.
  An empty GTK window with one WebKitGTK view, opened from Python, takes 167 MB under the same
  conditions, so saving memory in our code alone would not reach the goal. A maintainer has to accept
  another goal for Linux or choose another UI technology.
- **Latency: met**, counted until the echo is ready to draw. The goal is about latency we add,
  and after that point the key only waits for the next frame of the display, up to 16.7 ms at
  60 Hz. The *drawn* rows include that wait and are above 16 ms at p95.
- **20 sessions** stay usable while 19 of them print ten lines per second.

## Method

[`tests/native/bench.py`](../../tests/native/bench.py) drives the real application:

```sh
pnpm --dir apps/desktop tauri build --no-bundle
ENODIA_BINARY=$PWD/target/release/enodia python3 tests/native/bench.py
```

- **Startup** runs from launching the process until the unlock form is usable, with files
  already in the disk cache. It includes the WebDriver session.
- **Memory** is the proportional set size of the app and its children, ten seconds after
  unlocking. PSS counts a page shared by several processes once.
- **Latency** takes 300 keys, one at a time, typed into `cat` in a local terminal. *Ready*
  ends when xterm asks for a frame with the echo, *drawn* when the page has changed.

The display is Xvfb with software drawing. A real display adds its own delay, and a graphics
card changes the drawing cost and the libraries in memory. One laptop, one run: expect
differences of some percent. Repeated runs gave 207 to 225 MB idle.
