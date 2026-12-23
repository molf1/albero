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
    for (i, pos) in positions.iter_mut().enumerate() {
        if let Some(&cid) = skeleton.chain_of.get(i)
            && cid != usize::MAX
            && let Some(&p) = skeleton.commit_pos.get(i)
            && p.x.is_finite()
            && p.y.is_finite()
        {
            *pos = p;
            placed[i] = true;
        }
    }

    let full_chains = chains::decompose(&skeleton.dag);
    let mut chain_pos = vec![usize::MAX; n];
    for ch in &full_chains {
        for (k, &node) in ch.nodes.iter().enumerate() {
            if node < n {
                chain_pos[node] = k;
            }
        }
    }

    for ch in &full_chains {
        let skel_cid = ch.nodes.iter().find_map(|&node| {
            skeleton
                .chain_of
                .get(node)
                .copied()
                .filter(|&cid| cid != usize::MAX && cid < skeleton.chain_nodes.len())
        });
        let Some(cid) = skel_cid else {
            continue;
        };
        let skel_nodes = &skeleton.chain_nodes[cid];
        if skel_nodes.is_empty() {
            continue;
        }
        let path = skeleton
            .chain_paths
            .get(cid)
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
            if idx >= n {
                continue;
            }
            if placed[node] {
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
            let (nk, np, ns) = samples[next];
            let p = if pk == nk {
                pp
            } else if path.len() >= 2 {
                let t = ((idx as f32 - pk as f32) / (nk as f32 - pk as f32)).clamp(0.0, 1.0);
                sample_at_length(path, &lengths, total, ps + (ns - ps) * t)
            } else {
                let t = ((idx as f32 - pk as f32) / (nk as f32 - pk as f32)).clamp(0.0, 1.0);
                pp.lerp(np, t)
            };
            positions[node] = p;
            placed[node] = true;
        }
    }

    let chain_key = |ch: &chains::Chain| -> u64 {
        ch.nodes
            .first()
            .and_then(|&n| skeleton.dag.commits.get(n))
            .map(|c| c.key)
            .unwrap_or(0)
    };
    let mut order: Vec<usize> = (0..full_chains.len()).collect();
    order.sort_by_key(|&i| (full_chains[i].depth, chain_key(&full_chains[i]), i));
    let center_x = (bounds.0 + bounds.2) * 0.5;
    let width = (bounds.2 - bounds.0).max(1.0);
    let height = (bounds.3 - bounds.1).max(1.0);
    let crown_y = bounds.1 + height * 0.34;
    for &ci in &order {
        let ch = &full_chains[ci];
        let key = chain_key(ch);
        let has_skel = ch.nodes.iter().any(|&node| {
            skeleton
                .chain_of
                .get(node)
                .copied()
                .is_some_and(|cid| cid != usize::MAX)
        });
        if has_skel {
            continue;
        }
        let fork = ch.fork_commit.and_then(|fc| {
            positions
                .get(fc)
                .copied()
                .filter(|p| p.x.is_finite() && p.y.is_finite())
        });
        let root_chain = fork.is_none();
        let anchor = fork.unwrap_or_else(|| {
            let side = if hash_key(seed, key, 7000) > 0.5 {
                1.0
            } else {
                -1.0
            };
            GP::new(center_x + side * width * 0.08, 0.0)
        });
        let rel = anchor.x - center_x;
        let side = if rel.abs() > width * 0.04 {
            rel.signum()
        } else if hash_key(seed, key, 7100) > 0.5 {
            1.0
        } else {
            -1.0
        };
        let jitter = (hash_key(seed, key, 7200) - 0.5) * 0.5;
        let dir = GP::new(side * 0.62 + jitter * 0.4, -0.78).norm();
        let perp = dir.perp();
        let span = (height * (0.07 + 0.05 * hash_key(seed, key, 7300)))
            .max(24.0)
            .min(width * 0.25);
        let len = ch.nodes.len().max(1);
        for (k, &node) in ch.nodes.iter().enumerate() {
            if node >= n {
                continue;
            }
            let t = (k as f32 + 1.0) / (len as f32 + 1.0);
            let wobble = (t * std::f32::consts::TAU * (0.75 + hash_key(seed, key, 7400))).sin()
                * span
                * 0.14;
            let target = if root_chain {
                let up = GP::new(anchor.x + side * span * 0.18 * t, anchor.y - span * t);
                up + perp * wobble
            } else {
                anchor + dir * (span * t) + perp * wobble
            };
            let p = clamp_point(target, bounds);
            positions[node] = p;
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
