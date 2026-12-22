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
