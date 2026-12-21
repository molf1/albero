use std::collections::HashMap;

use super::{Commit, CommitPage};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GraphPosition {
    pub row: usize,
    pub lane: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphNodeKind {
    Normal,
    Merge,
    Root,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphEdgeKind {
    FirstParent,
    AdditionalParent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphRow {
    pub row: usize,
    pub lane: usize,
    pub commit: Commit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphNode {
    pub commit_id: String,
    pub history_row: usize,
    pub lane: usize,
    pub kind: GraphNodeKind,
    pub parent_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphEdge {
    pub source_commit_id: String,
    pub target_parent_id: String,
    pub source: GraphPosition,
    pub target: Option<GraphPosition>,
    pub kind: GraphEdgeKind,
    pub crosses_page_boundary: bool,
    pub is_backward: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphConnection {
    pub parent_commit_id: String,
    pub lane: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphPage {
    pub rows: Vec<GraphRow>,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
    pub continuation: GraphState,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphState {
    next_row: usize,
    pending: Vec<Option<String>>,
    previous_positions: HashMap<String, GraphPosition>,
}

impl GraphState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reset when the repository or HEAD snapshot changes.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn active_connections(&self) -> Vec<GraphConnection> {
        self.pending
            .iter()
            .enumerate()
            .filter_map(|(lane, parent)| {
                parent.as_ref().map(|parent_commit_id| GraphConnection {
                    parent_commit_id: parent_commit_id.clone(),
                    lane,
                })
            })
            .collect()
    }

    pub fn layout_commit_page(&mut self, page: CommitPage) -> GraphPage {
        self.layout_page(page.commits)
    }

    pub fn layout_page(&mut self, commits: Vec<Commit>) -> GraphPage {
        let page_start = self.next_row;
        let previous_positions = std::mem::take(&mut self.previous_positions);

        let mut page_index = HashMap::with_capacity(commits.len());
        for (index, commit) in commits.iter().enumerate() {
            page_index.insert(commit.id.clone(), index);
        }

        let mut rows = Vec::with_capacity(commits.len());
        let mut nodes = Vec::with_capacity(commits.len());
        let mut raw_edges = Vec::new();
        let mut current_positions = HashMap::with_capacity(commits.len());

        for (local_row, commit) in commits.into_iter().enumerate() {
            let row = page_start + local_row;
            let lane = self.take_lane_for(&commit.id);
            let position = GraphPosition { row, lane };
            let kind = match commit.parent_ids.len() {
                0 => GraphNodeKind::Root,
                1 => GraphNodeKind::Normal,
                _ => GraphNodeKind::Merge,
            };

            for (parent_index, parent_id) in commit.parent_ids.iter().enumerate() {
                raw_edges.push(RawEdge {
                    source_commit_id: commit.id.clone(),
                    target_parent_id: parent_id.clone(),
                    source: position,
                    kind: if parent_index == 0 {
                        GraphEdgeKind::FirstParent
                    } else {
                        GraphEdgeKind::AdditionalParent
                    },
                });

                let known_backward = page_index
                    .get(parent_id)
                    .is_some_and(|&index| index < local_row)
                    || previous_positions.contains_key(parent_id);
                if known_backward {
                    continue;
                }

                if parent_index == 0 {
                    self.pending[lane] = Some(parent_id.clone());
                } else if !self
                    .pending
                    .iter()
                    .any(|pending| pending.as_deref() == Some(parent_id.as_str()))
                {
                    let target_lane = self.allocate_additional_lane(lane);
                    self.pending[target_lane] = Some(parent_id.clone());
                }
            }

            self.trim_trailing_free_lanes();

            let node = GraphNode {
                commit_id: commit.id.clone(),
                history_row: row,
                lane,
                kind,
                parent_ids: commit.parent_ids.clone(),
            };
            current_positions.insert(commit.id.clone(), position);
            rows.push(GraphRow { row, lane, commit });
            nodes.push(node);
        }

        self.next_row = page_start + rows.len();

        let edges = raw_edges
            .into_iter()
            .map(|raw| {
                let (target, crosses_page_boundary) =
                    if let Some(position) = current_positions.get(&raw.target_parent_id) {
                        (Some(*position), false)
                    } else if let Some(position) = previous_positions.get(&raw.target_parent_id) {
                        (Some(*position), true)
                    } else {
                        (None, true)
                    };
                let is_backward = target.is_some_and(|position| position.row < raw.source.row);
                GraphEdge {
                    source_commit_id: raw.source_commit_id,
                    target_parent_id: raw.target_parent_id,
                    source: raw.source,
                    target,
                    kind: raw.kind,
                    crosses_page_boundary,
                    is_backward,
                }
            })
            .collect();

        self.previous_positions = current_positions;
        let continuation = self.clone();

        GraphPage {
            rows,
            nodes,
            edges,
            continuation,
        }
    }

    fn take_lane_for(&mut self, commit_id: &str) -> usize {
        let mut matched_lane = None;
        for (lane, pending) in self.pending.iter_mut().enumerate() {
            if pending.as_deref() == Some(commit_id) {
                if matched_lane.is_none() {
                    matched_lane = Some(lane);
                }
                *pending = None;
            }
        }
        if let Some(lane) = matched_lane {
            return lane;
        }

        if let Some(lane) = self.pending.iter().position(Option::is_none) {
            return lane;
        }
        self.pending.push(None);
        self.pending.len() - 1
    }

    fn allocate_additional_lane(&mut self, source_lane: usize) -> usize {
        if self.pending.get(source_lane) == Some(&None) {
            return source_lane;
        }
        if let Some(lane) =
            (source_lane + 1..self.pending.len()).find(|&lane| self.pending[lane].is_none())
        {
            return lane;
        }
        if let Some(lane) = (0..source_lane)
            .rev()
            .find(|&lane| self.pending[lane].is_none())
        {
            return lane;
        }
        self.pending.push(None);
        self.pending.len() - 1
    }

    fn trim_trailing_free_lanes(&mut self) {
        while self.pending.last() == Some(&None) {
            self.pending.pop();
        }
    }
}

struct RawEdge {
    source_commit_id: String,
    target_parent_id: String,
    source: GraphPosition,
    kind: GraphEdgeKind,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.to_owned(),
            author_name: String::new(),
            author_email: String::new(),
            author_timestamp: 0,
            committer_name: String::new(),
            committer_email: String::new(),
            timestamp: 0,
            message: String::new(),
            parent_ids: parents.iter().map(|parent| (*parent).to_owned()).collect(),
        }
    }

    fn commit_page(commits: Vec<Commit>, has_more: bool) -> CommitPage {
        CommitPage {
            commits,
            next_cursor: None,
            has_more,
        }
    }

    fn find_node<'a>(page: &'a GraphPage, commit_id: &str) -> &'a GraphNode {
        page.nodes
            .iter()
            .find(|node| node.commit_id == commit_id)
            .unwrap_or_else(|| panic!("missing node {commit_id}"))
    }

    fn find_edge<'a>(
        page: &'a GraphPage,
        source_commit_id: &str,
        target_parent_id: &str,
        kind: GraphEdgeKind,
    ) -> &'a GraphEdge {
        page.edges
            .iter()
            .find(|edge| {
                edge.source_commit_id == source_commit_id
                    && edge.target_parent_id == target_parent_id
                    && edge.kind == kind
            })
            .unwrap_or_else(|| panic!("missing edge {source_commit_id} -> {target_parent_id}"))
    }

    fn connections(page: &GraphPage) -> Vec<(String, usize)> {
        page.continuation
            .active_connections()
            .into_iter()
            .map(|connection| (connection.parent_commit_id, connection.lane))
            .collect()
    }

    #[test]
    fn single_root_commit_is_a_root_node_without_edges() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![commit("R", &[])]);

        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].row, 0);
        assert_eq!(page.rows[0].lane, 0);
        assert_eq!(page.rows[0].commit.id, "R");
        assert_eq!(page.nodes.len(), 1);
        let node = find_node(&page, "R");
        assert_eq!(node.history_row, 0);
        assert_eq!(node.lane, 0);
        assert_eq!(node.kind, GraphNodeKind::Root);
        assert!(node.parent_ids.is_empty());
        assert!(page.edges.is_empty());
        assert!(page.continuation.active_connections().is_empty());
        assert_eq!(page.continuation, state);
    }

    #[test]
    fn linear_history_stays_in_one_lane() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("D", &["C"]),
            commit("C", &["B"]),
            commit("B", &["A"]),
            commit("A", &[]),
        ]);

        let expected = [
            ("D", GraphNodeKind::Normal),
            ("C", GraphNodeKind::Normal),
            ("B", GraphNodeKind::Normal),
            ("A", GraphNodeKind::Root),
        ];
        for (row, (id, kind)) in expected.into_iter().enumerate() {
            let node = find_node(&page, id);
            assert_eq!(node.history_row, row);
            assert_eq!(node.lane, 0);
            assert_eq!(node.kind, kind);
        }
        assert_eq!(page.edges.len(), 3);
        for (index, (source, target)) in
            [("D", "C"), ("C", "B"), ("B", "A")].into_iter().enumerate()
        {
            let edge = find_edge(&page, source, target, GraphEdgeKind::FirstParent);
            assert_eq!(
                edge.source,
                GraphPosition {
                    row: index,
                    lane: 0
                }
            );
            assert_eq!(
                edge.target,
                Some(GraphPosition {
                    row: index + 1,
                    lane: 0,
                })
            );
            assert!(!edge.crosses_page_boundary);
            assert!(!edge.is_backward);
        }
        assert!(page.continuation.active_connections().is_empty());
    }

    #[test]
    fn two_diverging_branches_use_separate_lanes() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("A", &["Base"]),
            commit("B", &["Base"]),
            commit("Base", &[]),
        ]);

        assert_eq!(find_node(&page, "A").lane, 0);
        assert_eq!(find_node(&page, "B").lane, 1);
        assert_eq!(find_node(&page, "Base").lane, 0);
        assert_eq!(find_node(&page, "Base").kind, GraphNodeKind::Root);

        for source in ["A", "B"] {
            let edge = find_edge(&page, source, "Base", GraphEdgeKind::FirstParent);
            assert_eq!(edge.target, Some(GraphPosition { row: 2, lane: 0 }));
            assert!(!edge.crosses_page_boundary);
            assert!(!edge.is_backward);
        }
        assert!(page.continuation.active_connections().is_empty());
    }

    #[test]
    fn two_branches_merging_converge_into_one_lane() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("M", &["A", "B"]),
            commit("A", &["S"]),
            commit("B", &["S"]),
            commit("S", &[]),
        ]);

        let m = find_node(&page, "M");
        assert_eq!(m.lane, 0);
        assert_eq!(m.kind, GraphNodeKind::Merge);
        assert_eq!(find_node(&page, "A").lane, 0);
        assert_eq!(find_node(&page, "B").lane, 1);
        assert_eq!(find_node(&page, "S").lane, 0);

        let merge_first = find_edge(&page, "M", "A", GraphEdgeKind::FirstParent);
        assert_eq!(merge_first.target, Some(GraphPosition { row: 1, lane: 0 }));
        let merge_second = find_edge(&page, "M", "B", GraphEdgeKind::AdditionalParent);
        assert_eq!(merge_second.target, Some(GraphPosition { row: 2, lane: 1 }));
        let a_parent = find_edge(&page, "A", "S", GraphEdgeKind::FirstParent);
        assert_eq!(a_parent.target, Some(GraphPosition { row: 3, lane: 0 }));
        let b_parent = find_edge(&page, "B", "S", GraphEdgeKind::FirstParent);
        assert_eq!(b_parent.target, Some(GraphPosition { row: 3, lane: 0 }));
        assert!(page.continuation.active_connections().is_empty());
    }

    #[test]
    fn merge_with_multiple_parents_represents_every_parent_edge() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("M", &["A", "B", "C"]),
            commit("A", &[]),
            commit("B", &[]),
            commit("C", &[]),
        ]);

        let m = find_node(&page, "M");
        assert_eq!(m.kind, GraphNodeKind::Merge);
        assert_eq!(m.lane, 0);
        assert_eq!(m.parent_ids, vec!["A", "B", "C"]);
        assert_eq!(find_node(&page, "A").lane, 0);
        assert_eq!(find_node(&page, "B").lane, 1);
        assert_eq!(find_node(&page, "C").lane, 2);
        assert_eq!(page.edges.len(), 3);

        let first = find_edge(&page, "M", "A", GraphEdgeKind::FirstParent);
        assert_eq!(first.target, Some(GraphPosition { row: 1, lane: 0 }));
        let second = find_edge(&page, "M", "B", GraphEdgeKind::AdditionalParent);
        assert_eq!(second.target, Some(GraphPosition { row: 2, lane: 1 }));
        let third = find_edge(&page, "M", "C", GraphEdgeKind::AdditionalParent);
        assert_eq!(third.target, Some(GraphPosition { row: 3, lane: 2 }));

        for id in ["A", "B", "C"] {
            let node = find_node(&page, id);
            assert_eq!(node.kind, GraphNodeKind::Root);
            assert!(node.parent_ids.is_empty());
        }
        assert!(page.continuation.active_connections().is_empty());
    }

    #[test]
    fn several_independent_roots_reuse_one_lane() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("R1", &[]),
            commit("R2", &[]),
            commit("R3", &[]),
        ]);

        for (row, id) in ["R1", "R2", "R3"].into_iter().enumerate() {
            let node = find_node(&page, id);
            assert_eq!(node.history_row, row);
            assert_eq!(node.lane, 0);
            assert_eq!(node.kind, GraphNodeKind::Root);
            assert!(node.parent_ids.is_empty());
        }
        assert!(page.edges.is_empty());
        assert!(page.continuation.active_connections().is_empty());
    }

    #[test]
    fn missing_parent_is_an_explicit_boundary_connection() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![commit("C", &["Missing"])]);

        let node = find_node(&page, "C");
        assert_eq!(node.kind, GraphNodeKind::Normal);
        assert_eq!(node.parent_ids, vec!["Missing"]);
        let edge = find_edge(&page, "C", "Missing", GraphEdgeKind::FirstParent);
        assert_eq!(edge.source, GraphPosition { row: 0, lane: 0 });
        assert_eq!(edge.target, None);
        assert!(edge.crosses_page_boundary);
        assert!(!edge.is_backward);
        assert_eq!(connections(&page), vec![("Missing".to_owned(), 0)]);
    }

    #[test]
    fn connections_continue_across_pagination_boundaries() {
        let mut state = GraphState::new();
        let page1 = state.layout_commit_page(commit_page(vec![commit("M", &["A", "B"])], true));
        assert_eq!(
            connections(&page1),
            vec![("A".to_owned(), 0), ("B".to_owned(), 1)]
        );
        for parent in ["A", "B"] {
            let kind = if parent == "A" {
                GraphEdgeKind::FirstParent
            } else {
                GraphEdgeKind::AdditionalParent
            };
            let edge = find_edge(&page1, "M", parent, kind);
            assert_eq!(edge.target, None);
            assert!(edge.crosses_page_boundary);
            assert!(!edge.is_backward);
        }

        let mut continuation = page1.continuation.clone();
        let page2 = continuation.layout_commit_page(commit_page(
            vec![commit("A", &["S"]), commit("B", &["S"])],
            true,
        ));
        assert_eq!(find_node(&page2, "A").lane, 0);
        assert_eq!(find_node(&page2, "A").history_row, 1);
        assert_eq!(find_node(&page2, "B").lane, 1);
        assert_eq!(find_node(&page2, "B").history_row, 2);
        assert_eq!(
            connections(&page2),
            vec![("S".to_owned(), 0), ("S".to_owned(), 1)]
        );
        for source in ["A", "B"] {
            let edge = find_edge(&page2, source, "S", GraphEdgeKind::FirstParent);
            assert_eq!(edge.target, None);
            assert!(edge.crosses_page_boundary);
            assert!(!edge.is_backward);
        }

        let mut continuation = page2.continuation.clone();
        let page3 = continuation.layout_commit_page(commit_page(vec![commit("S", &[])], false));
        assert_eq!(find_node(&page3, "S").lane, 0);
        assert_eq!(find_node(&page3, "S").history_row, 3);
        assert_eq!(find_node(&page3, "S").kind, GraphNodeKind::Root);
        assert!(page3.continuation.active_connections().is_empty());
    }

    #[test]
    fn parent_before_child_is_represented_as_a_backward_edge() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("M", &["A", "B"]),
            commit("A", &["P"]),
            commit("P", &[]),
            commit("B", &["P"]),
        ]);

        assert_eq!(find_node(&page, "P").history_row, 2);
        assert_eq!(find_node(&page, "P").lane, 0);
        assert_eq!(find_node(&page, "B").history_row, 3);
        assert_eq!(find_node(&page, "B").lane, 1);
        let backward = find_edge(&page, "B", "P", GraphEdgeKind::FirstParent);
        assert_eq!(backward.source, GraphPosition { row: 3, lane: 1 });
        assert_eq!(backward.target, Some(GraphPosition { row: 2, lane: 0 }));
        assert!(backward.is_backward);
        assert!(!backward.crosses_page_boundary);
        assert!(page.continuation.active_connections().is_empty());
    }

    #[test]
    fn parent_from_previous_page_is_backward_and_does_not_leak_a_lane() {
        let mut state = GraphState::new();
        let page1 = state.layout_page(vec![commit("P", &[])]);
        assert!(page1.continuation.active_connections().is_empty());

        let page2 = state.layout_page(vec![commit("C", &["P"])]);
        let edge = find_edge(&page2, "C", "P", GraphEdgeKind::FirstParent);
        assert_eq!(edge.target, Some(GraphPosition { row: 0, lane: 0 }));
        assert!(edge.is_backward);
        assert!(edge.crosses_page_boundary);
        assert!(page2.continuation.active_connections().is_empty());
        assert_eq!(find_node(&page2, "C").history_row, 1);
        assert_eq!(find_node(&page2, "C").lane, 0);
    }

    #[test]
    fn layout_is_deterministic_across_runs_and_page_splits() {
        let commits = vec![
            commit("M", &["A", "B"]),
            commit("A", &["S"]),
            commit("B", &["S"]),
            commit("S", &[]),
        ];

        let mut first_state = GraphState::new();
        let first = first_state.layout_page(commits.clone());
        let mut second_state = GraphState::new();
        let second = second_state.layout_page(commits.clone());
        assert_eq!(first, second);

        let mut split_state = GraphState::new();
        let page1 = split_state.layout_page(vec![commits[0].clone(), commits[1].clone()]);
        let page2 = split_state.layout_page(vec![commits[2].clone(), commits[3].clone()]);
        let split_nodes: Vec<(String, usize, usize, GraphNodeKind)> = page1
            .nodes
            .into_iter()
            .chain(page2.nodes)
            .map(|node| (node.commit_id, node.history_row, node.lane, node.kind))
            .collect();
        let full_nodes: Vec<_> = first
            .nodes
            .iter()
            .map(|node| {
                (
                    node.commit_id.clone(),
                    node.history_row,
                    node.lane,
                    node.kind,
                )
            })
            .collect();
        assert_eq!(split_nodes, full_nodes);
    }

    #[test]
    fn lanes_are_reused_after_a_branch_ends() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("M1", &["A", "B", "C"]),
            commit("B", &[]),
            commit("A", &["A1", "D"]),
            commit("A1", &[]),
            commit("D", &[]),
            commit("C", &[]),
        ]);

        assert_eq!(find_node(&page, "M1").lane, 0);
        assert_eq!(find_node(&page, "B").lane, 1);
        assert_eq!(find_node(&page, "A").lane, 0);
        assert_eq!(find_node(&page, "A1").lane, 0);
        assert_eq!(find_node(&page, "D").lane, 1);
        assert_eq!(find_node(&page, "C").lane, 2);
        assert_eq!(
            find_edge(&page, "A", "D", GraphEdgeKind::AdditionalParent).target,
            Some(GraphPosition { row: 4, lane: 1 })
        );
        assert_eq!(
            find_edge(&page, "M1", "B", GraphEdgeKind::AdditionalParent).target,
            Some(GraphPosition { row: 1, lane: 1 })
        );
        assert!(page.continuation.active_connections().is_empty());
    }

    #[test]
    fn reset_clears_continuation_state_for_snapshot_changes() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![commit("A", &["B"])]);
        assert_eq!(connections(&page), vec![("B".to_owned(), 0)]);

        state.reset();
        assert!(state.active_connections().is_empty());
        let page = state.layout_page(vec![commit("R", &[])]);
        let node = find_node(&page, "R");
        assert_eq!(node.history_row, 0);
        assert_eq!(node.lane, 0);
        assert!(page.edges.is_empty());
        assert!(page.continuation.active_connections().is_empty());
    }

    #[test]
    fn large_synthetic_linear_history_is_bounded_and_linear() {
        const TOTAL: usize = 2000;
        const PAGE_SIZE: usize = 200;

        let mut state = GraphState::new();
        let mut total_nodes = 0;
        let mut total_edges = 0;
        let mut next_row = 0;

        for page_start in (0..TOTAL).step_by(PAGE_SIZE) {
            let page_end = (page_start + PAGE_SIZE).min(TOTAL);
            let mut commits = Vec::with_capacity(page_end - page_start);
            for row in page_start..page_end {
                let id = format!("c{row}");
                if row + 1 < TOTAL {
                    let parent = format!("c{}", row + 1);
                    commits.push(commit(&id, &[parent.as_str()]));
                } else {
                    commits.push(commit(&id, &[]));
                }
            }

            let page = state.layout_page(commits);
            assert_eq!(page.rows.len(), page_end - page_start);
            assert_eq!(page.nodes.len(), page_end - page_start);
            for (offset, node) in page.nodes.iter().enumerate() {
                assert_eq!(node.history_row, next_row + offset);
                assert_eq!(node.lane, 0);
                assert_eq!(node.commit_id, format!("c{}", next_row + offset));
            }
            if page_end < TOTAL {
                assert_eq!(connections(&page), vec![(format!("c{page_end}"), 0)]);
            } else {
                assert!(page.continuation.active_connections().is_empty());
            }
            total_nodes += page.nodes.len();
            total_edges += page.edges.len();
            next_row = page_end;
        }

        assert_eq!(total_nodes, TOTAL);
        assert_eq!(total_edges, TOTAL - 1);
    }
}
