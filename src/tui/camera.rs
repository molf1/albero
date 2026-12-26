// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

#[cfg(test)]
use albero_core::tree_layout::{NODE_RADIUS, TreeLayout, TreeLayoutNode};
use albero_core::tree_layout::{TreeBounds, TreePoint};

use crate::geom2d::{Pos2, Rect, Vec2};

const DEFAULT_FOCUS_ZOOM: f32 = 0.9;
const FIT_PADDING: f32 = 56.0;
const FRAME_PADDING_Y: f32 = 12.0;
pub(crate) const MIN_NEIGHBOR_PX: f32 = 32.0;
pub(crate) const MAX_ZOOM_CAP: f32 = 12.0;
pub(crate) const SMALL_TREE_COMMITS: usize = 30;
pub(crate) const SMALL_TREE_MAX_FACTOR: f32 = 4.0;
#[cfg(test)]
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
        let zoom = if zoom.is_finite() && zoom > 0.0 {
            zoom
        } else {
            1.0
        };
        Self { center, zoom }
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

pub(crate) fn neighbor_distances(points: &[TreePoint]) -> Vec<f32> {
    let n = points.len();
    if n == 0 {
        return Vec::new();
    }
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for p in points {
        min_x = min_x.min(p.x);
        max_x = max_x.max(p.x);
        min_y = min_y.min(p.y);
        max_y = max_y.max(p.y);
    }
    let diag = ((max_x - min_x).powi(2) + (max_y - min_y).powi(2)).sqrt();
    let cell = (diag / (n as f32).sqrt()).max(0.25);
    let cols = (((max_x - min_x) / cell).floor() as usize + 1).max(1);
    let rows = (((max_y - min_y) / cell).floor() as usize + 1).max(1);
    let cell_count = cols.saturating_mul(rows);
    let mut counts = vec![0u32; cell_count];
    let mut cell_of = vec![0u32; n];
    for (i, p) in points.iter().enumerate() {
        let col = (((p.x - min_x) / cell).floor() as i64).clamp(0, cols as i64 - 1) as usize;
        let row = (((p.y - min_y) / cell).floor() as i64).clamp(0, rows as i64 - 1) as usize;
        let cell_idx = row * cols + col;
        cell_of[i] = cell_idx as u32;
        counts[cell_idx] += 1;
    }
    let mut starts = vec![0u32; cell_count + 1];
    for i in 0..cell_count {
        starts[i + 1] = starts[i] + counts[i];
    }
    let mut cursor = starts[..cell_count].to_vec();
    let mut order = vec![0u32; n];
    for (i, &cell_idx) in cell_of.iter().enumerate() {
        let c = cell_idx as usize;
        order[cursor[c] as usize] = i as u32;
        cursor[c] += 1;
    }
    let mut nearest = Vec::with_capacity(n);
    let max_ring = cols.max(rows) as i32;
    for (i, p) in points.iter().enumerate() {
        if n < 2 {
            nearest.push(f32::INFINITY);
            continue;
        }
        let cell_idx = cell_of[i] as usize;
        let col = (cell_idx % cols) as i32;
        let row = (cell_idx / cols) as i32;
        let mut best = f32::INFINITY;
        for ring in 0..=max_ring {
            if best.is_finite() && ring as f32 * cell > best {
                break;
            }
            let r0 = (row - ring).max(0);
            let r1 = (row + ring).min(rows as i32 - 1);
            let c0 = (col - ring).max(0);
            let c1 = (col + ring).min(cols as i32 - 1);
            if r0 > r1 || c0 > c1 {
                continue;
            }
            for r in r0..=r1 {
                let edge_row = ring == 0 || r == r0 || r == r1;
                for c in c0..=c1 {
                    if ring > 0 && !edge_row && c != c0 && c != c1 {
                        continue;
                    }
                    let bucket = r as usize * cols + c as usize;
                    let bucket_start = starts[bucket] as usize;
                    let bucket_end = starts[bucket + 1] as usize;
                    for &j in &order[bucket_start..bucket_end] {
                        let j = j as usize;
                        if j == i {
                            continue;
                        }
                        let q = points[j];
                        let d = (p.x - q.x).powi(2) + (p.y - q.y).powi(2);
                        if d < best {
                            best = d;
                        }
                    }
                }
            }
        }
        nearest.push(best.sqrt());
    }
    nearest
}

pub(crate) fn min_neighbor_distance(points: &[TreePoint]) -> Option<f32> {
    if points.len() < 2 {
        return None;
    }
    neighbor_distances(points)
        .into_iter()
        .fold(None, |best: Option<f32>, d| {
            Some(best.map_or(d, |best| best.min(d)))
        })
}

pub(crate) const GROUND_SCREEN_FRACTION: f32 = 0.76;

pub(crate) fn rising_sun_radius(bounds: &TreeBounds) -> f32 {
    let bh = (bounds.max_y - bounds.min_y).max(1.0);
    (bh * 0.055).clamp(32.0, 120.0)
}

pub(crate) fn rising_sun_x(bounds: &TreeBounds) -> f32 {
    bounds.max_x + rising_sun_radius(bounds) * 1.2
}

pub(crate) fn initial_camera(
    bounds: &TreeBounds,
    viewport: Rect,
    selected: Option<TreePoint>,
    maturity: f32,
) -> CanvasCamera {
    initial_camera_for(
        bounds,
        viewport,
        selected,
        maturity,
        crate::config::config().scene.rising_sun,
    )
}

fn initial_camera_for(
    bounds: &TreeBounds,
    viewport: Rect,
    selected: Option<TreePoint>,
    maturity: f32,
    rising_sun: bool,
) -> CanvasCamera {
    let m = maturity.clamp(0.0, 1.0);
    let target_fraction = 0.30 + 0.55 * m;
    let frame_max_x = if rising_sun {
        let radius = rising_sun_radius(bounds);
        bounds.max_x.max(rising_sun_x(bounds) + radius)
    } else {
        bounds.max_x
    };
    let frame_width = (bounds.width() + (frame_max_x - bounds.max_x)).max(1.0);
    let frame_center_x = (bounds.min_x + frame_max_x) * 0.5;
    let height_zoom = viewport.height() * target_fraction / bounds.height().max(1.0);
    let width_zoom = (viewport.width() - FIT_PADDING * 2.0).max(1.0) / frame_width;
    let zoom = height_zoom.min(width_zoom);
    let zoom = if zoom.is_finite() && zoom > 1e-6 {
        zoom
    } else {
        selected.map(|_| DEFAULT_FOCUS_ZOOM).unwrap_or(1.0)
    };
    let desired_ground = viewport.top() + viewport.height() * GROUND_SCREEN_FRACTION;
    let min_ground = viewport.top() + FRAME_PADDING_Y - bounds.min_y * zoom;
    let max_ground = viewport.bottom() - FRAME_PADDING_Y - bounds.max_y * zoom;
    let ground_y = if min_ground <= max_ground {
        desired_ground.clamp(min_ground, max_ground)
    } else {
        viewport.center().y - bounds.center().y * zoom
    };
    let center_y = (viewport.center().y - ground_y) / zoom;
    CanvasCamera::new(
        TreePoint {
            x: frame_center_x,
            y: center_y,
        },
        zoom,
    )
}

pub(crate) fn zoom_limits(
    bounds: &TreeBounds,
    viewport: Rect,
    maturity: f32,
    commits: usize,
    min_neighbor: Option<f32>,
) -> (CanvasCamera, f32, f32) {
    let initial = initial_camera(bounds, viewport, None, maturity);
    let min_zoom = initial.zoom * 0.5;
    let raw_max = match min_neighbor {
        Some(d) if d.is_finite() && d > 1e-5 => (MIN_NEIGHBOR_PX / d).min(MAX_ZOOM_CAP),
        _ => MAX_ZOOM_CAP,
    };
    let mut max_zoom = raw_max.max(initial.zoom);
    if commits < SMALL_TREE_COMMITS {
        max_zoom = max_zoom
            .min(initial.zoom * SMALL_TREE_MAX_FACTOR)
            .max(initial.zoom);
    }
    (initial, min_zoom, max_zoom)
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct CameraAnimation {
    from: CanvasCamera,
    to: CanvasCamera,
    elapsed: f32,
    duration: f32,
}

#[derive(Debug, Clone)]
pub(crate) struct CanvasState {
    pub camera: CanvasCamera,
    animation: Option<CameraAnimation>,
    zoom_goal: Option<(f32, Pos2, Rect)>,
    pan_target: Option<TreePoint>,
    pan_velocity: Vec2,
    initialized_generation: Option<u64>,
    initialized_commits: usize,
    bounds: Option<TreeBounds>,
    maturity: f32,
    min_neighbor: Option<f32>,
    initial_camera: CanvasCamera,
    min_zoom: f32,
    max_zoom: f32,
    last_viewport: Option<Rect>,
    user_adjusted: bool,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            camera: CanvasCamera::default(),
            animation: None,
            zoom_goal: None,
            pan_target: None,
            pan_velocity: Vec2::ZERO,
            initialized_generation: None,
            initialized_commits: 0,
            bounds: None,
            maturity: 0.0,
            min_neighbor: None,
            initial_camera: CanvasCamera::default(),
            min_zoom: 1e-4,
            max_zoom: 1e6,
            last_viewport: None,
            user_adjusted: false,
        }
    }
}

impl CanvasState {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ensure_initialized(
        &mut self,
        generation: u64,
        commits: usize,
        bounds: &TreeBounds,
        viewport: Rect,
        _selected: Option<TreePoint>,
        maturity: f32,
        min_neighbor: Option<f32>,
    ) {
        let layout_changed = self.initialized_generation != Some(generation)
            || self.initialized_commits != commits
            || self.bounds != Some(*bounds)
            || (self.maturity - maturity).abs() > 1e-6
            || self.min_neighbor != min_neighbor;
        let viewport_changed = self.last_viewport != Some(viewport);
        if !layout_changed && !viewport_changed {
            return;
        }
        let (initial, min_zoom, max_zoom) =
            zoom_limits(bounds, viewport, maturity, commits, min_neighbor);
        self.bounds = Some(*bounds);
        self.maturity = maturity;
        self.min_neighbor = min_neighbor;
        self.initial_camera = initial;
        self.min_zoom = min_zoom;
        self.max_zoom = max_zoom;
        self.last_viewport = Some(viewport);
        self.initialized_generation = Some(generation);
        self.initialized_commits = commits;
        if !self.user_adjusted {
            self.camera = initial;
            self.animation = None;
            self.zoom_goal = None;
            self.pan_target = None;
            self.pan_velocity = Vec2::ZERO;
        } else {
            self.camera.zoom = self.camera.zoom.clamp(self.min_zoom, self.max_zoom);
        }
    }

    pub(crate) fn reset_to_initial(&mut self, viewport: Rect) {
        if let Some(bounds) = self.bounds {
            let (initial, min_zoom, max_zoom) = zoom_limits(
                &bounds,
                viewport,
                self.maturity,
                self.initialized_commits,
                self.min_neighbor,
            );
            self.initial_camera = initial;
            self.min_zoom = min_zoom;
            self.max_zoom = max_zoom;
            self.last_viewport = Some(viewport);
            self.camera = initial;
        } else {
            self.camera = self.initial_camera;
        }
        self.animation = None;
        self.zoom_goal = None;
        self.pan_target = None;
        self.pan_velocity = Vec2::ZERO;
        self.user_adjusted = false;
    }

    pub(crate) fn apply_screenshot_zoom(
        &mut self,
        head: TreePoint,
        factor: Option<f32>,
        use_max: bool,
    ) {
        let target = if use_max {
            self.max_zoom
        } else {
            self.initial_camera.zoom * factor.unwrap_or(1.0)
        };
        let zoom = target.clamp(self.min_zoom, self.max_zoom);
        self.camera = CanvasCamera::new(head, zoom);
        self.animation = None;
        self.zoom_goal = None;
        self.pan_target = None;
        self.pan_velocity = Vec2::ZERO;
        self.user_adjusted = true;
    }

    pub(crate) fn zoom_range(&self) -> (f32, f32) {
        (self.min_zoom, self.max_zoom)
    }

    pub(crate) fn initial_zoom(&self) -> f32 {
        self.initial_camera.zoom
    }

    pub(crate) fn focus_on(&mut self, world: TreePoint, zoom: f32, duration: f32) {
        self.zoom_goal = None;
        self.pan_target = None;
        self.pan_velocity = Vec2::ZERO;
        self.user_adjusted = true;
        let zoom = zoom.clamp(self.min_zoom, self.max_zoom);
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
        self.user_adjusted = true;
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
        self.user_adjusted = true;
        let base = self
            .zoom_goal
            .map(|goal| goal.0)
            .unwrap_or(self.camera.zoom);
        let target = (base * factor).clamp(self.min_zoom, self.max_zoom);
        self.zoom_goal = Some((target, anchor, viewport));
    }
}

#[cfg(test)]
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
    use albero_core::git::{CompactCommit, FullHistory};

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
        assert!(focused.zoom > 0.0 && focused.zoom.is_finite());
        assert!(focused.zoom < 0.01);
        assert_eq!(focused.center.x, 0.0);
    }

    #[test]
    fn initial_camera_frames_roots_and_sun_at_start_sizes() {
        let bounds = TreeBounds {
            min_x: -1000.0,
            min_y: -900.0,
            max_x: 1000.0,
            max_y: 360.0,
        };
        let radius = rising_sun_radius(&bounds);
        let sun_x = rising_sun_x(&bounds);
        assert!(sun_x - radius > bounds.max_x);
        for (w, h) in [(1280.0, 800.0), (900.0, 600.0)] {
            let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(w, h));
            let camera = initial_camera_for(&bounds, viewport, None, 1.0, true);
            let top = camera.world_to_screen(
                TreePoint {
                    x: bounds.min_x,
                    y: bounds.min_y,
                },
                viewport,
            );
            let bottom = camera.world_to_screen(
                TreePoint {
                    x: bounds.max_x,
                    y: bounds.max_y,
                },
                viewport,
            );
            assert!(top.x >= 0.0 && top.y >= FRAME_PADDING_Y - 0.01);
            assert!(bottom.x <= w && bottom.y <= h - FRAME_PADDING_Y + 0.01);
            let sun_left = camera.world_to_screen(
                TreePoint {
                    x: sun_x - radius,
                    y: 0.0,
                },
                viewport,
            );
            let sun_right = camera.world_to_screen(
                TreePoint {
                    x: sun_x + radius,
                    y: 0.0,
                },
                viewport,
            );
            assert!(sun_left.x >= 0.0 && sun_right.x <= w);
            let start_y = -radius * 1.05;
            let final_y = bounds.min_y + radius;
            for y in [
                start_y - radius,
                start_y + radius,
                final_y - radius,
                final_y + radius,
            ] {
                let p = camera.world_to_screen(TreePoint { x: sun_x, y }, viewport);
                assert!(p.y >= 0.0 && p.y <= h);
            }
        }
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
    #[test]
    fn zoom_limits_follow_start_and_neighbor_spacing() {
        let viewport = viewport();
        let bounds = TreeBounds {
            min_x: -100.0,
            min_y: -500.0,
            max_x: 100.0,
            max_y: 80.0,
        };
        let (sprout, sprout_min, sprout_max) = zoom_limits(&bounds, viewport, 0.0, 10, Some(2.0));
        let (adult, adult_min, adult_max) = zoom_limits(&bounds, viewport, 1.0, 300, Some(2.0));
        assert!((sprout_min - sprout.zoom * 0.5).abs() < 1e-6);
        assert!((adult_min - adult.zoom * 0.5).abs() < 1e-6);
        assert!((sprout_max - sprout.zoom * SMALL_TREE_MAX_FACTOR).abs() < 1e-6);
        assert!((adult_max - MAX_ZOOM_CAP).abs() < 1e-6);
        let (_, _, fallback_max) = zoom_limits(&bounds, viewport, 1.0, 300, None);
        assert!((fallback_max - MAX_ZOOM_CAP).abs() < 1e-5);

        let mut state = CanvasState::default();
        state.ensure_initialized(1, 300, &bounds, viewport, None, 1.0, Some(2.0));
        let (min_zoom, max_zoom) = state.zoom_range();
        assert!((min_zoom - adult.zoom * 0.5).abs() < 1e-6);
        assert!((max_zoom - 12.0).abs() < 1e-6);
        let anchor = Pos2::new(450.0, 280.0);
        state.smooth_zoom_around(anchor, viewport, 1000.0);
        for _ in 0..200 {
            state.advance(0.05);
        }
        assert!((state.camera.zoom - max_zoom).abs() < 1e-3);
        state.smooth_zoom_around(anchor, viewport, 0.0001);
        for _ in 0..200 {
            state.advance(0.05);
        }
        assert!((state.camera.zoom - min_zoom).abs() < 1e-3);
    }

    #[test]
    fn resize_and_reload_keep_initial_frame_until_user_zooms() {
        let viewport = viewport();
        let bounds = TreeBounds {
            min_x: -100.0,
            min_y: -500.0,
            max_x: 100.0,
            max_y: 80.0,
        };
        let mut state = CanvasState::default();
        state.ensure_initialized(1, 10, &bounds, viewport, None, 1.0, Some(2.0));
        let initial = initial_camera(&bounds, viewport, None, 1.0);
        assert_eq!(state.camera, initial);

        let resized = Rect::from_min_size(Pos2::ZERO, Vec2::new(1100.0, 700.0));
        state.ensure_initialized(1, 10, &bounds, resized, None, 1.0, Some(2.0));
        assert_eq!(state.camera, initial_camera(&bounds, resized, None, 1.0));

        let reloaded_bounds = TreeBounds {
            min_x: -120.0,
            min_y: -560.0,
            max_x: 120.0,
            max_y: 90.0,
        };
        state.ensure_initialized(2, 11, &reloaded_bounds, resized, None, 1.0, Some(2.0));
        assert_eq!(
            state.camera,
            initial_camera(&reloaded_bounds, resized, None, 1.0)
        );

        let anchor = Pos2::new(550.0, 350.0);
        state.smooth_zoom_around(anchor, resized, 2.0);
        for _ in 0..100 {
            state.advance(0.05);
        }
        let zoomed = state.camera;
        assert!(zoomed.zoom > initial.zoom);
        state.ensure_initialized(2, 11, &reloaded_bounds, viewport, None, 1.0, Some(2.0));
        assert_eq!(state.camera.center, zoomed.center);
        assert!((state.camera.zoom - zoomed.zoom).abs() < 1e-5);

        state.reset_to_initial(viewport);
        assert_eq!(
            state.camera,
            initial_camera(&reloaded_bounds, viewport, None, 1.0)
        );
        state.ensure_initialized(2, 11, &reloaded_bounds, resized, None, 1.0, Some(2.0));
        assert_eq!(
            state.camera,
            initial_camera(&reloaded_bounds, resized, None, 1.0)
        );
    }
}
