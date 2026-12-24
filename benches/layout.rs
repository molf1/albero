// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::hint::black_box;

use albero::{Kind, build_bonsai};
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};

#[allow(dead_code, unused_imports)]
#[path = "../tests/fixtures.rs"]
mod fixtures;

const SEED: u64 = 0xA1BE_2026;
const BRANCHES: usize = 24;
const SIZES: [usize; 3] = [1_000, 20_000, 200_000];

fn bench_build_bonsai(c: &mut Criterion) {
    let mut group = c.benchmark_group("build_bonsai");
    group.sample_size(10);
    for &commits in &SIZES {
        let (parents, tips) = fixtures::synth_dag(commits, BRANCHES, SEED);
        let kinds: Vec<Kind> = parents
            .iter()
            .map(|ps| match ps.len() {
                0 => Kind::Root,
                1 => Kind::Normal,
                _ => Kind::Merge,
            })
            .collect();
        let names: Vec<String> = (0..tips.len())
            .map(|i| {
                if i == 0 {
                    "main".to_owned()
                } else {
                    format!("branch-{i}")
                }
            })
            .collect();
        group.bench_with_input(BenchmarkId::from_parameter(commits), &commits, |b, _| {
            b.iter(|| {
                black_box(build_bonsai(
                    SEED,
                    0,
                    &parents,
                    &kinds,
                    names.clone(),
                    tips.clone(),
                ))
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_build_bonsai);
criterion_main!(benches);
