#![allow(dead_code)]
use std::collections::{HashMap, HashSet};

use crate::git::{GraphEdgeKind, GraphNodeKind, GraphPage, GraphPosition, GraphState};

pub(crate) const ROW_SPACING: f32 = 64.0;
pub(crate) const NODE_RADIUS: f32 = 8.5;
const ROOT_CLUSTER_SPACING: f32 = 720.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TreePoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TreeBounds {
    pub min_x: f32,
    pub min_y: f32,
    pub max_x: f32,
    pub max_y: f32,
}

impl TreeBounds {
    pub(crate) fn point(point: TreePoint) -> Self {
        Self {
            min_x: point.x,
            min_y: point.y,
            max_x: point.x,
            max_y: point.y,
        }
    }

    pub(crate) fn expand(mut self, amount: f32) -> Self {
        self.min_x -= amount;
        self.min_y -= amount;
        self.max_x += amount;
        self.max_y += amount;
        self
    }

    pub(crate) fn include_point(&mut self, point: TreePoint) {
        self.min_x = self.min_x.min(point.x);
        self.min_y = self.min_y.min(point.y);
        self.max_x = self.max_x.max(point.x);
        self.max_y = self.max_y.max(point.y);
    }

    pub(crate) fn union(&mut self, other: Self) {
        self.min_x = self.min_x.min(other.min_x);
        self.min_y = self.min_y.min(other.min_y);
        self.max_x = self.max_x.max(other.max_x);
        self.max_y = self.max_y.max(other.max_y);
    }

    pub(crate) fn center(&self) -> TreePoint {
        TreePoint {
            x: (self.min_x + self.max_x) * 0.5,
            y: (self.min_y + self.max_y) * 0.5,
        }
    }

    pub(crate) fn width(&self) -> f32 {
        self.max_x - self.min_x
    }

    pub(crate) fn height(&self) -> f32 {
        self.max_y - self.min_y
    }

    pub(crate) fn intersects(&self, other: &Self) -> bool {
        self.max_x >= other.min_x
            && self.min_x <= other.max_x
            && self.max_y >= other.min_y
            && self.min_y <= other.max_y
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TreeBranchRoute {
    Direct,
    Backward,
    Continuation,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeLayoutNode {
    pub commit_id: String,
    pub subject: String,
    pub position: TreePoint,
    pub graph_position: GraphPosition,
    pub kind: GraphNodeKind,
    pub twig_anchor: TreePoint,
    pub branch_index: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeBranch {
    pub source_commit_id: String,
    pub target_parent_id: String,
    pub from_position: GraphPosition,
    pub to_position: Option<GraphPosition>,
    pub start: TreePoint,
    pub control1: TreePoint,
    pub control2: TreePoint,
    pub end: TreePoint,
    pub kind: GraphEdgeKind,
    pub route: TreeBranchRoute,
    pub bounds: TreeBounds,
    pub depth: usize,
    pub start_width: f32,
    pub end_width: f32,
    pub is_connector: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Limb {
    pub name: Option<String>,
    pub parent: Option<usize>,
    pub depth: usize,
    pub side: f32,
    pub fork_level: f32,
    pub tip_level: f32,
    pub girth_start: f32,
    pub girth_end: f32,
    pub path: Vec<TreePoint>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeBoundaryIndicator {
    pub parent_commit_id: String,
    pub lane: usize,
    pub point: TreePoint,
}

#[derive(Debug, Clone)]
struct RawCommit {
    id: String,
    row: usize,
    parents: Vec<String>,
    subject: String,
    kind: GraphNodeKind,
    graph_position: GraphPosition,
}

#[derive(Debug, Clone)]
struct PendingBranch {
    name: Option<String>,
    commits: Vec<String>,
    parent: Option<usize>,
    fork_commit: Option<String>,
}

#[derive(Debug, Clone, Copy)]
struct Core {
    parent: Option<usize>,
    fork_level: f32,
    tip_level: f32,
    fork_x: f32,
    fork_y: f32,
    side: f32,
    reach: f32,
    rise: f32,
    sway: f32,
    depth: usize,
    origin_x: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeLayout {
    pub bonsai: Option<crate::ui::bonsai::layout::Scene>,
    pub nodes: Vec<TreeLayoutNode>,
    pub branches: Vec<TreeBranch>,
    pub limbs: Vec<Limb>,
    pub indicators: Vec<TreeBoundaryIndicator>,
    pub bounds: TreeBounds,
    node_index: HashMap<String, usize>,
}

fn stable_hash(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn hash_unit(seed: &str, salt: u64) -> f32 {
    let h = stable_hash(seed) ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    ((h >> 33) & 0x7fff) as f32 / 32767.0
}

fn girth(depth: usize, row: f32) -> f32 {
    let level = match depth {
        0 => 4.5,
        1 => 1.2,
        2 => 0.8,
        _ => 0.58,
    };
    let row = row.max(0.0);
    let maturity = 0.72 + 0.48 * (row / (row + 22.0));
    level * maturity
}

fn root_cluster_offset(cluster: usize, half_width: f32) -> f32 {
    if cluster == 0 {
        return 0.0;
    }
    let spacing = ROOT_CLUSTER_SPACING.max(half_width * 3.0);
    let magnitude = ((cluster + 1) / 2) as f32 * spacing;
    if cluster % 2 == 1 {
        magnitude
    } else {
        -magnitude
    }
}

fn core_point(cores: &[Core], branch: usize, level: f32, max_level: f32) -> TreePoint {
    let core = cores[branch];
    if core.parent.is_none() {
        let span = max_level.max(1.0);
        let t = level / span;
        TreePoint {
            x: core.origin_x
                + core.sway * (0.58 * (t * 2.5 + 0.6).sin() + 0.30 * (t * 5.1 + 1.7).sin()),
            y: (max_level - level) * ROW_SPACING,
        }
    } else {
        let span = (core.tip_level - core.fork_level).max(1.0);
        let p = ((level - core.fork_level) / span).clamp(0.0, 1.0);
        let progress_x = 0.20 * p + 0.80 * (p * std::f32::consts::FRAC_PI_2).sin();
        let progress_y = 0.25 * p + 0.75 * p.powf(1.25);
        TreePoint {
            x: core.fork_x + core.side * core.reach * progress_x,
            y: core.fork_y - core.rise * progress_y,
        }
    }
}

impl TreeLayout {
    #[cfg(test)]
    pub(crate) fn build(pages: &[GraphPage], continuation: &GraphState) -> Self {
        Self::build_with_branches(pages, continuation, &[])
    }

    pub(crate) fn build_with_branches(
        pages: &[GraphPage],
        continuation: &GraphState,
        branches: &[(String, String)],
    ) -> Self {
        let _ = continuation;
        let mut meta: HashMap<&str, (GraphPosition, GraphNodeKind)> = HashMap::new();
        for page in pages {
            for node in &page.nodes {
                meta.insert(
                    node.commit_id.as_str(),
                    (
                        GraphPosition {
                            row: node.history_row,
                            lane: node.lane,
                        },
                        node.kind,
                    ),
                );
            }
        }
        let mut raw: Vec<RawCommit> = Vec::new();
        for page in pages {
            for row in &page.rows {
                let commit = &row.commit;
                let subject = commit.message.lines().next().unwrap_or("").trim();
                let parents = commit.parent_ids.clone();
                let kind = match (parents.len(), meta.get(commit.id.as_str())) {
                    (_, Some((_, kind))) => *kind,
                    (0, None) => GraphNodeKind::Root,
                    (1, None) => GraphNodeKind::Normal,
                    (_, None) => GraphNodeKind::Merge,
                };
                raw.push(RawCommit {
                    id: commit.id.clone(),
                    row: row.row,
                    parents,
                    subject: if subject.is_empty() {
                        "(no commit message)".to_owned()
                    } else {
                        subject.to_owned()
                    },
                    kind,
                    graph_position: GraphPosition {
                        row: row.row,
                        lane: row.lane,
                    },
                });
            }
        }
        raw.sort_by_key(|node| node.row);

        if raw.is_empty() {
            return Self {
                bonsai: None,
                nodes: Vec::new(),
                branches: Vec::new(),
                limbs: Vec::new(),
                indicators: Vec::new(),
                bounds: TreeBounds::point(TreePoint { x: 0.0, y: 0.0 }),
                node_index: HashMap::new(),
            };
        }
        use crate::ui::bonsai::layout::Kind as BKind;
        let n = raw.len();
        let id_to_index: HashMap<&str, usize> = raw
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.as_str(), i))
            .collect();
        let parents: Vec<Vec<usize>> = raw
            .iter()
            .map(|r| {
                r.parents
                    .iter()
                    .filter_map(|p| id_to_index.get(p.as_str()).copied())
                    .collect()
            })
            .collect();
        let kinds: Vec<BKind> = raw
            .iter()
            .map(|r| match r.parents.len() {
                0 => BKind::Root,
                1 => BKind::Normal,
                _ => BKind::Merge,
            })
            .collect();
        let head_index = 0usize;
        let shape_seed = crate::config::config().shape_seed;
        let seed = (stable_hash(&raw[0].id) ^ (n as u64).wrapping_mul(0x9E37_79B9))
            ^ shape_seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut branch_names: Vec<String> = Vec::new();
        let mut branch_tips: Vec<usize> = Vec::new();
        let (first_name, first_tip) = match branches.first() {
            Some((name, sha)) => match id_to_index.get(sha.as_str()) {
                Some(&tip) => (name.clone(), tip),
                None => (String::new(), head_index),
            },
            None => ("main".to_owned(), head_index),
        };
        branch_names.push(first_name);
        branch_tips.push(first_tip);
        for (name, sha) in branches.iter().skip(1) {
            if let Some(&tip) = id_to_index.get(sha.as_str()) {
                branch_names.push(name.clone());
                branch_tips.push(tip);
            }
        }
        let scene = crate::ui::bonsai::layout::build_bonsai(
            seed,
            head_index,
            &parents,
            &kinds,
            branch_names,
            branch_tips,
        );
        let tp = |p: crate::ui::bonsai::geom::GP| TreePoint { x: p.x, y: p.y };
        let nodes: Vec<TreeLayoutNode> = raw
            .iter()
            .enumerate()
            .map(|(i, r)| TreeLayoutNode {
                commit_id: r.id.clone(),
                subject: r.subject.clone(),
                position: tp(scene.commit_pos[i]),
                graph_position: r.graph_position,
                kind: r.kind,
                twig_anchor: tp(scene.commit_pos[i]),
                branch_index: scene
                    .chain_of
                    .get(i)
                    .copied()
                    .filter(|&cid| cid < scene.chain_nodes.len())
                    .unwrap_or(0),
            })
            .collect();
        let mut out_branches = Vec::new();
        for (i, r) in raw.iter().enumerate() {
            for (pi, &p) in parents[i].iter().enumerate() {
                let start = tp(scene.commit_pos[i]);
                let end = tp(scene.commit_pos[p]);
                let mid = TreePoint {
                    x: (start.x + end.x) * 0.5,
                    y: (start.y + end.y) * 0.5,
                };
                let mut bounds = TreeBounds::point(start);
                bounds.include_point(end);
                out_branches.push(TreeBranch {
                    source_commit_id: r.id.clone(),
                    target_parent_id: raw[p].id.clone(),
                    from_position: r.graph_position,
                    to_position: Some(raw[p].graph_position),
                    start,
                    control1: mid,
                    control2: mid,
                    end,
                    kind: if pi == 0 {
                        GraphEdgeKind::FirstParent
                    } else {
                        GraphEdgeKind::AdditionalParent
                    },
                    route: TreeBranchRoute::Direct,
                    bounds,
                    depth: scene
                        .chain_depth
                        .get(scene.chain_of[i])
                        .copied()
                        .unwrap_or(0),
                    start_width: 6.0,
                    end_width: 2.0,
                    is_connector: false,
                });
            }
        }
        let mut limbs: Vec<Limb> = Vec::new();
        let mut chain_names: HashMap<usize, String> = HashMap::new();
        for (bi, branch) in scene.dag.branches.iter().enumerate() {
            let tip = branch.tip;
            let cid = scene.chain_of.get(tip).copied().unwrap_or(usize::MAX);
            if cid >= scene.chain_nodes.len() {
                continue;
            }
            if let Some(name) = scene
                .dag
                .branch_names
                .get(bi)
                .filter(|name| !name.is_empty())
            {
                chain_names.entry(cid).or_insert_with(|| name.clone());
            }
        }
        for (cid, nodes_c) in scene.chain_nodes.iter().enumerate() {
            let depth = scene.chain_depth.get(cid).copied().unwrap_or(0);
            let girth = scene.chain_girth.get(cid).copied().unwrap_or((6.0, 1.0));
            limbs.push(Limb {
                name: chain_names.get(&cid).cloned(),
                parent: scene.chain_parent.get(cid).copied().flatten(),
                depth,
                side: scene.chain_side.get(cid).copied().unwrap_or(1.0),
                fork_level: 0.0,
                tip_level: 1.0,
                girth_start: girth.0,
                girth_end: girth.1,
                path: scene
                    .chain_paths
                    .get(cid)
                    .map(|p| p.iter().map(|&q| tp(q)).collect())
                    .unwrap_or_else(|| nodes_c.iter().map(|&i| nodes[i].position).collect()),
            });
        }
        let (min_x, min_y, max_x, max_y) = scene.bounds;
        let node_index = nodes
            .iter()
            .enumerate()
            .map(|(i, node)| (node.commit_id.clone(), i))
            .collect();
        Self {
            bonsai: Some(scene),
            nodes,
            branches: out_branches,
            limbs,
            indicators: Vec::new(),
            bounds: TreeBounds {
                min_x,
                min_y,
                max_x,
                max_y,
            },
            node_index,
        }
    }

    pub(crate) fn node(&self, commit_id: &str) -> Option<&TreeLayoutNode> {
        self.node_index
            .get(commit_id)
            .and_then(|&index| self.nodes.get(index))
    }

    pub(crate) fn nodes_in_y_range(&self, min_y: f32, max_y: f32) -> std::ops::Range<usize> {
        let start = self.nodes.partition_point(|node| node.position.y < min_y);
        let end = self.nodes.partition_point(|node| node.position.y <= max_y);
        start..end
    }

    pub(crate) fn branches_in_bounds(&self, bounds: &TreeBounds, out: &mut Vec<usize>) {
        out.clear();
        for (index, branch) in self.branches.iter().enumerate() {
            if branch.bounds.intersects(bounds) {
                out.push(index);
            }
        }
    }

    pub(crate) fn nearest_node(
        &self,
        point: TreePoint,
        max_distance: f32,
    ) -> Option<&TreeLayoutNode> {
        if max_distance <= 0.0 {
            return None;
        }
        let mut best: Option<(usize, f32)> = None;
        let hidden = self.bonsai.as_ref().map(|scene| &scene.chain_of);
        for (index, node) in self.nodes.iter().enumerate() {
            if hidden.and_then(|chains| chains.get(index)).copied() == Some(usize::MAX) {
                continue;
            }
            let dx = node.position.x - point.x;
            let dy = node.position.y - point.y;
            let d = dx * dx + dy * dy;
            if d <= max_distance * max_distance && best.map_or(true, |(_, bd)| d < bd) {
                best = Some((index, d));
            }
        }
        best.map(|(index, _)| &self.nodes[index])
    }
}

fn claim_chain(
    tip: &str,
    bid: usize,
    raw: &[RawCommit],
    by_id: &HashMap<String, usize>,
    owner: &mut HashMap<String, usize>,
) -> Vec<String> {
    let mut chain = Vec::new();
    let mut current = Some(tip.to_owned());
    while let Some(id) = current {
        if owner.contains_key(&id) {
            break;
        }
        let Some(&index) = by_id.get(&id) else {
            break;
        };
        owner.insert(id.clone(), bid);
        chain.push(id.clone());
        current = raw[index].parents.first().cloned();
    }
    chain
}

fn can_reach(from: &str, to: &str, raw: &[RawCommit], by_id: &HashMap<String, usize>) -> bool {
    if from == to {
        return true;
    }
    let mut stack = vec![from.to_owned()];
    let mut seen: HashSet<String> = HashSet::new();
    while let Some(id) = stack.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(&index) = by_id.get(&id) else {
            continue;
        };
        for parent in &raw[index].parents {
            if parent == to {
                return true;
            }
            if by_id.contains_key(parent) && !seen.contains(parent) {
                stack.push(parent.clone());
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{Commit, GraphState};

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.to_owned(),
            author_name: "Author".to_owned(),
            author_email: "author@example.com".to_owned(),
            author_timestamp: 1_700_000_000,
            committer_name: "Author".to_owned(),
            committer_email: "author@example.com".to_owned(),
            timestamp: 1_700_000_000,
            message: format!("commit {id}\n"),
            parent_ids: parents.iter().map(|parent| (*parent).to_owned()).collect(),
        }
    }

    fn layout(commits: Vec<Commit>, branches: &[(String, String)]) -> TreeLayout {
        let page = GraphState::new().layout_page(commits);
        let state = GraphState::new();
        TreeLayout::build_with_branches(&[page], &state, branches)
    }

    #[test]
    fn linear_history_spreads_sideways_with_all_edges() {
        let commits = (0..10)
            .rev()
            .map(|index| {
                let id = format!("c{index}");
                if index == 0 {
                    commit(&id, &[])
                } else {
                    let parent = format!("c{}", index - 1);
                    commit(&id, &[&parent])
                }
            })
            .collect();
        let layout = layout(commits, &[("main".to_owned(), "c9".to_owned())]);
        assert_eq!(layout.nodes.len(), 10);
        assert_eq!(layout.branches.len(), 9);
        let min_x = layout
            .nodes
            .iter()
            .map(|node| node.position.x)
            .fold(f32::INFINITY, f32::min);
        let max_x = layout
            .nodes
            .iter()
            .map(|node| node.position.x)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(max_x - min_x > 60.0);
        assert!(layout.branches.iter().all(|branch| {
            branch.kind == GraphEdgeKind::FirstParent
                && branch.start == layout.node(&branch.source_commit_id).unwrap().position
                && branch.end == layout.node(&branch.target_parent_id).unwrap().position
        }));
    }

    #[test]
    fn stacked_branches_get_their_own_limbs_and_commits() {
        let commits = vec![
            commit("D", &["C"]),
            commit("C", &["B"]),
            commit("B", &["A"]),
            commit("A", &["R"]),
            commit("R", &[]),
        ];
        let branches = vec![
            ("main".to_owned(), "R".to_owned()),
            ("develop/M1".to_owned(), "A".to_owned()),
            ("develop/M2".to_owned(), "C".to_owned()),
            ("develop/M3".to_owned(), "D".to_owned()),
        ];
        let layout = layout(commits, &branches);
        let scene = layout.bonsai.as_ref().unwrap();
        let label_pairs: Vec<(String, String)> = scene
            .branch_labels
            .iter()
            .map(|label| {
                (
                    label.name.clone(),
                    layout.nodes[label.commit].commit_id.clone(),
                )
            })
            .collect();
        for (name, tip) in &branches {
            assert!(
                label_pairs
                    .iter()
                    .any(|(label, commit)| label == name && commit == tip),
                "missing label {name} at {tip}: {label_pairs:?}"
            );
        }
        assert_eq!(label_pairs.len(), branches.len());
        for name in ["main", "develop/M1", "develop/M2", "develop/M3"] {
            assert_eq!(
                layout
                    .limbs
                    .iter()
                    .filter(|limb| limb.name.as_deref() == Some(name))
                    .count(),
                1,
                "limb {name}"
            );
        }
        let limb_of = |id: &str| layout.node(id).unwrap().branch_index;
        let main_limb = layout
            .limbs
            .iter()
            .position(|limb| limb.name.as_deref() == Some("main"))
            .unwrap();
        assert_eq!(limb_of("R"), main_limb);
        assert_ne!(limb_of("A"), limb_of("R"));
        assert_ne!(limb_of("C"), limb_of("A"));
        assert_eq!(limb_of("B"), limb_of("C"));
        assert_ne!(limb_of("D"), limb_of("C"));
        let m1 = layout.node("A").unwrap().branch_index;
        let m2 = layout.node("C").unwrap().branch_index;
        let m3 = layout.node("D").unwrap().branch_index;
        let main = layout.node("R").unwrap().branch_index;
        assert_eq!(layout.limbs[m1].parent, Some(main));
        assert_eq!(layout.limbs[m2].parent, Some(m1));
        assert_eq!(layout.limbs[m3].parent, Some(m2));
    }

    #[test]
    fn long_stacked_branch_keeps_default_trunk_and_each_branch_limb() {
        let mut commits = Vec::new();
        for index in (0..=8).rev() {
            let id = format!("c{index}");
            if index == 0 {
                commits.push(commit(&id, &[]));
            } else {
                let parent = format!("c{}", index - 1);
                commits.push(commit(&id, &[&parent]));
            }
        }
        let branches = vec![
            ("main".to_owned(), "c0".to_owned()),
            ("develop/M1".to_owned(), "c1".to_owned()),
            ("develop/M2".to_owned(), "c6".to_owned()),
            ("develop/M3".to_owned(), "c8".to_owned()),
        ];
        let layout = layout(commits, &branches);
        let scene = layout.bonsai.as_ref().unwrap();
        assert_eq!(scene.chain_nodes[0].len(), 1);
        assert_eq!(layout.limbs[0].name.as_deref(), Some("main"));
        assert_eq!(
            scene.chain_nodes[layout.node("c6").unwrap().branch_index].len(),
            5
        );
        for (name, tip) in &branches {
            assert!(
                scene.branch_labels.iter().any(
                    |label| label.name == *name && layout.nodes[label.commit].commit_id == *tip
                ),
                "label {name} at {tip}"
            );
            let limb = layout.node(tip).unwrap().branch_index;
            assert_eq!(layout.limbs[limb].name.as_deref(), Some(name.as_str()));
        }
    }

    #[test]
    fn named_branch_gets_its_own_limb_rooted_in_parent_branch() {
        let commits = vec![
            commit("M", &["A", "B"]),
            commit("A", &["Base"]),
            commit("B", &["Base"]),
            commit("Base", &[]),
        ];
        let branches = vec![
            ("main".to_owned(), "M".to_owned()),
            ("develop/M2".to_owned(), "B".to_owned()),
        ];
        let layout = layout(commits, &branches);
        assert_eq!(layout.nodes.len(), 4);
        assert_eq!(layout.branches.len(), 4);
        let main_limb = layout
            .limbs
            .iter()
            .position(|limb| limb.name.as_deref() == Some("main"))
            .unwrap();
        let branch_limb = layout
            .limbs
            .iter()
            .position(|limb| limb.name.as_deref() == Some("develop/M2"))
            .unwrap();
        assert_ne!(main_limb, branch_limb);
        assert_eq!(layout.limbs[branch_limb].parent, Some(main_limb));
        assert!(layout.limbs[branch_limb].depth >= 1);
        assert_ne!(
            layout.node("B").unwrap().branch_index,
            layout.node("M").unwrap().branch_index
        );
    }

    #[test]
    fn huge_partial_history_compacts_into_one_readable_tree() {
        let mut commits = Vec::new();
        for i in (0..60).rev() {
            let id = format!("m{i}");
            if i == 0 {
                commits.push(commit(&id, &[]));
            } else {
                let parent = format!("m{}", i - 1);
                commits.push(commit(&id, &[&parent]));
            }
        }
        for branch in 0..24 {
            let base = branch % 55;
            let mut parent = format!("m{base}");
            for step in 0..4 {
                let id = format!("s{branch}_{step}");
                commits.push(commit(&id, &[&parent]));
                parent = id;
            }
        }
        let layout = layout(commits, &[("main".to_owned(), "m59".to_owned())]);
        let scene = layout.bonsai.as_ref().unwrap();
        assert_eq!(scene.chain_nodes.len(), 12);
        assert!(scene.chain_nodes.iter().map(Vec::len).sum::<usize>() <= 170);
        assert_eq!(
            scene
                .chain_depth
                .iter()
                .filter(|&&depth| depth == 0)
                .count(),
            1
        );
        for depth in &scene.chain_depth {
            assert!(*depth < scene.chain_nodes.len());
        }
        for limb in &layout.limbs {
            if let Some(parent) = limb.parent {
                assert!(parent < layout.limbs.len());
            }
        }
        let (min_x, min_y, max_x, max_y) = scene.bounds;
        assert!(min_x.is_finite() && max_x.is_finite());
        assert!(max_x - min_x < 4000.0);
        assert!(max_y - min_y < 4000.0);
        for node in &layout.nodes {
            assert!(node.branch_index < layout.limbs.len());
        }
    }

    #[test]
    fn huge_linear_history_is_sampled_to_a_bounded_height() {
        let commits: Vec<_> = (0..320)
            .rev()
            .map(|i| {
                let id = format!("c{i}");
                if i == 0 {
                    commit(&id, &[])
                } else {
                    let parent = format!("c{}", i - 1);
                    commit(&id, &[&parent])
                }
            })
            .collect();
        let layout = layout(commits, &[("main".to_owned(), "c319".to_owned())]);
        let scene = layout.bonsai.as_ref().unwrap();
        assert_eq!(scene.chain_nodes.len(), 1);
        assert!(scene.chain_nodes[0].len() <= 40);
        let (_, min_y, _, max_y) = scene.bounds;
        assert!(max_y - min_y < 3000.0);
    }
}
