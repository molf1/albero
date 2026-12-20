use std::collections::{HashMap, HashSet, VecDeque};
use std::f32::consts::TAU;
use std::ops::Range;

use crate::git::{
    GraphConnection, GraphEdgeKind, GraphNodeKind, GraphPage, GraphPosition, GraphState,
};

pub(crate) const ROW_SPACING: f32 = 66.0;
pub(crate) const NODE_RADIUS: f32 = 8.5;
const BRANCH_CURVE_MARGIN: f32 = 8.0;
const ROOT_CLUSTER_SPACING: f32 = 720.0;
const HANDLE_FRACTION: f32 = 0.36;
const MAX_BRANCH_LATERAL: f32 = 2400.0;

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
pub(crate) struct TreeBoundaryIndicator {
    pub parent_commit_id: String,
    pub lane: usize,
    pub point: TreePoint,
}

#[derive(Debug, Clone, PartialEq)]
struct BranchIndex {
    order: Vec<usize>,
    min_y: Vec<f32>,
    tree: Vec<f32>,
    base: usize,
}

impl BranchIndex {
    fn new(branches: &[TreeBranch]) -> Self {
        let mut order: Vec<usize> = (0..branches.len()).collect();
        order.sort_unstable_by(|&left, &right| {
            branches[left]
                .bounds
                .min_y
                .total_cmp(&branches[right].bounds.min_y)
                .then_with(|| left.cmp(&right))
        });
        let min_y: Vec<f32> = order
            .iter()
            .map(|&index| branches[index].bounds.min_y)
            .collect();
        let base = order.len().max(1).next_power_of_two();
        let mut tree = vec![f32::NEG_INFINITY; base * 2];
        for (position, &index) in order.iter().enumerate() {
            tree[base + position] = branches[index].bounds.max_y;
        }
        for node in (1..base).rev() {
            tree[node] = tree[node * 2].max(tree[node * 2 + 1]);
        }
        Self {
            order,
            min_y,
            tree,
            base,
        }
    }

    fn query_y(&self, min_y: f32, max_y: f32, out: &mut Vec<usize>) {
        out.clear();
        if self.order.is_empty() || self.tree[1] < min_y {
            return;
        }
        let count = self.min_y.partition_point(|&start| start <= max_y);
        if count > 0 {
            self.query_node(1, 0, self.base, count, min_y, out);
        }
    }

    fn query_node(
        &self,
        node: usize,
        left: usize,
        right: usize,
        count: usize,
        min_y: f32,
        out: &mut Vec<usize>,
    ) {
        if left >= count || self.tree[node] < min_y {
            return;
        }
        if right - left == 1 {
            out.push(self.order[left]);
            return;
        }
        let middle = (left + right) / 2;
        self.query_node(node * 2, left, middle, count, min_y, out);
        self.query_node(node * 2 + 1, middle, right, count, min_y, out);
    }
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
struct BranchShape {
    reach: f32,
    tau: f32,
    clearance: f32,
    sway: f32,
    freq: f32,
    phase: f32,
    angle: f32,
    vertical_scale: f32,
}

impl BranchShape {
    fn new(seed_id: &str, visual_depth: usize) -> Self {
        let hash = stable_hash(seed_id).rotate_left(17);
        let fraction = |shift: u32| ((hash >> shift) & 0x1ff) as f32 / 511.0;
        let depth = visual_depth.max(1) as f32;
        Self {
            reach: (55.0 + fraction(0) * 120.0) * (1.0 + 0.05 * (depth - 1.0)),
            tau: 1.6 + fraction(9) * 2.2,
            clearance: 12.0 + 8.0 * depth + fraction(18) * 10.0,
            sway: 4.0 + fraction(27) * 12.0,
            freq: 0.25 + fraction(36) * 0.30,
            phase: fraction(45) * TAU,
            angle: 0.26 + fraction(54) * 0.72,
            vertical_scale: 0.40 + fraction(0) * 0.42,
        }
    }

    fn neutral() -> Self {
        Self {
            reach: 0.0,
            tau: 1.0,
            clearance: 0.0,
            sway: 0.0,
            freq: 1.0,
            phase: 0.0,
            angle: 0.0,
            vertical_scale: 0.5,
        }
    }
}

#[derive(Debug, Clone)]
struct Chain {
    parent_chain: Option<usize>,
    seed_id: String,
    depth: usize,
    side_sign: f32,
    shape: BranchShape,
    root_cluster: usize,
    anchor_id: Option<String>,
    anchor: Option<TreePoint>,
}

impl Chain {
    fn point_at(&self, step: f32) -> TreePoint {
        if self.parent_chain.is_none() {
            return TreePoint {
                x: trunk_curve(step) + root_cluster_offset(self.root_cluster),
                y: step_y_f(step),
            };
        }
        let anchor = self.anchor.expect("branch anchor positioned");
        let s = step + 1.0;
        let shape = &self.shape;
        let growth = 1.0 - (-s / shape.tau).exp();
        let wave = (s * shape.freq + shape.phase).sin() * growth;
        let lateral = shape.clearance
            + shape.angle * ROW_SPACING * s
            + shape.reach * growth
            + shape.sway * wave;
        let lateral = self.side_sign * lateral.min(MAX_BRANCH_LATERAL);
        let vertical_step = ROW_SPACING * shape.vertical_scale;
        let vertical = s * vertical_step + 5.0 * (s * 0.8 + shape.phase).sin();
        TreePoint {
            x: anchor.x + lateral,
            y: anchor.y + vertical,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Ownership {
    chain: usize,
    step: usize,
}

struct ChainSet {
    chains: Vec<Chain>,
    owner: HashMap<String, Ownership>,
    next_root_cluster: usize,
}

impl ChainSet {
    fn new() -> Self {
        Self {
            chains: Vec::new(),
            owner: HashMap::new(),
            next_root_cluster: 1,
        }
    }

    fn create_trunk_chain(&mut self, seed_id: &str) -> usize {
        let id = self.chains.len();
        self.chains.push(Chain {
            parent_chain: None,
            seed_id: seed_id.to_owned(),
            depth: 0,
            side_sign: 0.0,
            shape: BranchShape::neutral(),
            root_cluster: 0,
            anchor_id: None,
            anchor: None,
        });
        id
    }

    fn create_root_chain(&mut self, cluster: usize, seed_id: &str) -> usize {
        let id = self.chains.len();
        self.chains.push(Chain {
            parent_chain: None,
            seed_id: seed_id.to_owned(),
            depth: 0,
            side_sign: 0.0,
            shape: BranchShape::neutral(),
            root_cluster: cluster,
            anchor_id: None,
            anchor: None,
        });
        id
    }

    fn create_side_chain(&mut self, parent_chain: usize, anchor_id: &str, seed_id: &str) -> usize {
        let parent_depth = self.chains[parent_chain].depth;
        let side_sign = if parent_depth == 0 {
            if (stable_hash(seed_id) >> 8) % 100 < 65 {
                1.0
            } else {
                -1.0
            }
        } else if self.chains[parent_chain].side_sign >= 0.0 {
            1.0
        } else {
            -1.0
        };
        let depth = parent_depth + 1;
        let id = self.chains.len();
        self.chains.push(Chain {
            parent_chain: Some(parent_chain),
            seed_id: seed_id.to_owned(),
            depth,
            side_sign,
            shape: BranchShape::new(seed_id, depth.min(4)),
            root_cluster: 0,
            anchor_id: Some(anchor_id.to_owned()),
            anchor: None,
        });
        id
    }

    fn claim(&mut self, id: &str, chain: usize, step: usize) {
        self.owner
            .entry(id.to_owned())
            .or_insert(Ownership { chain, step });
    }

    fn owner(&self, id: &str) -> Option<Ownership> {
        self.owner.get(id).copied()
    }

    fn slope_at(&self, chain_id: usize, step: f32) -> f32 {
        let epsilon = 0.35;
        let before = self.chains[chain_id].point_at(step - epsilon);
        let after = self.chains[chain_id].point_at(step + epsilon);
        let dy = after.y - before.y;
        let dx = after.x - before.x;
        if dy.abs() < 0.001 {
            if dx >= 0.0 { 1.6 } else { -1.6 }
        } else {
            (dx / dy).clamp(-1.6, 1.6)
        }
    }
}

fn drain_chain_queue(
    queue: &mut VecDeque<usize>,
    chains: &mut ChainSet,
    raw: &[RawCommit],
    id_to_raw: &HashMap<&str, usize>,
) {
    while let Some(chain_id) = queue.pop_front() {
        let mut current = chains.chains[chain_id].seed_id.clone();
        let mut step = 0usize;
        let mut deferred: Vec<(String, String)> = Vec::new();
        while let Some(&raw_index) = id_to_raw.get(current.as_str()) {
            let node = &raw[raw_index];
            for parent in node.parents.iter().skip(1) {
                if chains.owner(parent).is_none()
                    && !deferred.iter().any(|(_, seed)| seed == parent)
                {
                    deferred.push((node.id.clone(), parent.clone()));
                }
            }
            if let Some(first_parent) = node.parents.first() {
                if chains.owner(first_parent).is_none()
                    && id_to_raw.contains_key(first_parent.as_str())
                {
                    chains.claim(first_parent, chain_id, step + 1);
                    current = first_parent.clone();
                    step += 1;
                    continue;
                }
            }
            break;
        }
        for (anchor, seed) in deferred {
            if chains.owner(&seed).is_none() {
                let branch = chains.create_side_chain(chain_id, &anchor, &seed);
                chains.claim(&seed, branch, 0);
                queue.push_back(branch);
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TreeLayout {
    pub nodes: Vec<TreeLayoutNode>,
    pub branches: Vec<TreeBranch>,
    pub indicators: Vec<TreeBoundaryIndicator>,
    pub bounds: TreeBounds,
    node_index: HashMap<String, usize>,
    branch_index: BranchIndex,
}

impl TreeLayout {
    pub(crate) fn build(pages: &[GraphPage], continuation: &GraphState) -> Self {
        let active = continuation.active_connections();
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
                indicators: Vec::new(),
                bounds: TreeBounds::point(TreePoint { x: 0.0, y: 0.0 }),
                node_index: HashMap::new(),
                branch_index: BranchIndex::new(&[]),
            };
        }

        let id_to_raw: HashMap<&str, usize> = raw
            .iter()
            .enumerate()
            .map(|(index, node)| (node.id.as_str(), index))
            .collect();
        let mut chains = ChainSet::new();
        let mut queue = VecDeque::new();
        let head_id = raw[0].id.clone();
        let trunk_chain = chains.create_trunk_chain(&head_id);
        chains.claim(&head_id, trunk_chain, 0);
        queue.push_back(trunk_chain);
        drain_chain_queue(&mut queue, &mut chains, &raw, &id_to_raw);
        for node in &raw {
            if chains.owner(&node.id).is_some() {
                continue;
            }
            let chain = if let Some((parent_id, parent_owner)) = node
                .parents
                .iter()
                .find_map(|parent| chains.owner(parent).map(|owner| (parent, owner)))
            {
                chains.create_side_chain(parent_owner.chain, parent_id, &node.id)
            } else {
                let cluster = chains.next_root_cluster;
                chains.next_root_cluster += 1;
                chains.create_root_chain(cluster, &node.id)
            };
            chains.claim(&node.id, chain, 0);
            queue.push_back(chain);
            drain_chain_queue(&mut queue, &mut chains, &raw, &id_to_raw);
        }
        let mut ownerships = vec![Ownership { chain: 0, step: 0 }; raw.len()];
        for (index, node) in raw.iter().enumerate() {
            ownerships[index] = chains
                .owner(&node.id)
                .expect("every loaded commit owns a chain");
        }

        let mut chain_nodes: Vec<Vec<(usize, usize)>> = vec![Vec::new(); chains.chains.len()];
        for (raw_index, ownership) in ownerships.iter().enumerate() {
            chain_nodes[ownership.chain].push((ownership.step, raw_index));
        }
        for list in &mut chain_nodes {
            list.sort_by_key(|&(step, raw_index)| (step, raw[raw_index].row));
        }
        let mut chain_order: Vec<usize> = (0..chains.chains.len()).collect();
        chain_order.sort_by_key(|&chain| (chains.chains[chain].depth, chain));
        let mut positions = vec![TreePoint { x: 0.0, y: 0.0 }; raw.len()];
        for chain_id in chain_order {
            if let Some(anchor_id) = chains.chains[chain_id].anchor_id.clone() {
                let anchor_index = *id_to_raw
                    .get(anchor_id.as_str())
                    .expect("branch anchor commit loaded");
                chains.chains[chain_id].anchor = Some(positions[anchor_index]);
            }
            for &(step, raw_index) in &chain_nodes[chain_id] {
                positions[raw_index] = chains.chains[chain_id].point_at(step as f32);
            }
        }

        let mut bounds = TreeBounds::point(positions[0]).expand(NODE_RADIUS + 4.0);
        for position in positions.iter().skip(1) {
            bounds.union(TreeBounds::point(*position).expand(NODE_RADIUS + 4.0));
        }
        let mut y_order: Vec<usize> = (0..raw.len()).collect();
        y_order.sort_by(|&left, &right| {
            positions[left]
                .y
                .total_cmp(&positions[right].y)
                .then_with(|| raw[left].row.cmp(&raw[right].row))
                .then_with(|| raw[left].id.cmp(&raw[right].id))
        });
        let mut nodes = Vec::with_capacity(raw.len());
        let mut node_index = HashMap::with_capacity(raw.len());
        for raw_index in y_order {
            node_index.insert(raw[raw_index].id.clone(), nodes.len());
            nodes.push(TreeLayoutNode {
                commit_id: raw[raw_index].id.clone(),
                subject: raw[raw_index].subject.clone(),
                position: positions[raw_index],
                graph_position: raw[raw_index].graph_position,
                kind: raw[raw_index].kind,
            });
        }

        let active_lanes: HashMap<&str, usize> = active
            .iter()
            .map(|connection| (connection.parent_commit_id.as_str(), connection.lane))
            .collect();
        let mut branches = Vec::new();
        let mut indicators = Vec::new();
        let mut seen_unresolved: HashSet<String> = HashSet::new();

        for (raw_index, raw_node) in raw.iter().enumerate() {
            let source_position = positions[raw_index];
            let source_owner = ownerships[raw_index];
            let source_chain = source_owner.chain;
            let source_step = source_owner.step;
            let source_depth = chains.chains[source_chain].depth;
            let source_row = raw_node.row as f32;
            let source_graph_position = raw_node.graph_position;
            for (parent_index, parent_id) in raw_node.parents.iter().enumerate() {
                let kind = if parent_index == 0 {
                    GraphEdgeKind::FirstParent
                } else {
                    GraphEdgeKind::AdditionalParent
                };
                if let Some(&target_index) = id_to_raw.get(parent_id.as_str()) {
                    let target_raw = &raw[target_index];
                    let target_position = positions[target_index];
                    let target_owner = ownerships[target_index];
                    let target_chain = target_owner.chain;
                    let target_step = target_owner.step;
                    let target_row = target_raw.row as f32;
                    let route = if target_raw.row < raw_node.row {
                        TreeBranchRoute::Backward
                    } else {
                        TreeBranchRoute::Direct
                    };
                    let (control1, control2) = branch_controls(
                        source_position,
                        target_position,
                        source_chain,
                        target_chain,
                        source_step as f32,
                        target_step as f32,
                        route,
                        &chains,
                    );
                    let branch_bounds =
                        branch_bounds(source_position, control1, control2, target_position);
                    bounds.union(branch_bounds);
                    branches.push(TreeBranch {
                        source_commit_id: raw_node.id.clone(),
                        target_parent_id: parent_id.clone(),
                        from_position: source_graph_position,
                        to_position: Some(target_raw.graph_position),
                        start: source_position,
                        control1,
                        control2,
                        end: target_position,
                        kind,
                        route,
                        bounds: branch_bounds,
                        depth: source_depth.max(chains.chains[target_chain].depth),
                        start_width: girth(source_depth, source_row),
                        end_width: girth(chains.chains[target_chain].depth, target_row),
                        is_connector: source_chain != target_chain,
                    });
                } else {
                    let target_owner = chains.owner(parent_id).unwrap_or(Ownership {
                        chain: source_chain,
                        step: source_step + 1,
                    });
                    let target_position =
                        chains.chains[target_owner.chain].point_at(target_owner.step as f32);
                    let (control1, control2) = branch_controls(
                        source_position,
                        target_position,
                        source_chain,
                        target_owner.chain,
                        source_step as f32,
                        target_owner.step as f32,
                        TreeBranchRoute::Continuation,
                        &chains,
                    );
                    let branch_bounds =
                        branch_bounds(source_position, control1, control2, target_position);
                    bounds.union(branch_bounds);
                    branches.push(TreeBranch {
                        source_commit_id: raw_node.id.clone(),
                        target_parent_id: parent_id.clone(),
                        from_position: source_graph_position,
                        to_position: None,
                        start: source_position,
                        control1,
                        control2,
                        end: target_position,
                        kind,
                        route: TreeBranchRoute::Continuation,
                        bounds: branch_bounds,
                        depth: source_depth.max(chains.chains[target_owner.chain].depth),
                        start_width: girth(source_depth, source_row),
                        end_width: girth(
                            chains.chains[target_owner.chain].depth,
                            target_owner.step as f32,
                        ),
                        is_connector: source_chain != target_owner.chain,
                    });
                    if seen_unresolved.insert(parent_id.clone()) {
                        let lane = active_lanes
                            .get(parent_id.as_str())
                            .copied()
                            .unwrap_or(target_owner.chain);
                        let indicator_bounds =
                            TreeBounds::point(target_position).expand(NODE_RADIUS + 6.0);
                        bounds.union(indicator_bounds);
                        indicators.push(TreeBoundaryIndicator {
                            parent_commit_id: parent_id.clone(),
                            lane,
                            point: target_position,
                        });
                    }
                }
            }
        }

        for connection in &active {
            if id_to_raw.contains_key(connection.parent_commit_id.as_str()) {
                continue;
            }
            if seen_unresolved.insert(connection.parent_commit_id.clone()) {
                append_indicator(&chains, &mut bounds, &mut indicators, connection);
            }
        }

        let branch_index = BranchIndex::new(&branches);
        Self {
            nodes,
            branches,
            indicators,
            bounds,
            node_index,
            branch_index,
        }
    }

    pub(crate) fn node(&self, commit_id: &str) -> Option<&TreeLayoutNode> {
        self.node_index
            .get(commit_id)
            .and_then(|&index| self.nodes.get(index))
    }

    pub(crate) fn nodes_in_y_range(&self, min_y: f32, max_y: f32) -> Range<usize> {
        let start = self.nodes.partition_point(|node| node.position.y < min_y);
        let end = self.nodes.partition_point(|node| node.position.y <= max_y);
        start..end
    }

    pub(crate) fn branches_in_bounds(&self, bounds: &TreeBounds, out: &mut Vec<usize>) {
        self.branch_index.query_y(bounds.min_y, bounds.max_y, out);
        out.retain(|&index| self.branches[index].bounds.intersects(bounds));
    }

    pub(crate) fn nearest_node(
        &self,
        point: TreePoint,
        max_distance: f32,
    ) -> Option<&TreeLayoutNode> {
        if max_distance <= 0.0 {
            return None;
        }
        let range = self.nodes_in_y_range(point.y - max_distance, point.y + max_distance);
        let max_distance_sq = max_distance * max_distance;
        let mut best: Option<(usize, f32)> = None;
        for index in range {
            let candidate = &self.nodes[index];
            let dx = candidate.position.x - point.x;
            let dy = candidate.position.y - point.y;
            let distance_sq = dx * dx + dy * dy;
            if distance_sq <= max_distance_sq
                && best.is_none_or(|(_, best_distance)| distance_sq < best_distance)
            {
                best = Some((index, distance_sq));
            }
        }
        best.and_then(|(index, _)| self.nodes.get(index))
    }
}

fn append_indicator(
    chains: &ChainSet,
    bounds: &mut TreeBounds,
    indicators: &mut Vec<TreeBoundaryIndicator>,
    connection: &GraphConnection,
) {
    let point = chains
        .owner(&connection.parent_commit_id)
        .map(|owner| chains.chains[owner.chain].point_at(owner.step as f32))
        .or_else(|| chains.chains.first().map(|chain| chain.point_at(0.0)))
        .unwrap_or(TreePoint { x: 0.0, y: 0.0 });
    bounds.union(TreeBounds::point(point).expand(NODE_RADIUS + 6.0));
    indicators.push(TreeBoundaryIndicator {
        parent_commit_id: connection.parent_commit_id.clone(),
        lane: connection.lane,
        point,
    });
}

#[cfg(test)]
pub(crate) fn row_y(row: usize) -> f32 {
    step_y_f(row as f32)
}

fn step_y_f(step: f32) -> f32 {
    step * ROW_SPACING + 16.0 * (step * 0.61).sin() + 8.0 * (step * 0.23).sin()
}

fn trunk_curve(step: f32) -> f32 {
    44.0 * (step * 0.28 + 0.3).sin() + 14.0 * (step * 0.11 + 1.1).sin()
}

fn root_cluster_offset(cluster: usize) -> f32 {
    if cluster == 0 {
        return 0.0;
    }
    let magnitude = ((cluster + 1) / 2) as f32 * ROOT_CLUSTER_SPACING;
    if cluster % 2 == 1 {
        magnitude
    } else {
        -magnitude
    }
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

fn stable_hash(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn outward_side(source_chain: usize, target_chain: usize, chains: &ChainSet) -> f32 {
    let source = &chains.chains[source_chain];
    let target = &chains.chains[target_chain];
    if source.depth > target.depth {
        source.side_sign
    } else if target.depth > source.depth {
        target.side_sign
    } else if source.parent_chain.is_some() {
        source.side_sign
    } else {
        target.side_sign
    }
}

fn branch_controls(
    start: TreePoint,
    end: TreePoint,
    source_chain: usize,
    target_chain: usize,
    source_step: f32,
    target_step: f32,
    route: TreeBranchRoute,
    chains: &ChainSet,
) -> (TreePoint, TreePoint) {
    match route {
        TreeBranchRoute::Backward => {
            let step_distance = (target_step - source_step).abs().max(1.0);
            let bow = (38.0 + step_distance * 15.0).min(110.0);
            let side = if end.x >= start.x { -1.0 } else { 1.0 };
            let lift = ((start.y - end.y).abs() * 0.25).max(22.0);
            (
                TreePoint {
                    x: start.x + side * bow,
                    y: start.y - lift,
                },
                TreePoint {
                    x: end.x + side * bow,
                    y: end.y + lift,
                },
            )
        }
        TreeBranchRoute::Direct | TreeBranchRoute::Continuation => {
            let dy = end.y - start.y;
            let cross_side = if source_chain != target_chain {
                outward_side(source_chain, target_chain, chains)
            } else {
                0.0
            };
            if dy.abs() < 6.0 {
                let dx = end.x - start.x;
                let span = dx.abs().max(28.0);
                let sag = (span * 0.12).clamp(10.0, 32.0);
                let bow = span * 0.18 * cross_side;
                (
                    TreePoint {
                        x: start.x + dx * 0.30 + bow,
                        y: start.y + sag,
                    },
                    TreePoint {
                        x: start.x + dx * 0.68 + bow,
                        y: end.y + sag,
                    },
                )
            } else {
                let direction = dy.signum();
                let span = dy.abs();
                let source_slope = chains.slope_at(source_chain, source_step);
                let target_slope = chains.slope_at(target_chain, target_step);
                let handle = span * HANDLE_FRACTION;
                let source_y = start.y + dy * HANDLE_FRACTION;
                let target_y = end.y - dy * HANDLE_FRACTION;
                let mut control1 = TreePoint {
                    x: start.x + source_slope * handle * direction,
                    y: source_y,
                };
                let mut control2 = TreePoint {
                    x: end.x - target_slope * handle * direction,
                    y: target_y,
                };
                if cross_side != 0.0 {
                    let bow = (span * 0.20).clamp(20.0, 170.0) * cross_side;
                    control1.x += bow;
                    control2.x += bow;
                }
                (
                    TreePoint {
                        x: control1.x,
                        y: control1.y,
                    },
                    TreePoint {
                        x: control2.x,
                        y: control2.y,
                    },
                )
            }
        }
    }
}

fn branch_bounds(
    start: TreePoint,
    control1: TreePoint,
    control2: TreePoint,
    end: TreePoint,
) -> TreeBounds {
    let mut bounds = TreeBounds::point(start);
    bounds.include_point(control1);
    bounds.include_point(control2);
    bounds.include_point(end);
    bounds.expand(BRANCH_CURVE_MARGIN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::Commit;

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.to_owned(),
            author_name: "Author".to_owned(),
            author_email: "author@example.com".to_owned(),
            author_timestamp: 0,
            committer_name: "Committer".to_owned(),
            committer_email: "committer@example.com".to_owned(),
            timestamp: 0,
            message: format!("commit {id}"),
            parent_ids: parents.iter().map(|parent| (*parent).to_owned()).collect(),
        }
    }

    fn pages(batches: Vec<Vec<Commit>>) -> (Vec<GraphPage>, GraphState) {
        let mut state = GraphState::new();
        let mut pages = Vec::new();
        for batch in batches {
            let mut page = state.layout_page(batch);
            page.continuation = GraphState::new();
            pages.push(page);
        }
        (pages, state)
    }

    fn edge_pairs(layout: &TreeLayout) -> Vec<(String, String, GraphEdgeKind)> {
        layout
            .branches
            .iter()
            .map(|branch| {
                (
                    branch.source_commit_id.clone(),
                    branch.target_parent_id.clone(),
                    branch.kind,
                )
            })
            .collect()
    }

    #[test]
    fn single_root_commit_layout() {
        let (pages, state) = pages(vec![vec![commit("R", &[])]]);
        let layout = TreeLayout::build(&pages, &state);
        assert_eq!(layout.nodes.len(), 1);
        assert_eq!(layout.branches.len(), 0);
        let node = layout.node("R").unwrap();
        assert_eq!(node.kind, GraphNodeKind::Root);
        assert_eq!(node.graph_position, GraphPosition { row: 0, lane: 0 });
        assert_eq!(
            node.position,
            TreePoint {
                x: trunk_curve(0.0),
                y: row_y(0)
            }
        );
    }

    #[test]
    fn linear_history_is_an_organic_tapered_trunk_with_all_edges() {
        let (pages, state) = pages(vec![vec![
            commit("D", &["C"]),
            commit("C", &["B"]),
            commit("B", &["A"]),
            commit("A", &[]),
        ]]);
        let layout = TreeLayout::build(&pages, &state);
        assert_eq!(layout.nodes.len(), 4);
        assert_eq!(layout.branches.len(), 3);
        let positions: Vec<TreePoint> = ["D", "C", "B", "A"]
            .iter()
            .map(|id| layout.node(id).unwrap().position)
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0].y < pair[1].y));
        let spacing_a = positions[1].y - positions[0].y;
        let spacing_b = positions[2].y - positions[1].y;
        assert!((spacing_a - spacing_b).abs() > 0.5);
        let min_x = positions
            .iter()
            .map(|point| point.x)
            .fold(f32::INFINITY, f32::min);
        let max_x = positions
            .iter()
            .map(|point| point.x)
            .fold(f32::NEG_INFINITY, f32::max);
        assert!(max_x - min_x > 10.0);
        for branch in &layout.branches {
            assert_eq!(branch.route, TreeBranchRoute::Direct);
            assert_eq!(branch.kind, GraphEdgeKind::FirstParent);
            assert_eq!(branch.depth, 0);
            assert!(branch.to_position.is_some());
            assert_eq!(
                branch.start,
                layout.node(&branch.source_commit_id).unwrap().position
            );
            assert_eq!(
                branch.end,
                layout.node(&branch.target_parent_id).unwrap().position
            );
            assert!(branch.start_width < branch.end_width);
        }
        assert!(edge_pairs(&layout).contains(&(
            "D".to_owned(),
            "C".to_owned(),
            GraphEdgeKind::FirstParent
        )));
    }

    #[test]
    fn branches_and_merges_preserve_every_parent_edge() {
        let (pages, state) = pages(vec![vec![
            commit("M", &["A", "B", "C"]),
            commit("A", &["Base"]),
            commit("B", &["Base"]),
            commit("C", &[]),
            commit("Base", &[]),
        ]]);
        let layout = TreeLayout::build(&pages, &state);
        assert_eq!(layout.nodes.len(), 5);
        assert_eq!(layout.branches.len(), 5);
        let merge = layout.node("M").unwrap();
        assert_eq!(merge.kind, GraphNodeKind::Merge);
        assert_eq!(
            edge_pairs(&layout)
                .iter()
                .filter(|(source, _, _)| source == "M")
                .count(),
            3
        );
        assert!(layout.branches.iter().any(|branch| {
            branch.source_commit_id == "M"
                && branch.target_parent_id == "A"
                && branch.kind == GraphEdgeKind::FirstParent
                && branch.to_position.is_some()
        }));
        assert!(layout.branches.iter().any(|branch| {
            branch.source_commit_id == "M"
                && branch.target_parent_id == "B"
                && branch.kind == GraphEdgeKind::AdditionalParent
                && branch.to_position.is_some()
        }));
        assert!(layout.branches.iter().any(|branch| {
            branch.source_commit_id == "M"
                && branch.target_parent_id == "C"
                && branch.kind == GraphEdgeKind::AdditionalParent
        }));
        let base_node = layout.node("Base").unwrap();
        let base_position = base_node.position;
        let base_expected_position = base_node.graph_position;
        assert!(
            layout
                .branches
                .iter()
                .filter(|branch| branch.target_parent_id == "Base")
                .all(|branch| {
                    branch.to_position == Some(base_expected_position)
                        && branch.end == base_position
                })
        );
        let merge_position = merge.position;
        let b = layout.node("B").unwrap().position;
        let c = layout.node("C").unwrap().position;
        assert!((b.x - merge_position.x).abs() > 40.0);
        assert!(b.y > merge_position.y);
        assert!((c.x - merge_position.x).abs() > 40.0);
        assert!(c.y > merge_position.y);
        assert_ne!(b, c);
        assert_eq!(base_position.x, trunk_curve(2.0));
        assert_eq!(base_position.y, row_y(2));
        assert!(
            layout
                .branches
                .iter()
                .filter(|branch| branch.source_commit_id == "M")
                .all(|branch| branch.depth == 1 || branch.target_parent_id == "A")
        );
    }

    #[test]
    fn disconnected_roots_are_distinct_root_structures() {
        let (pages, state) = pages(vec![vec![
            commit("R1", &[]),
            commit("R2", &[]),
            commit("R3", &[]),
        ]]);
        let layout = TreeLayout::build(&pages, &state);
        assert_eq!(layout.nodes.len(), 3);
        assert!(layout.branches.is_empty());
        assert!(layout.indicators.is_empty());
        assert!(
            layout
                .nodes
                .iter()
                .all(|node| node.kind == GraphNodeKind::Root)
        );
        let x1 = layout.node("R1").unwrap().position.x;
        let x2 = layout.node("R2").unwrap().position.x;
        let x3 = layout.node("R3").unwrap().position.x;
        assert!((x2 - x1).abs() > 300.0);
        assert!((x1 - x3).abs() > 300.0);
        assert!((x2 - x3).abs() > 300.0);
    }

    #[test]
    fn layout_is_deterministic_and_reports_continuations() {
        let (pages, state) = pages(vec![vec![
            commit("M", &["A", "B"]),
            commit("A", &["Missing"]),
        ]]);
        let first = TreeLayout::build(&pages, &state);
        let second = TreeLayout::build(&pages, &state);
        assert_eq!(first, second);
        assert!(first.branches.iter().any(|branch| {
            branch.target_parent_id == "Missing"
                && branch.route == TreeBranchRoute::Continuation
                && branch.to_position.is_none()
        }));
        assert_eq!(first.indicators.len(), 2);
        let missing = first
            .indicators
            .iter()
            .find(|indicator| indicator.parent_commit_id == "Missing")
            .unwrap();
        assert_eq!(
            missing.point,
            TreePoint {
                x: trunk_curve(2.0),
                y: row_y(2)
            }
        );
        let branch = first
            .indicators
            .iter()
            .find(|indicator| indicator.parent_commit_id == "B")
            .unwrap();
        assert!((branch.point.x - first.node("M").unwrap().position.x).abs() > 40.0);
    }

    #[test]
    fn positions_remain_stable_when_more_pages_are_loaded() {
        let (first_pages, first_state) = pages(vec![vec![commit("C0", &["C1"])]]);
        let first = TreeLayout::build(&first_pages, &first_state);
        let continuation = first
            .indicators
            .iter()
            .find(|indicator| indicator.parent_commit_id == "C1")
            .expect("continuation indicator")
            .point;
        let (all_pages, all_state) = pages(vec![
            vec![commit("C0", &["C1"])],
            vec![commit("C1", &["C2"])],
            vec![commit("C2", &[])],
        ]);
        let all = TreeLayout::build(&all_pages, &all_state);
        assert_eq!(
            first.node("C0").unwrap().position,
            all.node("C0").unwrap().position
        );
        assert_eq!(
            first.node("C0").unwrap().graph_position,
            all.node("C0").unwrap().graph_position
        );
        assert_eq!(all.node("C1").unwrap().position, continuation);
        assert!(all.branches.iter().any(|branch| {
            branch.source_commit_id == "C0"
                && branch.target_parent_id == "C1"
                && branch.route == TreeBranchRoute::Direct
        }));
    }

    #[test]
    fn branch_pagination_keeps_existing_nodes_and_merge_structure_stable() {
        let (first_pages, first_state) =
            pages(vec![vec![commit("H", &["A", "B"]), commit("A", &["R"])]]);
        let first = TreeLayout::build(&first_pages, &first_state);
        assert_eq!(first.indicators.len(), 2);
        let b_continuation = first
            .indicators
            .iter()
            .find(|indicator| indicator.parent_commit_id == "B")
            .unwrap()
            .point;
        let r_continuation = first
            .indicators
            .iter()
            .find(|indicator| indicator.parent_commit_id == "R")
            .unwrap()
            .point;
        let (all_pages, all_state) = pages(vec![
            vec![commit("H", &["A", "B"]), commit("A", &["R"])],
            vec![commit("B", &["C"]), commit("C", &["R"]), commit("R", &[])],
        ]);
        let all = TreeLayout::build(&all_pages, &all_state);
        assert_eq!(all.nodes.len(), 5);
        assert_eq!(all.branches.len(), 5);
        assert!(all.indicators.is_empty());
        for id in ["H", "A"] {
            assert_eq!(
                first.node(id).unwrap().position,
                all.node(id).unwrap().position
            );
        }
        assert_eq!(all.node("B").unwrap().position, b_continuation);
        assert_eq!(all.node("R").unwrap().position, r_continuation);
        let h = all.node("H").unwrap().position;
        let b = all.node("B").unwrap().position;
        let c = all.node("C").unwrap().position;
        assert!((b.x - h.x).abs() > 40.0);
        assert!(c.y > b.y);
        assert!((c.x - h.x).abs() > (b.x - h.x).abs());
        assert!(all.branches.iter().any(|branch| {
            branch.source_commit_id == "H"
                && branch.target_parent_id == "B"
                && branch.kind == GraphEdgeKind::AdditionalParent
        }));
        assert!(all.branches.iter().any(|branch| {
            branch.source_commit_id == "B"
                && branch.target_parent_id == "C"
                && branch.route == TreeBranchRoute::Direct
        }));
    }

    #[test]
    fn backward_parent_links_use_backward_curve_geometry() {
        let (pages, state) = pages(vec![vec![commit("P", &[]), commit("C", &["P"])]]);
        let layout = TreeLayout::build(&pages, &state);
        let branch = layout
            .branches
            .iter()
            .find(|branch| branch.source_commit_id == "C")
            .unwrap();
        assert_eq!(branch.route, TreeBranchRoute::Backward);
        assert!(branch.to_position.unwrap().row < branch.from_position.row);
        assert_eq!(branch.start, layout.node("C").unwrap().position);
        assert_eq!(branch.end, layout.node("P").unwrap().position);
    }

    #[test]
    fn branch_fork_loaded_later_keeps_existing_branch_positions_stable() {
        let (first_pages, first_state) = pages(vec![vec![
            commit("H", &["A", "B0"]),
            commit("A", &["T"]),
            commit("B0", &["B1"]),
            commit("B1", &["F"]),
        ]]);
        let first = TreeLayout::build(&first_pages, &first_state);
        let (all_pages, all_state) = pages(vec![
            vec![
                commit("H", &["A", "B0"]),
                commit("A", &["T"]),
                commit("B0", &["B1"]),
                commit("B1", &["F"]),
            ],
            vec![commit("T", &["F"]), commit("F", &[])],
        ]);
        let all = TreeLayout::build(&all_pages, &all_state);
        assert_eq!(all.nodes.len(), 6);
        assert_eq!(all.branches.len(), 6);
        assert!(all.indicators.is_empty());
        for id in ["H", "A", "B0", "B1"] {
            assert_eq!(
                first.node(id).unwrap().position,
                all.node(id).unwrap().position
            );
        }
        assert!(all.branches.iter().any(|branch| {
            branch.source_commit_id == "B1"
                && branch.target_parent_id == "F"
                && branch.route == TreeBranchRoute::Direct
                && branch.to_position.is_some()
        }));
    }

    #[test]
    fn large_layout_spatial_queries_cull_most_work() {
        const TOTAL: usize = 2000;
        const PAGE_SIZE: usize = 100;
        let mut batches = Vec::new();
        for start in (0..TOTAL).step_by(PAGE_SIZE) {
            let mut batch = Vec::with_capacity(PAGE_SIZE);
            for index in start..start + PAGE_SIZE {
                let id = format!("c{index}");
                if index + 1 < TOTAL {
                    let parent = format!("c{}", index + 1);
                    batch.push(commit(&id, &[parent.as_str()]));
                } else {
                    batch.push(commit(&id, &[]));
                }
            }
            batches.push(batch);
        }
        let (pages, state) = pages(batches);
        let layout = TreeLayout::build(&pages, &state);
        assert_eq!(layout.nodes.len(), TOTAL);
        assert_eq!(layout.branches.len(), TOTAL - 1);

        let center = layout.node("c1000").unwrap().position;
        let visible = TreeBounds {
            min_x: center.x - 500.0,
            min_y: center.y - 10.0 * ROW_SPACING,
            max_x: center.x + 500.0,
            max_y: center.y + 10.0 * ROW_SPACING,
        };
        let nodes = layout.nodes_in_y_range(visible.min_y, visible.max_y);
        let mut branches = Vec::new();
        layout.branches_in_bounds(&visible, &mut branches);
        assert!(nodes.len() <= 26);
        assert!(branches.len() <= 30);
        let hit = layout.nearest_node(center, NODE_RADIUS * 2.0).unwrap();
        assert_eq!(hit.commit_id, "c1000");
        assert!(
            layout
                .nearest_node(
                    TreePoint {
                        x: center.x + 5000.0,
                        y: center.y
                    },
                    NODE_RADIUS * 2.0
                )
                .is_none()
        );
    }
}
