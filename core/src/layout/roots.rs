// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use super::ribbons::ribbon;
use super::{Pad, WoodRibbon, WoodRole};
use crate::geom::{GP, gnarl_path, hash_key, sample_path};

#[allow(clippy::too_many_arguments)]
pub(super) fn build_roots(
    seed: u64,
    commits: usize,
    ribbons: &[WoodRibbon],
    pads: &[Pad],
    height: f32,
    trunk_w0: f32,
    ground_ry: f32,
    root_depth: f32,
    maturity: f32,
    root_key: u64,
) -> Vec<WoodRibbon> {
    let sprout_root = 1.0 - smoothstep(0.0, 0.35, maturity);
    let mut surface_top = 0.0f32;
    for ribbon in ribbons {
        surface_top = surface_top.min(ribbon.min.y);
    }
    for pad in pads {
        surface_top = surface_top.min(pad.center.y - pad.ry);
    }
    let surface_height = (-surface_top).max(height * 0.8).max(20.0);

    // Deep roots: each stage gets roots ~20-30% shorter than its above-ground height.
    let mut roots: Vec<WoodRibbon> = Vec::new();
    let roots_per_side = (2 + (commits as f32).sqrt() as usize / 4).clamp(2, 4);
    for side_idx in 0..2 {
        let side = if side_idx == 0 { 1.0 } else { -1.0 };
        for tier_idx in 0..roots_per_side {
            let tier_presence = if tier_idx == 0 {
                1.0
            } else {
                1.0 - sprout_root
            };
            if tier_presence <= 0.02 {
                continue;
            }
            let ri = (tier_idx * 2 + side_idx) as u64;
            let tier = tier_idx as f32;
            let h1 = hash_key(seed, root_key, 9000 + ri);
            let h2 = hash_key(seed, root_key, 9100 + ri);
            let h3 = hash_key(seed, root_key, 9300 + ri);
            let tier_depth = match tier_idx {
                0 => 1.0,
                1 => 0.82,
                _ => 0.65,
            };
            let depth = root_depth * (0.82 + 0.18 * h1) * tier_depth * (1.0 + 0.80 * sprout_root);
            let reach_frac = match tier_idx {
                0 => 0.20 + 0.06 * h2,
                1 => 0.24 + 0.08 * h2,
                _ => 0.22 + 0.08 * h2,
            };
            let reach = surface_height * reach_frac * (1.0 - 0.88 * sprout_root);
            let start = GP::new(
                side * trunk_w0 * (0.02 + 0.07 * h2),
                ground_ry * (0.04 + 0.08 * h3) + tier * 0.8,
            );
            let arch = GP::new(
                start.x + side * reach * (0.32 + 0.06 * h3),
                start.y + depth * 0.12 + ground_ry * (0.05 + 0.06 * h2),
            );
            let mid = GP::new(
                start.x + side * reach * (0.62 + 0.10 * h2),
                start.y + depth * 0.55,
            );
            let end = GP::new(start.x + side * reach, start.y + depth);
            let wig = (trunk_w0 * 0.06).clamp(1.2, 7.0);
            let path = gnarl_path(
                start,
                arch,
                mid,
                end,
                22,
                seed ^ root_key.rotate_left(17) ^ 0x900D ^ (ri * 13),
                wig,
            );
            let w0 = (trunk_w0 * (0.13 - 0.016 * tier.max(0.0))).max(1.0)
                * (0.90 + 0.20 * h2)
                * tier_presence;
            let w1 = (w0 * 0.14).max(0.45 * tier_presence);
            let shade = 0.95 - 0.02 * tier.min(3.0);
            let main_path = path.clone();
            roots.push(ribbon(path, w0, w1, 1.0, shade, WoodRole::Bough, 1, 0.0));
            if commits > 3 {
                let n_rootlets = if commits > 8 {
                    2 + usize::from(h1 > 0.5)
                } else {
                    1
                };
                for l in 0..n_rootlets {
                    let hl = hash_key(seed, root_key, 9200 + ri * 11 + l as u64);
                    let lf = l as f32;
                    let u = 0.30 + 0.42 * (l as f32 / n_rootlets as f32) + 0.08 * hl;
                    let base = sample_path(&main_path, u);
                    let branch_reach = reach * (0.34 + 0.22 * hl) * (1.0 - 0.16 * lf).max(0.45);
                    let branch_depth = depth * (0.12 + 0.20 * hl) * (1.0 - 0.12 * lf).max(0.45);
                    let tip = GP::new(base.x + side * branch_reach, base.y + branch_depth);
                    let fp1 = GP::new(
                        base.x + side * branch_reach * 0.40,
                        base.y + branch_depth * 0.10,
                    );
                    let fp2 = GP::new(
                        base.x + side * branch_reach * 0.75,
                        base.y + branch_depth * 0.48,
                    );
                    let fp = gnarl_path(
                        base,
                        fp1,
                        fp2,
                        tip,
                        12,
                        seed ^ root_key.rotate_left(17) ^ 0x5EED ^ (ri * 17 + l as u64),
                        (wig * 0.55).max(0.45),
                    );
                    let rootlet_presence = 1.0 - 0.85 * sprout_root;
                    roots.push(ribbon(
                        fp,
                        ((w0 * (0.44 - 0.08 * lf)).max(0.65)) * rootlet_presence,
                        ((w1 * 0.8).max(0.42)) * rootlet_presence,
                        1.0,
                        shade - 0.03,
                        WoodRole::Bough,
                        1,
                        0.0,
                    ));
                }
            }
        }
    }

    // Central roots diving from the middle of the trunk straight into the soil.
    let center_roots = if commits > 3 { 2 } else { 1 };
    for ci in 0..center_roots {
        let h1 = hash_key(seed, root_key, 9600 + ci as u64);
        let h2 = hash_key(seed, root_key, 9610 + ci as u64);
        let h3 = hash_key(seed, root_key, 9620 + ci as u64);
        let sway = ((h1 * 2.0 - 1.0) * surface_height * (0.04 + 0.04 * h2)
            + (ci as f32 - (center_roots as f32 - 1.0) * 0.5) * trunk_w0 * 0.05)
            * (1.0 - 0.80 * sprout_root);
        let start = GP::new(
            (h1 * 2.0 - 1.0) * trunk_w0 * 0.025,
            ground_ry * (0.02 + 0.06 * h3),
        );
        let depth =
            root_depth * (0.75 + 0.15 * h2) * (1.0 - 0.03 * ci as f32) * (1.0 + 0.80 * sprout_root);
        let p1 = start + GP::new(sway * 0.28, depth * 0.26);
        let p2 = start + GP::new(sway * 0.78, depth * 0.64);
        let p3 = start + GP::new(sway * 1.10, depth);
        let cwig = (trunk_w0 * 0.035).clamp(0.6, 4.0);
        let path = gnarl_path(
            start,
            p1,
            p2,
            p3,
            16,
            seed ^ root_key.rotate_left(17) ^ 0xC0DE ^ ((ci as u64) * 23),
            cwig,
        );
        let w0 = (trunk_w0 * 0.10).max(0.8) * (0.90 + 0.18 * h1);
        let w1 = (w0 * 0.13).max(0.4);
        roots.push(ribbon(path, w0, w1, 1.0, 0.94, WoodRole::Bough, 1, 0.0));
    }
    roots
}

pub(super) fn ground_radius(roots: &[WoodRibbon], trunk_w0: f32) -> f32 {
    let root_reach = roots.iter().fold(0.0f32, |m, root| {
        m.max(root.max.x.abs()).max(root.min.x.abs())
    });
    (trunk_w0 * 2.2)
        .clamp(34.0, 900.0)
        .max(root_reach * 1.02 + 16.0)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
