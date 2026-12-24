// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use super::chains::Chain;
use super::{BranchLabel, Kind, Scene};
use crate::geom::GP;

pub(super) fn build_branch_labels(
    scene: &Scene,
    commits: usize,
    chain_of: &[usize],
    commit_pos: &[GP],
) -> Vec<BranchLabel> {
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
    branch_labels
}

pub(super) fn build_key_commits(scene: &Scene, chains: &[Chain], commits: usize) -> Vec<bool> {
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
    key_commits
}
