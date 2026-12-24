// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use super::{GrassBlade, Ground, Leaf, Pad, Pebble, WoodRibbon};
use crate::geom::{GP, Rng};

pub(super) fn build_ground(seed: u64, ground_rx: f32, ground_ry: f32) -> Ground {
    let mut rng = Rng::new(seed ^ 0x900D_1234);
    let grass_count = (46.0 + ground_rx * 0.22).min(170.0) as usize;
    let pebble_count = (6.0 + ground_rx / 38.0).min(26.0) as usize;
    let veg_scale = (ground_rx / 200.0).clamp(0.45, 2.2);
    let mut grass = Vec::with_capacity(grass_count);
    for i in 0..grass_count {
        let x = if i * 5 < grass_count * 3 {
            rng.range(-ground_rx * 0.76, ground_rx * 0.76)
        } else {
            rng.range(-ground_rx * 0.22, ground_rx * 0.22)
        };
        let height = rng.range(9.0, 26.0)
            * veg_scale
            * (1.0 - 0.25 * (x.abs() / ground_rx.max(1.0f32))).clamp(0.65, 1.0);
        grass.push(GrassBlade {
            base: GP::new(x, ground_ry * rng.range(-0.05, 0.50)),
            height,
            lean: rng.signed() * height * 0.55,
            phase: rng.range(0.0, 10.0),
            tone: rng.range(0.42, 0.74),
        });
    }
    let mut pebbles = Vec::with_capacity(pebble_count);
    for _ in 0..pebble_count {
        pebbles.push(Pebble {
            pos: GP::new(
                rng.range(-ground_rx * 0.82, ground_rx * 0.82),
                ground_ry * rng.range(0.0, 0.44),
            ),
            rx: rng.range(4.0, 12.0) * veg_scale.min(1.6),
            ry: rng.range(2.2, 5.2) * veg_scale.min(1.6),
            seed: (rng.next() as u64) | 1,
            tone: rng.range(0.18, 0.34),
        });
    }
    Ground {
        base: GP::new(0.0, 0.0),
        rx: ground_rx,
        mound_ry: ground_ry,
        grass,
        pebbles,
    }
}

pub(super) fn scene_bounds(
    commit_pos: &[GP],
    ribbons: &[WoodRibbon],
    roots: &[WoodRibbon],
    pads: &[Pad],
    leaves: &[Leaf],
    ground_rx: f32,
    ground_ry: f32,
) -> (f32, f32, f32, f32) {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut inc = |p: GP, pad: f32| {
        min_x = min_x.min(p.x - pad);
        max_x = max_x.max(p.x + pad);
        min_y = min_y.min(p.y - pad);
        max_y = max_y.max(p.y + pad);
    };
    for &p in commit_pos {
        inc(p, 14.0);
    }
    for r in ribbons.iter().chain(roots.iter()) {
        inc(r.min, 0.0);
        inc(r.max, 0.0);
    }
    for p in pads {
        inc(p.center + GP::new(-p.rx, -p.ry), 4.0);
        inc(p.center + GP::new(p.rx, p.ry), 4.0);
    }
    for leaf in leaves {
        let pad = leaf.width * 0.6 + 4.0;
        inc(leaf.base, pad);
        inc(leaf.tip, pad);
    }
    inc(GP::new(-ground_rx * 0.9, ground_ry * 0.3), 0.0);
    inc(GP::new(ground_rx * 0.9, ground_ry * 0.3), 0.0);
    inc(GP::new(0.0, ground_ry), 6.0);
    (min_x, min_y, max_x, max_y)
}
