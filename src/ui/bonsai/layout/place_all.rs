use crate::git::FullHistory;

use super::super::geom::{GP, hash_key};
use super::Scene;

#[cfg(test)]
#[path = "../../../../tests/fixtures.rs"]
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
struct Crown {
    fork: GP,
    center: GP,
    dir: GP,
    perp: GP,
    half_u: f32,
    half_v: f32,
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
        let c = p;
        (GP::new(0.0, -1.0), p, c)
    } else {
        let c = GP::new((min_x + max_x) * 0.5, min_y + height * 0.3);
        (GP::new(0.0, -1.0), c, c)
    };
    let mut bbox: Option<(f32, f32, f32, f32)> = None;
    for pad in &skeleton.pads {
        if pad.branch != cid {
            continue;
        }
        let x0 = pad.center.x - pad.rx;
        let y0 = pad.center.y - pad.ry;
        let x1 = pad.center.x + pad.rx;
        let y1 = pad.center.y + pad.ry;
        bbox = Some(match bbox {
            Some((ax0, ay0, ax1, ay1)) => (ax0.min(x0), ay0.min(y0), ax1.max(x1), ay1.max(y1)),
            None => (x0, y0, x1, y1),
        });
    }
    let (center, bx0, by0, bx1, by1) = match bbox {
        Some((x0, y0, x1, y1)) => (GP::new((x0 + x1) * 0.5, (y0 + y1) * 0.5), x0, y0, x1, y1),
        None => {
            let c = if cid == 0 {
                GP::new((min_x + max_x) * 0.5, min_y + height * 0.34)
            } else {
                tip
            };
            let rx = if cid == 0 {
                width * 0.22
            } else {
                fallback_radius
            };
            let ry = if cid == 0 {
                height * 0.14
            } else {
                fallback_radius
            };
            (c, c.x - rx, c.y - ry, c.x + rx, c.y + ry)
        }
    };
    let perp = dir.perp();
    let mut half_u = 0.0f32;
    let mut half_v = 0.0f32;
    for (x, y) in [(bx0, by0), (bx0, by1), (bx1, by0), (bx1, by1)] {
        let d = GP::new(x, y) - center;
        half_u = half_u.max((d.x * dir.x + d.y * dir.y).abs());
        half_v = half_v.max((d.x * perp.x + d.y * perp.y).abs());
    }
    let min_radius = if cid == 0 {
        (width.min(height) * 0.05).max(4.0)
    } else {
        fallback_radius.max(4.0)
    };
    Crown {
        fork,
        center,
        dir,
        perp,
        half_u: half_u.max(min_radius),
        half_v: half_v.max(min_radius),
    }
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

    // Trunk (main) commits stay along the trunk wood.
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
        let mut samples: Vec<(usize, GP, f32)> = Vec::with_capacity(skel_nodes.len());
        for &node in skel_nodes {
            let k = chain_pos.get(node).copied().unwrap_or(usize::MAX);
            if k == usize::MAX || k >= ch.nodes.len() {
                continue;
            }
            let p = skeleton.commit_pos.get(node).copied().unwrap_or_default();
            let s = if path.len() >= 2 {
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
            } else if path.len() >= 2 {
                let t = ((idx as f32 - pk as f32) / (nk as f32 - pk as f32)).clamp(0.0, 1.0);
                sample_at_length(path, &lengths, total, ps + (ns - ps) * t)
            } else {
                let t = ((idx as f32 - pk as f32) / (nk as f32 - pk as f32)).clamp(0.0, 1.0);
                pp.lerp(samples[next].1, t)
            };
            positions[node] = p;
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
        let crown = crowns[target];
        let own_branch = skel_cid.is_some();
        let len = ch.nodes.len().max(1);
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
                let u = -0.85 + 1.7 * t;
                let lateral = (hash_key(seed, key, 8200) - 0.5) * 2.0;
                let width = (1.0 - u * u).max(0.0).sqrt();
                let v = lateral * width * 0.92;
                crown.center + crown.dir * (u * crown.half_u) + crown.perp * (v * crown.half_v)
            } else {
                let r = hash_key(seed, key, 8300).sqrt();
                let theta = hash_key(seed, key, 8301) * std::f32::consts::TAU;
                let u = r * theta.cos();
                let v = r * theta.sin();
                crown.center + crown.dir * (u * crown.half_u) + crown.perp * (v * crown.half_v)
            };
            positions[node] = clamp_point(p, bounds);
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
        let p = clamp_point(anchor + GP::new(side * 18.0, -18.0), bounds);
        positions[i] = p;
        placed[i] = true;
    }
    positions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{CompactCommit, FullHistory};
    use crate::ui::bonsai::layout::{Kind, build_bonsai, build_bonsai_with_keys};
    use crate::ui::tree_layout::TreeLayout;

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
