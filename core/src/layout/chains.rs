// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use super::Dag;
use super::Kind;
use crate::geom::{GP, hash_u};

#[derive(Clone)]
pub(super) struct Chain {
    pub(super) nodes: Vec<usize>,
    pub(super) orig_len: usize,
    pub(super) parent: Option<usize>,
    pub(super) fork_commit: Option<usize>,
    pub(super) fork_idx: usize,
    pub(super) children: Vec<usize>,
    pub(super) depth: usize,
    pub(super) subtree: usize,
    pub(super) side: f32,
    pub(super) tip_dir: GP,
    pub(super) key: u64,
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
    let key = nodes
        .first()
        .and_then(|&n| dag.commits.get(n))
        .map(|c| c.key)
        .unwrap_or(0);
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
        key,
    });
}

pub(super) fn decompose(dag: &Dag) -> Vec<Chain> {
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
    heads.sort_unstable_by_key(|&a| std::cmp::Reverse(a));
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

pub(super) const KEEP_ALL_CHAINS: usize = 14;
pub(super) const MAX_DISPLAY_CHAINS: usize = 12;
pub(super) const MAX_DISPLAY_NODES: usize = 170;

fn chain_targets(lengths: &[usize]) -> Vec<usize> {
    lengths
        .iter()
        .enumerate()
        .map(|(i, &len)| len.min(if i == 0 { 16 } else { 10 }))
        .collect()
}

fn sample_chain_nodes(
    nodes: &[usize],
    important: &[bool],
    target: usize,
    dag: &Dag,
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
    let mut room = target.saturating_sub(2);
    let mut important_indices: Vec<usize> = (1..len - 1)
        .filter(|&i| important.get(i).copied().unwrap_or(false))
        .collect();
    if important_indices.len() > room {
        let priority = |i: usize| -> u64 {
            let key = nodes
                .get(i)
                .and_then(|&n| dag.commits.get(n))
                .map(|c| c.key)
                .unwrap_or(0);
            let mut x = key ^ 0x9E37_79B9_7F4A_7C15u64;
            x ^= x >> 30;
            x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x ^= x >> 27;
            x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^ (x >> 31)
        };
        important_indices.sort_by_key(|&i| (std::cmp::Reverse(priority(i)), i));
        important_indices.truncate(room);
    }
    important_indices.sort_unstable();
    for &i in &important_indices {
        keep[i] = true;
        room = room.saturating_sub(1);
    }
    let mut kept_indices: Vec<usize> = (0..len).filter(|&i| keep[i]).collect();
    while room > 0 {
        let mut widest: Option<(usize, usize)> = None;
        for pair in kept_indices.windows(2) {
            let span = pair[1] - pair[0];
            if span > 1 && widest.is_none_or(|(best, _)| span > best) {
                widest = Some((span, pair[0]));
            }
        }
        let Some((_, start)) = widest else {
            break;
        };
        let pos = kept_indices.partition_point(|&i| i <= start);
        let end = kept_indices[pos];
        let idx = start + (end - start) / 2;
        keep[idx] = true;
        kept_indices.insert(pos, idx);
        room -= 1;
    }
    let positions: Vec<usize> = (0..len).filter(|&i| keep[i]).collect();
    let sampled = positions.iter().map(|&i| nodes[i]).collect();
    (sampled, positions)
}

pub(super) fn simplify_chains(
    dag: &Dag,
    chains: Vec<Chain>,
    max_chains: usize,
    _max_nodes: usize,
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
        ar.cmp(&br)
            .then_with(|| chains[a].key.cmp(&chains[b].key))
            .then(a.cmp(&b))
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
    let mut old_ids: Vec<usize> = Vec::new();
    if selected[0] {
        old_ids.push(0);
    }
    let mut rest: Vec<usize> = (1..n).filter(|&i| selected[i]).collect();
    rest.sort_by_key(|&i| (chains[i].key, i));
    old_ids.extend(rest);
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
    for &old_i in old_ids.iter().skip(1) {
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
    let targets = chain_targets(&lengths);
    let mut old_positions: Vec<Vec<usize>> = Vec::with_capacity(new_chains.len());
    for i in 0..new_chains.len() {
        let target = targets[i].clamp(1, new_chains[i].nodes.len());
        let (sampled, positions) =
            sample_chain_nodes(&new_chains[i].nodes, &important[i], target, dag);
        new_chains[i].nodes = sampled;
        old_positions.push(positions);
    }
    let mut fallback = Vec::new();
    for i in 1..new_chains.len() {
        let old_i = old_ids[i];
        let mut attached = false;
        if let Some(old_p) = chains[old_i].parent
            && old_p < n
            && selected[old_p]
        {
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
        if !attached {
            fallback.push(i);
        }
    }
    if !fallback.is_empty() {
        let trunk_len = new_chains[0].nodes.len().max(1);
        let max_anchor = ((trunk_len - 1) as f32 * 0.68).round() as usize;
        for i in fallback {
            let fork_pos = if trunk_len <= 1 || max_anchor == 0 {
                0
            } else {
                let key = new_chains[i].key;
                let h = hash_u(0x9E37_79B9, key);
                ((h * (max_anchor + 1) as f32).floor() as usize)
                    .min(max_anchor)
                    .min(trunk_len - 1)
            };
            let fork_node = new_chains[0].nodes[fork_pos];
            new_chains[i].parent = Some(0);
            new_chains[i].fork_idx = fork_pos;
            new_chains[i].fork_commit = Some(fork_node);
            new_chains[0].children.push(i);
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
