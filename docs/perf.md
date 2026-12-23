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
