// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use crate::git::FullHistory;

use super::{Scene, WoodRibbon, WoodRole};
use crate::geom::{GP, hash_key};

#[cfg(test)]
#[path = "../../../tests/fixtures.rs"]
mod fixtures;
use super::chains;

fn path_lengths(path: &[GP]) -> (Vec<f32>, f32) {
    let mut lengths = Vec::with_capacity(path.len());
    let mut total = 0.0f32;
    for (i, &p) in path.iter().enumerate() {
        if i > 0 {
            total += p.dist(path[i - 1]);
        }
        lengths.push(total);
    }
    (lengths, total)
}

fn sample_at_length(path: &[GP], lengths: &[f32], total: f32, s: f32) -> GP {
    if path.is_empty() {
        return GP::default();
    }
    if path.len() == 1 || total <= 1e-5 {
        return path[0];
    }
    let target = s.clamp(0.0, total);
    let idx = lengths
        .partition_point(|&l| l < target)
        .clamp(1, path.len() - 1);
    let a = lengths[idx - 1];
    let b = lengths[idx];
    let t = if b > a { (target - a) / (b - a) } else { 0.0 };
    path[idx - 1].lerp(path[idx], t.clamp(0.0, 1.0))
}

fn nearest_length(path: &[GP], lengths: &[f32], p: GP) -> f32 {
    if path.is_empty() {
        return 0.0;
    }
    if path.len() == 1 {
        return 0.0;
    }
    let mut best = (f32::INFINITY, 0.0f32);
    for i in 1..path.len() {
        let a = path[i - 1];
        let b = path[i];
        let ab = b - a;
        let denom = ab.x * ab.x + ab.y * ab.y;
        let t = if denom > 1e-8 {
            (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / denom).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let q = a + ab * t;
        let d = p.dist(q);
        if d < best.0 {
            best = (d, lengths[i - 1] + (lengths[i] - lengths[i - 1]) * t);
        }
    }
    best.1
}

fn clamp_point(p: GP, bounds: (f32, f32, f32, f32)) -> GP {
    let (min_x, min_y, max_x, max_y) = bounds;
    if !min_x.is_finite() || !max_x.is_finite() || !min_y.is_finite() || !max_y.is_finite() {
        return p;
    }
    let mx = ((max_x - min_x) * 0.5).clamp(0.0, 2.0);
    let my = ((max_y - min_y) * 0.5).clamp(0.0, 2.0);
    let x = if max_x - min_x > 2.0 * mx {
        p.x.clamp(min_x + mx, max_x - mx)
    } else {
        (min_x + max_x) * 0.5
    };
    let y = if max_y - min_y > 2.0 * my {
        p.y.clamp(min_y + my, max_y - my)
    } else {
        (min_y + max_y) * 0.5
    };
    GP::new(x, y)
}

#[derive(Clone, Copy)]
struct PadEllipse {
    center: GP,
    rx: f32,
    ry: f32,
}

#[derive(Clone)]
struct Crown {
    fork: GP,
    center: GP,
    dir: GP,
    pads: Vec<PadEllipse>,
}

fn trunk_center_x(ribbon: &WoodRibbon, t: f32) -> f32 {
    let pts = &ribbon.pts;
    if pts.len() < 3 {
        return pts.first().map(|p| p.x).unwrap_or(0.0);
    }
    let span = (pts.len() - 2) as f32;
    let idx = (1.0 + t.clamp(0.0, 1.0) * span).clamp(1.0, pts.len() as f32 - 1.0);
    let i0 = (idx.floor() as usize).min(pts.len() - 2);
    let u = (idx - i0 as f32).clamp(0.0, 1.0);
    pts[i0].x + (pts[i0 + 1].x - pts[i0].x) * u
}

fn trunk_half_width(ribbon: &WoodRibbon, t: f32) -> f32 {
    let len = ribbon.pts.len().max(2);
    let index = 1.0 + t.clamp(0.0, 1.0) * (len - 2) as f32;
    let tr = (index / (len - 1) as f32).clamp(0.0, 1.0);
    let world_w = ribbon.w1 + (ribbon.w0 - ribbon.w1) * (1.0 - tr).max(0.0).powf(ribbon.taper);
    (world_w * 0.5 * 0.88).max(0.5)
}

fn trunk_point(ribbon: &WoodRibbon, t0: f32, frac: f32, height: f32) -> GP {
    let mut t = t0.clamp(0.0, 1.0);
    for _ in 0..5 {
        let eps = 1e-3f32;
        let xa = trunk_center_x(ribbon, t - eps);
        let xb = trunk_center_x(ribbon, t + eps);
        let dxdt = (xb - xa) / (2.0 * eps);
        let normal = GP::new(dxdt, -height).norm().perp();
        let half = trunk_half_width(ribbon, t);
        let lat = frac.clamp(-1.0, 1.0) * half;
        t = (t0 - normal.y * lat / height.max(1.0)).clamp(0.0, 1.0);
    }
    let x = trunk_center_x(ribbon, t);
    let eps = 1e-3f32;
    let dxdt = (trunk_center_x(ribbon, t + eps) - trunk_center_x(ribbon, t - eps)) / (2.0 * eps);
    let normal = GP::new(dxdt, -height).norm().perp();
    let half = trunk_half_width(ribbon, t);
    let lat = frac.clamp(-1.0, 1.0) * half;
    let mut p = GP::new(x, -height * t) + normal * lat;
    p.y = -height * t0.clamp(0.0, 1.0);
    p
}

fn crown_for(skeleton: &Scene, cid: usize, fallback_radius: f32) -> Crown {
    let (min_x, min_y, max_x, max_y) = skeleton.bounds;
    let height = (max_y - min_y).max(1.0);
    let width = (max_x - min_x).max(1.0);
    let path = skeleton
        .chain_paths
        .get(cid)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let (dir, tip, fork) = if path.len() >= 2 {
        let a = path[0];
        let b = path[path.len() - 1];
        let d = b - a;
        (
            if d.len() > 1e-3 {
                d.norm()
            } else {
                GP::new(0.0, -1.0)
            },
            b,
            a,
        )
    } else if let Some(nodes) = skeleton.chain_nodes.get(cid)
        && let Some(&last) = nodes.last()
        && let Some(&p) = skeleton.commit_pos.get(last)
    {
        (GP::new(0.0, -1.0), p, p)
    } else {
        let c = GP::new((min_x + max_x) * 0.5, min_y + height * 0.3);
        (GP::new(0.0, -1.0), c, c)
    };
    let mut pads: Vec<PadEllipse> = Vec::new();
    for pad in &skeleton.pads {
        if pad.branch == cid && pad.rx > 0.0 && pad.ry > 0.0 {
            pads.push(PadEllipse {
                center: pad.center,
                rx: pad.rx,
                ry: pad.ry,
            });
        }
    }
    if pads.is_empty() {
        let (c, rx, ry) = if cid == 0 {
            let rx = width * 0.22;
            let ry = height * 0.14;
            (
                GP::new((min_x + max_x) * 0.5, min_y + height * 0.34),
                rx,
                ry,
            )
        } else {
            (tip, fallback_radius, fallback_radius)
        };
        let max_y = -ry - 1.0;
        let center = GP::new(c.x, c.y.min(max_y));
        pads.push(PadEllipse { center, rx, ry });
    }
    let center = {
        let mut sx = 0.0f32;
        let mut sy = 0.0f32;
        let mut area = 0.0f32;
        for pad in &pads {
            let a = pad.rx * pad.ry;
            sx += pad.center.x * a;
            sy += pad.center.y * a;
            area += a;
        }
        if area > 1e-5 {
            GP::new(sx / area, sy / area)
        } else {
            pads[0].center
        }
    };
    Crown {
        fork,
        center,
        dir,
        pads,
    }
}

fn keep_in_pad_above_ground(p: GP, pad: PadEllipse) -> GP {
    if p.y <= -0.5 {
        return p;
    }
    let y = -0.5f32.min(pad.center.y + pad.ry);
    let dy = ((y - pad.center.y) / pad.ry.max(1.0)).clamp(-0.99, 0.99);
    let span = pad.rx * (1.0 - dy * dy).max(0.0).sqrt() * 0.95;
    let x = (p.x - pad.center.x).clamp(-span, span) + pad.center.x;
    GP::new(x, y)
}

fn pick_pad_by_area(pads: &[PadEllipse], total_area: f32, pick: f32) -> &PadEllipse {
    let mut remaining = pick.clamp(0.0, total_area * 0.999_999);
    for (idx, pad) in pads.iter().enumerate() {
        if idx + 1 == pads.len() {
            return pad;
        }
        let area = pad.rx * pad.ry;
        if remaining <= area {
            return pad;
        }
        remaining -= area;
    }
    pads.last().unwrap()
}

fn point_in_pad_uniform(pad: PadEllipse, seed: u64, key: u64) -> GP {
    let r = hash_key(seed, key, 8401).sqrt();
    let theta = hash_key(seed, key, 8402) * std::f32::consts::TAU;
    let p = pad.center + GP::new(pad.rx * r * theta.cos(), pad.ry * r * theta.sin());
    keep_in_pad_above_ground(p, pad)
}

fn point_in_pad_axial(
    pads: &[PadEllipse],
    total_area: f32,
    dir: GP,
    t: f32,
    seed: u64,
    key: u64,
) -> GP {
    let perp = dir.perp();
    let mut min_u = f32::INFINITY;
    let mut max_u = f32::NEG_INFINITY;
    for pad in pads {
        let cu = pad.center.x * dir.x + pad.center.y * dir.y;
        let ru = ((pad.rx * dir.x).powi(2) + (pad.ry * dir.y).powi(2)).sqrt();
        min_u = min_u.min(cu - ru);
        max_u = max_u.max(cu + ru);
    }
    if !min_u.is_finite() || !max_u.is_finite() || max_u - min_u < 1e-4 {
        return point_in_pad_uniform(pads[0], seed, key);
    }
    let target_u = min_u + (max_u - min_u) * t.clamp(0.0, 1.0);
    let mut pick = hash_key(seed, key, 8403) * total_area;
    let mut chosen = pads[0];
    let mut found = false;
    for pad in pads {
        let cu = pad.center.x * dir.x + pad.center.y * dir.y;
        let ru = ((pad.rx * dir.x).powi(2) + (pad.ry * dir.y).powi(2)).sqrt();
        if target_u >= cu - ru && target_u <= cu + ru {
            let area = pad.rx * pad.ry;
            if pick <= area {
                chosen = *pad;
                found = true;
                break;
            }
            pick -= area;
        }
    }
    if !found {
        let mut best = (f32::INFINITY, pads[0]);
        for pad in pads {
            let cu = pad.center.x * dir.x + pad.center.y * dir.y;
            let ru = ((pad.rx * dir.x).powi(2) + (pad.ry * dir.y).powi(2)).sqrt();
            let dist = if target_u < cu - ru {
                cu - ru - target_u
            } else if target_u > cu + ru {
                target_u - (cu + ru)
            } else {
                0.0
            };
            if dist < best.0 {
                best = (dist, *pad);
            }
        }
        chosen = best.1;
    }
    let cu = chosen.center.x * dir.x + chosen.center.y * dir.y;
    let ru = ((chosen.rx * dir.x).powi(2) + (chosen.ry * dir.y).powi(2)).sqrt();
    let target_u = target_u.clamp(cu - ru * 0.96, cu + ru * 0.96);
    let dx = dir * (target_u - cu);
    let rx = chosen.rx.max(1.0);
    let ry = chosen.ry.max(1.0);
    let a = (perp.x * perp.x) / (rx * rx) + (perp.y * perp.y) / (ry * ry);
    let b = 2.0 * (dx.x * perp.x / (rx * rx) + dx.y * perp.y / (ry * ry));
    let c = (dx.x * dx.x) / (rx * rx) + (dx.y * dx.y) / (ry * ry) - 1.0;
    let disc = (b * b - 4.0 * a * c).max(0.0);
    let root = disc.sqrt();
    let denom = 2.0 * a.max(1e-6);
    let w_lo = (-b - root) / denom;
    let w_hi = (-b + root) / denom;
    let mid = (w_lo + w_hi) * 0.5;
    let half = (w_hi - w_lo) * 0.5 * 0.92;
    let lateral = mid + (hash_key(seed, key, 8200) * 2.0 - 1.0) * half;
    keep_in_pad_above_ground(chosen.center + dx + perp * lateral, chosen)
}

fn nearest_branch(anchor: GP, crowns: &[Crown]) -> usize {
    if crowns.len() <= 1 {
        return 0;
    }
    let mut best = (f32::INFINITY, 0usize);
    for (cid, crown) in crowns.iter().enumerate().skip(1) {
        let d = anchor.dist(crown.fork);
        if d < best.0 {
            best = (d, cid);
        }
    }
    best.1
}

pub(crate) fn place_all(history: &FullHistory, skeleton: &Scene, seed: u64) -> Vec<GP> {
    let n = history.commits.len();
    if n == 0 {
        return Vec::new();
    }
    let dag_n = skeleton.dag.commits.len();
    let mut positions = vec![GP::default(); n];
    let mut placed = vec![false; n];
    if dag_n < n {
        return positions;
    }
    let bounds = skeleton.bounds;
    let (min_x, min_y, max_x, max_y) = bounds;
    let center_x = (min_x + max_x) * 0.5;
    let width = (max_x - min_x).max(1.0);
    let height = (max_y - min_y).max(1.0);
    let crown_y = min_y + height * 0.34;

    for (i, pos) in positions.iter_mut().enumerate() {
        if skeleton.chain_of.get(i).copied() == Some(0)
            && let Some(&p) = skeleton.commit_pos.get(i)
            && p.x.is_finite()
            && p.y.is_finite()
        {
            *pos = p;
            placed[i] = true;
        }
    }

    let full_chains = chains::decompose(&skeleton.dag);
    let chain_key = |ch: &chains::Chain| -> u64 {
        ch.nodes
            .first()
            .and_then(|&n| skeleton.dag.commits.get(n))
            .map(|c| c.key)
            .unwrap_or(0)
    };
    let branch_count = skeleton.chain_nodes.len().max(1);
    let fallback_radius = (height * 0.045).max(8.0);
    let crowns: Vec<Crown> = (0..branch_count)
        .map(|cid| crown_for(skeleton, cid, fallback_radius))
        .collect();

    let mut chain_pos = vec![usize::MAX; n];
    for ch in &full_chains {
        for (k, &node) in ch.nodes.iter().enumerate() {
            if node < n {
                chain_pos[node] = k;
            }
        }
    }

    // Trunk (main) commits stay inside the trunk wood, older lower / newer upper.
    let trunk_ribbon = skeleton
        .ribbons
        .iter()
        .find(|ribbon| ribbon.role == WoodRole::Trunk);
    let trunk_height = trunk_ribbon
        .and_then(|ribbon| ribbon.pts.last())
        .map(|p| -p.y)
        .unwrap_or(0.0);
    for ch in &full_chains {
        let skel_cid = ch.nodes.iter().find_map(|&node| {
            skeleton
                .chain_of
                .get(node)
                .copied()
                .filter(|&cid| cid != usize::MAX && cid < skeleton.chain_nodes.len())
        });
        if skel_cid != Some(0) {
            continue;
        }
        let skel_nodes = &skeleton.chain_nodes[0];
        if skel_nodes.is_empty() {
            continue;
        }
        let path = skeleton
            .chain_paths
            .first()
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let (lengths, total) = path_lengths(path);
        let use_beam = trunk_ribbon.is_some() && trunk_height > 1.0;
        let mut samples: Vec<(usize, GP, f32)> = Vec::with_capacity(skel_nodes.len());
        for &node in skel_nodes {
            let k = chain_pos.get(node).copied().unwrap_or(usize::MAX);
            if k == usize::MAX || k >= ch.nodes.len() {
                continue;
            }
            let p = skeleton.commit_pos.get(node).copied().unwrap_or_default();
            let s = if use_beam {
                (-p.y / trunk_height).clamp(0.0, 1.0)
            } else if path.len() >= 2 {
                nearest_length(path, &lengths, p)
            } else {
                k as f32
            };
            samples.push((k, p, s));
        }
        if samples.is_empty() {
            continue;
        }
        for (idx, &node) in ch.nodes.iter().enumerate() {
            if idx >= n || placed[node] {
                continue;
            }
            let mut prev = 0usize;
            let mut next = 0usize;
            for (si, &(k, _, _)) in samples.iter().enumerate() {
                if k <= idx {
                    prev = si;
                }
                if k >= idx {
                    next = si;
                    break;
                }
            }
            let (pk, pp, ps) = samples[prev];
            let (nk, _np, ns) = samples[next];
            let p = if pk == nk {
                pp
            } else {
                let t = ((idx as f32 - pk as f32) / (nk as f32 - pk as f32)).clamp(0.0, 1.0);
                if use_beam {
                    let ribbon = trunk_ribbon.unwrap();
                    let t0 = ps + (ns - ps) * t;
                    let frac = ((idx as f32 + 0.5) * 0.618_034).fract() * 2.0 - 1.0;
                    trunk_point(ribbon, t0, frac, trunk_height)
                } else if path.len() >= 2 {
                    sample_at_length(path, &lengths, total, ps + (ns - ps) * t)
                } else {
                    pp.lerp(samples[next].1, t)
                }
            };
            positions[node] = clamp_point(p, bounds);
            placed[node] = true;
        }
    }

    // Assign every non-trunk chain to a skeleton branch crown.
    let mut branch_fork: Vec<Option<usize>> = vec![None; branch_count];
    for ch in &full_chains {
        if let Some(cid) = ch.nodes.iter().find_map(|&node| {
            skeleton
                .chain_of
                .get(node)
                .copied()
                .filter(|&cid| cid != usize::MAX && cid > 0 && cid < skeleton.chain_nodes.len())
        }) {
            branch_fork[cid] = ch.fork_commit;
        }
    }
    let mut order: Vec<usize> = (0..full_chains.len()).collect();
    order.sort_by_key(|&i| (full_chains[i].depth, chain_key(&full_chains[i]), i));
    let mut chain_branch: Vec<Option<usize>> = vec![None; full_chains.len()];
    for &ci in &order {
        let ch = &full_chains[ci];
        let skel_cid = ch.nodes.iter().find_map(|&node| {
            skeleton
                .chain_of
                .get(node)
                .copied()
                .filter(|&cid| cid != usize::MAX && cid < skeleton.chain_nodes.len())
        });
        if skel_cid == Some(0) {
            chain_branch[ci] = None;
            continue;
        }
        let target = if let Some(cid) = skel_cid {
            cid
        } else if let Some(parent_branch) = ch
            .parent
            .and_then(|p| chain_branch.get(p).copied().flatten())
        {
            parent_branch
        } else {
            let anchor = ch
                .fork_commit
                .and_then(|fc| {
                    positions
                        .get(fc)
                        .copied()
                        .filter(|p| p.x.is_finite() && p.y.is_finite())
                })
                .unwrap_or_else(|| {
                    let side = if hash_key(seed, chain_key(ch), 7000) > 0.5 {
                        1.0
                    } else {
                        -1.0
                    };
                    GP::new(center_x + side * width * 0.08, 0.0)
                });
            let fork_commit = ch.fork_commit;
            let candidates: Vec<usize> = (1..branch_count)
                .filter(|&cid| {
                    fork_commit.is_none_or(|fc| branch_fork[cid].is_some_and(|g| g >= fc))
                })
                .collect();
            if candidates.is_empty() {
                nearest_branch(anchor, &crowns)
            } else {
                let mut best = (f32::INFINITY, candidates[0]);
                for cid in candidates {
                    let d = anchor.dist(crowns[cid].center);
                    if d < best.0 {
                        best = (d, cid);
                    }
                }
                best.1
            }
        };
        chain_branch[ci] = Some(target);
        let crown = crowns[target].clone();
        let own_branch = skel_cid.is_some();
        let len = ch.nodes.len().max(1);
        let total_area: f32 = crown.pads.iter().map(|p| p.rx * p.ry).sum();
        let ground_bounds = (min_x, min_y, max_x, max_y.min(-0.5));
        for (k, &node) in ch.nodes.iter().enumerate() {
            if node >= n {
                continue;
            }
            let key = skeleton.dag.commits.get(node).map(|c| c.key).unwrap_or(0);
            let p = if own_branch {
                let t = if len <= 1 {
                    0.5
                } else {
                    k as f32 / (len - 1) as f32
                };
                point_in_pad_axial(&crown.pads, total_area, crown.dir, t, seed, key)
            } else {
                let pad = pick_pad_by_area(
                    &crown.pads,
                    total_area,
                    hash_key(seed, key, 8400) * total_area,
                );
                point_in_pad_uniform(*pad, seed, key)
            };
            positions[node] = clamp_point(p, ground_bounds);
            placed[node] = true;
        }
    }
    for i in 0..n {
        if placed[i] && positions[i].x.is_finite() && positions[i].y.is_finite() {
            continue;
        }
        let anchor = skeleton
            .dag
            .commits
            .get(i)
            .and_then(|c| c.parents.first().copied())
            .and_then(|p| {
                positions
                    .get(p)
                    .copied()
                    .filter(|q| q.x.is_finite() && q.y.is_finite())
            })
            .unwrap_or(GP::new(center_x, crown_y));
        let side = if hash_key(
            seed,
            skeleton.dag.commits.get(i).map(|c| c.key).unwrap_or(0),
            7500,
        ) > 0.5
        {
            1.0
        } else {
            -1.0
        };
        let p = clamp_point(
            anchor + GP::new(side * 18.0, -18.0),
            (min_x, min_y, max_x, max_y.min(-0.5)),
        );
        positions[i] = p;
        placed[i] = true;
    }
    positions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{CompactCommit, FullHistory};
    use crate::layout::{Kind, build_bonsai, build_bonsai_with_keys};
    use crate::tree_layout::TreeLayout;

    use super::chains;
    use super::fixtures;

    fn oid(n: usize) -> gix::ObjectId {
        gix::ObjectId::from_hex(format!("{:040x}", n + 1).as_bytes()).unwrap()
    }

    fn make_history_with_ids(
        parents: &[Vec<usize>],
        tips: &[usize],
        ids: &[gix::ObjectId],
        head: usize,
    ) -> (FullHistory, String, Vec<(String, String)>) {
        let n = parents.len();
        let mut flat = Vec::new();
        let mut commits = Vec::with_capacity(n);
        for (i, ps) in parents.iter().enumerate() {
            let first_parent = flat.len() as u32;
            flat.extend(ps.iter().map(|&p| p as u32));
            commits.push(CompactCommit {
                id: ids[i],
                time: (n - i) as i64,
                author: 0,
                first_parent,
                parent_count: ps.len() as u16,
            });
        }
        let history = FullHistory {
            commits,
            parents: flat,
            authors: vec!["A <a@e>".to_owned()],
            refs: Vec::new(),
        };
        let head_id = ids[head].to_string();
        let mut branches = Vec::new();
        for (i, &tip) in tips.iter().enumerate() {
            let name = if i == 0 {
                "main".to_owned()
            } else {
                format!("branch-{i}")
            };
            branches.push((name, ids[tip].to_string()));
        }
        (history, head_id, branches)
    }

    fn make_history(
        parents: &[Vec<usize>],
        tips: &[usize],
    ) -> (FullHistory, String, Vec<(String, String)>) {
        let ids: Vec<gix::ObjectId> = (0..parents.len()).map(oid).collect();
        make_history_with_ids(parents, tips, &ids, 0)
    }

    fn layout_for(
        parents: &[Vec<usize>],
        tips: &[usize],
        ids: &[gix::ObjectId],
        head: usize,
    ) -> TreeLayout {
        let (history, head_id, branches) = make_history_with_ids(parents, tips, ids, head);
        TreeLayout::build_from_history(&history, &head_id, &branches)
    }

    fn base_layout(n: usize) -> (Vec<Vec<usize>>, Vec<usize>, Vec<gix::ObjectId>, TreeLayout) {
        let (parents, tips) = fixtures::synth_dag(n, 24, 42);
        let ids: Vec<gix::ObjectId> = (0..n).map(oid).collect();
        let layout = layout_for(&parents, &tips, &ids, 0);
        (parents, tips, ids, layout)
    }

    fn add_commit(
        parents: &[Vec<usize>],
        tips: &[usize],
        ids: &[gix::ObjectId],
        mode: usize,
    ) -> (Vec<Vec<usize>>, Vec<usize>, Vec<gix::ObjectId>, usize) {
        let n = parents.len();
        let new_id = oid(n + 1000);
        let mut new_parents = Vec::with_capacity(n + 1);
        let mut new_ids = Vec::with_capacity(n + 1);
        let mut new_tips: Vec<usize> = tips.iter().map(|&t| t + 1).collect();
        let head = usize::from(mode != 0);
        let shifted: Vec<Vec<usize>> = parents
            .iter()
            .map(|ps| ps.iter().map(|&p| p + 1).collect())
            .collect();
        match mode {
            0 => {
                new_parents.push(vec![1]);
                new_parents.extend(shifted);
                new_ids.push(new_id);
                new_ids.extend_from_slice(ids);
                new_tips[0] = 0;
            }
            1 => {
                let old_tip = tips.get(1).copied().unwrap_or(0);
                new_parents.push(vec![old_tip + 1]);
                new_parents.extend(shifted);
                new_ids.push(new_id);
                new_ids.extend_from_slice(ids);
                if new_tips.len() > 1 {
                    new_tips[1] = 0;
                } else {
                    new_tips.push(0);
                }
            }
            _ => {
                new_parents.push(vec![1]);
                new_parents.extend(shifted);
                new_ids.push(new_id);
                new_ids.extend_from_slice(ids);
                new_tips.push(0);
            }
        }
        (new_parents, new_tips, new_ids, head)
    }

    fn stability(n: usize, mode: usize) -> (f64, f64, f64) {
        let (parents, tips, ids, base) = base_layout(n);
        let base_height = base.bounds.height();
        let (np, nt, nids, head) = add_commit(&parents, &tips, &ids, mode);
        let next = layout_for(&np, &nt, &nids, head);
        let next_height = next.bounds.height();
        let mut within = 0usize;
        let mut within_y = 0usize;
        let mut max_shift = 0.0f64;
        for i in 0..n {
            let a = base.nodes[i].position;
            let b = next.nodes[i + 1].position;
            let dx = (a.x - b.x) as f64 / base_height.max(1.0) as f64;
            let dy = (a.y - b.y) as f64 / base_height.max(1.0) as f64;
            let d = (dx * dx + dy * dy).sqrt();
            let dyf = ((a.y as f64 / base_height.max(1.0) as f64)
                - (b.y as f64 / next_height.max(1.0) as f64))
                .abs();
            max_shift = max_shift.max(d);
            if d <= 0.02 {
                within += 1;
            }
            if dyf <= 0.02 {
                within_y += 1;
            }
        }
        (
            within as f64 / n as f64,
            within_y as f64 / n as f64,
            max_shift,
        )
    }

    fn sparse_fraction(positions: &[GP], threshold: f32) -> f64 {
        use std::collections::HashMap;
        let cell = threshold;
        let mut buckets: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, p) in positions.iter().enumerate() {
            let key = ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32);
            buckets.entry(key).or_default().push(i);
        }
        let mut sparse = 0usize;
        for (i, p) in positions.iter().enumerate() {
            let cx = (p.x / cell).floor() as i32;
            let cy = (p.y / cell).floor() as i32;
            let mut near = false;
            'search: for dx in -1..=1 {
                for dy in -1..=1 {
                    if let Some(v) = buckets.get(&(cx + dx, cy + dy)) {
                        for &j in v {
                            if j != i && p.dist(positions[j]) <= threshold {
                                near = true;
                                break 'search;
                            }
                        }
                    }
                }
            }
            if !near {
                sparse += 1;
            }
        }
        sparse as f64 / positions.len().max(1) as f64
    }

    #[test]
    fn nearest_neighbor_spacing_does_not_regress() {
        for (n, before) in [(300usize, 1.0f64), (20_000usize, 0.0544f64)] {
            let (parents, tips) = fixtures::synth_dag(n, 24, 42);
            let ids: Vec<gix::ObjectId> = (0..n).map(oid).collect();
            let layout = layout_for(&parents, &tips, &ids, 0);
            let pos: Vec<GP> = layout
                .nodes
                .iter()
                .map(|p| GP::new(p.position.x, p.position.y))
                .collect();
            let frac = sparse_fraction(&pos, 0.5);
            eprintln!("NEAREST N={n} sparse={frac:.4} before={before:.4}");
            assert!(
                frac >= before - 1e-6,
                "nearest-neighbor isolation regressed for N={n}: {before:.4} -> {frac:.4}"
            );
        }
    }

    #[test]
    fn branch_commits_stay_inside_crown_and_above_ground() {
        let n = 20_000;
        let (parents, tips) = fixtures::synth_dag(n, 24, 42);
        let ids: Vec<gix::ObjectId> = (0..n).map(oid).collect();
        let layout = layout_for(&parents, &tips, &ids, 0);
        let scene = layout.bonsai.as_ref().unwrap();
        let full_chains = chains::decompose(&scene.dag);
        let trunk: std::collections::HashSet<usize> = full_chains
            .iter()
            .find(|ch| {
                ch.nodes
                    .iter()
                    .any(|&node| scene.chain_of.get(node).copied() == Some(0))
            })
            .map(|ch| ch.nodes.iter().copied().collect())
            .unwrap_or_default();
        let mut branch_commits = 0usize;
        for (i, node) in layout.nodes.iter().enumerate() {
            assert!(
                node.position.y <= 0.0,
                "commit {i} is below ground: y={}",
                node.position.y
            );
            if trunk.contains(&i) {
                continue;
            }
            branch_commits += 1;
            let inside = scene.pads.iter().any(|pad| {
                let dx = (node.position.x - pad.center.x) / pad.rx.max(1.0);
                let dy = (node.position.y - pad.center.y) / pad.ry.max(1.0);
                dx * dx + dy * dy <= 1.001
            });
            assert!(
                inside,
                "branch commit {i} at ({}, {}) is outside all branch crowns",
                node.position.x, node.position.y
            );
        }
        assert!(branch_commits > 0);
    }

    #[test]
    fn place_all_is_deterministic_and_inside_bounds() {
        let (parents, tips) = fixtures::synth_dag(300, 24, 42);
        let (history, _head, branches) = make_history(&parents, &tips);
        let kinds: Vec<Kind> = parents
            .iter()
            .map(|ps| match ps.len() {
                0 => Kind::Root,
                1 => Kind::Normal,
                _ => Kind::Merge,
            })
            .collect();
        let names: Vec<String> = branches.iter().map(|(name, _)| name.clone()).collect();
        let scene = build_bonsai(42, 0, &parents, &kinds, names, tips);
        let a = place_all(&history, &scene, 42);
        let b = place_all(&history, &scene, 42);
        assert_eq!(a.len(), parents.len());
        assert_eq!(a, b);
        let (min_x, min_y, max_x, max_y) = scene.bounds;
        for p in &a {
            assert!(p.x.is_finite() && p.y.is_finite());
            assert!(p.x >= min_x - 0.01 && p.x <= max_x + 0.01);
            assert!(p.y >= min_y - 0.01 && p.y <= max_y + 0.01);
        }
    }

    #[test]
    fn place_all_handles_octopus_multiple_roots_and_shallow_roots() {
        let parents = vec![vec![1, 2, 3], vec![4], vec![4], vec![4], vec![5], vec![]];
        let tips = vec![0, 1, 2, 3];
        let (history, _head, branches) = make_history(&parents, &tips);
        let kinds: Vec<Kind> = parents
            .iter()
            .map(|ps| match ps.len() {
                0 => Kind::Root,
                1 => Kind::Normal,
                _ => Kind::Merge,
            })
            .collect();
        let names: Vec<String> = branches.iter().map(|(name, _)| name.clone()).collect();
        let scene = build_bonsai(7, 0, &parents, &kinds, names, tips);
        let pos = place_all(&history, &scene, 7);
        assert_eq!(pos.len(), parents.len());
        let (min_x, min_y, max_x, max_y) = scene.bounds;
        assert!(pos.iter().all(|p| {
            p.x.is_finite()
                && p.y.is_finite()
                && p.x >= min_x - 0.01
                && p.x <= max_x + 0.01
                && p.y >= min_y - 0.01
                && p.y <= max_y + 0.01
        }));

        let roots_parents = vec![vec![1], vec![], vec![3], vec![]];
        let roots_tips = vec![0, 2];
        let (history, _head, branches) = make_history(&roots_parents, &roots_tips);
        let kinds: Vec<Kind> = roots_parents
            .iter()
            .map(|ps| match ps.len() {
                0 => Kind::Root,
                1 => Kind::Normal,
                _ => Kind::Merge,
            })
            .collect();
        let names: Vec<String> = branches.iter().map(|(name, _)| name.clone()).collect();
        let scene = build_bonsai(9, 0, &roots_parents, &kinds, names, roots_tips);
        let pos = place_all(&history, &scene, 9);
        assert_eq!(pos.len(), roots_parents.len());
        assert!(pos.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
    }

    #[test]
    fn place_all_handles_200k() {
        let n = 200_000;
        let (parents, tips) = fixtures::synth_dag(n, 24, 42);
        let ids: Vec<gix::ObjectId> = (0..n).map(oid).collect();
        let (history, _head, branches) = make_history_with_ids(&parents, &tips, &ids, 0);
        let kinds: Vec<Kind> = parents
            .iter()
            .map(|ps| match ps.len() {
                0 => Kind::Root,
                1 => Kind::Normal,
                _ => Kind::Merge,
            })
            .collect();
        let names: Vec<String> = branches.iter().map(|(name, _)| name.clone()).collect();
        let keys: Vec<u64> = (0..n as u64).collect();
        let scene = build_bonsai_with_keys(42, 0, &parents, &kinds, names, tips, &keys);
        let start = std::time::Instant::now();
        let pos = place_all(&history, &scene, 42);
        let elapsed = start.elapsed();
        eprintln!("PLACE_ALL_200K elapsed={:?}", elapsed);
        assert_eq!(pos.len(), n);
        assert!(pos.iter().all(|p| p.x.is_finite() && p.y.is_finite()));
        if !cfg!(debug_assertions) {
            assert!(
                elapsed < std::time::Duration::from_secs(1),
                "place_all 200k took {elapsed:?}"
            );
        }
    }

    #[test]
    fn growth_stability_adding_commit() {
        let mut failed = false;
        for n in [30usize, 300, 20_000] {
            for (mode, name) in [(0, "main"), (1, "old branch"), (2, "new branch")] {
                let (pct, pct_y, max_shift) = stability(n, mode);
                eprintln!(
                    "STABILITY N={n} mode={name}: within2%={:.4} within2%_y={:.4} max_shift={:.4}",
                    pct, pct_y, max_shift
                );
                if pct < 0.95 {
                    failed = true;
                }
            }
        }
        assert!(!failed, "growth stability below 95% within 2%");
    }
}
