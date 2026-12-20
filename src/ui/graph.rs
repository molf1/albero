use std::collections::HashMap;

use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};

use crate::git::{GraphEdgeKind, GraphNodeKind, GraphPage, GraphPosition, GraphState};

pub(crate) const ROW_HEIGHT: f32 = 30.0;
pub(crate) const LANE_WIDTH: f32 = 14.0;
pub(crate) const GRAPH_PADDING: f32 = 10.0;
pub(crate) const MAX_GRAPH_WIDTH: f32 = 220.0;
pub(crate) const MIN_GRAPH_WIDTH: f32 = 36.0;

const LANE_FIRST: Color32 = Color32::from_rgb(126, 138, 130);
const LANE_ADDITIONAL: Color32 = Color32::from_rgb(90, 101, 94);
const LANE_BACKWARD: Color32 = Color32::from_rgb(154, 164, 156);
const NODE_COLOR: Color32 = Color32::from_rgb(190, 200, 192);
const NODE_SELECTED: Color32 = Color32::from_rgb(240, 246, 241);
const NODE_BACKGROUND: Color32 = Color32::from_rgb(11, 15, 12);
const BOUNDARY_COLOR: Color32 = Color32::from_rgb(150, 162, 152);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphPoint {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphLineRoute {
    Direct,
    Backward,
    Continuation,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphLine {
    pub from: GraphPoint,
    pub to: GraphPoint,
    pub from_position: GraphPosition,
    pub to_position: Option<GraphPosition>,
    pub parent_kind: GraphEdgeKind,
    pub route: GraphLineRoute,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphDot {
    pub commit_id: String,
    pub position: GraphPosition,
    pub point: GraphPoint,
    pub kind: GraphNodeKind,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphBoundaryIndicator {
    pub parent_commit_id: String,
    pub lane: usize,
    pub point: GraphPoint,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraphScene {
    pub width: f32,
    pub lines: Vec<GraphLine>,
    pub dots: Vec<GraphDot>,
    pub indicators: Vec<GraphBoundaryIndicator>,
}

impl GraphScene {
    #[cfg(test)]
    pub fn from_pages(pages: &[GraphPage]) -> Self {
        match pages.last() {
            Some(last) => Self::from_pages_with_continuation(pages, &last.continuation),
            None => Self::from_pages_with_continuation(pages, &GraphState::new()),
        }
    }

    pub fn from_pages_with_continuation(pages: &[GraphPage], continuation: &GraphState) -> Self {
        let active = continuation.active_connections();
        let mut node_positions: HashMap<&str, GraphPosition> = HashMap::new();
        let mut max_lane = 0usize;
        for page in pages {
            for node in &page.nodes {
                node_positions.insert(
                    node.commit_id.as_str(),
                    GraphPosition {
                        row: node.history_row,
                        lane: node.lane,
                    },
                );
                max_lane = max_lane.max(node.lane);
            }
        }

        let total_rows = pages
            .last()
            .and_then(|page| page.rows.last())
            .map(|row| row.row + 1)
            .unwrap_or(0);
        let bottom_y = total_rows as f32 * ROW_HEIGHT;

        let mut lines = Vec::new();
        let mut dots = Vec::new();

        for page in pages {
            for node in &page.nodes {
                let position = GraphPosition {
                    row: node.history_row,
                    lane: node.lane,
                };
                max_lane = max_lane.max(node.lane);
                dots.push(GraphDot {
                    commit_id: node.commit_id.clone(),
                    position,
                    point: point_for(position),
                    kind: node.kind,
                });
            }

            for edge in &page.edges {
                max_lane = max_lane.max(edge.source.lane);
                let from_position = edge.source;
                let (to_position, route) = if let Some(target) = edge.target {
                    let route = if target.row < from_position.row {
                        GraphLineRoute::Backward
                    } else {
                        GraphLineRoute::Direct
                    };
                    (Some(target), route)
                } else if let Some(target) = node_positions.get(edge.target_parent_id.as_str()) {
                    let target = *target;
                    let route = if target.row < from_position.row {
                        GraphLineRoute::Backward
                    } else {
                        GraphLineRoute::Direct
                    };
                    (Some(target), route)
                } else {
                    let lane = active
                        .iter()
                        .find(|connection| {
                            connection.parent_commit_id == edge.target_parent_id
                                && connection.lane == from_position.lane
                        })
                        .or_else(|| {
                            active.iter().find(|connection| {
                                connection.parent_commit_id == edge.target_parent_id
                            })
                        })
                        .map(|connection| connection.lane)
                        .unwrap_or(from_position.lane);
                    max_lane = max_lane.max(lane);
                    lines.push(GraphLine {
                        from: point_for(from_position),
                        to: GraphPoint {
                            x: x_for_lane(lane),
                            y: bottom_y,
                        },
                        from_position,
                        to_position: None,
                        parent_kind: edge.kind,
                        route: GraphLineRoute::Continuation,
                    });
                    continue;
                };

                if let Some(target) = to_position {
                    max_lane = max_lane.max(target.lane);
                    lines.push(GraphLine {
                        from: point_for(from_position),
                        to: point_for(target),
                        from_position,
                        to_position: Some(target),
                        parent_kind: edge.kind,
                        route,
                    });
                }
            }
        }

        let mut indicators = Vec::new();
        for connection in active {
            if node_positions.contains_key(connection.parent_commit_id.as_str()) {
                continue;
            }
            max_lane = max_lane.max(connection.lane);
            indicators.push(GraphBoundaryIndicator {
                parent_commit_id: connection.parent_commit_id,
                lane: connection.lane,
                point: GraphPoint {
                    x: x_for_lane(connection.lane),
                    y: bottom_y,
                },
            });
        }

        let width = ((max_lane as f32 + 1.0) * LANE_WIDTH + GRAPH_PADDING * 2.0)
            .clamp(MIN_GRAPH_WIDTH, MAX_GRAPH_WIDTH);

        Self {
            width,
            lines,
            dots,
            indicators,
        }
    }
}

fn x_for_lane(lane: usize) -> f32 {
    GRAPH_PADDING + lane as f32 * LANE_WIDTH
}

fn point_for(position: GraphPosition) -> GraphPoint {
    GraphPoint {
        x: x_for_lane(position.lane),
        y: position.row as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5,
    }
}

pub(crate) fn paint_scene(
    painter: &egui::Painter,
    scene: &GraphScene,
    origin: Pos2,
    clip_rect: egui::Rect,
    selected_commit_id: Option<&str>,
) {
    let painter = painter.with_clip_rect(clip_rect);
    let to_screen = |point: GraphPoint| origin + Vec2::new(point.x, point.y);
    let content_left = clip_rect.left() - origin.x;
    let content_right = clip_rect.right() - origin.x;
    let content_top = clip_rect.top() - origin.y;
    let content_bottom = clip_rect.bottom() - origin.y;

    for line in &scene.lines {
        let min_x = line.from.x.min(line.to.x);
        let max_x = line.from.x.max(line.to.x);
        let min_y = line.from.y.min(line.to.y);
        let max_y = line.from.y.max(line.to.y);
        if max_x < content_left - 1.0
            || min_x > content_right + 1.0
            || max_y < content_top - 1.0
            || min_y > content_bottom + 1.0
        {
            continue;
        }
        let from = to_screen(line.from);
        let to = to_screen(line.to);
        let dashed = line.parent_kind == GraphEdgeKind::AdditionalParent
            || line.route != GraphLineRoute::Direct;
        let color = match line.route {
            GraphLineRoute::Backward => LANE_BACKWARD,
            GraphLineRoute::Direct if line.parent_kind == GraphEdgeKind::FirstParent => LANE_FIRST,
            GraphLineRoute::Direct => LANE_ADDITIONAL,
            GraphLineRoute::Continuation if line.parent_kind == GraphEdgeKind::FirstParent => {
                LANE_FIRST
            }
            GraphLineRoute::Continuation => LANE_ADDITIONAL,
        };
        let width = if line.parent_kind == GraphEdgeKind::FirstParent {
            1.5
        } else {
            1.25
        };
        let stroke = Stroke::new(width, color);
        if dashed {
            let (dash, gap) = if line.route == GraphLineRoute::Backward {
                (4.0, 2.5)
            } else {
                (3.0, 2.5)
            };
            paint_dashed_line(&painter, from, to, stroke, dash, gap);
            if line.route == GraphLineRoute::Backward {
                paint_arrow_head(&painter, from, to, color);
            }
        } else {
            painter.line_segment([from, to], stroke);
        }
    }

    let dot_start = scene
        .dots
        .partition_point(|dot| dot.point.y < content_top - 8.0);
    let dot_end = scene
        .dots
        .partition_point(|dot| dot.point.y <= content_bottom + 8.0);
    for dot in &scene.dots[dot_start..dot_end] {
        let center = to_screen(dot.point);
        let selected = selected_commit_id == Some(dot.commit_id.as_str());
        let color = if selected { NODE_SELECTED } else { NODE_COLOR };
        let radius = match dot.kind {
            GraphNodeKind::Merge => 4.0,
            GraphNodeKind::Root => 3.0,
            GraphNodeKind::Normal => {
                if selected {
                    3.8
                } else {
                    2.7
                }
            }
        };
        match dot.kind {
            GraphNodeKind::Root => {
                painter.circle_filled(center, radius, NODE_BACKGROUND);
                painter.circle_stroke(center, radius, Stroke::new(1.4, color));
            }
            GraphNodeKind::Merge => {
                painter.circle_filled(center, radius, NODE_BACKGROUND);
                painter.circle_stroke(center, radius, Stroke::new(1.8, color));
                painter.circle_filled(center, 1.6, color);
            }
            GraphNodeKind::Normal => {
                painter.circle_filled(center, radius, color);
                if selected {
                    painter.circle_stroke(center, radius + 1.8, Stroke::new(1.2, NODE_SELECTED));
                }
            }
        }
    }

    for indicator in &scene.indicators {
        if indicator.point.x < content_left - 4.0
            || indicator.point.x > content_right + 4.0
            || indicator.point.y < content_top - 4.0
            || indicator.point.y > content_bottom + 4.0
        {
            continue;
        }
        let center = to_screen(indicator.point);
        painter.circle_filled(center, 3.2, NODE_BACKGROUND);
        painter.circle_stroke(center, 3.2, Stroke::new(1.2, BOUNDARY_COLOR));
    }
}

fn paint_dashed_line(
    painter: &egui::Painter,
    from: Pos2,
    to: Pos2,
    stroke: Stroke,
    dash: f32,
    gap: f32,
) {
    let delta = to - from;
    let length = delta.length();
    if length <= f32::EPSILON {
        return;
    }
    let direction = delta / length;
    let mut distance = 0.0;
    while distance < length {
        let end = (distance + dash).min(length);
        painter.line_segment(
            [from + direction * distance, from + direction * end],
            stroke,
        );
        distance += dash + gap;
    }
}

fn paint_arrow_head(painter: &egui::Painter, from: Pos2, to: Pos2, color: Color32) {
    let delta = to - from;
    let length = delta.length();
    if length <= f32::EPSILON {
        return;
    }
    let direction = delta / length;
    let normal = Vec2::new(-direction.y, direction.x);
    let back = to - direction * 5.0;
    painter.line_segment([to, back + normal * 2.5], Stroke::new(1.1, color));
    painter.line_segment([to, back - normal * 2.5], Stroke::new(1.1, color));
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
            author_timestamp: 1,
            committer_name: "Committer".to_owned(),
            committer_email: "committer@example.com".to_owned(),
            timestamp: 1,
            message: format!("commit {id}"),
            parent_ids: parents.iter().map(|parent| (*parent).to_owned()).collect(),
        }
    }

    fn dot<'a>(scene: &'a GraphScene, commit_id: &str) -> &'a GraphDot {
        scene
            .dots
            .iter()
            .find(|dot| dot.commit_id == commit_id)
            .unwrap_or_else(|| panic!("missing dot {commit_id}"))
    }

    fn line<'a>(
        scene: &'a GraphScene,
        source: GraphPosition,
        target: GraphPosition,
        parent_kind: GraphEdgeKind,
    ) -> &'a GraphLine {
        scene
            .lines
            .iter()
            .find(|line| {
                line.from_position == source
                    && line.to_position == Some(target)
                    && line.parent_kind == parent_kind
            })
            .unwrap_or_else(|| panic!("missing line {source:?} -> {target:?}"))
    }

    #[test]
    fn scene_renders_linear_history() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("D", &["C"]),
            commit("C", &["B"]),
            commit("B", &["A"]),
            commit("A", &[]),
        ]);
        let scene = GraphScene::from_pages(&[page]);

        assert_eq!(scene.dots.len(), 4);
        assert_eq!(scene.lines.len(), 3);
        assert!(scene.indicators.is_empty());
        for (row, id) in ["D", "C", "B", "A"].into_iter().enumerate() {
            let dot = dot(&scene, id);
            assert_eq!(dot.position.row, row);
            assert_eq!(dot.position.lane, 0);
            assert_eq!(dot.point.y, row as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5);
        }
        for row in 0..3 {
            let rendered = line(
                &scene,
                GraphPosition { row, lane: 0 },
                GraphPosition {
                    row: row + 1,
                    lane: 0,
                },
                GraphEdgeKind::FirstParent,
            );
            assert_eq!(rendered.route, GraphLineRoute::Direct);
            assert_eq!(rendered.from.y, row as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5);
            assert_eq!(
                rendered.to.y,
                (row + 1) as f32 * ROW_HEIGHT + ROW_HEIGHT * 0.5
            );
        }
    }

    #[test]
    fn scene_renders_diverging_branches() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("A", &["Base"]),
            commit("B", &["Base"]),
            commit("Base", &[]),
        ]);
        let scene = GraphScene::from_pages(&[page]);

        assert_eq!(scene.dots.len(), 3);
        assert_eq!(scene.lines.len(), 2);
        let target = GraphPosition { row: 2, lane: 0 };
        assert_eq!(
            line(
                &scene,
                GraphPosition { row: 0, lane: 0 },
                target,
                GraphEdgeKind::FirstParent
            )
            .route,
            GraphLineRoute::Direct
        );
        assert_eq!(
            line(
                &scene,
                GraphPosition { row: 1, lane: 1 },
                target,
                GraphEdgeKind::FirstParent
            )
            .route,
            GraphLineRoute::Direct
        );
        assert_eq!(dot(&scene, "B").point.x, GRAPH_PADDING + LANE_WIDTH);
    }

    #[test]
    fn scene_renders_merges_and_multiple_parents() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("M", &["A", "B", "C"]),
            commit("A", &[]),
            commit("B", &[]),
            commit("C", &[]),
        ]);
        let scene = GraphScene::from_pages(&[page]);

        assert_eq!(dot(&scene, "M").kind, GraphNodeKind::Merge);
        assert_eq!(scene.lines.len(), 3);
        let source = GraphPosition { row: 0, lane: 0 };
        let first = line(
            &scene,
            source,
            GraphPosition { row: 1, lane: 0 },
            GraphEdgeKind::FirstParent,
        );
        assert_eq!(first.route, GraphLineRoute::Direct);
        let second = line(
            &scene,
            source,
            GraphPosition { row: 2, lane: 1 },
            GraphEdgeKind::AdditionalParent,
        );
        assert_eq!(second.route, GraphLineRoute::Direct);
        let third = line(
            &scene,
            source,
            GraphPosition { row: 3, lane: 2 },
            GraphEdgeKind::AdditionalParent,
        );
        assert_eq!(third.route, GraphLineRoute::Direct);
        assert!(scene.indicators.is_empty());
    }

    #[test]
    fn scene_resolves_connections_across_pages() {
        let mut state = GraphState::new();
        let page1 = state.layout_page(vec![commit("M", &["A", "B"]), commit("A", &["S"])]);
        let scene1 = GraphScene::from_pages(std::slice::from_ref(&page1));
        assert_eq!(scene1.indicators.len(), 2);
        let continuation = scene1
            .lines
            .iter()
            .find(|line| {
                line.route == GraphLineRoute::Continuation
                    && line.from_position == GraphPosition { row: 1, lane: 0 }
            })
            .unwrap();
        assert_eq!(continuation.to_position, None);

        let page2 = state.layout_page(vec![commit("B", &["S"]), commit("S", &[])]);
        let scene = GraphScene::from_pages(&[page1, page2]);
        assert!(scene.indicators.is_empty());
        assert!(
            scene
                .lines
                .iter()
                .all(|line| line.route != GraphLineRoute::Continuation)
        );
        let m_to_b = line(
            &scene,
            GraphPosition { row: 0, lane: 0 },
            GraphPosition { row: 2, lane: 1 },
            GraphEdgeKind::AdditionalParent,
        );
        assert_eq!(m_to_b.route, GraphLineRoute::Direct);
        let a_to_s = line(
            &scene,
            GraphPosition { row: 1, lane: 0 },
            GraphPosition { row: 3, lane: 0 },
            GraphEdgeKind::FirstParent,
        );
        assert_eq!(a_to_s.route, GraphLineRoute::Direct);
        assert_eq!(
            line(
                &scene,
                GraphPosition { row: 2, lane: 1 },
                GraphPosition { row: 3, lane: 0 },
                GraphEdgeKind::FirstParent,
            )
            .route,
            GraphLineRoute::Direct
        );
    }

    #[test]
    fn scene_marks_backward_connections() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![
            commit("M", &["A", "B"]),
            commit("A", &["P"]),
            commit("P", &[]),
            commit("B", &["P"]),
        ]);
        let scene = GraphScene::from_pages(&[page]);

        let backward = line(
            &scene,
            GraphPosition { row: 3, lane: 1 },
            GraphPosition { row: 2, lane: 0 },
            GraphEdgeKind::FirstParent,
        );
        assert_eq!(backward.route, GraphLineRoute::Backward);
        assert!(backward.to.y < backward.from.y);
        assert!(
            scene
                .lines
                .iter()
                .filter(|line| line.parent_kind == GraphEdgeKind::FirstParent)
                .any(|line| line.route == GraphLineRoute::Backward)
        );
    }

    #[test]
    fn scene_shows_unresolved_boundary_indicators() {
        let mut state = GraphState::new();
        let page = state.layout_page(vec![commit("C", &["Missing"])]);
        let scene = GraphScene::from_pages(&[page]);

        assert_eq!(scene.lines.len(), 1);
        let rendered = &scene.lines[0];
        assert_eq!(rendered.route, GraphLineRoute::Continuation);
        assert_eq!(rendered.to_position, None);
        assert_eq!(rendered.to.y, ROW_HEIGHT);
        assert_eq!(rendered.from_position, GraphPosition { row: 0, lane: 0 });
        assert_eq!(scene.indicators.len(), 1);
        let indicator = &scene.indicators[0];
        assert_eq!(indicator.parent_commit_id, "Missing");
        assert_eq!(indicator.lane, 0);
        assert_eq!(indicator.point.y, ROW_HEIGHT);
        assert_eq!(indicator.point.x, GRAPH_PADDING);
    }

    #[test]
    fn scene_uses_external_continuation_when_pages_are_stripped() {
        let mut state = GraphState::new();
        let mut page = state.layout_page(vec![commit("C", &["Missing"])]);
        let continuation = std::mem::take(&mut page.continuation);
        assert!(page.continuation.active_connections().is_empty());
        assert!(!continuation.active_connections().is_empty());
        let scene = GraphScene::from_pages_with_continuation(&[page], &continuation);
        assert_eq!(scene.indicators.len(), 1);
        assert_eq!(scene.lines.len(), 1);
        assert_eq!(scene.lines[0].route, GraphLineRoute::Continuation);
    }

    #[test]
    fn large_loaded_history_scene_builds_and_culls_within_bounds() {
        const TOTAL: usize = 5000;
        const PAGE_SIZE: usize = 100;
        let mut state = GraphState::new();
        let mut pages = Vec::new();
        for start in (0..TOTAL).step_by(PAGE_SIZE) {
            let mut commits = Vec::with_capacity(PAGE_SIZE);
            for index in start..start + PAGE_SIZE {
                let id = format!("c{index}");
                if index + 1 < TOTAL {
                    let parent = format!("c{}", index + 1);
                    commits.push(commit(&id, &[parent.as_str()]));
                } else {
                    commits.push(commit(&id, &[]));
                }
            }
            let mut page = state.layout_page(commits);
            page.continuation = GraphState::new();
            pages.push(page);
        }

        let started = std::time::Instant::now();
        let scene = GraphScene::from_pages_with_continuation(&pages, &state);
        let elapsed = started.elapsed();
        assert_eq!(scene.dots.len(), TOTAL);
        assert_eq!(scene.lines.len(), TOTAL - 1);
        assert!(scene.indicators.is_empty());

        let content_top = 2500.0 * ROW_HEIGHT;
        let content_bottom = 2520.0 * ROW_HEIGHT;
        let visible_dots = scene
            .dots
            .iter()
            .filter(|dot| dot.point.y >= content_top - 8.0 && dot.point.y <= content_bottom + 8.0)
            .count();
        let visible_lines = scene
            .lines
            .iter()
            .filter(|line| {
                let min_y = line.from.y.min(line.to.y);
                let max_y = line.from.y.max(line.to.y);
                !(max_y < content_top - 1.0 || min_y > content_bottom + 1.0)
            })
            .count();
        assert!(visible_dots <= 22);
        assert!(visible_lines <= 24);
        println!(
            "graph_scene_5000 build_us={} dots={} lines={} visible_dots={} visible_lines={}",
            elapsed.as_micros(),
            scene.dots.len(),
            scene.lines.len(),
            visible_dots,
            visible_lines
        );
    }
}
