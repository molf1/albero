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

    pub(crate) fn pan_screen(&mut self, delta: Vec2) {
        if !delta.x.is_finite() || !delta.y.is_finite() {
            return;
        }
        self.center.x -= delta.x / self.zoom;
        self.center.y -= delta.y / self.zoom;
    }
}

pub(crate) const GROUND_SCREEN_FRACTION: f32 = 0.76;

pub(crate) fn initial_camera(
    bounds: &TreeBounds,
    viewport: Rect,
    selected: Option<TreePoint>,
    maturity: f32,
) -> CanvasCamera {
    let m = maturity.clamp(0.0, 1.0);
    let target_fraction = 0.30 + 0.55 * m;
    let height_zoom = viewport.height() * target_fraction / bounds.height().max(1.0);
    let width_zoom = (viewport.width() - FIT_PADDING * 2.0).max(1.0) / bounds.width().max(1.0);
    let zoom = height_zoom.min(width_zoom);
    if !zoom.is_finite() || zoom < MIN_ZOOM {
        return selected
            .map(|point| CanvasCamera::new(point, DEFAULT_FOCUS_ZOOM))
            .unwrap_or_else(|| CanvasCamera::new(bounds.center(), MIN_ZOOM));
    }
    let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    let ground_y = viewport.top() + viewport.height() * GROUND_SCREEN_FRACTION;
    let center_y = (viewport.center().y - ground_y) / zoom;
    CanvasCamera::new(
        TreePoint {
            x: bounds.center().x,
            y: center_y,
        },
        zoom,
    )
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
    initialized_commits: usize,
}

impl CanvasState {
    pub(crate) fn ensure_initialized(
        &mut self,
        generation: u64,
        commits: usize,
        bounds: &TreeBounds,
        viewport: Rect,
        selected: Option<TreePoint>,
        maturity: f32,
    ) {
        if self.initialized_generation != Some(generation) || self.initialized_commits != commits {
            self.camera = initial_camera(bounds, viewport, selected, maturity);
            self.animation = None;
            self.zoom_goal = None;
            self.pan_target = None;
            self.pan_velocity = Vec2::ZERO;
            self.initialized_generation = Some(generation);
            self.initialized_commits = commits;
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
    use crate::git::{CompactCommit, FullHistory};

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
    fn initial_camera_uses_maturity_and_keeps_ground_line() {
        let viewport = viewport();
        let bounds = TreeBounds {
            min_x: -100.0,
            min_y: -500.0,
            max_x: 100.0,
            max_y: 80.0,
        };
        let sprout = initial_camera(&bounds, viewport, None, 0.0);
        let adult = initial_camera(&bounds, viewport, None, 1.0);
        let sprout_fraction = bounds.height() * sprout.zoom / viewport.height();
        let adult_fraction = bounds.height() * adult.zoom / viewport.height();
        assert!((sprout_fraction - 0.30).abs() < 0.02);
        assert!((adult_fraction - 0.85).abs() < 0.02);
        let ground = TreePoint { x: 0.0, y: 0.0 };
        let sprout_ground = sprout.world_to_screen(ground, viewport).y;
        let adult_ground = adult.world_to_screen(ground, viewport).y;
        let expected = viewport.top() + viewport.height() * GROUND_SCREEN_FRACTION;
        assert!((sprout_ground - expected).abs() < 0.01);
        assert!((adult_ground - expected).abs() < 0.01);

        let huge = TreeBounds {
            min_x: -500.0,
            min_y: 0.0,
            max_x: 500.0,
            max_y: 200_000.0,
        };
        let selected = TreePoint { x: 0.0, y: 0.0 };
        let focused = initial_camera(&huge, viewport, Some(selected), 1.0);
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
        let a = format!("{:040x}", 0xaau8);
        let b = format!("{:040x}", 0xbbu8);
        let history = FullHistory {
            commits: vec![
                CompactCommit {
                    id: gix::ObjectId::from_hex(a.as_bytes()).unwrap(),
                    time: 100,
                    author: 0,
                    first_parent: 0,
                    parent_count: 1,
                },
                CompactCommit {
                    id: gix::ObjectId::from_hex(b.as_bytes()).unwrap(),
                    time: 50,
                    author: 0,
                    first_parent: 1,
                    parent_count: 0,
                },
            ],
            parents: vec![1],
            authors: vec!["Author <author@example.com>".to_owned()],
            refs: vec![("main".to_owned(), 0)],
        };
        let layout = TreeLayout::build_from_history(&history, &a, &[]);
        let viewport = viewport();
        let camera = initial_camera(&layout.bounds, viewport, None, 1.0);
        let node = layout.node(&a).unwrap();
        let screen = camera.world_to_screen(node.position, viewport);
        let hit = hit_test_node(&layout, &camera, viewport, screen).unwrap();
        assert_eq!(hit.commit_id, a);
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
