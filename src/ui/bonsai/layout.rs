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
    orig_len: usize,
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
    let orig_len = nodes.len();
    chains.push(Chain {
        nodes,
        orig_len,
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
    let mut chains = chains;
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
    (height * amp).min(520.0) * trunk_shape(t, seed)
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
    for k in 0..l {
        let target = total * ((k + 1) as f32 / span).min(0.97);
        let p = sample_polyline(&poly, &cum, target);
        let node = chains[cid].nodes[k];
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

fn resolve_collisions(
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

fn enforce_separation(commit_pos: &mut [GP], fixed: &[bool], active: &[bool]) {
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

const KEEP_ALL_CHAINS: usize = 14;
const MAX_DISPLAY_CHAINS: usize = 12;
const MAX_DISPLAY_NODES: usize = 170;

fn chain_targets(lengths: &[usize], max_nodes: usize, compact: bool) -> Vec<usize> {
    if lengths.is_empty() {
        return Vec::new();
    }
    let capped: Vec<usize> = lengths
        .iter()
        .enumerate()
        .map(|(i, &len)| {
            if compact {
                len.min(if i == 0 { 40 } else { 16 })
            } else {
                len
            }
        })
        .collect();
    let total: usize = capped.iter().sum();
    if total <= max_nodes {
        return capped;
    }
    let m = lengths.len();
    let mut targets = vec![0usize; m];
    let trunk_budget = (max_nodes * 50 / 100).max(20).min(capped[0]).max(1);
    targets[0] = trunk_budget;
    let rest_len: usize = capped.iter().skip(1).sum();
    let rest_budget = max_nodes.saturating_sub(trunk_budget);
    for i in 1..m {
        let len = capped[i];
        if len <= 1 {
            targets[i] = len;
        } else if rest_len == 0 {
            targets[i] = 2.min(len);
        } else {
            targets[i] = ((len as f32 * rest_budget as f32 / rest_len as f32).round() as usize)
                .clamp(2, len);
        }
    }
    let mut sum: usize = targets.iter().sum();
    while sum > max_nodes {
        let mut best: Option<usize> = None;
        for i in 0..m {
            let floor = if i == 0 { 6 } else { 3 };
            if targets[i] > floor && best.map_or(true, |b| targets[i] > targets[b]) {
                best = Some(i);
            }
        }
        let Some(b) = best else { break };
        targets[b] -= 1;
        sum -= 1;
    }
    targets
}

fn sample_chain_nodes(
    nodes: &[usize],
    important: &[bool],
    target: usize,
    salts: &[usize],
) -> (Vec<usize>, Vec<usize>) {
    let len = nodes.len();
    if len <= target {
        return (nodes.to_vec(), (0..len).collect());
    }
    if target <= 1 {
        let idx = len - 1;
        return (vec![nodes[idx]], vec![idx]);
    }
    let mut keep = vec![false; len];
    keep[0] = true;
    keep[len - 1] = true;
    let mut count = 2usize;
    for i in 0..len {
        if important.get(i).copied().unwrap_or(false) && !keep[i] {
            keep[i] = true;
            count += 1;
        }
    }
    if count > target {
        keep.fill(false);
        keep[0] = true;
        keep[len - 1] = true;
        let imp: Vec<usize> = (0..len)
            .filter(|&i| i != 0 && i != len - 1 && important.get(i).copied().unwrap_or(false))
            .collect();
        let room = target.saturating_sub(2);
        if room > 0 && !imp.is_empty() {
            if imp.len() <= room {
                for i in imp {
                    keep[i] = true;
                }
            } else {
                for k in 0..room {
                    let pos = if room <= 1 {
                        0
                    } else {
                        (k as f32 * (imp.len() - 1) as f32 / (room - 1) as f32).round() as usize
                    };
                    keep[imp[pos.min(imp.len() - 1)]] = true;
                }
            }
        }
        count = keep.iter().filter(|&&k| k).count();
    }
    if count < target {
        let mut grid = Vec::with_capacity(target);
        for k in 0..target {
            let idx = (k as f32 * (len - 1) as f32 / (target - 1) as f32).round() as usize;
            grid.push(idx);
        }
        grid.extend(salts.iter().copied().filter(|&i| i < len));
        for idx in grid {
            if count >= target {
                break;
            }
            if !keep[idx] {
                keep[idx] = true;
                count += 1;
            }
        }
    }
    if count < target {
        for i in (0..len).rev() {
            if count >= target {
                break;
            }
            if !keep[i] {
                keep[i] = true;
                count += 1;
            }
        }
    }
    let positions: Vec<usize> = (0..len).filter(|&i| keep[i]).collect();
    let sampled = positions.iter().map(|&i| nodes[i]).collect();
    (sampled, positions)
}

fn simplify_chains(
    dag: &Dag,
    chains: Vec<Chain>,
    max_chains: usize,
    max_nodes: usize,
) -> Vec<Chain> {
    let n = chains.len();
    if n == 0 {
        return chains;
    }
    let commits = dag.commits.len();
    let mut commit_chain = vec![usize::MAX; commits];
    for (ci, ch) in chains.iter().enumerate() {
        for &node in &ch.nodes {
            if node < commits {
                commit_chain[node] = ci;
            }
        }
    }
    let mut ref_tips = vec![false; commits];
    let mut ref_chain = vec![false; n];
    for branch in &dag.branches {
        if branch.tip < commits {
            ref_tips[branch.tip] = true;
            if commit_chain[branch.tip] < n {
                ref_chain[commit_chain[branch.tip]] = true;
            }
        }
    }
    ref_chain[0] = true;
    let budget = if n <= KEEP_ALL_CHAINS {
        n
    } else {
        max_chains.clamp(6, n)
    };
    const MAX_REF_CHAINS: usize = 13;
    let mut selected = vec![false; n];
    selected[0] = true;
    let mut selected_count = 1usize;
    let mut selected_refs = if ref_chain[0] { 1 } else { 0 };
    let mut candidates: Vec<usize> = (1..n).collect();
    candidates.sort_by(|&a, &b| {
        let ar = if ref_chain[a] { 0 } else { 1 };
        let br = if ref_chain[b] { 0 } else { 1 };
        let sa = chains[a].subtree + chains[a].nodes.len();
        let sb = chains[b].subtree + chains[b].nodes.len();
        ar.cmp(&br).then_with(|| sb.cmp(&sa)).then(a.cmp(&b))
    });
    for &c in &candidates {
        if selected[c] {
            continue;
        }
        let is_ref = ref_chain[c];
        if is_ref {
            if selected_refs >= MAX_REF_CHAINS || selected_count >= 14 {
                continue;
            }
        } else if selected_count >= budget {
            continue;
        }
        let mut pending = Vec::new();
        let mut cur = c;
        while !selected[cur] {
            pending.push(cur);
            match chains[cur].parent {
                Some(p) if p < n && p != cur => cur = p,
                _ => break,
            }
        }
        let pending_refs = pending.iter().filter(|&&p| ref_chain[p]).count();
        if is_ref && selected_refs + pending_refs > MAX_REF_CHAINS {
            continue;
        }
        if !is_ref && selected_count + pending.len() > budget {
            continue;
        }
        for p in pending {
            if !selected[p] {
                selected[p] = true;
                selected_count += 1;
                if ref_chain[p] {
                    selected_refs += 1;
                }
            }
        }
    }
    let old_ids: Vec<usize> = (0..n).filter(|&i| selected[i]).collect();
    let mut old_to_new = vec![usize::MAX; n];
    for (new_idx, &old) in old_ids.iter().enumerate() {
        old_to_new[old] = new_idx;
    }
    let mut new_chains: Vec<Chain> = old_ids
        .iter()
        .map(|&old| {
            let mut ch = chains[old].clone();
            ch.children.clear();
            ch.parent = None;
            ch.fork_commit = None;
            ch.fork_idx = 0;
            ch
        })
        .collect();
    let mut important: Vec<Vec<bool>> = new_chains
        .iter()
        .map(|ch| {
            ch.nodes
                .iter()
                .map(|&node| {
                    if node >= commits {
                        return false;
                    }
                    let c = &dag.commits[node];
                    ref_tips[node] || c.is_head || c.kind != Kind::Normal
                })
                .collect()
        })
        .collect();
    for new_i in 1..new_chains.len() {
        let old_i = old_ids[new_i];
        let Some(old_p) = chains[old_i].parent else {
            continue;
        };
        if old_p >= n || !selected[old_p] {
            continue;
        }
        let new_p = old_to_new[old_p];
        let fork_pos = chains[old_i]
            .fork_commit
            .and_then(|fc| chains[old_p].nodes.iter().position(|&x| x == fc))
            .unwrap_or(chains[old_i].fork_idx);
        if fork_pos < important[new_p].len() {
            important[new_p][fork_pos] = true;
        }
    }
    let lengths: Vec<usize> = new_chains.iter().map(|c| c.nodes.len()).collect();
    let compact = n > KEEP_ALL_CHAINS || commits > 200;
    let targets = chain_targets(&lengths, max_nodes, compact);
    let mut old_positions: Vec<Vec<usize>> = Vec::with_capacity(new_chains.len());
    for i in 0..new_chains.len() {
        let target = targets[i].clamp(1, new_chains[i].nodes.len());
        let salts: Vec<usize> = (0..new_chains[i].nodes.len()).collect();
        let (sampled, positions) =
            sample_chain_nodes(&new_chains[i].nodes, &important[i], target, &salts);
        new_chains[i].nodes = sampled;
        old_positions.push(positions);
    }
    let mut fallback = Vec::new();
    for i in 1..new_chains.len() {
        let old_i = old_ids[i];
        let mut attached = false;
        if let Some(old_p) = chains[old_i].parent {
            if old_p < n && selected[old_p] {
                let new_p = old_to_new[old_p];
                let target_old_pos = chains[old_i]
                    .fork_commit
                    .and_then(|fc| chains[old_p].nodes.iter().position(|&x| x == fc))
                    .unwrap_or(chains[old_i].fork_idx);
                let positions = &old_positions[new_p];
                let fork_pos = positions
                    .iter()
                    .position(|&p| p == target_old_pos)
                    .or_else(|| {
                        positions
                            .iter()
                            .enumerate()
                            .min_by_key(|&(_, p)| p.abs_diff(target_old_pos))
                            .map(|(j, _)| j)
                    })
                    .unwrap_or(0);
                let fork_pos = fork_pos.min(new_chains[new_p].nodes.len().saturating_sub(1));
                let fork_node = new_chains[new_p].nodes[fork_pos];
                new_chains[i].parent = Some(new_p);
                new_chains[i].fork_idx = fork_pos;
                new_chains[i].fork_commit = Some(fork_node);
                new_chains[new_p].children.push(i);
                attached = true;
            }
        }
        if !attached {
            fallback.push(i);
        }
    }
    if !fallback.is_empty() {
        let trunk_len = new_chains[0].nodes.len().max(1);
        let max_anchor = ((trunk_len - 1) as f32 * 0.68).round() as usize;
        let count = fallback.len();
        for (j, i) in fallback.into_iter().enumerate() {
            let fork_pos = if count <= 1 || max_anchor == 0 {
                0
            } else {
                let pos = (j as f32 * max_anchor as f32 / (count - 1) as f32).round() as usize;
                // mix in a little deterministic offset so equal anchors do not all stack
                (pos + (j % 2)).min(max_anchor).min(trunk_len - 1)
            };
            let fork_node = new_chains[0].nodes[fork_pos];
            new_chains[i].parent = Some(0);
            new_chains[i].fork_idx = fork_pos;
            new_chains[i].fork_commit = Some(fork_node);
            new_chains[0].children.push(i);
        }
    }
    if compact && new_chains.len() > 2 {
        let trunk_len = new_chains[0].nodes.len();
        if trunk_len >= 2 {
            let mut kids: Vec<usize> = new_chains[0]
                .children
                .iter()
                .copied()
                .filter(|&k| k != 0 && k < new_chains.len())
                .collect();
            kids.sort_by_key(|&k| (new_chains[k].fork_idx, k));
            let count = kids.len();
            let lo = ((trunk_len - 1) as f32 * 0.12).round() as usize;
            let hi = ((trunk_len - 1) as f32 * 0.80).round() as usize;
            for (k, &cid) in kids.iter().enumerate() {
                let frac = if count <= 1 {
                    0.5
                } else {
                    k as f32 / (count - 1) as f32
                };
                let pos = (lo as f32 + (hi.saturating_sub(lo)) as f32 * frac).round() as usize;
                let pos = pos.min(trunk_len - 1);
                let fork_node = new_chains[0].nodes[pos];
                new_chains[cid].fork_idx = pos;
                new_chains[cid].fork_commit = Some(fork_node);
            }
        }
    }
    for i in 0..new_chains.len() {
        let mut depth = 0usize;
        let mut cur = i;
        while let Some(p) = new_chains[cur].parent {
            depth += 1;
            cur = p;
            if depth > 10_000 {
                break;
            }
        }
        new_chains[i].depth = depth;
    }
    new_chains
}

pub fn layout_scene(scene: &mut Scene) {
    let seed = scene.dag.seed;
    let commits = scene.dag.commits.len();
    let chains = simplify_chains(
        &scene.dag,
        decompose(&scene.dag),
        MAX_DISPLAY_CHAINS,
        MAX_DISPLAY_NODES,
    );
    let max_depth = chains.iter().map(|c| c.depth).max().unwrap_or(0);
    let main_len = chains[0].nodes.len();
    let max_chain_len = chains
        .iter()
        .map(|c| c.nodes.len())
        .max()
        .unwrap_or(main_len);
    let skeleton_len = main_len.max(max_chain_len);
    let height = trunk_height(skeleton_len, max_depth, seed);
    let amp = trunk_amp(skeleton_len);
    let old_t = ((commits as f32 - 30.0) / 70.0).clamp(0.0, 1.0);
    let trunk_w0 = (height * (0.075 + 0.11 * old_t)).min(700.0).max(6.0);
    let sway_cap = (height * 0.75).clamp(240.0, 900.0);
    let trunk = |t: f32| {
        GP::new(
            (height * amp).min(sway_cap) * trunk_shape(t, seed),
            -height * t,
        )
    };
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
            0.88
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
    let mut active = vec![false; commits];
    for ch in &chains {
        for &node in &ch.nodes {
            active[node] = true;
        }
    }
    resolve_collisions(&mut commit_pos, &fixed, &init, &active, seed);
    enforce_separation(&mut commit_pos, &fixed, &active);
    let mut chain_of = vec![usize::MAX; commits];
    for (cid, ch) in chains.iter().enumerate() {
        for &node in &ch.nodes {
            chain_of[node] = cid;
        }
    }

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
    let pad_scale = (height / 550.0).clamp(0.5, 12.0);
    let density_pad = if chains.len() > 4 {
        (50.0 / (50.0 + chains.len() as f32)).sqrt().max(0.28)
    } else {
        1.0
    };
    let pad_scale = pad_scale * density_pad;
    let mut chain_reach: Vec<f32> = chains
        .iter()
        .skip(1)
        .map(|ch| {
            ch.nodes
                .iter()
                .map(|&node| commit_pos[node].x.abs())
                .fold(0.0f32, f32::max)
        })
        .collect();
    chain_reach.sort_by(|a, b| a.total_cmp(b));
    let real_reach = chain_reach
        .get(chain_reach.len() / 2)
        .copied()
        .unwrap_or(0.0);
    let crown_fill = ((height * 0.40 - real_reach) / (height * 0.40)).clamp(0.0, 1.0);
    let crown_fill = if commits > 3 && crown_fill > 0.15 {
        crown_fill
    } else {
        0.0
    };

    // Wood ribbons.
    let mut ribbons: Vec<WoodRibbon> = Vec::with_capacity(chains.len() + 4);
    let mut trunk_draw = Vec::with_capacity(paths[0].len() + 2);
    trunk_draw.push(GP::new(0.0, ground_ry * 0.55));
    trunk_draw.extend_from_slice(&paths[0]);
    ribbons.push(ribbon(
        trunk_draw,
        trunk_w0,
        (trunk_w0 * (0.16 + 0.14 * old_t)).max(1.6),
        1.6 - 0.40 * old_t,
        0.92,
        WoodRole::Trunk,
        0,
        0.0,
    ));
    for (cid, ch) in chains.iter().enumerate().skip(1) {
        let depth = ch.depth;
        let subtree = ch.subtree.max(ch.nodes.len());
        let base = (trunk_w0
            * match depth {
                1 => 0.42 + 0.10 * old_t,
                2 => 0.27 + 0.07 * old_t,
                3 => 0.18 + 0.05 * old_t,
                _ => 0.12 + 0.03 * old_t,
            })
        .min(
            height
                * match depth {
                    1 => 0.085,
                    2 => 0.058,
                    3 => 0.040,
                    _ => 0.026,
                },
        );
        let weight = 0.62 + 0.38 * (subtree as f32 / 12.0).min(1.0);
        let w0 = (base * weight).max(1.5);
        let w1 = (w0 * (0.16 + 0.24 * old_t)).max(0.9);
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

    // Foliage pads. Large or narrow crowns get procedural boughs so every
    // repository reads as a full, tiered bonsai silhouette.
    let mut pads: Vec<Pad> = Vec::new();
    let trunk_pad_count = if commits <= 3 || crown_fill > 0.0 {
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
            + (hash_u(seed, 8150 + j as u64) - 0.5) * 0.035)
            .clamp(0.12, 0.92);
        let anchor = trunk(t);
        let side = if j % 2 == 0 { 1.0 } else { -1.0 };
        let h = hash_u(seed, 8100 + j as u64);
        let taper = (1.05 - 0.50 * jf.powf(1.5)).clamp(0.52, 1.05);
        let size = (0.56 + 0.16 * h) * pad_scale * 0.90 * taper * (1.0 + 0.15 * old_t);
        let rx = 104.0 * size;
        let ry = 70.0 * size;
        let gap = (48.0 + 42.0 * hash_u(seed, 8200 + j as u64))
            * (1.0 + 0.35 * old_t)
            * pad_scale.max(0.65);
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
        let bw = (trunk_w0 * (0.10 + 0.04 * old_t)).clamp(0.9, 10.0);
        ribbons.push(ribbon(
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
            weight: decor_weight,
            branch: 0,
        });
    }

    if crown_fill > 0.0 {
        let limb_count = (4.0 + 4.0 * crown_fill).round().clamp(4.0, 8.0) as usize;
        for j in 0..limb_count {
            let jf = if limb_count <= 1 {
                0.5
            } else {
                j as f32 / (limb_count - 1) as f32
            };
            let side = if j % 2 == 0 { 1.0 } else { -1.0 };
            let h1 = hash_u(seed, 8500 + j as u64);
            let h2 = hash_u(seed, 8510 + j as u64);
            let h3 = hash_u(seed, 8520 + j as u64);
            let t = (0.24 + 0.64 * (j as f32 + 0.5) / limb_count as f32 + (h1 - 0.5) * 0.04)
                .clamp(0.18, 0.92);
            let anchor = trunk(t);
            let reach = height * (0.38 - 0.21 * jf) * (0.88 + 0.24 * h2);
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
                seed ^ 0x8500 ^ j as u64,
                (trunk_w0 * 0.024).clamp(1.0, 7.0),
            );
            let w0 = (trunk_w0 * (0.24 - 0.13 * jf)).max(2.4);
            let w1 = (w0 * 0.26).max(1.0);
            let role = if jf < 0.55 {
                WoodRole::Limb
            } else {
                WoodRole::Bough
            };
            let pad_rx = height * (0.185 - 0.07 * jf) * (0.90 + 0.18 * h1);
            let pad_ry = pad_rx * 0.54;
            let weight_base = ((commits as f32) * (0.22 - 0.08 * jf) + 2.0).max(2.0);
            let sub = if j + 2 < limb_count {
                let hs = hash_u(seed, 8600 + j as u64);
                let start = super::geom::sample_path(&path, 0.44 + 0.14 * hs);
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
                    seed ^ 0x8600 ^ j as u64,
                    (trunk_w0 * 0.012).clamp(0.8, 3.0),
                );
                Some((sub_tip, spath, w0))
            } else {
                None
            };
            ribbons.push(ribbon(path, w0, w1, 0.95, 0.96 - 0.02 * jf, role, 1, 0.0));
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
                if k == 2 && jf > 0.75 {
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
                ribbons.push(ribbon(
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

    // Apex pad.
    let top = trunk(1.0);
    let apex_size = if commits <= 2 {
        0.30
    } else {
        ((0.50 + 0.055 * (commits as f32).sqrt()).min(1.15)
            * pad_scale
            * 0.85
            * (1.0 + 0.20 * old_t))
            .max(0.34)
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
            * (1.0 + 0.25 * old_t)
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
    let ground_rx = (trunk_w0 * 2.2)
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
        if tip >= commits || chain_of[tip] == usize::MAX {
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
    let mut chain_nodes = Vec::with_capacity(chains.len());
    let mut chain_parent = Vec::with_capacity(chains.len());
    let mut chain_depth = Vec::with_capacity(chains.len());
    let mut chain_side = Vec::with_capacity(chains.len());
    let mut chain_girth = Vec::with_capacity(chains.len());
    for ch in chains.iter() {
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
        if c.kind != Kind::Merge
            || scene.chain_of.get(i).copied().unwrap_or(usize::MAX) == usize::MAX
        {
            continue;
        }
        for &p in c.parents.iter().skip(1) {
            if scene.chain_of.get(p).copied().unwrap_or(usize::MAX) != usize::MAX {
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
