// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::fmt::Write as _;
use std::path::PathBuf;

use albero::{Kind, build_bonsai};

#[path = "fixtures.rs"]
mod fixtures;

const COMMITS: usize = 256;
const BRANCHES: usize = 6;
const SEEDS: [u64; 3] = [1, 2, 3];
const TOLERANCE: f64 = 0.01;

fn snapshot_text() -> String {
    let mut out = String::new();
    for seed in SEEDS {
        let (parents, tips) = fixtures::synth_dag(COMMITS, BRANCHES, seed);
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
        let scene = build_bonsai(seed, 0, &parents, &kinds, names, tips);
        writeln!(out, "seed {seed}").unwrap();
        writeln!(out, "commit_pos {}", scene.commit_pos.len()).unwrap();
        for (i, p) in scene.commit_pos.iter().enumerate() {
            writeln!(out, "{i} {:.5} {:.5}", p.x, p.y).unwrap();
        }
        writeln!(out, "ribbons {}", scene.ribbons.len()).unwrap();
        for (i, r) in scene.ribbons.iter().enumerate() {
            writeln!(
                out,
                "{i} pts {} {:.5} {:.5} {:.5} {:.5} {:?} {} {:.5} {:.5} {:.5} {:.5} {:.5}",
                r.pts.len(),
                r.w0,
                r.w1,
                r.taper,
                r.shade,
                r.role,
                r.level,
                r.lod_min,
                r.min.x,
                r.min.y,
                r.max.x,
                r.max.y
            )
            .unwrap();
            for (j, p) in r.pts.iter().enumerate() {
                writeln!(out, "p {j} {:.5} {:.5}", p.x, p.y).unwrap();
            }
        }
        writeln!(out, "pads {}", scene.pads.len()).unwrap();
        for (i, pad) in scene.pads.iter().enumerate() {
            writeln!(
                out,
                "{i} {:.5} {:.5} {:.5} {:.5} {} {:.5} {}",
                pad.center.x, pad.center.y, pad.rx, pad.ry, pad.level, pad.weight, pad.branch
            )
            .unwrap();
        }
    }
    out
}

fn golden_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("golden")
        .join("bonsai_layout.txt")
}

fn compare_lines(actual: &str, expected: &str) {
    let actual_lines: Vec<&str> = actual.lines().collect();
    let expected_lines: Vec<&str> = expected.lines().collect();
    assert_eq!(
        actual_lines.len(),
        expected_lines.len(),
        "snapshot line count differs"
    );
    for (line_index, (actual_line, expected_line)) in
        actual_lines.iter().zip(expected_lines.iter()).enumerate()
    {
        let actual_tokens: Vec<&str> = actual_line.split_whitespace().collect();
        let expected_tokens: Vec<&str> = expected_line.split_whitespace().collect();
        assert_eq!(
            actual_tokens.len(),
            expected_tokens.len(),
            "line {} token count differs: actual={actual_line:?} expected={expected_line:?}",
            line_index + 1
        );
        for (token_index, (actual_token, expected_token)) in
            actual_tokens.iter().zip(expected_tokens.iter()).enumerate()
        {
            if let (Ok(actual_value), Ok(expected_value)) =
                (actual_token.parse::<f64>(), expected_token.parse::<f64>())
            {
                assert!(
                    (actual_value - expected_value).abs() <= TOLERANCE,
                    "line {} token {} differs: actual={actual_token} expected={expected_token}",
                    line_index + 1,
                    token_index + 1
                );
            } else {
                assert_eq!(
                    actual_token,
                    expected_token,
                    "line {} token {} differs",
                    line_index + 1,
                    token_index + 1
                );
            }
        }
    }
}

#[test]
fn bonsai_layout_matches_golden_snapshot() {
    let expected = std::fs::read_to_string(golden_path()).expect("golden snapshot file");
    compare_lines(&snapshot_text(), &expected);
}
