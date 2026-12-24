// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod chains;
mod foliage;
mod ground;
mod labels;
pub(crate) mod place_all;
mod ribbons;
mod roots;
mod trunk;

use crate::geom::GP;
use crate::scale::{tree_maturity, tree_scale};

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
    pub key: u64,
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
pub struct Leaf {
    pub base: GP,
    pub tip: GP,
    pub width: f32,
    pub branch: usize,
    pub weight: f32,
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
    pub leaves: Vec<Leaf>,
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

pub fn layout_scene(scene: &mut Scene) {
    let seed = scene.dag.seed;
    let commits = scene.dag.commits.len();
    let mut chains = chains::simplify_chains(
        &scene.dag,
        chains::decompose(&scene.dag),
        chains::MAX_DISPLAY_CHAINS,
        chains::MAX_DISPLAY_NODES,
    );
    for ch in &mut chains {
        ch.key = ch
            .nodes
            .first()
            .and_then(|&n| scene.dag.commits.get(n))
            .map(|c| c.key)
            .unwrap_or(0);
    }
    let main_len = chains[0].nodes.len();
    let max_chain_len = chains
        .iter()
        .map(|c| c.nodes.len())
        .max()
        .unwrap_or(main_len);
    let skeleton_len = main_len.max(max_chain_len);
    let maturity = tree_maturity(commits);
    let m30 = tree_maturity(30);
    let small = 1.0 - smoothstep(0.40, m30, maturity);
    let real_branches = chains.len().saturating_sub(1);
    let scale = tree_scale(commits, real_branches);
    let height = scale.height;
    let sway = if maturity >= m30 {
        0.75
    } else {
        let sway_t = (maturity / m30).clamp(0.0, 1.0);
        0.75 * (0.03 + 0.97 * smoothstep(0.0, 1.0, sway_t))
    };
    let old_t = maturity;
    let trunk_w0 = scale.trunk_width.max(1.5);
    let trunk = |t: f32| GP::new(height * sway * trunk::trunk_shape(t, seed), -height * t);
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
    for (i, &node) in chains[0].nodes.iter().enumerate() {
        let frac = if commits == 1 {
            1.0
        } else if m == 1 {
            0.88
        } else {
            0.06 + 0.88 * i as f32 / (m - 1) as f32
        };
        let p = trunk::sample_polyline(&main_path, &main_cum, main_total * frac);
        commit_pos[node] = p;
        init[node] = p;
        fixed[node] = true;
    }
    trunk::place_chain_children(0, &mut chains, &mut commit_pos, &mut init, seed, height);
    let mut active = vec![false; commits];
    for ch in &chains {
        for &node in &ch.nodes {
            active[node] = true;
        }
    }
    let commit_keys: Vec<u64> = scene.dag.commits.iter().map(|c| c.key).collect();
    trunk::resolve_collisions(&mut commit_pos, &fixed, &init, &active, seed, &commit_keys);
    trunk::enforce_separation(&mut commit_pos, &fixed, &active, seed, &commit_keys);
    let mut chain_of = vec![usize::MAX; commits];
    for (cid, ch) in chains.iter().enumerate() {
        for &node in &ch.nodes {
            chain_of[node] = cid;
        }
    }

    // Final branch paths through resolved commit positions.
    let paths = ribbons::build_paths(&chains, &commit_pos, &main_path);
    let ground_ry = (trunk_w0 * 0.45).clamp(6.0, 80.0);
    let density_pad = if chains.len() > 4 {
        (50.0 / (50.0 + chains.len() as f32)).sqrt().max(0.28)
    } else {
        1.0
    };
    let pad_scale = (scale.pad_radius / 70.0) * density_pad;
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
    let mut ribbons =
        ribbons::build_wood_ribbons(&chains, &paths, height, trunk_w0, old_t, commits, ground_ry);

    // Foliage pads. Large or narrow crowns get procedural boughs so every
    // repository reads as a full, tiered bonsai silhouette.
    let (pads, leaves, foliage_ribbons) = foliage::build_foliage(
        seed,
        commits,
        &chains,
        &commit_pos,
        &trunk,
        pad_scale,
        crown_fill,
        old_t,
        skeleton_len,
        trunk_w0,
        height,
        maturity,
        scale.pad_radius,
        small,
    );
    ribbons.extend(foliage_ribbons);

    // Root depth and reach follow the whole above-ground tree size.
    let roots = roots::build_roots(
        seed,
        commits,
        &ribbons,
        &pads,
        height,
        trunk_w0,
        ground_ry,
        scale.root_depth,
        maturity,
        chains[0].key,
    );
    let ground_rx = roots::ground_radius(&roots, trunk_w0);

    // Ground with grass and pebbles scaled to the root zone.
    let ground = ground::build_ground(seed, ground_rx, ground_ry);

    // Branch labels attached to actual reference tip commits.
    let branch_labels = labels::build_branch_labels(scene, commits, &chain_of, &commit_pos);

    // Key leaf commits: tips of the heaviest chains (plus all tips for small trees).
    let key_commits = labels::build_key_commits(scene, &chains, commits);

    // Bounds.
    let (min_x, min_y, max_x, max_y) = ground::scene_bounds(
        &commit_pos,
        &ribbons,
        &roots,
        &pads,
        &leaves,
        ground_rx,
        ground_ry,
    );

    scene.commit_pos = commit_pos;
    scene.key_commits = key_commits;
    scene.branch_labels = branch_labels;
    scene.pads = pads;
    scene.leaves = leaves;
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

pub(crate) fn commit_branch_indices(scene: &Scene) -> Vec<usize> {
    let n = scene.dag.commits.len();
    if n == 0 {
        return Vec::new();
    }
    let full = chains::decompose(&scene.dag);
    let mut node_chain = vec![0usize; n];
    for (cid, chain) in full.iter().enumerate() {
        for &node in &chain.nodes {
            if node < n {
                node_chain[node] = cid;
            }
        }
    }
    let mut chain_branch = vec![usize::MAX; full.len()];
    for (bi, branch) in scene.dag.branches.iter().enumerate() {
        if branch.tip < n {
            let cid = node_chain[branch.tip];
            if chain_branch[cid] == usize::MAX {
                chain_branch[cid] = bi;
            }
        }
    }
    for cid in 0..full.len() {
        let mut cur = cid;
        for _ in 0..=full.len() {
            if chain_branch[cur] != usize::MAX {
                break;
            }
            if let Some(parent) = full[cur].parent {
                cur = parent;
            } else {
                chain_branch[cur] = 0;
                break;
            }
        }
        if chain_branch[cur] == usize::MAX {
            chain_branch[cur] = 0;
        }
        let branch = chain_branch[cur];
        if chain_branch[cid] == usize::MAX {
            chain_branch[cid] = branch;
        }
    }
    node_chain
        .into_iter()
        .map(|cid| {
            let branch = chain_branch[cid];
            if branch == usize::MAX { 0 } else { branch }
        })
        .collect()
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
    let keys: Vec<u64> = (0..parents.len() as u64).collect();
    build_bonsai_with_keys(seed, head, parents, kinds, branch_names, branch_tips, &keys)
}

pub fn build_bonsai_with_keys(
    seed: u64,
    head: usize,
    parents: &[Vec<usize>],
    kinds: &[Kind],
    branch_names: Vec<String>,
    branch_tips: Vec<usize>,
    keys: &[u64],
) -> Scene {
    let commits = parents
        .iter()
        .enumerate()
        .map(|(i, ps)| DagCommit {
            parents: ps.clone(),
            branch: 0,
            is_head: i == head,
            kind: kinds[i],
            key: keys.get(i).copied().unwrap_or(i as u64),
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
        leaves: Vec::new(),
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

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_branch_indices_cover_normal_commits() {
        let parents = vec![vec![1, 2], vec![3], vec![3], vec![]];
        let kinds = [Kind::Merge, Kind::Normal, Kind::Normal, Kind::Root];
        let scene = build_bonsai(
            42,
            0,
            &parents,
            &kinds,
            vec!["main".to_owned(), "feature".to_owned()],
            vec![0, 2],
        );
        let branches = commit_branch_indices(&scene);
        assert_eq!(branches, vec![0, 0, 1, 0]);
    }
}
