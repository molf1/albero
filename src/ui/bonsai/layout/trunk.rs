use std::collections::BTreeMap;

use super::super::geom::{GP, cubic_path, hash_u};
use super::chains::Chain;
use super::{COMMIT_SEP, MIN_SEP};

pub(super) fn trunk_amp(main_len: usize) -> f32 {
    1.0 + (main_len as f32 / 120.0).min(2.5)
}

pub(super) fn trunk_shape(t: f32, seed: u64) -> f32 {
    let ph1 = -0.30 + 0.10 * (hash_u(seed, 40) - 0.5);
    let ph2 = 0.90;
    0.145 * t.powf(1.9) - 0.205 * (t * 7.2 + ph1).sin() * t.powf(0.55)
        + 0.035 * (t * 13.5 + ph2).sin() * t.powf(1.25)
}

fn trunk_x(height: f32, t: f32, seed: u64, amp: f32) -> f32 {
    (height * amp).min(520.0) * trunk_shape(t, seed)
}

pub(super) fn trunk_height(main_len: usize, max_depth: usize, seed: u64) -> f32 {
    let base = 46.0 + (max_depth as f32) * COMMIT_SEP * 0.35;
    if main_len <= 1 {
        return base;
    }
    let amp = trunk_amp(main_len);
    let mut len = 0.0f32;
    let mut prev = GP::new(trunk_x(1.0, 0.0, seed, amp), 0.0);
    for i in 1..=160 {
        let t = i as f32 / 160.0;
        let p = GP::new(trunk_x(1.0, t, seed, amp), -t);
        len += p.dist(prev);
        prev = p;
    }
    let need = (main_len - 1) as f32 * COMMIT_SEP * 1.14 / 0.88;
    (need / len.max(1e-3)).max(base)
}

fn node_tangent(chains: &[Chain], cid: usize, idx: usize, commit_pos: &[GP]) -> GP {
    let nodes = &chains[cid].nodes;
    let cur = commit_pos[nodes[idx.min(nodes.len().saturating_sub(1))]];
    let prev = if idx > 0 {
        commit_pos[nodes[idx - 1]]
    } else {
        cur + GP::new(0.0, COMMIT_SEP)
    };
    let next = if idx + 1 < nodes.len() {
        commit_pos[nodes[idx + 1]]
    } else {
        cur + chains[cid].tip_dir * COMMIT_SEP
    };
    let t = next - prev;
    if t.len() > 1e-3 {
        t.norm()
    } else {
        GP::new(0.0, -1.0)
    }
}

pub(super) fn sample_polyline(poly: &[GP], cum: &[f32], target: f32) -> GP {
    if poly.len() < 2 {
        return poly.first().copied().unwrap_or_default();
    }
    let mut lo = 0usize;
    let mut hi = cum.len() - 1;
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if cum[mid] <= target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let seg = (cum[hi] - cum[lo]).max(1e-4);
    poly[lo].lerp(poly[hi], ((target - cum[lo]) / seg).clamp(0.0, 1.0))
}

#[allow(clippy::too_many_arguments)]
fn place_chain(
    cid: usize,
    fork_pos: GP,
    parent_angle: f32,
    chains: &mut Vec<Chain>,
    commit_pos: &mut [GP],
    init: &mut [GP],
    seed: u64,
    height: f32,
    angle_bias: f32,
) {
    let l = chains[cid].nodes.len().max(1);
    let subtree = chains[cid].subtree.max(l);
    let depth = chains[cid].depth;
    let side = chains[cid].side;
    let hsh = hash_u(seed, 5000 + cid as u64);
    let fork_t = (-fork_pos.y / height.max(1.0)).clamp(0.0, 1.0);
    let depth_base = match depth {
        1 => 0.54,
        2 => 0.38,
        3 => 0.27,
        _ => 0.19,
    };
    let lower = if depth == 1 {
        (1.05 - 0.50 * fork_t).clamp(0.50, 1.05)
    } else {
        (1.00 - 0.45 * fork_t).clamp(0.52, 1.00)
    };
    let commit_count = chains[cid].orig_len.max(l) as f32;
    let weight_boost = 0.62 + 0.52 * ((commit_count + 1.0).ln() / 5.0).clamp(0.0, 1.0);
    let subtree_boost = 0.90 + 0.20 * ((subtree as f32).sqrt().min(8.0) / 8.0);
    let base_len = height * depth_base * lower * weight_boost * subtree_boost * (0.92 + 0.16 * hsh);
    let min_len = COMMIT_SEP * (l as f32 + 0.35) * 0.72 * (0.55 + 0.45 * lower);
    let max_len = height
        * match depth {
            1 => 0.62,
            2 => 0.50,
            3 => 0.40,
            _ => 0.30,
        };
    let mut len = base_len.max(min_len).min(max_len);
    let spread = match depth {
        1 => 1.18,
        2 => 0.96,
        3 => 0.82,
        _ => 0.70,
    };
    let up = -std::f32::consts::FRAC_PI_2;
    let tilt = if depth == 1 {
        0.0
    } else {
        (parent_angle - up).clamp(-0.95, 0.95)
    };
    let base = up + tilt;
    let spread_j = spread * (0.82 + 0.36 * hash_u(seed, 5700 + cid as u64));
    let flat = ((fork_t - 0.55) / 0.4).clamp(0.0, 1.0);
    let min_spread = if depth == 1 { 0.95 } else { 0.78 };
    let spread_eff = (spread_j * (1.0 + 0.16 * flat)).clamp(min_spread, 1.42);
    let angle_j = (hash_u(seed, 5800 + cid as u64) - 0.5) * 0.18;
    let droop =
        (0.07 + 0.06 * hash_u(seed, 5900 + cid as u64)) * if depth == 1 { 1.0 } else { 0.8 };
    let max_rise = height
        * match depth {
            1 => 0.14,
            2 => 0.11,
            3 => 0.08,
            _ => 0.06,
        };
    let flatten = |a: f32| {
        let dev = a - up;
        let min_dev = (max_rise / len.max(1.0)).clamp(0.0, 1.0).asin().min(1.45);
        if dev.abs() < min_dev {
            up + min_dev.copysign(dev)
        } else {
            a
        }
    };
    let a0 = flatten(
        base + side * spread_eff * (0.72 + 0.10 * hash_u(seed, 5600 + cid as u64))
            + angle_j * 0.6
            + angle_bias * 0.7,
    );
    let a1 = flatten(
        base + side * spread_eff * (0.92 + 0.18 * hash_u(seed, 5500 + cid as u64))
            + angle_j
            + angle_bias,
    );
    let rise = (-a1.sin()).max(0.0);
    if rise > 0.04 {
        let headroom = (fork_pos.y + height * 0.96).max(0.0);
        len = len.min(headroom * 0.80 / rise);
    }
    let dir = |a: f32| GP::new(a.cos(), a.sin());
    let p0 = fork_pos;
    let p1 = p0 + dir(a0) * (len * 0.36);
    let p2 = p0 + dir(a1) * (len * 0.86);
    let mut p3 = p2 + dir(a1) * (len * 0.14) + GP::new(0.0, len * droop);
    p3.y = p3.y.min(-height * 0.02);
    let mut poly = cubic_path(p0, p1, p2, p3, 40);
    let base_poly = poly.clone();
    let n_poly = base_poly.len();
    let wave_amp = len * (0.035 + 0.020 * hash_u(seed, 6000 + cid as u64));
    let wave_phase = if hash_u(seed, 6100 + cid as u64) > 0.5 {
        0.0
    } else {
        std::f32::consts::PI
    };
    for (i, point) in poly.iter_mut().enumerate() {
        let t = i as f32 / (n_poly - 1).max(1) as f32;
        let tangent = if i == 0 {
            base_poly[1] - base_poly[0]
        } else if i + 1 >= n_poly {
            base_poly[n_poly - 1] - base_poly[n_poly - 2]
        } else {
            base_poly[i + 1] - base_poly[i - 1]
        };
        let normal = tangent.norm().perp();
        let wave = (t * std::f32::consts::TAU + wave_phase).sin() * wave_amp;
        let warped = base_poly[i] + normal * wave;
        *point = GP::new(warped.x, warped.y.min(-height * 0.02));
    }
    let mut cum = vec![0.0f32; poly.len()];
    for i in 1..poly.len() {
        cum[i] = cum[i - 1] + poly[i].dist(poly[i - 1]);
    }
    let total = (*cum.last().unwrap_or(&1.0)).max(1.0);
    let span = l as f32 + 0.35;
    for (k, &node) in chains[cid].nodes.iter().enumerate() {
        let target = total * ((k + 1) as f32 / span).min(0.97);
        let p = sample_polyline(&poly, &cum, target);
        commit_pos[node] = p;
        init[node] = p;
    }
    chains[cid].tip_dir = (poly[n_poly - 1] - poly[n_poly - 2]).norm();
    let mut kids: Vec<(usize, usize)> = chains[cid]
        .children
        .iter()
        .map(|&k| (chains[k].fork_idx, k))
        .collect();
    kids.sort_unstable();
    let first_side = if cid == 0 { -1.0 } else { side };
    let mut side_slots = [0usize; 2];
    for (j, &(fidx, kid)) in kids.iter().enumerate() {
        let cside = if cid == 0 && j % 2 == 1 {
            -first_side
        } else {
            first_side
        };
        let slot_idx = if cside > 0.0 { 0 } else { 1 };
        let slot = side_slots[slot_idx];
        side_slots[slot_idx] += 1;
        let level = (slot / 2 + 1) as f32;
        let angle_bias = if slot % 2 == 0 {
            level * 0.19
        } else {
            -level * 0.19
        };
        chains[kid].side = cside;
        let Some(fc) = chains[kid].fork_commit else {
            continue;
        };
        let fpos = commit_pos[fc];
        let tang = node_tangent(chains, cid, fidx, commit_pos);
        let ang = tang.y.atan2(tang.x);
        place_chain(
            kid, fpos, ang, chains, commit_pos, init, seed, height, angle_bias,
        );
    }
}

pub(super) fn resolve_collisions(
    commit_pos: &mut [GP],
    fixed: &[bool],
    init: &[GP],
    active: &[bool],
    seed: u64,
) {
    let n = commit_pos.len();
    let target = MIN_SEP + 2.5;
    let cell = target * 1.5;
    let mut next = vec![GP::default(); n];
    for _pass in 0..20 {
        let mut buckets: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
        for (i, p) in commit_pos.iter().enumerate() {
            if !active[i] {
                continue;
            }
            let key = ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32);
            buckets.entry(key).or_default().push(i);
        }
        let mut max_step = 0.0f32;
        for i in 0..n {
            let p = commit_pos[i];
            if !active[i] || fixed[i] {
                next[i] = p;
                continue;
            }
            let mut push = GP::new(0.0, 0.0);
            let cx = (p.x / cell).floor() as i32;
            let cy = (p.y / cell).floor() as i32;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(v) = buckets.get(&(cx + dx, cy + dy)) {
                        for &j in v {
                            if j == i {
                                continue;
                            }
                            let d = p - commit_pos[j];
                            let dist = d.len();
                            if dist < MIN_SEP {
                                if dist > 1e-3 {
                                    let f = (target - dist) * 0.55;
                                    push = push + d * (f / dist);
                                } else {
                                    let h = hash_u(seed, 7000 + i as u64 * 31 + j as u64);
                                    push = push + GP::new((h - 0.5) * target, (0.5 - h) * target);
                                }
                            }
                        }
                    }
                }
            }
            let spring = (init[i] - p) * 0.035;
            let step = push * 0.6 + spring;
            let mag = step.len();
            if mag > max_step {
                max_step = mag;
            }
            next[i] = p + step;
        }
        commit_pos.copy_from_slice(&next);
        if max_step < 0.08 {
            break;
        }
    }
    for _ in 0..30 {
        let mut buckets: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
        for (i, p) in commit_pos.iter().enumerate() {
            if !active[i] {
                continue;
            }
            let key = ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32);
            buckets.entry(key).or_default().push(i);
        }
        let mut any = false;
        for i in 0..n {
            if !active[i] || fixed[i] {
                continue;
            }
            let p = commit_pos[i];
            let cx = (p.x / cell).floor() as i32;
            let cy = (p.y / cell).floor() as i32;
            let mut push = GP::new(0.0, 0.0);
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(v) = buckets.get(&(cx + dx, cy + dy)) {
                        for &j in v {
                            if j == i {
                                continue;
                            }
                            let d = p - commit_pos[j];
                            let dist = d.len();
                            if dist < MIN_SEP {
                                any = true;
                                let dir = if dist > 1e-3 {
                                    d * (1.0 / dist)
                                } else {
                                    GP::new(1.0, 0.0)
                                };
                                push = push + dir * (target - dist + 0.6);
                            }
                        }
                    }
                }
            }
            if push.len() > 1e-4 {
                commit_pos[i] = p + push;
            }
        }
        if !any {
            break;
        }
    }
}

pub(super) fn enforce_separation(commit_pos: &mut [GP], fixed: &[bool], active: &[bool]) {
    let n = commit_pos.len();
    let target = MIN_SEP * 1.02 + 0.35;
    let cell = target * 1.5;
    let mut placed: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    let key = |p: GP| -> (i32, i32) { ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32) };
    for i in 0..n {
        if active[i] && fixed[i] {
            placed.entry(key(commit_pos[i])).or_default().push(i);
        }
    }
    for i in 0..n {
        if !active[i] || fixed[i] {
            continue;
        }
        let mut p = commit_pos[i];
        for _try in 0..256 {
            let (cx, cy) = key(p);
            let mut worst: Option<(f32, GP)> = None;
            for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(v) = placed.get(&(cx + dx, cy + dy)) {
                        for &j in v {
                            let d = p - commit_pos[j];
                            let dist = d.len();
                            if dist < target && worst.is_none_or(|(wd, _)| dist < wd) {
                                let dir = if dist > 1e-3 {
                                    d * (1.0 / dist)
                                } else {
                                    let h = hash_u(7919, i as u64 * 31 + j as u64);
                                    GP::new((h - 0.5) * 2.0, 0.5 - h).norm()
                                };
                                worst = Some((dist, dir));
                            }
                        }
                    }
                }
            }
            match worst {
                Some((dist, dir)) => p = p + dir * (target - dist + 0.08),
                None => break,
            }
        }
        // Fallback: deterministic spiral search around p if still crowded.
        let mut tries = 0usize;
        'spiral: loop {
            let (cx, cy) = key(p);
            let mut ok = true;
            'check: for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(v) = placed.get(&(cx + dx, cy + dy)) {
                        for &j in v {
                            if p.dist(commit_pos[j]) < target {
                                ok = false;
                                break 'check;
                            }
                        }
                    }
                }
            }
            if ok {
                break 'spiral;
            }
            tries += 1;
            if tries > 4000 {
                break 'spiral;
            }
            let ring = (tries as f32 / 6.0).floor() + 1.0;
            let ang = tries as f32 * 2.399_963;
            p = commit_pos[i] + GP::new(ang.cos(), ang.sin()) * (ring * target * 0.6);
        }
        commit_pos[i] = p;
        placed.entry(key(p)).or_default().push(i);
    }
}

pub(super) fn place_chain_children(
    cid: usize,
    chains: &mut Vec<Chain>,
    commit_pos: &mut [GP],
    init: &mut [GP],
    seed: u64,
    height: f32,
) {
    let mut kids: Vec<(usize, usize)> = chains[cid]
        .children
        .iter()
        .map(|&k| (chains[k].fork_idx, k))
        .collect();
    kids.sort_unstable();
    let first_side = if cid == 0 { -1.0 } else { chains[cid].side };
    let mut side_slots = [0usize; 2];
    for (j, &(fidx, kid)) in kids.iter().enumerate() {
        let cside = if cid == 0 && j % 2 == 1 {
            -first_side
        } else {
            first_side
        };
        let slot_idx = if cside > 0.0 { 0 } else { 1 };
        let slot = side_slots[slot_idx];
        side_slots[slot_idx] += 1;
        let level = (slot / 2 + 1) as f32;
        let angle_bias = if slot % 2 == 0 {
            level * 0.19
        } else {
            -level * 0.19
        };
        chains[kid].side = cside;
        let Some(fc) = chains[kid].fork_commit else {
            continue;
        };
        let fpos = commit_pos[fc];
        let tang = node_tangent(chains, cid, fidx, commit_pos);
        let ang = tang.y.atan2(tang.x);
        place_chain(
            kid, fpos, ang, chains, commit_pos, init, seed, height, angle_bias,
        );
    }
}
