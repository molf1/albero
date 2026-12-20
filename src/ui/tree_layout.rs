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
                nodes: Vec::new(),
                branches: Vec::new(),
                limbs: Vec::new(),
                indicators: Vec::new(),
                bounds: TreeBounds::point(TreePoint { x: 0.0, y: 0.0 }),
                node_index: HashMap::new(),
            };
        }

        let by_id: HashMap<String, usize> = raw
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id.clone(), index))
            .collect();
        let head_id = raw[0].id.clone();

        let mut owner: HashMap<String, usize> = HashMap::new();
        let mut pending: Vec<PendingBranch> = Vec::new();
        let main_name = branches
            .first()
            .and_then(|(name, _)| (!name.is_empty()).then(|| name.clone()));
        let main_commits = claim_chain(&head_id, 0, &raw, &by_id, &mut owner);
        pending.push(PendingBranch {
            name: main_name,
            commits: main_commits,
            parent: None,
            fork_commit: None,
        });

        let mut named: Vec<(String, String)> = branches
            .iter()
            .skip(1)
            .filter(|(name, _)| !name.is_empty())
            .cloned()
            .collect();
        let mut remaining_named: Vec<(String, String)> = Vec::new();
        for (name, sha) in named.drain(..) {
            if sha != head_id && by_id.contains_key(&sha) {
                remaining_named.push((name, sha));
            }
        }
        while !remaining_named.is_empty() {
            let mut pick = 0usize;
            for (index, (_, sha)) in remaining_named.iter().enumerate() {
                let contains_other =
                    remaining_named
                        .iter()
                        .enumerate()
                        .any(|(other, (_, other_sha))| {
                            other != index && can_reach(sha, other_sha, &raw, &by_id)
                        });
                if !contains_other {
                    pick = index;
                    break;
                }
            }
            let (name, sha) = remaining_named.remove(pick);
            let bid = pending.len();
            let commits = claim_chain(&sha, bid, &raw, &by_id, &mut owner);
            if commits.is_empty() {
                continue;
            }
            pending.push(PendingBranch {
                name: Some(name),
                commits,
                parent: None,
                fork_commit: None,
            });
        }

        for raw_node in &raw {
            if owner.contains_key(&raw_node.id) {
                continue;
            }
            let bid = pending.len();
            let commits = claim_chain(&raw_node.id, bid, &raw, &by_id, &mut owner);
            if commits.is_empty() {
                continue;
            }
            pending.push(PendingBranch {
                name: None,
                commits,
                parent: None,
                fork_commit: None,
            });
        }

        for branch in pending.iter_mut().skip(1) {
            if let Some(oldest) = branch.commits.last() {
                let node = &raw[by_id[oldest]];
                if let Some(parent_id) = node.parents.first() {
                    if let Some(&parent_owner) = owner.get(parent_id) {
                        branch.parent = Some(parent_owner);
                        branch.fork_commit = Some(parent_id.clone());
                    } else if !node.parents.is_empty() && by_id.contains_key(parent_id) {
                        branch.parent = Some(0);
                        branch.fork_commit = Some(parent_id.clone());
                    }
                }
            }
        }

        let mut order: Vec<usize> = vec![0];
        let mut used = vec![false; pending.len()];
        used[0] = true;
        loop {
            let mut added = false;
            for index in 1..pending.len() {
                if used[index] {
                    continue;
                }
                let ready = match pending[index].parent {
                    Some(parent) => used[parent],
                    None => true,
                };
                if ready {
                    used[index] = true;
                    order.push(index);
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
        for index in 0..pending.len() {
            if !used[index] {
                order.push(index);
            }
        }

        let mut commit_level: HashMap<String, f32> = HashMap::new();
        let mut commit_step: HashMap<String, usize> = HashMap::new();
        let mut branch_steps: Vec<Vec<(String, usize, f32)>> = vec![Vec::new(); pending.len()];
        let mut max_level = 0.0f32;
        for &branch_index in &order {
            let branch = &pending[branch_index];
            let len = branch.commits.len();
            let root_like = branch.parent.is_none();
            let fork_level = branch
                .fork_commit
                .as_ref()
                .and_then(|id| commit_level.get(id).copied())
                .unwrap_or(0.0);
            let mut entries = Vec::with_capacity(len);
            for (position, commit_id) in branch.commits.iter().enumerate() {
                let step = if branch_index == 0 || root_like {
                    len - 1 - position
                } else {
                    len - position
                };
                let level = if branch_index == 0 || root_like {
                    step as f32
                } else {
                    fork_level + step as f32
                };
                commit_level.insert(commit_id.clone(), level);
                commit_step.insert(commit_id.clone(), step);
                max_level = max_level.max(level);
                entries.push((commit_id.clone(), step, level));
            }
            branch_steps[branch_index] = entries;
        }

        let half_width = if max_level > 0.0 {
            (max_level * ROW_SPACING * 0.62).max(110.0)
        } else {
            90.0
        };
        let mut cores: Vec<Core> = vec![
            Core {
                parent: None,
                fork_level: 0.0,
                tip_level: 0.0,
                fork_x: 0.0,
                fork_y: 0.0,
                side: 0.0,
                reach: 0.0,
                rise: 0.0,
                sway: 0.0,
                depth: 0,
                origin_x: 0.0,
            };
            pending.len()
        ];

        let mut root_cluster = 0usize;
        let mut child_counts: HashMap<usize, usize> = HashMap::new();
        let mut left_weight: HashMap<usize, f32> = HashMap::new();
        let mut right_weight: HashMap<usize, f32> = HashMap::new();
        for &branch_index in &order {
            let branch = &pending[branch_index];
            let branches_len = branch.commits.len();
            let root_like = branch_index == 0 || branch.parent.is_none();
            if root_like {
                let origin_x = if branch_index == 0 {
                    0.0
                } else {
                    root_cluster += 1;
                    root_cluster_offset(root_cluster, half_width)
                };
                let tip_level = commit_level
                    .get(branch.commits.first().unwrap_or(&String::new()))
                    .copied()
                    .unwrap_or(0.0);
                cores[branch_index] = Core {
                    parent: None,
                    fork_level: 0.0,
                    tip_level,
                    fork_x: origin_x,
                    fork_y: max_level * ROW_SPACING,
                    side: 0.0,
                    reach: 0.0,
                    rise: 0.0,
                    sway: if branch_index == 0 {
                        half_width * 0.14
                    } else {
                        half_width * 0.05
                    },
                    depth: 0,
                    origin_x,
                };
            } else {
                let parent = branch.parent.expect("parent branch");
                let fork_commit = branch.fork_commit.as_ref().expect("fork commit");
                let fork_level = commit_level.get(fork_commit).copied().unwrap_or(0.0);
                let fork = core_point(&cores, parent, fork_level, max_level);
                let index = *child_counts.get(&parent).unwrap_or(&0);
                child_counts.insert(parent, index + 1);
                let lw = *left_weight.get(&parent).unwrap_or(&0.0);
                let rw = *right_weight.get(&parent).unwrap_or(&0.0);
                let side = if (lw - rw).abs() < 0.01 {
                    if index % 2 == 0 { -1.0 } else { 1.0 }
                } else if lw <= rw {
                    -1.0
                } else {
                    1.0
                };
                let depth = cores[parent].depth + (if parent == 0 { 1 } else { 1 });
                let count = branches_len as f32;
                let seed = branch.name.clone().unwrap_or_else(|| fork_commit.clone());
                let jitter = 0.92 + 0.16 * hash_unit(&seed, 11);
                let mut reach = half_width
                    * ((0.50 + 0.075 * count.sqrt()).min(0.95) * jitter)
                    * (1.0 - 0.07 * depth as f32).max(0.48);
                let edge_x = if side < 0.0 {
                    fork.x + half_width * 1.06
                } else {
                    half_width * 1.06 - fork.x
                };
                reach = reach
                    .min(edge_x.max(half_width * 0.18))
                    .max(half_width * 0.20);
                let tip_level = fork_level + count;
                let rise = (reach * 0.55).max(count * ROW_SPACING * 0.95);
                cores[branch_index] = Core {
                    parent: Some(parent),
                    fork_level,
                    tip_level,
                    fork_x: fork.x,
                    fork_y: fork.y,
                    side,
                    reach,
                    rise,
                    sway: 0.0,
                    depth,
                    origin_x: 0.0,
                };
                if side < 0.0 {
                    *left_weight.entry(parent).or_insert(0.0) += reach;
                } else {
                    *right_weight.entry(parent).or_insert(0.0) += reach;
                }
            }
        }

        let mut position_by_id: HashMap<String, (TreePoint, TreePoint, usize)> = HashMap::new();
        let mut limbs: Vec<Limb> = Vec::with_capacity(pending.len());
        for &branch_index in &order {
            let branch = &pending[branch_index];
            let steps = &branch_steps[branch_index];
            if steps.is_empty() {
                continue;
            }
            let core = cores[branch_index];
            let root_like = core.parent.is_none();
            let main_like = branch_index == 0 || root_like;
            let len = steps.len();
            let side_sign = core.side;
            let mut path: Vec<TreePoint> = Vec::new();
            let start_level = if root_like { 0.0 } else { core.fork_level };
            let end_level = if root_like {
                commit_level.get(&branch.commits[0]).copied().unwrap_or(0.0)
            } else {
                core.tip_level
            };
            let span_levels = (end_level - start_level).max(1.0);
            let samples = ((span_levels * 1.6).ceil() as usize).clamp(8, 48);
            for sample in 0..=samples {
                let t = sample as f32 / samples as f32;
                path.push(core_point(
                    &cores,
                    branch_index,
                    start_level + span_levels * t,
                    max_level,
                ));
            }
            let depth = if branch_index == 0 || root_like {
                0
            } else {
                core.depth
            };
            let commit_count = branch.commits.len() as f32;
            let (girth_start, girth_end) = if main_like {
                (6.4, 2.7)
            } else {
                let base = (3.2 - 0.55 * (depth.saturating_sub(1)) as f32).max(1.25);
                let size = 0.78 + 0.12 * commit_count.sqrt().min(1.8);
                let start = base * size;
                (start, (start * 0.38).max(0.55))
            };
            limbs.push(Limb {
                name: branch.name.clone(),
                parent: if root_like { None } else { core.parent },
                depth,
                side: side_sign,
                fork_level: core.fork_level,
                tip_level: end_level,
                girth_start,
                girth_end,
                path,
            });

            let entries: Vec<(String, usize, f32)> = if root_like && branch_index != 0 {
                let mut base = Vec::with_capacity(len);
                for (position, (id, _step, _level)) in steps.iter().enumerate() {
                    let step = len - 1 - position;
                    base.push((id.clone(), step, step as f32));
                }
                base
            } else {
                steps.clone()
            };
            for (commit_id, step, level) in entries {
                let anchor = core_point(&cores, branch_index, level, max_level);
                let pos = if main_like {
                    if len == 1 {
                        anchor
                    } else if step == 0 {
                        anchor
                    } else {
                        let t = step as f32 / (len - 1) as f32;
                        let canopy = (0.42
                            + 0.58 * (std::f32::consts::PI * t).sin().max(0.0).powf(0.8))
                        .clamp(0.42, 1.0);
                        let variation = 0.55 + 0.45 * hash_unit(&commit_id, 31);
                        let side = (if step % 2 == 1 { -1.0 } else { 1.0 })
                            * if hash_unit(&commit_id, 13) > 0.84 {
                                -1.0
                            } else {
                                1.0
                            };
                        let twig_len = half_width * canopy * variation * 0.98;
                        let lift = ROW_SPACING * (0.18 + 0.30 * hash_unit(&commit_id, 47)) * canopy;
                        TreePoint {
                            x: anchor.x + side * twig_len,
                            y: anchor.y - lift,
                        }
                    }
                } else {
                    let span = (core.tip_level - core.fork_level).max(1.0);
                    let p = ((level - core.fork_level) / span).clamp(0.0, 1.0);
                    let before = core_point(&cores, branch_index, level - 0.35, max_level);
                    let after = core_point(&cores, branch_index, level + 0.35, max_level);
                    let tangent = (after.x - before.x, after.y - before.y);
                    let len_t = (tangent.0 * tangent.0 + tangent.1 * tangent.1)
                        .sqrt()
                        .max(0.001);
                    let mut nx = -tangent.1 / len_t;
                    let mut ny = tangent.0 / len_t;
                    if ny > 0.0 {
                        nx = -nx;
                        ny = -ny;
                    }
                    let alt = if step % 2 == 1 { 1.0 } else { -1.0 };
                    let twig_len = ROW_SPACING
                        * 0.38
                        * (0.72 + 0.28 * (std::f32::consts::PI * p).sin().max(0.0))
                        * (0.72 + 0.44 * hash_unit(&commit_id, 17));
                    TreePoint {
                        x: anchor.x + nx * alt * twig_len,
                        y: anchor.y + ny * alt * twig_len,
                    }
                };
                position_by_id.insert(commit_id, (pos, anchor, branch_index));
            }
        }

        let mut nodes: Vec<TreeLayoutNode> = raw
            .iter()
            .map(|raw_node| {
                let (position, twig_anchor, branch_index) =
                    position_by_id.get(&raw_node.id).copied().unwrap_or((
                        TreePoint { x: 0.0, y: 0.0 },
                        TreePoint { x: 0.0, y: 0.0 },
                        0,
                    ));
                TreeLayoutNode {
                    commit_id: raw_node.id.clone(),
                    subject: raw_node.subject.clone(),
                    position,
                    graph_position: raw_node.graph_position,
                    kind: raw_node.kind,
                    twig_anchor,
                    branch_index,
                }
            })
            .collect();
        nodes.sort_by(|a, b| {
            a.position
                .y
                .total_cmp(&b.position.y)
                .then_with(|| a.position.x.total_cmp(&b.position.x))
                .then_with(|| a.commit_id.cmp(&b.commit_id))
        });

        let mut bounds = TreeBounds::point(TreePoint { x: 0.0, y: 0.0 });
        for node in &nodes {
            bounds.union(TreeBounds::point(node.position).expand(NODE_RADIUS + 4.0));
            bounds.union(TreeBounds::point(node.twig_anchor).expand(NODE_RADIUS + 4.0));
        }
        for limb in &limbs {
            for point in &limb.path {
                bounds.include_point(*point);
            }
        }

        let mut branches = Vec::new();
        let mut indicators = Vec::new();
        let mut seen_unresolved: HashSet<String> = HashSet::new();
        for raw_node in &raw {
            let source_node = position_by_id.get(&raw_node.id).copied().unwrap_or((
                TreePoint { x: 0.0, y: 0.0 },
                TreePoint { x: 0.0, y: 0.0 },
                0,
            ));
            let source_position = source_node.0;
            let source_branch = source_node.2;
            let source_depth = limbs.get(source_branch).map(|limb| limb.depth).unwrap_or(0);
            for (parent_index, parent_id) in raw_node.parents.iter().enumerate() {
                let kind = if parent_index == 0 {
                    GraphEdgeKind::FirstParent
                } else {
                    GraphEdgeKind::AdditionalParent
                };
                if let Some(target_raw_index) = by_id.get(parent_id.as_str()) {
                    let target_raw = &raw[*target_raw_index];
                    let target_node = position_by_id.get(parent_id).copied().unwrap_or((
                        source_position,
                        source_position,
                        source_branch,
                    ));
                    let target_position = target_node.0;
                    let target_branch = target_node.2;
                    let route = if target_raw.row < raw_node.row {
                        TreeBranchRoute::Backward
                    } else {
                        TreeBranchRoute::Direct
                    };
                    let same_branch = target_branch == source_branch;
                    let dx = target_position.x - source_position.x;
                    let dy = target_position.y - source_position.y;
                    let length = (dx * dx + dy * dy).sqrt().max(1.0);
                    let salt = (raw_node.row as u64) * 131 + parent_index as u64 * 17;
                    let bend = (hash_unit(&raw_node.id, salt) - 0.5) * 0.22 * length;
                    let nx = -dy / length;
                    let ny = dx / length;
                    let bow = if same_branch {
                        bend * 0.65
                    } else {
                        bend * 1.5 + 34.0 * if dx >= 0.0 { 1.0 } else { -1.0 }
                    };
                    let control1 = TreePoint {
                        x: source_position.x + dx * 0.34 + nx * bow,
                        y: source_position.y + dy * 0.34 + ny * bow * 0.55,
                    };
                    let control2 = TreePoint {
                        x: source_position.x + dx * 0.68 + nx * bow * 0.85,
                        y: source_position.y + dy * 0.68 + ny * bow * 0.55,
                    };
                    let mut branch_bounds = TreeBounds::point(source_position);
                    branch_bounds.include_point(control1);
                    branch_bounds.include_point(control2);
                    branch_bounds.include_point(target_position);
                    branch_bounds = branch_bounds.expand(8.0);
                    bounds.union(branch_bounds);
                    branches.push(TreeBranch {
                        source_commit_id: raw_node.id.clone(),
                        target_parent_id: parent_id.clone(),
                        from_position: raw_node.graph_position,
                        to_position: Some(target_raw.graph_position),
                        start: source_position,
                        control1,
                        control2,
                        end: target_position,
                        kind,
                        route,
                        bounds: branch_bounds,
                        depth: source_depth,
                        start_width: girth(source_depth, raw_node.row as f32),
                        end_width: girth(source_depth, target_raw.row as f32),
                        is_connector: !same_branch,
                    });
                } else if seen_unresolved.insert(parent_id.clone()) {
                    let point = TreePoint {
                        x: source_position.x,
                        y: source_position.y + ROW_SPACING * 0.55,
                    };
                    bounds.include_point(point);
                    indicators.push(TreeBoundaryIndicator {
                        parent_commit_id: parent_id.clone(),
                        lane: raw_node.graph_position.lane,
                        point,
                    });
                }
            }
        }

        let node_index = nodes
            .iter()
            .enumerate()
            .map(|(index, node)| (node.commit_id.clone(), index))
            .collect();
        Self {
            nodes,
            branches,
            limbs,
            indicators,
            bounds,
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
        for (index, node) in self.nodes.iter().enumerate() {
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
}
