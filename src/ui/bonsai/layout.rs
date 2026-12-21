#![allow(dead_code)]
use std::collections::BTreeMap;

use super::geom::{GP, Rng, cubic_path, gnarl_path, hash_u};
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Root,
    Normal,
    Merge,
}

#[derive(Clone)]
pub struct DagCommit {
    pub parents: Vec<usize>,
    pub branch: usize,
    pub is_head: bool,
    pub kind: Kind,
}
#[derive(Clone)]
pub struct BranchInfo {
    pub tip: usize,
}
#[derive(Clone)]
pub struct Dag {
    pub commits: Vec<DagCommit>,
    pub head: usize,
    pub seed: u64,
    pub branches: Vec<BranchInfo>,
    pub branch_names: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WoodRole {
    Trunk,
    Limb,
    Bough,
    Twig,
}

#[derive(Clone, PartialEq)]
pub struct BranchLabel {
    pub name: String,
    pub pos: GP,
    pub side: f32,
    pub commit: usize,
}

#[derive(Clone, PartialEq)]
pub struct Pad {
    pub center: GP,
    pub rx: f32,
    pub ry: f32,
    pub level: u8,
    pub weight: f32,
    pub branch: usize,
}

#[derive(Clone, PartialEq)]
pub struct WoodRibbon {
    pub pts: Vec<GP>,
    pub w0: f32,
    pub w1: f32,
    pub taper: f32,
    pub shade: f32,
    pub role: WoodRole,
    pub level: u8,
    pub lod_min: f32,
    pub min: GP,
    pub max: GP,
}

#[derive(Clone)]
pub struct GrassBlade {
    pub base: GP,
    pub height: f32,
    pub lean: f32,
    pub phase: f32,
    pub tone: f32,
}
#[derive(Clone)]
pub struct Pebble {
    pub pos: GP,
    pub rx: f32,
    pub ry: f32,
    pub seed: u64,
    pub tone: f32,
}
#[derive(Clone)]
pub struct Ground {
    pub base: GP,
    pub rx: f32,
    pub mound_ry: f32,
    pub grass: Vec<GrassBlade>,
    pub pebbles: Vec<Pebble>,
}

#[derive(Clone)]
pub struct Scene {
    pub seed: u64,
    pub merge_edges: Vec<(usize, usize)>,
    pub dag: Dag,
    pub commit_pos: Vec<GP>,
    pub key_commits: Vec<bool>,
    pub branch_labels: Vec<BranchLabel>,
    pub pads: Vec<Pad>,
    pub ribbons: Vec<WoodRibbon>,
    pub roots: Vec<WoodRibbon>,
    pub ground: Ground,
    pub bounds: (f32, f32, f32, f32),
    pub chain_of: Vec<usize>,
    pub chain_nodes: Vec<Vec<usize>>,
    pub chain_parent: Vec<Option<usize>>,
    pub chain_depth: Vec<usize>,
    pub chain_side: Vec<f32>,
    pub chain_girth: Vec<(f32, f32)>,
    pub chain_paths: Vec<Vec<GP>>,
}

pub const COMMIT_SEP: f32 = 30.0;
pub const MIN_SEP: f32 = 22.0;

#[derive(Clone)]
struct Chain {
    nodes: Vec<usize>,
    parent: Option<usize>,
    fork_commit: Option<usize>,
    fork_idx: usize,
    children: Vec<usize>,
    depth: usize,
    subtree: usize,
    side: f32,
    tip_dir: GP,
}

fn start_chain(
    start: usize,
    dag: &Dag,
    chain_of: &mut [usize],
    chains: &mut Vec<Chain>,
    stop_at: Option<&[bool]>,
) {
    let n = dag.commits.len();
    let cid = chains.len();
    let mut nodes = Vec::new();
    let mut cur = start;
    let mut fork_commit = None;
    loop {
        chain_of[cur] = cid;
        nodes.push(cur);
        let Some(&p) = dag.commits[cur].parents.first() else {
            break;
        };
        if p >= n {
            break;
        }
        let is_ref_stop = stop_at.is_some_and(|stops| stops[p] && p != start);
        if chain_of[p] == usize::MAX && !is_ref_stop {
            cur = p;
            continue;
        }
        fork_commit = Some(p);
        break;
    }
    nodes.reverse();
    chains.push(Chain {
        nodes,
        parent: None,
        fork_commit,
        fork_idx: 0,
        children: Vec::new(),
        depth: 0,
        subtree: 0,
        side: 0.0,
        tip_dir: GP::new(0.0, -1.0),
    });
}

fn decompose(dag: &Dag) -> Vec<Chain> {
    let n = dag.commits.len();
    let mut chain_of = vec![usize::MAX; n];
    let mut chains: Vec<Chain> = Vec::new();
    let mut ref_tips = vec![false; n];
    for branch in &dag.branches {
        if branch.tip < n {
            ref_tips[branch.tip] = true;
        }
    }
    let trunk = dag
        .branches
        .first()
        .map(|branch| branch.tip)
        .unwrap_or(dag.head)
        .min(n.saturating_sub(1));
    start_chain(trunk, dag, &mut chain_of, &mut chains, None);
    let mut heads: Vec<usize> = (0..n)
        .filter(|&i| ref_tips[i] && chain_of[i] == usize::MAX)
        .collect();
    heads.sort_unstable_by(|&a, &b| b.cmp(&a));
    for h in heads {
        if chain_of[h] == usize::MAX {
            start_chain(h, dag, &mut chain_of, &mut chains, Some(&ref_tips));
        }
    }
    for i in 0..n {
        if chain_of[i] == usize::MAX {
            start_chain(i, dag, &mut chain_of, &mut chains, Some(&ref_tips));
        }
    }
    let mut parents = vec![None; chains.len()];
    let mut forks = vec![None; chains.len()];
    for c in 0..chains.len() {
        let Some(fc) = chains[c].fork_commit else {
            continue;
        };
        let pc = chain_of[fc];
        if pc == usize::MAX || pc == c {
            continue;
        }
        if let Some(idx) = chains[pc].nodes.iter().position(|&x| x == fc) {
            chains[c].fork_idx = idx;
            parents[c] = Some(pc);
            forks[c] = Some(fc);
        }
    }
    for c in 0..chains.len() {
        chains[c].parent = parents[c];
        chains[c].fork_commit = forks[c];
    }
    let mut chains = reroot_chains(chains);
    for c in 0..chains.len() {
        let mut d = 0usize;
        let mut cur = c;
        while let Some(p) = chains[cur].parent {
            d += 1;
            cur = p;
            if d > 10_000 {
                break;
            }
        }
        chains[c].depth = d;
    }
    let mut memo = vec![0usize; chains.len()];
    for c in 0..chains.len() {
        subtree_size(c, &chains, &mut memo);
    }
    for c in 0..chains.len() {
        chains[c].subtree = memo[c];
    }
    chains
}

fn reroot_chains(chains: Vec<Chain>) -> Vec<Chain> {
    let n = chains.len();
    if n <= 1 {
        return chains;
    }
    let longest = chains
        .iter()
        .enumerate()
        .max_by_key(|(_, chain)| chain.nodes.len())
        .map(|(i, _)| i)
        .unwrap_or(0);
    let root = if chains[longest].nodes.len() > chains[0].nodes.len() * 2
        && chains[longest].nodes.len() >= 5
    {
        longest
    } else {
        0
    };
    if root == 0 {
        let mut chains = chains;
        for chain in &mut chains {
            chain.children.clear();
        }
        for c in 0..n {
            if let Some(parent) = chains[c].parent {
                chains[parent].children.push(c);
            }
        }
        return chains;
    }
    let mut adj: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for c in 0..n {
        if let Some(parent) = chains[c].parent {
            let fork_idx = chains[c].fork_idx.min(chains[parent].nodes.len() - 1);
            adj[parent].push((c, fork_idx));
            adj[c].push((parent, 0));
        }
    }
    let mut old_parent = vec![None; n];
    old_parent[root] = Some(usize::MAX);
    let mut order = vec![root];
    let mut qi = 0usize;
    while qi < order.len() {
        let cur = order[qi];
        qi += 1;
        for &(next, _) in &adj[cur] {
            if old_parent[next].is_none() {
                old_parent[next] = Some(cur);
                order.push(next);
            }
        }
    }
    for c in 0..n {
        if old_parent[c].is_none() {
            old_parent[c] = Some(usize::MAX);
            order.push(c);
        }
    }
    let mut new_index = vec![usize::MAX; n];
    for (new, &old) in order.iter().enumerate() {
        new_index[old] = new;
    }
    let mut out: Vec<Chain> = Vec::with_capacity(n);
    let mut flipped_anchor = 1usize;
    for (new, &old) in order.iter().enumerate() {
        let mut chain = chains[old].clone();
        chain.children.clear();
        chain.parent = None;
        chain.fork_commit = None;
        chain.fork_idx = 0;
        chain.depth = 0;
        chain.subtree = 0;
        chain.side = 0.0;
        if new > 0 {
            if let Some(parent_old) = old_parent[old] {
                if parent_old >= n {
                    out.push(chain);
                    continue;
                }
                let parent_new = new_index[parent_old];
                if parent_new < new {
                    let flipped = chains[old].parent != Some(parent_old);
                    let (attach_new, anchor) = if flipped && parent_new != 0 {
                        let anchor = flipped_anchor.min(out[0].nodes.len().saturating_sub(1));
                        flipped_anchor += 1;
                        (0usize, anchor)
                    } else {
                        let anchor = adj[parent_old]
                            .iter()
                            .find(|&&(nb, _)| nb == old)
                            .map(|&(_, idx)| idx)
                            .unwrap_or(0)
                            .min(out[parent_new].nodes.len().saturating_sub(1));
                        (parent_new, anchor)
                    };
                    let anchor = anchor.min(out[attach_new].nodes.len().saturating_sub(1));
                    chain.fork_idx = anchor;
                    chain.fork_commit = Some(out[attach_new].nodes[anchor]);
                    chain.parent = Some(attach_new);
                    out[attach_new].children.push(new);
                }
            }
        }
        out.push(chain);
    }
    for c in 0..out.len() {
        if let Some(parent) = out[c].parent {
            if !out[parent].children.contains(&c) {
                out[parent].children.push(c);
            }
        }
    }
    out
}

fn subtree_size(c: usize, chains: &[Chain], memo: &mut [usize]) -> usize {
    if memo[c] > 0 {
        return memo[c];
    }
    let mut s = chains[c].nodes.len();
    for &k in &chains[c].children {
        s += subtree_size(k, chains, memo);
    }
    memo[c] = s;
    s
}

fn trunk_amp(main_len: usize) -> f32 {
    1.0 + (main_len as f32 / 120.0).min(2.5)
}

fn trunk_shape(t: f32, seed: u64) -> f32 {
    let ph1 = -0.30 + 0.10 * (hash_u(seed, 40) - 0.5);
    let ph2 = 0.90;
    0.145 * t.powf(1.9) - 0.205 * (t * 7.2 + ph1).sin() * t.powf(0.55)
        + 0.035 * (t * 13.5 + ph2).sin() * t.powf(1.25)
}

fn trunk_x(height: f32, t: f32, seed: u64, amp: f32) -> f32 {
    height * amp * trunk_shape(t, seed)
}

fn trunk_height(main_len: usize, max_depth: usize, seed: u64) -> f32 {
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

fn sample_polyline(poly: &[GP], cum: &[f32], target: f32) -> GP {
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

fn place_chain(
    cid: usize,
    fork_pos: GP,
    parent_angle: f32,
    chains: &mut Vec<Chain>,
    commit_pos: &mut [GP],
    init: &mut [GP],
    seed: u64,
    height: f32,
) {
    let l = chains[cid].nodes.len().max(1);
    let subtree = chains[cid].subtree.max(l);
    let depth = chains[cid].depth;
    let side = chains[cid].side;
    let hsh = hash_u(seed, 5000 + cid as u64);
    let depth_scale = match depth {
        1 => 0.08,
        2 => 0.055,
        3 => 0.035,
        _ => 0.020,
    };
    let len = COMMIT_SEP
        * (l as f32 + 1.5 + 0.12 * (subtree as f32).sqrt().min(16.0))
        * (0.92 + 0.16 * hsh)
        + height * depth_scale * (0.70 + 0.50 * hash_u(seed, 5600 + cid as u64));
    let spread = match depth {
        1 => 1.02,
        2 => 0.78,
        3 => 0.62,
        _ => 0.50,
    };
    let up = -std::f32::consts::FRAC_PI_2;
    let tilt = (parent_angle - up).clamp(
        if depth == 1 { -0.35 } else { -0.95 },
        if depth == 1 { 0.35 } else { 0.95 },
    );
    let base = up + tilt;
    let spread_j = spread * (0.82 + 0.36 * hash_u(seed, 5700 + cid as u64));
    let angle_j = (hash_u(seed, 5800 + cid as u64) - 0.5) * 0.18;
    let droop =
        (0.06 + 0.05 * hash_u(seed, 5900 + cid as u64)) * if depth == 1 { 1.0 } else { 0.8 };
    let a0 =
        base + side * spread_j * (0.72 + 0.10 * hash_u(seed, 5600 + cid as u64)) + angle_j * 0.6;
    let a1 = base + side * spread_j * (0.92 + 0.18 * hash_u(seed, 5500 + cid as u64)) + angle_j;
    let dir = |a: f32| GP::new(a.cos(), a.sin());
    let p0 = fork_pos;
    let p1 = p0 + dir(a0) * (len * 0.36);
    let p2 = p0 + dir(a1) * (len * 0.86);
    let p3 = p2 + dir(a1) * (len * 0.14) + GP::new(0.0, len * droop);
    let poly = cubic_path(p0, p1, p2, p3, 40);
    let mut cum = vec![0.0f32; poly.len()];
    for i in 1..poly.len() {
        cum[i] = cum[i - 1] + poly[i].dist(poly[i - 1]);
    }
    let total = (*cum.last().unwrap_or(&1.0)).max(1.0);
    let span = l as f32 + 0.35;
    for k in 0..l {
        let target = total * ((k + 1) as f32 / span).min(0.97);
        let p = sample_polyline(&poly, &cum, target);
        let node = chains[cid].nodes[k];
        commit_pos[node] = p;
        init[node] = p;
    }
    chains[cid].tip_dir = (p3 - p2).norm();
    let mut kids: Vec<(usize, usize)> = chains[cid]
        .children
        .iter()
        .map(|&k| (chains[k].fork_idx, k))
        .collect();
    kids.sort_unstable();
    let first_side = if cid == 0 { -1.0 } else { -side };
    for (j, &(fidx, kid)) in kids.iter().enumerate() {
        let cside = if j % 2 == 0 { first_side } else { -first_side };
        chains[kid].side = cside;
        let Some(fc) = chains[kid].fork_commit else {
            continue;
        };
        let fpos = commit_pos[fc];
        let tang = node_tangent(chains, cid, fidx, commit_pos);
        let ang = tang.y.atan2(tang.x);
        place_chain(kid, fpos, ang, chains, commit_pos, init, seed, height);
    }
}

fn resolve_collisions(commit_pos: &mut [GP], fixed: &[bool], init: &[GP], seed: u64) {
    let n = commit_pos.len();
    let target = MIN_SEP + 2.5;
    let cell = target * 1.5;
    let mut next = vec![GP::default(); n];
    for _pass in 0..20 {
        let mut buckets: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
        for (i, p) in commit_pos.iter().enumerate() {
            let key = ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32);
            buckets.entry(key).or_default().push(i);
        }
        let mut max_step = 0.0f32;
        for i in 0..n {
            let p = commit_pos[i];
            if fixed[i] {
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
            let key = ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32);
            buckets.entry(key).or_default().push(i);
        }
        let mut any = false;
        for i in 0..n {
            if fixed[i] {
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

fn enforce_separation(commit_pos: &mut [GP], fixed: &[bool]) {
    let n = commit_pos.len();
    let target = MIN_SEP * 1.02 + 0.35;
    let cell = target * 1.5;
    let mut placed: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
    let key = |p: GP| -> (i32, i32) { ((p.x / cell).floor() as i32, (p.y / cell).floor() as i32) };
    for i in 0..n {
        if fixed[i] {
            placed.entry(key(commit_pos[i])).or_default().push(i);
        }
    }
    for i in 0..n {
        if fixed[i] {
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
                            if dist < target && worst.map_or(true, |(wd, _)| dist < wd) {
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

fn catmull(p0: GP, p1: GP, p2: GP, p3: GP, t: f32) -> GP {
    let t2 = t * t;
    let t3 = t2 * t;
    (p1 * 2.0
        + (p2 - p0) * t
        + (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * t2
        + (p1 * 3.0 - p0 - p2 * 3.0 + p3) * t3)
        * 0.5
}

fn smooth_path(points: &[GP], sub: usize) -> Vec<GP> {
    let n = points.len();
    if n < 2 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity((n - 1) * sub + 1);
    for i in 0..n - 1 {
        let p0 = if i == 0 {
            points[0] * 2.0 - points[1]
        } else {
            points[i - 1]
        };
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = if i + 2 < n {
            points[i + 2]
        } else {
            points[n - 1] * 2.0 - points[n - 2]
        };
        for s in 0..sub {
            out.push(catmull(p0, p1, p2, p3, s as f32 / sub as f32));
        }
    }
    out.push(points[n - 1]);
    out
}

fn ribbon(
    pts: Vec<GP>,
    w0: f32,
    w1: f32,
    taper: f32,
    shade: f32,
    role: WoodRole,
    level: u8,
    lod_min: f32,
) -> WoodRibbon {
    let mut min = GP::new(f32::INFINITY, f32::INFINITY);
    let mut max = GP::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    let pad = (w0.max(w1) * 0.5 + 2.0).max(3.0);
    for p in &pts {
        min.x = min.x.min(p.x);
        min.y = min.y.min(p.y);
        max.x = max.x.max(p.x);
        max.y = max.y.max(p.y);
    }
    min.x -= pad;
    min.y -= pad;
    max.x += pad;
    max.y += pad;
    WoodRibbon {
        pts,
        w0,
        w1,
        taper,
        shade,
        role,
        level,
        lod_min,
        min,
        max,
    }
}

#[allow(dead_code)]
pub fn closest_pair(pos: &[GP]) -> (f32, usize, usize) {
    let n = pos.len();
    let mut min = f32::INFINITY;
    let mut pair = (0usize, 0usize);
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&a, &b| pos[a].x.total_cmp(&pos[b].x));
    for a in 0..n {
        let i = order[a];
        for b in a + 1..n {
            let j = order[b];
            if pos[j].x - pos[i].x >= min {
                break;
            }
            let d = pos[i].dist(pos[j]);
            if d < min {
                min = d;
                pair = (i, j);
            }
        }
    }
    (min, pair.0, pair.1)
}

#[allow(dead_code)]
pub fn min_commit_separation(pos: &[GP]) -> f32 {
    closest_pair(pos).0
}

pub fn layout_scene(scene: &mut Scene) {
    let seed = scene.dag.seed;
    let commits = scene.dag.commits.len();
    let chains = decompose(&scene.dag);
    let max_depth = chains.iter().map(|c| c.depth).max().unwrap_or(0);
    let main_len = chains[0].nodes.len();
    let height = trunk_height(main_len, max_depth, seed);
    let amp = trunk_amp(main_len);
    let trunk_w0 = (8.0 + (commits as f32).sqrt() * 4.2 + main_len as f32 * 1.1)
        .min(height * 0.075)
        .min(700.0)
        .max(6.0);
    let trunk = |t: f32| GP::new(trunk_x(height, t, seed, amp), -height * t);
    let mut commit_pos = vec![GP::default(); commits];
    let mut init = vec![GP::default(); commits];
    let mut fixed = vec![false; commits];

    let m = chains[0].nodes.len();
    let mut main_path = Vec::with_capacity(257);
    for i in 0..=256 {
        main_path.push(trunk(i as f32 / 256.0));
    }
    let mut main_cum = vec![0.0f32; main_path.len()];
    for i in 1..main_path.len() {
        main_cum[i] = main_cum[i - 1] + main_path[i].dist(main_path[i - 1]);
    }
    let main_total = *main_cum.last().unwrap_or(&1.0);
    for i in 0..m {
        let frac = if m == 1 {
            0.58
        } else {
            0.06 + 0.88 * i as f32 / (m - 1) as f32
        };
        let p = sample_polyline(&main_path, &main_cum, main_total * frac);
        let node = chains[0].nodes[i];
        commit_pos[node] = p;
        init[node] = p;
        fixed[node] = true;
    }
    let mut chains = chains;
    place_chain_children(0, &mut chains, &mut commit_pos, &mut init, seed, height);
    resolve_collisions(&mut commit_pos, &fixed, &init, seed);
    enforce_separation(&mut commit_pos, &fixed);

    // Final branch paths through resolved commit positions.
    let mut paths: Vec<Vec<GP>> = Vec::with_capacity(chains.len());
    for (cid, ch) in chains.iter().enumerate() {
        if cid == 0 {
            paths.push(main_path.clone());
            continue;
        }
        let mut pts = Vec::with_capacity(ch.nodes.len() + 2);
        if let Some(fc) = ch.fork_commit {
            pts.push(commit_pos[fc]);
        }
        for &nd in &ch.nodes {
            pts.push(commit_pos[nd]);
        }
        if let Some(&last) = pts.last() {
            pts.push(last + ch.tip_dir * (COMMIT_SEP * 0.55));
        }
        paths.push(smooth_path(&pts, 4));
    }

    let ground_ry = (trunk_w0 * 0.45).clamp(6.0, 80.0);
    let pad_scale_base = (height / 550.0).clamp(0.5, 8.0);
    let density_pad = if height < 3000.0 && chains.len() < 200 {
        (50.0 / (50.0 + chains.len() as f32)).sqrt().max(0.28)
    } else {
        1.0
    };
    let pad_scale = pad_scale_base * density_pad;

    // Wood ribbons.
    let mut ribbons: Vec<WoodRibbon> = Vec::with_capacity(chains.len() + 4);
    let mut trunk_draw = Vec::with_capacity(paths[0].len() + 2);
    trunk_draw.push(GP::new(0.0, ground_ry * 0.55));
    trunk_draw.extend_from_slice(&paths[0]);
    ribbons.push(ribbon(
        trunk_draw,
        trunk_w0,
        1.6,
        0.92,
        1.0,
        WoodRole::Trunk,
        0,
        0.0,
    ));
    for (cid, ch) in chains.iter().enumerate().skip(1) {
        let depth = ch.depth;
        let subtree = ch.subtree.max(ch.nodes.len());
        let base = trunk_w0
            * match depth {
                1 => 0.50,
                2 => 0.34,
                3 => 0.22,
                _ => 0.14,
            };
        let weight = 0.62 + 0.38 * (subtree as f32 / 12.0).min(1.0);
        let w0 = (base * weight).max(1.5);
        let w1 = (w0 * 0.14).max(0.9);
        let role = match depth {
            1 => WoodRole::Limb,
            2 => WoodRole::Bough,
            _ => WoodRole::Twig,
        };
        let lod_min = match depth {
            0 | 1 | 2 => 0.0,
            3 => 0.20,
            _ => 0.55,
        };
        let shade = match depth {
            1 => 0.98,
            2 => 0.92,
            _ => 0.86,
        };
        ribbons.push(ribbon(
            paths[cid].clone(),
            w0,
            w1,
            0.95,
            shade,
            role,
            depth.min(255) as u8,
            lod_min,
        ));
    }

    // Trunk "back branch" pads with thin decorative boughs.
    let mut pads: Vec<Pad> = Vec::new();
    let trunk_pad_count = (main_len / 3).clamp(0, 4);
    for j in 0..trunk_pad_count {
        let t = 0.30 + 0.52 * (j as f32 + 1.0) / (trunk_pad_count as f32 + 1.0);
        let anchor = trunk(t);
        let side = if j % 2 == 0 { 1.0 } else { -1.0 };
        let h = hash_u(seed, 8100 + j as u64);
        let taper = 1.0 - 0.07 * j as f32;
        let size = (0.56 + 0.16 * h) * pad_scale * 0.86 * taper;
        let rx = 104.0 * size;
        let ry = 70.0 * size;
        let gap = (48.0 + 42.0 * hash_u(seed, 8200 + j as u64)) * pad_scale.max(0.65);
        let center = GP::new(anchor.x + side * (rx + gap), anchor.y - 12.0 - ry * 0.22);
        let p1 = anchor + GP::new((center.x - anchor.x) * 0.35, 10.0);
        let p2 = anchor + GP::new((center.x - anchor.x) * 0.72, (center.y - anchor.y) * 0.55);
        let path = gnarl_path(
            anchor,
            p1,
            p2,
            center + GP::new(-side * 5.0, 3.0),
            18,
            seed ^ 0x8100 ^ j as u64,
            2.0,
        );
        let bw = (trunk_w0 * 0.10).clamp(0.9, 7.0);
        ribbons.push(ribbon(
            path,
            bw,
            (bw * 0.35).max(0.65),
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
            weight: 1.0,
            branch: 0,
        });
    }

    // Apex pad.
    let top = trunk(1.0);
    let apex_size = if commits <= 2 {
        0.30
    } else {
        ((0.50 + 0.055 * (commits as f32).sqrt()).min(1.15) * pad_scale * 0.85).max(0.34)
    };
    let apex_rx = 104.0 * apex_size;
    let apex_ry = 70.0 * apex_size;
    pads.push(Pad {
        center: GP::new(top.x + 6.0 * apex_size, top.y - apex_ry * 0.55),
        rx: apex_rx,
        ry: apex_ry,
        level: 0,
        weight: commits as f32,
        branch: 0,
    });

    // Branch pads at chain tips (last commit sits inside the foliage).
    for (cid, ch) in chains.iter().enumerate().skip(1) {
        let depth = ch.depth;
        let tip = *ch.nodes.last().unwrap();
        let tip_pos = commit_pos[tip];
        let subtree = ch.subtree.max(ch.nodes.len());
        let size = (0.45 + 0.12 * (subtree as f32).sqrt()).min(1.70)
            * (1.0 - 0.07 * depth as f32).max(0.5)
            * pad_scale
            * if depth >= 4 { 0.70 } else { 1.0 };
        let rx = 104.0 * size;
        let ry = 70.0 * size;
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

    // Root depth and reach follow the whole above-ground tree size.
    let mut surface_top = 0.0f32;
    for ribbon in &ribbons {
        surface_top = surface_top.min(ribbon.min.y);
    }
    for pad in &pads {
        surface_top = surface_top.min(pad.center.y - pad.ry);
    }
    let surface_height = (-surface_top).max(height * 0.8).max(20.0);

    // Deep roots: each stage gets roots ~20-30% shorter than its above-ground height.
    let mut roots: Vec<WoodRibbon> = Vec::new();
    let roots_per_side = (2 + (commits as f32).sqrt() as usize / 4).clamp(2, 4);
    let mut rng = Rng::new(seed ^ 0x900D_1234);
    for side_idx in 0..2 {
        let side = if side_idx == 0 { 1.0 } else { -1.0 };
        for tier_idx in 0..roots_per_side {
            let ri = (tier_idx * 2 + side_idx) as u64;
            let tier = tier_idx as f32;
            let h1 = hash_u(seed, 9000 + ri);
            let h2 = hash_u(seed, 9100 + ri);
            let h3 = hash_u(seed, 9300 + ri);
            let tier_depth = match tier_idx {
                0 => 1.0,
                1 => 0.82,
                _ => 0.65,
            };
            let depth = surface_height * (0.23 + 0.05 * h1) * tier_depth;
            let reach_frac = match tier_idx {
                0 => 0.20 + 0.06 * h2,
                1 => 0.24 + 0.08 * h2,
                _ => 0.22 + 0.08 * h2,
            };
            let reach = surface_height * reach_frac;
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
            let path = gnarl_path(start, arch, mid, end, 22, seed ^ 0x900D ^ ri * 13, wig);
            let w0 = (trunk_w0 * (0.13 - 0.016 * tier.max(0.0))).max(1.0) * (0.90 + 0.20 * h2);
            let w1 = (w0 * 0.14).max(0.45);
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
                    let hl = hash_u(seed, 9200 + ri * 11 + l as u64);
                    let lf = l as f32;
                    let u = 0.30 + 0.42 * (l as f32 / n_rootlets as f32) + 0.08 * hl;
                    let base = super::geom::sample_path(&main_path, u);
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
                        seed ^ 0x5EED ^ ri * 17 + l as u64,
                        (wig * 0.55).max(0.45),
                    );
                    roots.push(ribbon(
                        fp,
                        (w0 * (0.44 - 0.08 * lf)).max(0.65),
                        (w1 * 0.8).max(0.42),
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
        let h1 = hash_u(seed, 9600 + ci as u64);
        let h2 = hash_u(seed, 9610 + ci as u64);
        let h3 = hash_u(seed, 9620 + ci as u64);
        let sway = (h1 * 2.0 - 1.0) * surface_height * (0.04 + 0.04 * h2)
            + (ci as f32 - (center_roots as f32 - 1.0) * 0.5) * trunk_w0 * 0.05;
        let start = GP::new(
            (h1 * 2.0 - 1.0) * trunk_w0 * 0.025,
            ground_ry * (0.02 + 0.06 * h3),
        );
        let depth = surface_height * (0.21 + 0.04 * h2) * (1.0 - 0.03 * ci as f32);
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
            seed ^ 0xC0DE ^ (ci as u64) * 23,
            cwig,
        );
        let w0 = (trunk_w0 * 0.10).max(0.8) * (0.90 + 0.18 * h1);
        let w1 = (w0 * 0.13).max(0.4);
        roots.push(ribbon(path, w0, w1, 1.0, 0.94, WoodRole::Bough, 1, 0.0));
    }

    let root_reach = roots.iter().fold(0.0f32, |m, root| {
        m.max(root.max.x.abs()).max(root.min.x.abs())
    });
    let ground_rx = (trunk_w0 * 3.4)
        .clamp(34.0, 900.0)
        .max(root_reach * 1.02 + 16.0);

    // Ground with grass and pebbles scaled to the root zone.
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
    let ground = Ground {
        base: GP::new(0.0, 0.0),
        rx: ground_rx,
        mound_ry: ground_ry,
        grass,
        pebbles,
    };

    // Branch labels attached to actual reference tip commits.
    let mut branch_labels = Vec::with_capacity(scene.dag.branches.len());
    for (bi, branch) in scene.dag.branches.iter().enumerate() {
        let Some(name) = scene
            .dag
            .branch_names
            .get(bi)
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let tip = branch.tip;
        if tip >= commits {
            continue;
        }
        let pos = commit_pos[tip];
        let side = if pos.x >= 0.0 { 1.0 } else { -1.0 };
        branch_labels.push(BranchLabel {
            name: name.clone(),
            pos: pos + GP::new(side * 16.0, -4.0),
            side,
            commit: tip,
        });
    }

    // Key leaf commits: tips of the heaviest chains (plus all tips for small trees).
    let mut key_commits = vec![false; commits];
    let mut chain_tips: Vec<(usize, usize)> = chains
        .iter()
        .enumerate()
        .skip(1)
        .map(|(_, ch)| (ch.subtree, *ch.nodes.last().unwrap_or(&0)))
        .collect();
    chain_tips.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let key_limit = if chains.len() <= 24 { chains.len() } else { 24 };
    for &(_, tip) in chain_tips.iter().take(key_limit) {
        key_commits[tip] = true;
    }
    for (i, c) in scene.dag.commits.iter().enumerate() {
        if c.is_head || c.kind == Kind::Merge || c.kind == Kind::Root {
            key_commits[i] = true;
        }
    }

    // Bounds.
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
    for &p in &commit_pos {
        inc(p, 14.0);
    }
    for r in ribbons.iter().chain(roots.iter()) {
        inc(r.min, 0.0);
        inc(r.max, 0.0);
    }
    for p in &pads {
        inc(p.center + GP::new(-p.rx, -p.ry), 4.0);
        inc(p.center + GP::new(p.rx, p.ry), 4.0);
    }
    inc(GP::new(-ground_rx * 0.9, ground_ry * 0.3), 0.0);
    inc(GP::new(ground_rx * 0.9, ground_ry * 0.3), 0.0);
    inc(GP::new(0.0, ground_ry), 6.0);

    scene.commit_pos = commit_pos;
    scene.key_commits = key_commits;
    scene.branch_labels = branch_labels;
    scene.pads = pads;
    scene.ribbons = ribbons;
    scene.roots = roots;
    scene.ground = ground;
    scene.bounds = (min_x, min_y, max_x, max_y);
    let mut chain_of = vec![0usize; commits];
    let mut chain_nodes = Vec::with_capacity(chains.len());
    let mut chain_parent = Vec::with_capacity(chains.len());
    let mut chain_depth = Vec::with_capacity(chains.len());
    let mut chain_side = Vec::with_capacity(chains.len());
    let mut chain_girth = Vec::with_capacity(chains.len());
    for (cid, ch) in chains.iter().enumerate() {
        for &n in &ch.nodes {
            chain_of[n] = cid;
        }
        chain_nodes.push(ch.nodes.clone());
        chain_parent.push(ch.parent);
        chain_depth.push(ch.depth);
        chain_side.push(ch.side);
        chain_girth.push((ch.subtree.max(ch.nodes.len()) as f32, ch.depth as f32));
    }
    chain_girth = chain_girth
        .into_iter()
        .enumerate()
        .map(|(cid, (sub, depth))| {
            let g = if cid == 0 {
                trunk_w0
            } else {
                let base = trunk_w0
                    * match depth as usize {
                        1 => 0.50,
                        2 => 0.34,
                        3 => 0.22,
                        _ => 0.14,
                    };
                (base * (0.62 + 0.38 * (sub / 12.0).min(1.0))).max(1.5)
            };
            (g, g * 0.16)
        })
        .collect();
    scene.chain_of = chain_of;
    scene.chain_nodes = chain_nodes;
    scene.chain_parent = chain_parent;
    scene.chain_depth = chain_depth;
    scene.chain_side = chain_side;
    scene.chain_girth = chain_girth;
    scene.chain_paths = paths;
    let mut merge_edges = Vec::new();
    for (i, c) in scene.dag.commits.iter().enumerate() {
        if c.kind == Kind::Merge {
            for &p in c.parents.iter().skip(1) {
                merge_edges.push((p, i));
            }
        }
    }
    scene.merge_edges = merge_edges;
}

/// Builds the approved glyph bonsai layout for an arbitrary Git commit DAG.
pub fn build_bonsai(
    seed: u64,
    head: usize,
    parents: &[Vec<usize>],
    kinds: &[Kind],
    branch_names: Vec<String>,
    branch_tips: Vec<usize>,
) -> Scene {
    let commits = parents
        .iter()
        .enumerate()
        .map(|(i, ps)| DagCommit {
            parents: ps.clone(),
            branch: 0,
            is_head: i == head,
            kind: kinds[i],
        })
        .collect();
    let branches = branch_tips.iter().map(|&tip| BranchInfo { tip }).collect();
    let dag = Dag {
        commits,
        head,
        seed,
        branches,
        branch_names,
    };
    let mut scene = Scene {
        seed,
        merge_edges: Vec::new(),
        dag,
        commit_pos: Vec::new(),
        key_commits: Vec::new(),
        branch_labels: Vec::new(),
        pads: Vec::new(),
        ribbons: Vec::new(),
        roots: Vec::new(),
        ground: Ground {
            base: GP::default(),
            rx: 0.0,
            mound_ry: 0.0,
            grass: Vec::new(),
            pebbles: Vec::new(),
        },
        bounds: (0.0, 0.0, 0.0, 0.0),
        chain_of: Vec::new(),
        chain_nodes: Vec::new(),
        chain_parent: Vec::new(),
        chain_depth: Vec::new(),
        chain_side: Vec::new(),
        chain_girth: Vec::new(),
        chain_paths: Vec::new(),
    };
    layout_scene(&mut scene);
    scene
}

impl std::fmt::Debug for Scene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scene")
            .field("bounds", &self.bounds)
            .finish()
    }
}

impl PartialEq for Scene {
    fn eq(&self, other: &Self) -> bool {
        self.seed == other.seed
            && self.bounds == other.bounds
            && self.commit_pos.len() == other.commit_pos.len()
    }
}

fn place_chain_children(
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
    let first_side = if cid == 0 { -1.0 } else { -chains[cid].side };
    for (j, &(fidx, kid)) in kids.iter().enumerate() {
        let cside = if j % 2 == 0 { first_side } else { -first_side };
        chains[kid].side = cside;
        let Some(fc) = chains[kid].fork_commit else {
            continue;
        };
        let fpos = commit_pos[fc];
        let tang = node_tangent(chains, cid, fidx, commit_pos);
        let ang = tang.y.atan2(tang.x);
        place_chain(kid, fpos, ang, chains, commit_pos, init, seed, height);
    }
}
