// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use super::chains::Chain;
use super::ribbons::ribbon;
use super::{Leaf, Pad, WoodRibbon, WoodRole};
use crate::geom::{GP, gnarl_path, hash_key, sample_path};

#[allow(clippy::too_many_arguments)]
pub(super) fn build_foliage(
    seed: u64,
    commits: usize,
    chains: &[Chain],
    commit_pos: &[GP],
    trunk: &impl Fn(f32) -> GP,
    pad_scale: f32,
    crown_fill: f32,
    old_t: f32,
    skeleton_len: usize,
    trunk_w0: f32,
    height: f32,
    maturity: f32,
    pad_radius: f32,
    small: f32,
) -> (Vec<Pad>, Vec<Leaf>, Vec<WoodRibbon>) {
    let trunk_key = chains.first().map(|c| c.key).unwrap_or(0);
    let mut pads: Vec<Pad> = Vec::new();
    let mut leaves: Vec<Leaf> = Vec::new();
    let mut foliage_ribbons: Vec<WoodRibbon> = Vec::new();
    let m100 = super::super::scale::tree_maturity(100);
    let base_decor = smoothstep(0.62, 0.92, maturity);
    let boost = if maturity < m100 {
        0.68 * smoothstep(0.54, 0.60, maturity)
    } else {
        0.0
    };
    let decor_scale = if maturity < m100 {
        base_decor.max(boost)
    } else {
        base_decor
    };
    let leaf_pad = 1.0 - smoothstep(0.54, 0.60, maturity);
    let decor_active = decor_scale > 0.01 && leaf_pad <= 0.02;
    let young = maturity < m100;
    let late = smoothstep(0.30, 0.40, maturity);
    let explicit = 1.0 - smoothstep(0.40, 0.45, maturity);
    let trunk_pad_count = if commits <= 3 || crown_fill > 0.0 || !decor_active {
        0
    } else {
        let pad_cap = 6.0 + 4.0 * old_t;
        (((skeleton_len as f32) / 6.0 + chains.len() as f32 * 0.25) * (1.0 + 0.35 * old_t))
            .round()
            .clamp(2.0, pad_cap) as usize
    };
    let decor_weight = ((commits as f32) * 0.16).max(1.0);
    for j in 0..trunk_pad_count {
        let jf = if trunk_pad_count <= 1 {
            0.5
        } else {
            j as f32 / (trunk_pad_count - 1) as f32
        };
        let t = (0.18
            + 0.72 * (j as f32 + 1.0) / (trunk_pad_count as f32 + 1.0)
            + (hash_key(seed, trunk_key, 8150 + j as u64) - 0.5) * 0.035)
            .clamp(0.12, 0.92);
        let anchor = trunk(t);
        let side = if j % 2 == 0 { 1.0 } else { -1.0 };
        let h = hash_key(seed, trunk_key, 8100 + j as u64);
        let taper = (1.05 - 0.50 * jf.powf(1.5)).clamp(0.52, 1.05);
        let size =
            (0.56 + 0.16 * h) * pad_scale * 0.90 * taper * (1.0 + 0.15 * old_t) * decor_scale;
        let rx = 104.0 * size;
        let ry = 70.0 * size;
        let gap = (48.0 + 42.0 * hash_key(seed, trunk_key, 8200 + j as u64))
            * (1.0 + 0.35 * old_t)
            * pad_scale.max(0.65)
            * decor_scale;
        let center = GP::new(anchor.x + side * (rx + gap), anchor.y - 12.0 - ry * 0.22);
        let p1 = anchor + GP::new((center.x - anchor.x) * 0.35, 10.0);
        let p2 = anchor + GP::new((center.x - anchor.x) * 0.72, (center.y - anchor.y) * 0.55);
        let path = gnarl_path(
            anchor,
            p1,
            p2,
            center + GP::new(-side * 5.0, 3.0),
            18,
            seed ^ trunk_key.rotate_left(17) ^ 0x8100 ^ j as u64,
            2.0,
        );
        let bw = (trunk_w0 * (0.10 + 0.04 * old_t)).clamp(0.9, 10.0) * decor_scale;
        foliage_ribbons.push(ribbon(
            path,
            bw,
            (bw * 0.32).max(0.65),
            0.90,
            0.82,
            WoodRole::Bough,
            1,
            0.0,
        ));
        pads.push(Pad {
            center,
            rx,
            ry,
            level: 1,
            weight: decor_weight * decor_scale,
            branch: 0,
        });
    }

    if crown_fill > 0.0 && decor_active {
        let limb_count = (4.0 + 4.0 * crown_fill).round().clamp(4.0, 8.0) as usize;
        for j in 0..limb_count {
            let jf = if limb_count <= 1 {
                0.5
            } else {
                j as f32 / (limb_count - 1) as f32
            };
            let side = if j % 2 == 0 { 1.0 } else { -1.0 };
            let h1 = hash_key(seed, trunk_key, 8500 + j as u64);
            let h2 = hash_key(seed, trunk_key, 8510 + j as u64);
            let h3 = hash_key(seed, trunk_key, 8520 + j as u64);
            let t = (0.24 + 0.64 * (j as f32 + 0.5) / limb_count as f32 + (h1 - 0.5) * 0.04)
                .clamp(0.18, 0.92);
            let anchor = trunk(t);
            let reach = height * (0.38 - 0.21 * jf) * (0.88 + 0.24 * h2) * decor_scale;
            let rise = reach * (0.34 + 0.30 * h3);
            let tip = anchor + GP::new(side * reach, -rise);
            let p1 = anchor + GP::new(side * reach * 0.34, rise * 0.06);
            let p2 = anchor + GP::new(side * reach * 0.72, -rise * 1.28);
            let path = gnarl_path(
                anchor,
                p1,
                p2,
                tip,
                20,
                seed ^ trunk_key.rotate_left(17) ^ 0x8500 ^ j as u64,
                (trunk_w0 * 0.024).clamp(1.0, 7.0),
            );
            let w0 = (trunk_w0 * (0.24 - 0.13 * jf)).max(2.4) * decor_scale;
            let w1 = (w0 * 0.26).max(1.0);
            let role = if jf < 0.55 {
                WoodRole::Limb
            } else {
                WoodRole::Bough
            };
            let pad_rx = height * (0.185 - 0.07 * jf) * (0.90 + 0.18 * h1) * decor_scale;
            let pad_ry = pad_rx * 0.54;
            let weight_base = ((commits as f32) * (0.22 - 0.08 * jf) + 2.0).max(2.0) * decor_scale;
            let sub = if j + 2 < limb_count {
                let hs = hash_key(seed, trunk_key, 8600 + j as u64);
                let start = sample_path(&path, 0.44 + 0.14 * hs);
                let sub_tip = start
                    + GP::new(
                        side * reach * (0.20 + 0.12 * hs),
                        -reach * (0.24 + 0.14 * h2),
                    );
                let s1 =
                    start + GP::new((sub_tip.x - start.x) * 0.34, (sub_tip.y - start.y) * 0.24);
                let s2 =
                    start + GP::new((sub_tip.x - start.x) * 0.72, (sub_tip.y - start.y) * 0.78);
                let spath = gnarl_path(
                    start,
                    s1,
                    s2,
                    sub_tip,
                    12,
                    seed ^ trunk_key.rotate_left(17) ^ 0x8600 ^ j as u64,
                    (trunk_w0 * 0.012).clamp(0.8, 3.0),
                );
                Some((sub_tip, spath, w0))
            } else {
                None
            };
            foliage_ribbons.push(ribbon(path, w0, w1, 0.95, 0.96 - 0.02 * jf, role, 1, 0.0));
            let tip_pads = [
                (tip + GP::new(side * pad_rx * 0.22, -pad_ry * 0.10), 1.0),
                (
                    tip + GP::new(-side * pad_rx * 0.52, -pad_ry * (0.70 + 0.20 * h2)),
                    0.64,
                ),
                (
                    tip + GP::new(
                        side * pad_rx * (0.72 + 0.16 * h3),
                        -pad_ry * (0.30 + 0.28 * h1),
                    ),
                    0.56,
                ),
            ];
            for (k, (center, scale)) in tip_pads.into_iter().enumerate() {
                if k == 2 && (jf > 0.75 || young) {
                    continue;
                }
                pads.push(Pad {
                    center,
                    rx: pad_rx * scale,
                    ry: pad_ry * scale,
                    level: if k == 0 { 1 } else { 2 },
                    weight: weight_base * scale,
                    branch: 0,
                });
            }
            if let Some((sub_tip, spath, parent_w)) = sub {
                foliage_ribbons.push(ribbon(
                    spath,
                    (parent_w * 0.46).max(1.2),
                    (parent_w * 0.16).max(0.7),
                    0.92,
                    0.88,
                    WoodRole::Bough,
                    2,
                    0.0,
                ));
                let srx = pad_rx * 0.58;
                let sry = pad_ry * 0.58;
                pads.push(Pad {
                    center: sub_tip + GP::new(side * srx * 0.18, -sry * 0.12),
                    rx: srx,
                    ry: sry,
                    level: 2,
                    weight: weight_base * 0.60,
                    branch: 0,
                });
            }
        }
    }

    // Explicit sprout leaves (drawn as outline + vein + petiole) and young leaf pads.
    let sprout_phase = 1.0 - smoothstep(0.25, 0.65, maturity);
    let leaf_r = pad_radius * (5.6 - 2.4 * smoothstep(0.0, 0.40, maturity));
    let pair_t = 0.82;
    if explicit > 0.001 {
        for index in 0..6 {
            let (side, tier, size_scale, start) = match index {
                0 => (1.0, 0.0, 1.0, 0.0),
                1 => (-1.0, 0.0, 1.0, 0.0),
                2 => (1.0, 1.0, 0.75, 0.02),
                3 => (-1.0, 2.0, 0.75, 0.05),
                4 => (1.0, 3.0, 0.75, 0.12),
                _ => (-1.0, 4.0, 0.75, 0.18),
            };
            let active = if index < 2 {
                1.0
            } else {
                smoothstep(start, start + 0.10, maturity)
            };
            let extra = if index < 4 { 1.0 } else { 1.0 - late };
            let amount = explicit * active * extra;
            if amount <= 0.02 {
                continue;
            }
            let anchor = trunk(pair_t - 0.10 * tier);
            let lr = leaf_r * size_scale;
            let len = lr * 1.25 * amount;
            let tip = anchor + GP::new(side * len * 0.92, -len * 0.38);
            leaves.push(Leaf {
                base: anchor,
                tip,
                width: lr * 0.30 * amount,
                branch: 0,
                weight: commits as f32 * amount,
            });
        }
        let branch_leaf = explicit * (1.0 - late);
        if branch_leaf > 0.001 {
            for (cid, ch) in chains.iter().enumerate().skip(1) {
                let Some(&tip_idx) = ch.nodes.last() else {
                    continue;
                };
                let base = commit_pos[tip_idx];
                let dir = (ch.tip_dir + GP::new(0.0, -0.35)).norm();
                let len = leaf_r * 0.95 * branch_leaf;
                let tip = base + GP::new(dir.x * len, dir.y * len);
                leaves.push(Leaf {
                    base,
                    tip,
                    width: leaf_r * 0.24 * branch_leaf,
                    branch: cid,
                    weight: commits as f32 * branch_leaf,
                });
            }
        }
    }
    let pad_leaf = leaf_pad * (1.0 - explicit * (1.0 - late));
    if pad_leaf > 0.001 {
        for index in 0..6 {
            let (side, tier, size_scale, start) = match index {
                0 => (1.0, 0.0, 1.0, 0.0),
                1 => (-1.0, 0.0, 1.0, 0.0),
                2 => (1.0, 1.0, 0.75, 0.02),
                3 => (-1.0, 2.0, 0.75, 0.05),
                4 => (1.0, 3.0, 0.75, 0.12),
                _ => (-1.0, 4.0, 0.75, 0.18),
            };
            let active = if index < 2 {
                1.0
            } else {
                smoothstep(start, start + 0.10, maturity)
            };
            let amount = pad_leaf * active;
            if amount <= 0.02 {
                continue;
            }
            let anchor = trunk(pair_t - 0.10 * tier);
            let lr = leaf_r * size_scale;
            let center = anchor + GP::new(side * lr * 0.95, -lr * 0.12 * amount);
            pads.push(Pad {
                center,
                rx: lr * 0.68 * amount,
                ry: lr * 0.48 * amount,
                level: 1,
                weight: commits as f32 * amount,
                branch: 0,
            });
        }
    }
    let top_tuft = leaf_pad * smoothstep(0.0, 0.10, maturity);
    if top_tuft > 0.02 {
        let top = trunk(0.92);
        let r = pad_radius * (1.40 + 0.15 * maturity) * top_tuft;
        pads.push(Pad {
            center: GP::new(top.x, top.y - r * 0.05),
            rx: r * 0.95,
            ry: r * 1.0,
            level: 1,
            weight: commits as f32 * top_tuft,
            branch: 0,
        });
    }
    let apex_phase = (1.0 - sprout_phase).clamp(0.0, 1.0);
    if apex_phase > 0.02 {
        let top = trunk(1.0);
        let apex_size = if commits <= 2 {
            0.30
        } else {
            ((0.50 + 0.055 * (commits as f32).sqrt()).min(1.15)
                * pad_scale
                * 0.85
                * (1.0 + 0.20 * old_t))
                .max(0.34)
        } * apex_phase;
        let apex_rx = 104.0 * apex_size;
        let apex_ry = 70.0 * apex_size;
        pads.push(Pad {
            center: GP::new(top.x + 6.0 * apex_size, top.y - apex_ry * 0.55),
            rx: apex_rx,
            ry: apex_ry,
            level: 0,
            weight: commits as f32 * apex_phase,
            branch: 0,
        });
    }

    // Branch pads at chain tips (last commit sits inside the foliage).
    for (cid, ch) in chains.iter().enumerate().skip(1) {
        let depth = ch.depth;
        let Some(&tip) = ch.nodes.last() else {
            continue;
        };
        let tip_pos = commit_pos[tip];
        let subtree = ch.subtree.max(ch.nodes.len());
        let size = (0.45 + 0.12 * (subtree as f32).sqrt()).min(1.70)
            * (1.0 - 0.07 * depth as f32).max(0.5)
            * pad_scale
            * (1.0 + 0.25 * old_t)
            * if depth >= 4 { 0.70 } else { 1.0 }
            * (1.0 + 0.25 * small);
        let rx = 104.0 * size;
        let ry = 70.0 * size + (rx - 70.0 * size) * small;
        let center = tip_pos + ch.tip_dir * (rx * 0.55) + GP::new(0.0, -ry * 0.12);
        pads.push(Pad {
            center,
            rx,
            ry,
            level: depth.min(255) as u8,
            weight: subtree as f32,
            branch: cid,
        });
    }

    if old_t > 0.05 {
        for (cid, ch) in chains.iter().enumerate().skip(1) {
            let depth = ch.depth;
            if depth > 2 || ch.nodes.len() < 4 {
                continue;
            }
            let mid = ch.nodes[ch.nodes.len() * 3 / 5];
            let p = commit_pos[mid];
            let subtree = ch.subtree.max(ch.nodes.len());
            let size = (0.34 + 0.10 * (subtree as f32).sqrt()).min(1.2)
                * (1.0 - 0.07 * depth as f32).max(0.5)
                * pad_scale
                * (1.0 + 0.15 * old_t)
                * 0.72;
            let rx = 104.0 * size;
            let ry = 70.0 * size;
            let side = if p.x >= 0.0 { 1.0 } else { -1.0 };
            let center = p + ch.tip_dir * (rx * 0.35) + GP::new(side * rx * 0.25, -ry * 0.65);
            pads.push(Pad {
                center,
                rx,
                ry,
                level: (depth + 1).min(255) as u8,
                weight: subtree as f32 * 0.6,
                branch: cid,
            });
        }
    }
    (pads, leaves, foliage_ribbons)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
