use std::collections::HashMap;

use crate::git::{BranchKind, FullHistory, GraphEdgeKind, GraphNodeKind, GraphPosition, Head};
use crate::history_state::RepositoryInfo;

#[cfg(test)]
pub(crate) const NODE_RADIUS: f32 = 8.5;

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

    pub(crate) fn include_point(&mut self, point: TreePoint) {
        self.min_x = self.min_x.min(point.x);
        self.min_y = self.min_y.min(point.y);
        self.max_x = self.max_x.max(point.x);
        self.max_y = self.max_y.max(point.y);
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

pub(crate) const LABEL_DEFAULT: u8 = 1;
pub(crate) const LABEL_LOCAL: u8 = 2;
pub(crate) const LABEL_REMOTE: u8 = 3;
pub(crate) const LABEL_TAG: u8 = 4;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeLabel {
    pub name: String,
    pub commit_id: String,
    pub position: TreePoint,
    pub priority: u8,
    pub branch_index: u32,
    pub side: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeLayout {
    pub bonsai: Option<crate::ui::bonsai::layout::Scene>,
    pub nodes: Vec<TreeLayoutNode>,
    pub branches: Vec<TreeBranch>,
    pub limbs: Vec<Limb>,
    pub indicators: Vec<TreeBoundaryIndicator>,
    pub labels: Vec<TreeLabel>,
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

impl TreeLayout {
    pub(crate) fn build_from_repository(
        repository: &RepositoryInfo,
        history: &FullHistory,
    ) -> Self {
        let head_sha = match &repository.head {
            Head::Branch { commit, .. } | Head::Detached { commit } => commit.clone(),
            Head::Unborn { .. } => String::new(),
        };
        let main_name = match &repository.head {
            Head::Branch { name, .. } => name.clone(),
            Head::Unborn { branch } => branch.clone(),
            _ => String::new(),
        };
        let local_branches: Vec<_> = repository
            .branches
            .iter()
            .filter(|branch| branch.kind == BranchKind::Local)
            .collect();
        let remote_branches: Vec<_> = repository
            .branches
            .iter()
            .filter(|branch| branch.kind == BranchKind::Remote)
            .collect();
        let default_branch = local_branches
            .iter()
            .find(|branch| branch.name == "main")
            .or_else(|| local_branches.iter().find(|branch| branch.name == "master"))
            .or_else(|| {
                local_branches
                    .iter()
                    .find(|branch| branch.name == main_name)
            })
            .or_else(|| local_branches.first())
            .or_else(|| {
                remote_branches.iter().find(|branch| {
                    branch.name.split_once('/').map(|(_, tail)| tail) == Some("main")
                })
            })
            .or_else(|| {
                remote_branches.iter().find(|branch| {
                    branch.name.split_once('/').map(|(_, tail)| tail) == Some("master")
                })
            });
        let mut branch_pairs: Vec<(String, String)> = Vec::new();
        let mut branch_priorities: Vec<u8> = Vec::new();
        if let Some(branch) = default_branch {
            let name = branch
                .name
                .split_once('/')
                .map(|(_, tail)| tail)
                .filter(|_| branch.kind == BranchKind::Remote)
                .unwrap_or(&branch.name)
                .to_owned();
            branch_pairs.push((name, branch.commit.clone()));
            branch_priorities.push(LABEL_DEFAULT);
        } else if !head_sha.is_empty() {
            let name = if main_name.is_empty() {
                "HEAD".to_owned()
            } else {
                main_name
            };
            branch_pairs.push((name, head_sha.clone()));
            branch_priorities.push(LABEL_DEFAULT);
        }
        for branch in &local_branches {
            if branch_pairs.first().map(|(name, _)| name.as_str()) != Some(branch.name.as_str()) {
                branch_pairs.push((branch.name.clone(), branch.commit.clone()));
                branch_priorities.push(LABEL_LOCAL);
            }
        }
        for branch in &remote_branches {
            if branch.name.ends_with("/HEAD") {
                continue;
            }
            let display = branch
                .name
                .split_once('/')
                .map(|(_, tail)| tail.to_owned())
                .unwrap_or_else(|| branch.name.clone());
            let duplicate = branch_pairs.iter().any(|(name, commit)| {
                commit == &branch.commit && (name == &display || name == &branch.name)
            });
            if duplicate {
                continue;
            }
            let name = if branch_pairs.iter().any(|(name, _)| name == &display) {
                branch.name.clone()
            } else {
                display
            };
            branch_pairs.push((name, branch.commit.clone()));
            branch_priorities.push(LABEL_REMOTE);
        }
        let tags = repository
            .tags
            .iter()
            .map(|(name, commit)| (name.clone(), commit.clone()))
            .collect::<Vec<_>>();
        Self::build_from_history_with_labels(
            history,
            &head_sha,
            &branch_pairs,
            &branch_priorities,
            &tags,
        )
    }

    #[cfg(test)]
    pub(crate) fn build_from_history(
        history: &FullHistory,
        head_id: &str,
        branches: &[(String, String)],
    ) -> Self {
        let priorities: Vec<u8> = (0..branches.len())
            .map(|index| {
                if index == 0 {
                    LABEL_DEFAULT
                } else {
                    LABEL_LOCAL
                }
            })
            .collect();
        Self::build_from_history_with_labels(history, head_id, branches, &priorities, &[])
    }

    fn build_from_history_with_labels(
        history: &FullHistory,
        head_id: &str,
        branches: &[(String, String)],
        branch_priorities: &[u8],
        tags: &[(String, String)],
    ) -> Self {
        let n = history.commits.len();
        if n == 0 {
            return Self {
                bonsai: None,
                nodes: Vec::new(),
                branches: Vec::new(),
                limbs: Vec::new(),
                indicators: Vec::new(),
                labels: Vec::new(),
                bounds: TreeBounds::point(TreePoint { x: 0.0, y: 0.0 }),
                node_index: HashMap::new(),
            };
        }
        use crate::ui::bonsai::layout::Kind as BKind;
        let ids: Vec<String> = history
            .commits
            .iter()
            .map(|commit| commit.id.to_string())
            .collect();
        let id_to_index: HashMap<&str, usize> = ids
            .iter()
            .enumerate()
            .map(|(index, id)| (id.as_str(), index))
            .collect();
        let parents: Vec<Vec<usize>> = history
            .commits
            .iter()
            .map(|commit| {
                let start = commit.first_parent as usize;
                let end = start + commit.parent_count as usize;
                history.parents[start..end]
                    .iter()
                    .map(|&parent| parent as usize)
                    .collect()
            })
            .collect();
        let kinds: Vec<BKind> = parents
            .iter()
            .map(|ps| match ps.len() {
                0 => BKind::Root,
                1 => BKind::Normal,
                _ => BKind::Merge,
            })
            .collect();
        let head_index = id_to_index.get(head_id).copied().unwrap_or(0);
        let shape_seed = crate::config::config().shape_seed;
        let root_idx = parents
            .iter()
            .enumerate()
            .filter(|(_, ps)| ps.is_empty())
            .min_by(|(a, _), (b, _)| {
                history.commits[*a]
                    .time
                    .cmp(&history.commits[*b].time)
                    .then_with(|| ids[*a].cmp(&ids[*b]))
            })
            .map(|(i, _)| i)
            .or_else(|| {
                (0..n).min_by(|&a, &b| {
                    history.commits[a]
                        .time
                        .cmp(&history.commits[b].time)
                        .then_with(|| ids[a].cmp(&ids[b]))
                })
            })
            .unwrap_or(0);
        let root_id = ids.get(root_idx).map(String::as_str).unwrap_or("");
        let seed = stable_hash(root_id) ^ shape_seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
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
        let keys: Vec<u64> = ids.iter().map(|id| stable_hash(id)).collect();
        let scene = crate::ui::bonsai::layout::build_bonsai_with_keys(
            seed,
            head_index,
            &parents,
            &kinds,
            branch_names,
            branch_tips,
            &keys,
        );
        let all_positions = crate::ui::bonsai::layout::place_all::place_all(history, &scene, seed);
        let tp = |p: crate::ui::bonsai::geom::GP| TreePoint { x: p.x, y: p.y };
        let pos_of = |i: usize| {
            all_positions
                .get(i)
                .copied()
                .unwrap_or_else(|| scene.commit_pos.get(i).copied().unwrap_or_default())
        };
        let node_kinds: Vec<GraphNodeKind> = parents
            .iter()
            .map(|ps| match ps.len() {
                0 => GraphNodeKind::Root,
                1 => GraphNodeKind::Normal,
                _ => GraphNodeKind::Merge,
            })
            .collect();
        let graph_positions: Vec<GraphPosition> =
            (0..n).map(|row| GraphPosition { row, lane: 0 }).collect();
        let commit_branches = crate::ui::bonsai::layout::commit_branch_indices(&scene);
        let nodes: Vec<TreeLayoutNode> = (0..n)
            .map(|i| TreeLayoutNode {
                commit_id: ids[i].clone(),
                subject: String::new(),
                position: tp(pos_of(i)),
                graph_position: graph_positions[i],
                kind: node_kinds[i],
                twig_anchor: tp(pos_of(i)),
                branch_index: commit_branches.get(i).copied().unwrap_or(0),
            })
            .collect();
        let mut out_branches = Vec::new();
        for i in 0..n {
            for (pi, &p) in parents[i].iter().enumerate() {
                let start = tp(pos_of(i));
                let end = tp(pos_of(p));
                let mid = TreePoint {
                    x: (start.x + end.x) * 0.5,
                    y: (start.y + end.y) * 0.5,
                };
                let mut bounds = TreeBounds::point(start);
                bounds.include_point(end);
                out_branches.push(TreeBranch {
                    source_commit_id: ids[i].clone(),
                    target_parent_id: ids[p].clone(),
                    from_position: graph_positions[i],
                    to_position: Some(graph_positions[p]),
                    start,
                    control1: mid,
                    control2: mid,
                    end,
                    kind: if pi == 0 {
                        GraphEdgeKind::FirstParent
                    } else {
                        GraphEdgeKind::AdditionalParent
                    },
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
        let mut labels: Vec<TreeLabel> = Vec::new();
        for (index, (name, sha)) in branches.iter().enumerate() {
            let Some(&node_idx) = id_to_index.get(sha.as_str()) else {
                continue;
            };
            let Some(node) = nodes.get(node_idx) else {
                continue;
            };
            labels.push(TreeLabel {
                name: name.clone(),
                commit_id: node.commit_id.clone(),
                position: node.position,
                priority: branch_priorities.get(index).copied().unwrap_or(LABEL_LOCAL),
                branch_index: node.branch_index as u32,
                side: if node.position.x >= 0.0 { 1.0 } else { -1.0 },
            });
        }
        for (name, sha) in tags {
            let Some(&node_idx) = id_to_index.get(sha.as_str()) else {
                continue;
            };
            let Some(node) = nodes.get(node_idx) else {
                continue;
            };
            labels.push(TreeLabel {
                name: name.clone(),
                commit_id: node.commit_id.clone(),
                position: node.position,
                priority: LABEL_TAG,
                branch_index: node.branch_index as u32,
                side: if node.position.x >= 0.0 { 1.0 } else { -1.0 },
            });
        }
        labels.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then_with(|| a.name.cmp(&b.name))
        });
        Self {
            bonsai: Some(scene),
            nodes,
            branches: out_branches,
            limbs,
            indicators: Vec::new(),
            labels,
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

    #[cfg(test)]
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
            if d <= max_distance * max_distance && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((index, d));
            }
        }
        best.map(|(index, _)| &self.nodes[index])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::CompactCommit;

    fn oid(byte: u8) -> gix::ObjectId {
        gix::ObjectId::from_hex(format!("{:040x}", byte).as_bytes()).unwrap()
    }

    fn compact(byte: u8, time: i64, first_parent: u32, parent_count: u16) -> CompactCommit {
        CompactCommit {
            id: oid(byte),
            time,
            author: 0,
            first_parent,
            parent_count,
        }
    }

    #[test]
    fn full_history_layout_handles_branch_newer_than_head() {
        let future = oid(1);
        let head = oid(2);
        let history = FullHistory {
            commits: vec![
                compact(1, 100, 0, 1),
                compact(2, 200, 1, 1),
                compact(3, 300, 2, 0),
            ],
            parents: vec![1, 2],
            authors: vec!["Author <author@example.com>".to_owned()],
            refs: vec![("future".to_owned(), 0), ("main".to_owned(), 1)],
        };
        let layout = TreeLayout::build_from_history(
            &history,
            &head.to_string(),
            &[
                ("main".to_owned(), head.to_string()),
                ("future".to_owned(), future.to_string()),
            ],
        );
        let scene = layout.bonsai.as_ref().unwrap();
        assert_eq!(scene.dag.head, 1);
        assert_eq!(layout.nodes.len(), 3);
        for (index, commit) in scene.dag.commits.iter().enumerate() {
            for &parent in &commit.parents {
                assert!(parent > index, "parent {parent} must follow child {index}");
            }
        }
        assert!(
            scene
                .commit_pos
                .iter()
                .all(|p| p.x.is_finite() && p.y.is_finite())
        );
        assert!(layout.node(&head.to_string()).is_some());
        assert!(layout.node(&future.to_string()).is_some());
    }

    #[test]
    fn full_history_layout_ignores_bad_commit_dates_for_topology() {
        let head = oid(10);
        let parent = oid(11);
        let root = oid(12);
        let history = FullHistory {
            commits: vec![
                compact(10, 100, 0, 1),
                compact(11, 900, 1, 1),
                compact(12, 50, 2, 0),
            ],
            parents: vec![1, 2],
            authors: vec!["Author <author@example.com>".to_owned()],
            refs: vec![("main".to_owned(), 0)],
        };
        let layout = TreeLayout::build_from_history(
            &history,
            &head.to_string(),
            &[("main".to_owned(), head.to_string())],
        );
        let scene = layout.bonsai.as_ref().unwrap();
        assert_eq!(scene.dag.head, 0);
        assert_eq!(scene.dag.commits[0].parents, vec![1]);
        assert_eq!(scene.dag.commits[1].parents, vec![2]);
        assert_eq!(scene.dag.commits[2].parents, Vec::<usize>::new());
        assert_eq!(
            layout.node(&parent.to_string()).unwrap().commit_id,
            parent.to_string()
        );
        assert_eq!(
            layout.node(&root.to_string()).unwrap().commit_id,
            root.to_string()
        );
    }

    #[test]
    fn full_history_layout_compacts_large_linear_history() {
        let count = 320usize;
        let commits: Vec<CompactCommit> = (0..count)
            .map(|index| CompactCommit {
                id: gix::ObjectId::from_hex(format!("{:040x}", index + 1).as_bytes()).unwrap(),
                time: (count - index) as i64,
                author: 0,
                first_parent: index as u32,
                parent_count: u16::from(index + 1 < count),
            })
            .collect();
        let parents: Vec<u32> = (0..count)
            .filter(|index| index + 1 < count)
            .map(|index| (index + 1) as u32)
            .collect();
        let head = commits[0].id.to_string();
        let history = FullHistory {
            commits,
            parents,
            authors: vec!["Author <author@example.com>".to_owned()],
            refs: vec![("main".to_owned(), 0)],
        };
        let layout =
            TreeLayout::build_from_history(&history, &head, &[("main".to_owned(), head.clone())]);
        let scene = layout.bonsai.as_ref().unwrap();
        assert_eq!(layout.nodes.len(), count);
        assert_eq!(scene.chain_nodes.len(), 1);
        assert!(scene.chain_nodes[0].len() <= 40);
        let (_, min_y, _, max_y) = scene.bounds;
        assert!(max_y - min_y < 3000.0);
    }

    #[test]
    fn ref_labels_keep_priority_order_and_include_tags() {
        let history = FullHistory {
            commits: vec![
                compact(1, 100, 0, 1),
                compact(2, 90, 1, 1),
                compact(3, 80, 2, 1),
                compact(4, 70, 3, 0),
            ],
            parents: vec![1, 2, 3],
            authors: vec!["Author <author@example.com>".to_owned()],
            refs: vec![
                ("main".to_owned(), 0),
                ("feature".to_owned(), 1),
                ("origin/remote".to_owned(), 2),
                ("v1.0".to_owned(), 3),
            ],
        };
        let branches = vec![
            ("main".to_owned(), oid(1).to_string()),
            ("feature".to_owned(), oid(2).to_string()),
            ("origin/remote".to_owned(), oid(3).to_string()),
        ];
        let priorities = [LABEL_DEFAULT, LABEL_LOCAL, LABEL_REMOTE];
        let tags = vec![("v1.0".to_owned(), oid(4).to_string())];
        let layout = TreeLayout::build_from_history_with_labels(
            &history,
            &oid(1).to_string(),
            &branches,
            &priorities,
            &tags,
        );
        let names: Vec<&str> = layout
            .labels
            .iter()
            .map(|label| label.name.as_str())
            .collect();
        assert_eq!(names, vec!["main", "feature", "origin/remote", "v1.0"]);
        let prios: Vec<u8> = layout.labels.iter().map(|label| label.priority).collect();
        assert_eq!(
            prios,
            vec![LABEL_DEFAULT, LABEL_LOCAL, LABEL_REMOTE, LABEL_TAG]
        );
        assert!(
            layout
                .labels
                .iter()
                .all(|label| label.position.x.is_finite())
        );
        assert_eq!(layout.nodes.len(), 4);
    }
}
