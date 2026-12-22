use eframe::egui::{Pos2, Rect, Vec2};

use super::tree_layout::{NODE_RADIUS, TreeBounds, TreeLayout, TreeLayoutNode, TreePoint};

pub(crate) const MIN_ZOOM: f32 = 0.06;
pub(crate) const MAX_ZOOM: f32 = 3.0;
const DEFAULT_FOCUS_ZOOM: f32 = 0.9;
const FIT_PADDING: f32 = 56.0;
const HIT_RADIUS_SCREEN: f32 = 12.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct CanvasCamera {
    pub center: TreePoint,
    pub zoom: f32,
}

impl Default for CanvasCamera {
    fn default() -> Self {
        Self {
            center: TreePoint { x: 0.0, y: 0.0 },
            zoom: 1.0,
        }
    }
}

impl CanvasCamera {
    pub(crate) fn new(center: TreePoint, zoom: f32) -> Self {
        Self {
            center,
            zoom: zoom.clamp(MIN_ZOOM, MAX_ZOOM),
        }
    }

    pub(crate) fn world_to_screen(&self, world: TreePoint, viewport: Rect) -> Pos2 {
        let center = viewport.center();
        Pos2::new(
            center.x + (world.x - self.center.x) * self.zoom,
            center.y + (world.y - self.center.y) * self.zoom,
        )
    }

    pub(crate) fn screen_to_world(&self, screen: Pos2, viewport: Rect) -> TreePoint {
        let center = viewport.center();
        TreePoint {
            x: self.center.x + (screen.x - center.x) / self.zoom,
            y: self.center.y + (screen.y - center.y) / self.zoom,
        }
    }

    #[allow(dead_code)]
    pub(crate) fn pan_screen(&mut self, delta: Vec2) {
        if !delta.x.is_finite() || !delta.y.is_finite() {
            return;
        }
        self.center.x -= delta.x / self.zoom;
        self.center.y -= delta.y / self.zoom;
    }

    #[allow(dead_code)]
    pub(crate) fn visible_world_bounds(&self, viewport: Rect) -> TreeBounds {
        let top_left = self.screen_to_world(viewport.left_top(), viewport);
        let bottom_right = self.screen_to_world(viewport.right_bottom(), viewport);
        TreeBounds {
            min_x: top_left.x.min(bottom_right.x),
            min_y: top_left.y.min(bottom_right.y),
            max_x: top_left.x.max(bottom_right.x),
            max_y: top_left.y.max(bottom_right.y),
        }
    }

    #[allow(dead_code)]
    pub(crate) fn zoom_around(&mut self, anchor: Pos2, viewport: Rect, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let world_at_anchor = self.screen_to_world(anchor, viewport);
        let new_zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        if (new_zoom - self.zoom).abs() <= f32::EPSILON {
            return;
        }
        self.zoom = new_zoom;
        let center = viewport.center();
        self.center = TreePoint {
            x: world_at_anchor.x - (anchor.x - center.x) / new_zoom,
            y: world_at_anchor.y - (anchor.y - center.y) / new_zoom,
        };
    }

    pub(crate) fn fit(bounds: &TreeBounds, viewport: Rect, padding: f32) -> Option<Self> {
        let available_width = (viewport.width() - padding * 2.0).max(1.0);
        let available_height = (viewport.height() - padding * 2.0).max(1.0);
        let fit_zoom = (available_width / bounds.width().max(1.0))
            .min(available_height / bounds.height().max(1.0));
        if !fit_zoom.is_finite() || fit_zoom < MIN_ZOOM {
            return None;
        }
        Some(Self {
            center: bounds.center(),
            zoom: fit_zoom.min(MAX_ZOOM),
        })
    }
}

pub(crate) fn initial_camera(
    bounds: &TreeBounds,
    viewport: Rect,
    selected: Option<TreePoint>,
) -> CanvasCamera {
    CanvasCamera::fit(bounds, viewport, FIT_PADDING).unwrap_or_else(|| {
        CanvasCamera::new(
            selected.unwrap_or_else(|| bounds.center()),
            DEFAULT_FOCUS_ZOOM,
        )
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CameraAnimation {
    from: CanvasCamera,
    to: CanvasCamera,
    elapsed: f32,
    duration: f32,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct CanvasState {
    pub camera: CanvasCamera,
    animation: Option<CameraAnimation>,
    zoom_goal: Option<(f32, Pos2, Rect)>,
    pan_target: Option<TreePoint>,
    pan_velocity: Vec2,
    initialized_generation: Option<u64>,
}

impl CanvasState {
    pub(crate) fn ensure_initialized(
        &mut self,
        generation: u64,
        bounds: &TreeBounds,
        viewport: Rect,
        selected: Option<TreePoint>,
    ) {
        if self.initialized_generation != Some(generation) {
            self.camera = initial_camera(bounds, viewport, selected);
            self.animation = None;
            self.zoom_goal = None;
            self.pan_target = None;
            self.pan_velocity = Vec2::ZERO;
            self.initialized_generation = Some(generation);
        }
    }

    pub(crate) fn focus_on(&mut self, world: TreePoint, zoom: f32, duration: f32) {
        self.zoom_goal = None;
        self.pan_target = None;
        self.pan_velocity = Vec2::ZERO;
        let target = CanvasCamera::new(world, zoom);
        if duration <= 0.0
            || ((target.center.x - self.camera.center.x).abs() < 0.1
                && (target.center.y - self.camera.center.y).abs() < 0.1
                && (target.zoom - self.camera.zoom).abs() < 0.0001)
        {
            self.camera = target;
            self.animation = None;
            return;
        }
        self.animation = Some(CameraAnimation {
            from: self.camera,
            to: target,
            elapsed: 0.0,
            duration,
        });
    }

    pub(crate) fn advance(&mut self, dt: f32) -> bool {
        let dt = dt.max(0.0);
        if let Some((target, anchor, viewport)) = self.zoom_goal {
            let diff = target - self.camera.zoom;
            if diff.abs() < 0.0006 {
                self.camera.zoom = target;
                self.zoom_goal = None;
            } else {
                let world_at_anchor = self.camera.screen_to_world(anchor, viewport);
                let alpha = 1.0 - (-dt * 11.5).exp();
                self.camera.zoom += diff * alpha;
                let center = viewport.center();
                self.camera.center = TreePoint {
                    x: world_at_anchor.x - (anchor.x - center.x) / self.camera.zoom,
                    y: world_at_anchor.y - (anchor.y - center.y) / self.camera.zoom,
                };
                return true;
            }
        }
        if let Some(target) = self.pan_target {
            let alpha = 1.0 - (-dt.max(0.001) * 15.0).exp();
            let old = self.camera.center;
            let next = TreePoint {
                x: old.x + (target.x - old.x) * alpha,
                y: old.y + (target.y - old.y) * alpha,
            };
            let step_dt = dt.max(0.001);
            self.pan_velocity = Vec2::new(
                (next.x - old.x) * self.camera.zoom / step_dt * 0.75 + self.pan_velocity.x * 0.25,
                (next.y - old.y) * self.camera.zoom / step_dt * 0.75 + self.pan_velocity.y * 0.25,
            );
            self.camera.center = next;
            let remaining = ((target.x - next.x).powi(2) + (target.y - next.y).powi(2)).sqrt();
            if remaining < 0.04 {
                self.camera.center = target;
                self.pan_target = None;
            }
            return true;
        }
        if self.pan_velocity.length() > 0.35 {
            let decay = (-dt * 3.8).exp();
            let delta = self.pan_velocity * dt;
            self.camera.pan_screen(delta);
            self.pan_velocity *= decay;
            if self.pan_velocity.length() <= 0.35 {
                self.pan_velocity = Vec2::ZERO;
            }
            return true;
        }
        if self.animation.is_none() {
            return false;
        }
        let Some(mut animation) = self.animation.take() else {
            return false;
        };
        animation.elapsed += dt.max(0.0);
        let progress = (animation.elapsed / animation.duration).clamp(0.0, 1.0);
        let eased = progress * progress * progress * (progress * (progress * 6.0 - 15.0) + 10.0);
        self.camera = CanvasCamera {
            center: TreePoint {
                x: animation.from.center.x
                    + (animation.to.center.x - animation.from.center.x) * eased,
                y: animation.from.center.y
                    + (animation.to.center.y - animation.from.center.y) * eased,
            },
            zoom: animation.from.zoom + (animation.to.zoom - animation.from.zoom) * eased,
        };
        if progress >= 1.0 {
            self.camera = animation.to;
            self.animation = None;
            false
        } else {
            self.animation = Some(animation);
            true
        }
    }

    #[cfg(test)]
    pub(crate) fn is_animating(&self) -> bool {
        self.animation.is_some()
            || self.zoom_goal.is_some()
            || self.pan_target.is_some()
            || self.pan_velocity.length() > 0.35
    }

    #[allow(dead_code)]
    pub(crate) fn cancel_animation(&mut self) {
        self.animation = None;
        self.zoom_goal = None;
        self.pan_target = None;
        self.pan_velocity = Vec2::ZERO;
    }

    #[allow(dead_code)]
    pub(crate) fn pan_screen(&mut self, delta: Vec2) {
        if delta == Vec2::ZERO {
            return;
        }
        self.cancel_animation();
        self.camera.pan_screen(delta);
    }

    pub(crate) fn pan_drag(&mut self, delta: Vec2) {
        if delta == Vec2::ZERO || !delta.x.is_finite() || !delta.y.is_finite() {
            return;
        }
        self.animation = None;
        self.zoom_goal = None;
        self.pan_velocity = Vec2::ZERO;
        let target = self.pan_target.unwrap_or(self.camera.center);
        self.pan_target = Some(TreePoint {
            x: target.x - delta.x / self.camera.zoom,
            y: target.y - delta.y / self.camera.zoom,
        });
    }

    #[allow(dead_code)]
    pub(crate) fn zoom_around(&mut self, anchor: Pos2, viewport: Rect, factor: f32) {
        self.cancel_animation();
        self.camera.zoom_around(anchor, viewport, factor);
    }

    pub(crate) fn smooth_zoom_around(&mut self, anchor: Pos2, viewport: Rect, factor: f32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        self.animation = None;
        self.pan_target = None;
        self.pan_velocity = Vec2::ZERO;
        let base = self
            .zoom_goal
            .map(|goal| goal.0)
            .unwrap_or(self.camera.zoom);
        let target = (base * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom_goal = Some((target, anchor, viewport));
    }
}

pub(crate) fn hit_test_node<'a>(
    layout: &'a TreeLayout,
    camera: &CanvasCamera,
    viewport: Rect,
    screen_position: Pos2,
) -> Option<&'a TreeLayoutNode> {
    let world = camera.screen_to_world(screen_position, viewport);
    let hit_radius = (HIT_RADIUS_SCREEN / camera.zoom).max(NODE_RADIUS);
    layout.nearest_node(world, hit_radius)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{Commit, GraphState};

    fn viewport() -> Rect {
        Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(900.0, 560.0))
    }

    #[test]
    fn pan_and_transform_roundtrip() {
        let viewport = viewport();
        let mut camera = CanvasCamera::new(TreePoint { x: 40.0, y: -20.0 }, 1.5);
        let world = TreePoint { x: 125.0, y: 90.0 };
        let screen = camera.world_to_screen(world, viewport);
        let roundtrip = camera.screen_to_world(screen, viewport);
        assert!((roundtrip.x - world.x).abs() < 0.001);
        assert!((roundtrip.y - world.y).abs() < 0.001);

        camera.pan_screen(Vec2::new(30.0, -15.0));
        assert!((camera.center.x - 20.0).abs() < 0.001);
        assert!((camera.center.y - -10.0).abs() < 0.001);
    }

    #[test]
    fn zoom_preserves_cursor_world_point_and_enforces_limits() {
        let viewport = viewport();
        let mut camera = CanvasCamera::new(TreePoint { x: 10.0, y: 20.0 }, 1.0);
        let anchor = Pos2::new(720.0, 140.0);
        let before = camera.screen_to_world(anchor, viewport);
        camera.zoom_around(anchor, viewport, 1.6);
        let after = camera.screen_to_world(anchor, viewport);
        assert!((camera.zoom - 1.6).abs() < 0.001);
        assert!((after.x - before.x).abs() < 0.001);
        assert!((after.y - before.y).abs() < 0.001);

        camera.zoom_around(anchor, viewport, 1000.0);
        assert_eq!(camera.zoom, MAX_ZOOM);
        let at_max = camera.screen_to_world(anchor, viewport);
        camera.zoom_around(anchor, viewport, 0.00001);
        assert_eq!(camera.zoom, MIN_ZOOM);
        let at_min = camera.screen_to_world(anchor, viewport);
        assert!((at_min.x - at_max.x).abs() < 0.01);
        assert!((at_min.y - at_max.y).abs() < 0.01);
    }

    #[test]
    fn initial_camera_fits_small_tree_and_focuses_selected_for_huge_tree() {
        let viewport = viewport();
        let small = TreeBounds {
            min_x: -100.0,
            min_y: -100.0,
            max_x: 100.0,
            max_y: 100.0,
        };
        let fit = initial_camera(&small, viewport, None);
        assert!(fit.zoom > 1.0);
        assert_eq!(fit.center, small.center());

        let huge = TreeBounds {
            min_x: -500.0,
            min_y: 0.0,
            max_x: 500.0,
            max_y: 200_000.0,
        };
        let selected = TreePoint { x: 0.0, y: 0.0 };
        let focused = initial_camera(&huge, viewport, Some(selected));
        assert_eq!(focused.zoom, DEFAULT_FOCUS_ZOOM.clamp(MIN_ZOOM, MAX_ZOOM));
        assert_eq!(focused.center, selected);
    }

    #[test]
    fn camera_animation_is_bounded_and_stops_when_complete() {
        let mut state = CanvasState::default();
        state.focus_on(
            TreePoint {
                x: 300.0,
                y: -200.0,
            },
            1.5,
            0.2,
        );
        assert!(state.is_animating());
        assert!(state.advance(0.05));
        assert!(state.is_animating());
        assert!(!state.advance(0.2));
        assert!(!state.is_animating());
        assert_eq!(
            state.camera.center,
            TreePoint {
                x: 300.0,
                y: -200.0
            }
        );
        assert_eq!(state.camera.zoom, 1.5);
        assert!(!state.advance(0.016));
    }

    #[test]
    fn hit_testing_selects_nodes_and_reports_empty_canvas() {
        let mut graph_state = GraphState::new();
        let page = graph_state.layout_page(vec![
            Commit {
                id: "A".to_owned(),
                author_name: String::new(),
                author_email: String::new(),
                author_timestamp: 0,
                committer_name: String::new(),
                committer_email: String::new(),
                timestamp: 0,
                message: String::new(),
                parent_ids: vec!["B".to_owned()],
            },
            Commit {
                id: "B".to_owned(),
                author_name: String::new(),
                author_email: String::new(),
                author_timestamp: 0,
                committer_name: String::new(),
                committer_email: String::new(),
                timestamp: 0,
                message: String::new(),
                parent_ids: Vec::new(),
            },
        ]);
        let layout = TreeLayout::build(&[page], &graph_state);
        let viewport = viewport();
        let camera = initial_camera(&layout.bounds, viewport, None);
        let node = layout.node("A").unwrap();
        let screen = camera.world_to_screen(node.position, viewport);
        let hit = hit_test_node(&layout, &camera, viewport, screen).unwrap();
        assert_eq!(hit.commit_id, "A");
        assert!(
            hit_test_node(
                &layout,
                &camera,
                viewport,
                Pos2::new(viewport.right() - 10.0, viewport.bottom() - 10.0),
            )
            .is_none()
        );
    }
}
