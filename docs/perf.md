# Performance

All numbers were measured on the terminal build in this repository.

## Environment

- Date: 2026-12-26
- Host: Chimera Linux, AMD Ryzen 7 5700X (16 logical CPUs)
- Toolchain: rustc 1.100.1 / cargo 1.100.0
- Workspace: `albero` 0.1.6 + `albero-core` 0.1.6

## `build_bonsai` benchmark

Command: `cargo bench --bench layout` (Criterion 0.8.2, 10 samples, 3 s warmup,
about 5 s measurement). Fixture: synthetic DAG, 24 branches, seed `0xA1BE_2026`.

| Commits | Estimate | Range |
| ---: | ---: | ---: |
| 1,000 | 804.09 µs | 803.95–804.28 µs |
| 20,000 | 2.0118 ms | 2.0004–2.0425 ms |
| 200,000 | 15.682 ms | 15.627–15.742 ms |

## Binary size

Measured with `os.path.getsize` on the Linux x86_64 build.

| Profile | Path | Bytes | Size |
| --- | --- | ---: | ---: |
| `release` | `target/release/albero` | 5,383,376 | 5.13 MiB |
| `dist` | `target/dist/albero` | 5,104,504 | 4.87 MiB |

## Terminal idle animation CPU

- Fixture: 20,000 commits, 24 branches, 6 tags generated with
  `scripts/make_demo_repo.py --commits 20000 --branches 24`
- Terminal: PTY, 96x35 cells, `TERM=xterm-256color`, `COLORTERM=truecolor`
- Profile: `release`; default theme and scene (`motion = true`,
  `idle_fps = 12`); comparison with `[scene] idle_animation = "stop"`.
- Method: process CPU from `/proc/<pid>/stat` (`utime + stime`) over a 5 s
  sample starting 4 s after launch; terminal output bytes counted over the same
  sample. Three runs per mode.

| `idle_animation` | Idle CPU (% of 1 core) | Output bytes/s |
| --- | ---: | ---: |
| `always` | 0.60, 0.80, 1.00 (median 0.80) | ~42,400 |
| `stop` | 0.00, 0.00, 0.00 | 0 |

Idle animation uses wall-clock time, loops at `idle_fps`, and stops redraws
after the 2 s grace when `idle_animation = "stop"`. `motion = false` freezes
time-based effects.
