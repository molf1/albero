# Performance baseline

- Date: 2026-12-22
- CPU: AMD Ryzen 7 5700X 8-Core Processor (16 logical processors)
- OS: Windows 11 (10.0.26300)
- Toolchain: rustc 1.100.1 / cargo 1.100.1
- Profile: `bench` (optimized)
- Command: `cargo bench --bench layout`

Fixture: `synth_dag(commits, 24, 0xA1BE_2026)`, `head = 0`,
branch names `main`, `branch-1` … `branch-23`.
Criterion settings: 10 samples, default 3 s warmup / 5 s measurement.

## `build_bonsai`

| Commits | Estimate | Range |
| ---: | ---: | ---: |
| 1,000 | 1.3108 ms | 1.3099–1.3120 ms |
| 20,000 | 3.0154 ms | 3.0105–3.0191 ms |
| 200,000 | 20.856 ms | 20.806–20.911 ms |

200,000 commits completed successfully: no stack overflow, no out-of-memory,
and well under 60 s.

## `layout_scene` phases

Per-phase timings are not available without changing the code: `layout_scene`
is a single monolithic function and its internal phases (chain decomposition,
trunk and branch placement, collision resolution, ribbons, foliage, roots,
ground, labels) are not separately callable or instrumented. Only the total
`build_bonsai` time is measured here.

## Full history load — demo repository (20k commits)

- Date: 2026-12-23
- Demo repository: `E:\TEMP\opencode\albero-demo-repo` — 20,000 commits,
  24 local branches, 6 annotated tags (30 refs total).
- Command: `albero.exe --window --screenshot <file.png>` from the demo
  repository, release build, 3 runs with temporary timing logs
  (`ALBERO_PERF_LOG=1`; instrumentation not kept in the tree).
- Peak memory: Windows peak working set of the process, polled externally.

| Metric | Range (3 runs) | Median |
| --- | ---: | ---: |
| Time to first frame | 145.00–152.07 ms | 147.94 ms |
| Full history load (open + overview + `walk_all`) | 179.25–187.19 ms | 182.24 ms |
| Peak working set | 125.89–128.15 MiB | 127.43 MiB |

Loaded data verified in the same run: 20,000 commits, 24 branches,
30 refs (24 branches + 6 tags).

## `place_all` — 200,000 commits (release)

- Date: 2026-12-23
- CPU: AMD Ryzen 7 5700X 8-Core Processor (16 logical processors)
- OS: Windows 11 (10.0.26300)
- Toolchain: rustc 1.100.1 / cargo 1.100.1
- Profile: `release`
- Command: `cargo test --release --lib place_all_handles_200k -- --nocapture`
  (test binary run directly; peak working set polled externally with psutil)
- Fixture: `synth_dag(200_000, 24, 42)`, `head = 0`, 24 branches.

| Metric | Range (3 runs) | Median |
| --- | ---: | ---: |
| `place_all` time | 59.65–60.46 ms | 59.65 ms |
| Peak working set | 56.78–56.86 MiB | 56.84 MiB |

`place_all` is well under the 1 s release budget for 200,000 commits.
Peak working set includes the test harness, synthetic fixture, full history,
and skeleton scene built before the timed `place_all` call.

## Task 8 frame performance (release)

- Date: 2026-12-23
- CPU: AMD Ryzen 7 5700X 8-Core Processor (16 logical processors)
- OS: Windows 11 (10.0.26300)
- Toolchain: rustc 1.100.1 / cargo 1.100.1
- Profile: `release`
- Fixtures:
  - 20k: `E:\TEMP\opencode\albero-demo-repo` (20,000 commits, 24 branches)
  - 100k: `E:\TEMP\opencode\albero-demo-100k`
    (`scripts/make_demo_repo.py --commits 100000 --branches 24`)
- View: initial camera after tree reveal completes, static tree/commit
  layers cached as `Mesh`, commits aggregated into 3×3 px screen cells
  through the spatial grid and only cells in the viewport are drawn.

### Window

Method: `albero.exe --window --screenshot <file.png>` from the fixture
repository; temporary instrumentation logged eframe
`IntegrationInfo::cpu_usage` (previous frame CPU: app UI + egui
tessellation + GL submission, excluding vsync) and the app frame call
duration; 3 runs per fixture, 90–91 steady frames per run after the
first cache build.

| Fixture | App frame call (median) | eframe CPU frame (median) | p90 | Max steady | Target |
| --- | ---: | ---: | ---: | ---: | ---: |
| 20k | 0.09 ms | 1.50 ms | 1.88 ms | 2.14 ms | < 16 ms |
| 100k | 0.10 ms | 2.74 ms | 2.87 ms | 4.68 ms | < 16 ms |

(Per-run medians: 20k 1.56 / 1.45 / 1.51 ms; 100k 2.75 / 2.75 / 2.74 ms.)
At max zoom with cached labels the steady CPU frame was 0.88 ms (20k)
and 2.26 ms (100k).

### Terminal CPU rasterizer (headless, into buffer)

Method: temporary headless loop around the terminal renderer: egui
`run_ui` → `tessellate` → `term::raster::Rasterizer::render` → Kitty
frame encode into a `Vec<u8>` buffer (no TTY, no terminal session, no
stdout writes), 1280×800 content, UI scale 1.2. 60 measured frames
after 300 warm-up frames; median of 60 frames.

| Fixture | UI | Tessellate | CPU raster | UI+tess+raster | Kitty encode | Triangles |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 20k | 0.12 ms | 0.91 ms | 2.27 ms | 3.24 ms | 2.32 ms | 54,654 |
| 100k | 0.20 ms | 2.36 ms | 5.62 ms | 8.15 ms | 6.51 ms | 102,844 |

A second 20k run gave 3.43 ms UI+tess+raster and 2.33 ms encode. Both
targets are met: window steady frame 2.74 ms < 16 ms and terminal CPU
rasterizer 8.15 ms (14.66 ms including Kitty buffer encode) < 33 ms at
100k.

### Cache rebuild profile (not steady frame)

The first frame after history load (and after camera changes) rebuilds
the cached meshes. At 100k the initial full cache build took ~65 ms on
the test machine: median-neighbor estimate ~34 ms, spatial grid ~15 ms,
commit mesh ~13 ms, tree mesh ~3 ms. After that, cached steady frames
are the numbers above. Commit messages are read lazily from Git only
for visible cells once the short-hash/subject LOD stage is active.

## Task 8b frame re-measurement (release)

- Date: 2026-12-23
- CPU: AMD Ryzen 7 5700X 8-Core Processor (16 logical processors)
- Profile: `release`
- Fixtures: same demo 20k and 100k repositories as above.
- View: initial camera at start, after reveal settles; ordinary commits are
  hidden through 2× initial zoom, so the cached start frame contains the
  Task-7 legacy glyph tree and skeleton markers only.

### Window

Method: same temporary eframe `IntegrationInfo::cpu_usage` logging as the
Task 8 run; 3 runs per fixture, 91 steady frames per run after the first
cache build.

| Fixture | App frame call (median) | eframe CPU frame (median) | p90 | Max steady | Target |
| --- | ---: | ---: | ---: | ---: | ---: |
| 20k | 0.14 ms | 1.64 ms | 1.88 ms | 3.96 ms | < 16 ms |
| 100k | 0.22 ms | 1.43 ms | 1.59 ms | 2.09 ms | < 16 ms |

(Per-run medians: 20k 1.74 / 1.59 / 1.61 ms; 100k 1.43 / 1.42 / 1.44 ms.)

### Terminal CPU rasterizer (headless, into buffer)

Method: same headless egui → tessellate → `Rasterizer::render` → Kitty
buffer encode loop, 1280×800, UI scale 1.2, 60 measured frames after
300 warm-up frames; median of 60 frames, 3 runs.

| Fixture | UI | Tessellate | CPU raster | UI+tess+raster (3 runs) | Kitty encode | Triangles |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 20k | 0.14 ms | 0.50 ms | 2.59 ms | 3.27–3.33 ms | 3.39 ms | 59,084 |
| 100k | 0.23 ms | 0.48 ms | 2.65 ms | 3.34–3.79 ms | 3.22 ms | 56,116 |

Both targets remain met at 100k: window steady CPU frame 1.43 ms < 16 ms;
terminal CPU rasterizer 3.34–3.79 ms (with Kitty buffer encode ~6.6–7.1 ms)
< 33 ms. Triangles are lower than Task 8 because ordinary commits are not
drawn at the start zoom; high-zoom commit/silhouette layers are cached as
meshes and rebuilt only on camera/theme/data changes.

### Task 8b start-frame pixel comparison

Compared `screenshots/task8b/01-demo-20k-start.png` against
`screenshots/task7/01-demo-20k-initial.png` and
`screenshots/task8b/06-sprout-1-start.png` against
`screenshots/task7/05-sprout-1-initial.png` (full 1280×800 RGBA → RGB,
max channel difference):

| Fixture | Differing pixels (>0) | >10 | >20 | Max delta | UI/HUD pixels differing |
| --- | ---: | ---: | ---: | ---: | ---: |
| 20k | 2,841 (0.2774%) | 81 (0.0079%) | 64 | 181 | 0 |
| sprout | 231 (0.0226%) | 63 (0.0062%) | 55 | 162 | 0 |

The residual differences are confined to the Task-7 animated layer
(head glow/pulse, ambient insects/falling leaves, grass sway and canopy
pulse); the cached static glyph tree, branch labels, UI and camera are
pixel-identical.

# Idle performance (Task 12)
Measured in the task test VM: Debian 13 (trixie) under QEMU, kitty 0.41.1,
Xfce, software OpenGL (llvmpipe). Host CPU model is whatever QEMU
`-accel whpx -cpu max` exposes; treat numbers as relative on this VM, not
benchmarks of bare metal.

Config for both rows (all other defaults unchanged):

```toml
theme = "default"
[scene]
idle_animation = "always" # or "stop"
animation_fps = 30
```

Method: `ALBERO_STATS=1` gives frames/bytes/CPU work; process CPU is read from
`/proc/<pid>/stat` (`utime + stime`) over a 5 s sample starting 3-4 s after
launch (after history/reveal settles). Kitty content area is 864×630
(96×35 cells, 9×18 px cell, 870×644 window). "Idle bytes/s" is output emitted
while idle; for `stop`, frames after the 2 s activity grace are zero.

| Backend | `idle_animation` | Idle CPU (% of 1 core) | Idle bytes/s | Notes |
|---|---|---:|---:|---|
| Kitty | `always` | 14.6% | ~471 KB/s (15,309 B/frame at ~30.8 fps) | 247 frames in 8.03 s |
| Kitty | `stop` | 0.00% | 0 B/s after 2 s | 69 startup/grace frames, then sleep |
| Native window (llvmpipe) | `always` | 49.6% | n/a | software OpenGL window; no terminal byte stream |
| Native window (llvmpipe) | `stop` | 0.00% | n/a | sleeps after 2 s |
| Sixel (PTY harness) | `always` | 17.2% | ~2.32 MB/s (sampled) | 30.7 fps; adaptive 12..24 palette levels |
| Sixel (PTY harness) | `stop` | 0.00% | 0 B/s in the 5 s sample | 69 startup/grace frames, then sleep |

Sixel note: no Sixel-capable terminal was installed in the VM, so the Sixel
backend was run under a PTY that answered the Kitty probe/DA1 query as a
Sixel terminal (`CSI ?62;4c`) and answered the cell/area queries; stdout was
counted in the harness. Visual Sixel was not checked in this task.

## Kitty optimization

The first 30 fps Kitty build using one dirty bounding box measured 20.4% idle
CPU in this VM (above the 15% target). Kept animation on and optimized:

- `flate2` now uses `zlib-rs` (faster zlib compression at the same protocol
  `o=z`).
- Small/medium raster frames (≤ 600,000 px, covering the 864×630 VM window)
  render on the rasterizer's single-thread path; thread-scope setup cost was
  higher than the work saved on these frames. Larger frames keep the parallel
  path.
- Kitty updates split changed pixels into multiple small dirty rectangles
  (24 px tiles, greedy merge; fallback to one bounding box for dense changes
  or >24 rectangles). This reduces idle output from ~80 KB/frame to ~15 KB/frame
  and cuts encode/write CPU.

Result: 14.6% CPU with `idle_animation = "always"` and continuous animation,
below 15%. Unchanged frames are still skipped. During interaction (zoom/pan),
the terminal loop uses up to 60 fps; idle ambient animation uses `animation_fps`
(default 30).

Window CPU with `always` is dominated by llvmpipe software OpenGL in the VM;
with `stop` it drops to 0.00%.

# Idle performance (Task 13)

Same VM and 864×630 Kitty content area as Task 12. Defaults now use
`idle_fps = 12` and `interaction_fps = 60` (both configurable 1–60).

## Initial idle profile (before optimization)

Old full-frame path at 30 fps, 864×630, default theme, `ALBERO_STATS=1`:
`avg_work_ms = 5.10` per tick. Breakdown (ms/tick and share of work):

| Stage | ms/tick | Share |
| --- | ---: | ---: |
| egui UI | 0.22 | 4.3% |
| Tessellation | 0.88 | 17.3% |
| Raster | 3.31 | 64.9% |
| Dirty diff | 0.16 | 3.1% |
| zlib/base64 encode | 0.27 | 5.3% |
| stdout write | 0.27 | 5.3% |

Raster dominated the old idle frame (24,646 triangles, 87,522 px).

## Changes

- Cache the static rendered layer keyed by data generation/count, config
  revision, camera, selection and viewport size; any input, focus change,
  wake, resize or invalidation drops the cache and triggers a full frame.
- During idle, draw only ambient particles over the cached static base,
  restore the previous particle dirty rectangles before redrawing, and send
  only newly dirty particle rectangles (Kitty/Sixel partial updates).
- `idle_fps` (default 12) controls idle animation scheduling; interaction
  frames (zoom, pan, hover) use `interaction_fps` (default 60). Motion remains
  time-based.
- Enable terminal focus reporting (`?1004h`); disable it on exit with all
  other terminal modes restored. Focus out pauses scheduling immediately;
  focus in resumes immediately.

## Idle fps scan (after optimization)

Steady-state Kitty idle CPU from `/proc/<pid>/stat` and output from
`/proc/<pid>/io` `wchar`, sampled for 5 s starting 3.5 s after launch:

| `idle_fps` | CPU (% of 1 core) | Output KB/s |
| ---: | ---: | ---: |
| 8 | 0.60% | 102 |
| 12 | 1.00% | 149 |
| 15 | 1.20% | 184 |
| 30 | 3.00% | 361 |

Fast idle frame stats (`ALBERO_STATS=1`, 12 fps, 6 s run including startup):
`avg_work_ms = 2.84`, breakdown `ui=0.32 tess=0.34 raster=1.34 diff=0.18
zlib=0.37 write=0.21` ms/tick. Steady frames rasterize 272 triangles / 253 px
instead of a full frame.

## Focus pause/resume (Kitty)

Live window focus test over 864×630 Kitty (`idle_fps = 12`):

| State | CPU (% of 1 core) | Output |
| --- | ---: | ---: |
| Focused baseline | 0.50% | ~148 KB/s |
| Unfocused (3 s sample) | 0.00% | 0 B/s |
| Refocused (first 2 s) | 2.99% | ~157 KB/s |

A forced-Kitty PTY run confirmed `?1004h` on enter and the final restore
sequence includes `?1004l`, mouse/focus disables, `?7h`, `?25h`, `?1049l`.

## Before/after summary

Before = Task 12 baseline (`idle_fps` 30 full-frame path, or `stop`).
After = static layer cache + 12 fps idle + particle rectangles.

| Backend | Mode | Before | After |
| --- | --- | --- | --- |
| Kitty | `always` | 14.6% CPU, ~471 KB/s | 1.00% CPU, ~149 KB/s |
| Kitty | `stop` | 0.00% CPU, 0 B/s | 0.00% CPU, 0 B/s |
| Sixel (PTY) | `always` | 17.2% CPU, ~2.32 MB/s | 2.20% CPU, ~843 KB/s |
| Sixel (PTY) | `stop` | 0.00% CPU, 0 B/s | 0.00% CPU, 0 B/s |
| Native window (llvmpipe) | `always` | 49.6% CPU | 26.6% CPU |
| Native window (llvmpipe) | `stop` | 0.00% CPU | 0.00% CPU |

Kitty idle CPU target `< 3%` is met with continuous animation (`1.0%` at the
12 fps default). Sixel stays on the same PTY harness (no visual Sixel
terminal in the VM); its adaptive palette rose to 12..20 levels in the after
run as work per frame dropped.

# Native window idle performance (Task 13b)

- Date: 2026-12-24
- Host: Windows 11, AMD Ryzen 7 5700X (16 logical CPUs), NVIDIA RTX 3060 Ti
  (driver 32.0.16.2101), rustc 1.100.1, release build
- Fixture: `E:\TEMP\opencode\albero-demo-repo` (20,000 commits, 24 branches)
- Config: default theme, `idle_fps = 12`, `interaction_fps = 60`,
  `idle_animation = "always"` or `"stop"`.
- Method: `albero.exe --window --config <file>` focused via
  `SetForegroundWindow`; 6 s warm-up, then CPU from process `cpu_times`
  (`user + system` delta / wall time, shown as % of one core) and GPU from
  Windows `\GPU Engine(*)\Utilization Percentage` counters filtered to the
  process PID (sum of its engines, 12 one-second samples). `stop` was sampled
  after the 2 s grace; unfocused was sampled after focusing another window.

## Idle-frame profile (900x600)

Before (full egui frame at 12 fps, temporary frame timers): app UI
0.24 ms/frame total — scene FX 0.025 ms, static tree cache check/add 0.000 ms
(cache hit; mesh built once), ambient particles 0.008 ms, labels ~0.09 ms,
remaining UI ~0.12 ms. eframe egui tessellation + GL submission/present took
~1.3 ms/frame (the cached static tree `Shape::Mesh` was still appended to the
primitive and uploaded every frame). Total ~1.55 ms/frame -> 1.86% of one core
at 12 fps.

After (static window layer cached as one texture; idle ticks draw only that
texture quad plus ambient particle shapes): app fast path 0.012 ms/frame,
eframe tessellation + GL ~0.115 ms/frame, total ~0.127 ms/frame. The static
tree is not rebuilt, tessellated or appended as a mesh on idle ticks; CPU
timer resolution on Windows is 15.6 ms, so measured process values below are
quantized in ~0.12% steps over a 13 s sample. Focus loss, input, theme/config
change, data change, camera change or resize invalidates the cached layer.

| Window | Mode | CPU before (% 1 core) | GPU before | CPU after (% 1 core) | GPU after |
| --- | --- | ---: | ---: | ---: | ---: |
| 900x600 | `always` | 1.86% | 0.25% | 0.27–1.09% (5 runs, median 0.84%) | 0.01% |
| 1280x800 | `always` | 2.92% | 0.32% | 0.24–0.80% (4 runs, median 0.57%) | ~0.01% (avg 0.01–0.04%) |
| 900x600 | `stop` | 0.00% | 0.00% | 0.00% | 0.00% |
| 900x600 | unfocused, `always` | 0.00% | 0.00% | 0.00% | 0.00% |

Idle target `< 3%` of one core with animation still running is met at both
window sizes; leaves/insects continue moving at 12 fps over the cached static
frame. The remaining fast-path cost is eframe's per-repaint loop plus one
full-window textured quad and the particle shapes; the larger GPU figure on
some before/after samples was transient capture work (one-time static texture
capture / Windows counter quantization).

## Terminal idle animation performance (Task 9)

- Date: 2026-12-26
- Host: Chimera Linux, AMD Ryzen 7 5700X (16 logical CPUs)
- Toolchain: rustc 1.100.1 / cargo 1.100.0
- Profile: `release`
- Fixture: `/tmp/opencode/t9-demo`, generated with
  `scripts/make_demo_repo.py --commits 20000 --branches 24`
- Terminal: PTY, 96x35 cells, `TERM=xterm-256color`,
  `COLORTERM=truecolor`
- Config: default theme and scene (`motion = true`, `idle_fps = 12`);
  comparison run with `[scene] idle_animation = "stop"`.
- Method: process CPU from `/proc/<pid>/stat` (`utime + stime`) over a
  5 s sample starting 4 s after launch; terminal output bytes counted
  over the same sample. 3 runs per mode.

| `idle_animation` | Idle CPU (% of 1 core) | Output bytes/s |
| --- | ---: | ---: |
| `always` | 0.60, 0.80, 0.80 (median 0.80) | ~42,400 |
| `stop` | 0.00, 0.00, 0.00 | 0 |

Time-based effects (reveal, sway, HEAD pulse, leaves, insects, mist,
stars, comets, lake, sun) run at `idle_fps`; with `motion = false` or
after the 2 s grace with `idle_animation = "stop"`, no idle frames are
drawn.
