use super::super::geom::GP;
use super::Dag;
use super::Kind;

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
    for (c, parent) in old_parent.iter_mut().enumerate() {
        if parent.is_none() {
            *parent = Some(usize::MAX);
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
        if new > 0
            && let Some(parent_old) = old_parent[old]
        {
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
        out.push(chain);
    }
    for c in 0..out.len() {
        if let Some(parent) = out[c].parent
            && !out[parent].children.contains(&c)
        {
            out[parent].children.push(c);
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

pub(super) const KEEP_ALL_CHAINS: usize = 14;
pub(super) const MAX_DISPLAY_CHAINS: usize = 12;
pub(super) const MAX_DISPLAY_NODES: usize = 170;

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
            if targets[i] > floor && best.is_none_or(|b| targets[i] > targets[b]) {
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
    for (i, keep_i) in keep.iter_mut().enumerate() {
        if important.get(i).copied().unwrap_or(false) && !*keep_i {
            *keep_i = true;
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

pub(super) fn simplify_chains(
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
