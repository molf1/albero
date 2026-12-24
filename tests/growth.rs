// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use albero::{Kind, build_bonsai};

#[path = "fixtures.rs"]
mod fixtures;

#[test]
fn leaf_count_does_not_decrease_with_commits() {
    let counts = [1usize, 2, 5, 10, 20, 30, 50, 100, 300];
    let mut previous = 0usize;
    for commits in counts {
        let (parents, tips) = fixtures::synth_dag(commits, 24, 42);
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
        let scene = build_bonsai(42, 0, &parents, &kinds, names, tips);
        let count = scene.leaves.len() + scene.pads.len();
        assert!(
            count >= previous,
            "leaf count decreased at N={commits}: {previous} -> {count}"
        );
        previous = count;
    }
}
