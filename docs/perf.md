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
