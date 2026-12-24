// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use super::bonsai::layout::Scene;
use super::canvas::CanvasCamera;
use super::tree_layout::TreePoint;
use crate::config::MinimapCorner;

pub(crate) const MINIMAP_MIN_REL_ZOOM: f32 = 3.0;
const MINIMAP_SIZE: Vec2 = Vec2::new(172.0, 132.0);
const MINIMAP_MARGIN: f32 = 12.0;
const MINIMAP_TOP_OFFSET: f32 = 40.0;

fn with_alpha(color: Color32, alpha: f32) -> Color32 {
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

pub(crate) fn should_show(rel_zoom: f32) -> bool {
    rel_zoom.is_finite() && rel_zoom >= MINIMAP_MIN_REL_ZOOM
}

fn corner_rect(viewport: Rect, corner: MinimapCorner) -> Rect {
    let x = match corner {
        MinimapCorner::TopRight | MinimapCorner::BottomRight => {
            viewport.right() - MINIMAP_MARGIN - MINIMAP_SIZE.x
        }
        MinimapCorner::TopLeft | MinimapCorner::BottomLeft => viewport.left() + MINIMAP_MARGIN,
    };
    let y = match corner {
        MinimapCorner::TopRight | MinimapCorner::TopLeft => viewport.top() + MINIMAP_TOP_OFFSET,
        MinimapCorner::BottomRight | MinimapCorner::BottomLeft => {
            viewport.bottom() - MINIMAP_MARGIN - MINIMAP_SIZE.y
        }
    };
    Rect::from_min_size(
        Pos2::new(x.max(viewport.left() + MINIMAP_MARGIN), y),
        MINIMAP_SIZE,
    )
}

pub(crate) fn layout_rect(
    viewport: Rect,
    inspector: Option<Rect>,
    status: Rect,
    corner: MinimapCorner,
) -> Rect {
    let available = |rect: Rect| {
        viewport.contains_rect(rect)
            && inspector.is_none_or(|panel| !rect.intersects(panel))
            && !rect.intersects(status.expand(4.0))
    };
    for candidate in [
        corner,
        MinimapCorner::TopRight,
        MinimapCorner::TopLeft,
        MinimapCorner::BottomRight,
        MinimapCorner::BottomLeft,
    ] {
        let rect = corner_rect(viewport, candidate);
        if available(rect) {
            return rect;
        }
    }
    let preferred = corner_rect(viewport, corner);
    let min_x = viewport.left() + MINIMAP_MARGIN;
    let min_y = viewport.top() + MINIMAP_MARGIN;
    let max_x = (viewport.right() - MINIMAP_MARGIN - MINIMAP_SIZE.x).max(min_x);
    let max_y = (viewport.bottom() - MINIMAP_MARGIN - MINIMAP_SIZE.y).max(min_y);
    let mut fallback = Rect::from_min_size(
        Pos2::new(
            preferred.min.x.clamp(min_x, max_x),
            preferred.min.y.clamp(min_y, max_y),
        ),
        MINIMAP_SIZE,
    );
    if fallback.intersects(status.expand(4.0)) {
        let above = status.top() - MINIMAP_SIZE.y - 8.0;
        fallback = Rect::from_min_size(
            Pos2::new(fallback.min.x, above.clamp(min_y, max_y)),
            MINIMAP_SIZE,
        );
    }
    fallback
}

#[derive(Clone, Copy)]
struct MiniMapTransform {
    center: Pos2,
    world_center: Pos2,
    scale: f32,
    bounds: (f32, f32, f32, f32),
}

impl MiniMapTransform {
    fn new(bounds: (f32, f32, f32, f32), rect: Rect) -> Self {
        let inner = rect.shrink(10.0);
        let (min_x, min_y, max_x, max_y) = bounds;
        let bw = (max_x - min_x).max(1.0);
        let bh = (max_y - min_y).max(1.0);
        let scale = (inner.width() / bw).min(inner.height() / bh).max(1e-4);
        Self {
            center: inner.center(),
            world_center: Pos2::new((min_x + max_x) * 0.5, (min_y + max_y) * 0.5),
            scale,
            bounds,
        }
    }

    fn world_to_mini(&self, point: Pos2) -> Pos2 {
        Pos2::new(
            self.center.x + (point.x - self.world_center.x) * self.scale,
            self.center.y + (point.y - self.world_center.y) * self.scale,
        )
    }

    fn mini_to_world(&self, point: Pos2) -> TreePoint {
        let (min_x, min_y, max_x, max_y) = self.bounds;
        TreePoint {
            x: (self.world_center.x + (point.x - self.center.x) / self.scale).clamp(min_x, max_x),
            y: (self.world_center.y + (point.y - self.center.y) / self.scale).clamp(min_y, max_y),
        }
    }
}

pub(crate) fn click_to_world(scene: &Scene, rect: Rect, pointer: Pos2) -> Option<TreePoint> {
    if !rect.contains(pointer) {
        return None;
    }
    let transform = MiniMapTransform::new(scene.bounds, rect);
    Some(transform.mini_to_world(pointer))
}

pub(crate) fn paint(
    painter: &Painter,
    scene: &Scene,
    camera: &CanvasCamera,
    canvas_viewport: Rect,
    rect: Rect,
) {
    let theme = crate::config::theme();
    super::tui::paint_frame(
        painter,
        rect,
        None,
        Some(with_alpha(theme.background, 0.96)),
        theme.border,
        theme.secondary(),
    );
    let transform = MiniMapTransform::new(scene.bounds, rect);
    let leaf = crate::config::mix(theme.leaf_dark, theme.leaf_light, 0.55);
    let leaf_color = with_alpha(leaf, 0.34);
    for pad in &scene.pads {
        let center = transform.world_to_mini(Pos2::new(pad.center.x, pad.center.y));
        let rx = pad.rx * transform.scale;
        let ry = pad.ry * transform.scale;
        if rx <= 0.1 || ry <= 0.1 {
            continue;
        }
        let mut points = Vec::with_capacity(12);
        for i in 0..12 {
            let a = i as f32 / 12.0 * std::f32::consts::TAU;
            points.push(Pos2::new(center.x + a.cos() * rx, center.y + a.sin() * ry));
        }
        painter.add(Shape::convex_polygon(points, leaf_color, Stroke::NONE));
    }
    let wood = crate::config::mix(theme.wood_dark, theme.wood_light, 0.55);
    let wood_color = with_alpha(wood, 0.62);
    for ribbon in scene.ribbons.iter().chain(scene.roots.iter()) {
        for pair in ribbon.pts.windows(2) {
            let a = transform.world_to_mini(Pos2::new(pair[0].x, pair[0].y));
            let b = transform.world_to_mini(Pos2::new(pair[1].x, pair[1].y));
            painter.line_segment([a, b], Stroke::new(1.0, wood_color));
        }
    }

    let zoom = camera.zoom.max(1e-6);
    let half_w = canvas_viewport.width() * 0.5 / zoom;
    let half_h = canvas_viewport.height() * 0.5 / zoom;
    let view_min = transform.world_to_mini(Pos2::new(
        camera.center.x - half_w,
        camera.center.y - half_h,
    ));
    let view_max = transform.world_to_mini(Pos2::new(
        camera.center.x + half_w,
        camera.center.y + half_h,
    ));
    let frame = Rect::from_two_pos(view_min, view_max).intersect(rect.shrink(6.0));
    if frame.is_positive() {
        let clipped = painter.with_clip_rect(rect.shrink(5.0));
        clipped.rect_stroke(
            frame,
            0.0,
            Stroke::new(1.0, with_alpha(theme.accent_soft(), 0.96)),
            StrokeKind::Inside,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> (f32, f32, f32, f32) {
        (-500.0, -1400.0, 500.0, 100.0)
    }

    #[test]
    fn minimap_starts_at_three_times_initial_zoom() {
        assert!(!should_show(1.0));
        assert!(!should_show(2.0));
        assert!(!should_show(2.99));
        assert!(should_show(3.0));
        assert!(should_show(12.0));
    }

    #[test]
    fn minimap_transform_roundtrips_and_clamps() {
        let rect = Rect::from_min_size(Pos2::new(100.0, 50.0), MINIMAP_SIZE);
        let transform = MiniMapTransform::new(bounds(), rect);
        let world = TreePoint {
            x: 120.0,
            y: -300.0,
        };
        let mini = transform.world_to_mini(Pos2::new(world.x, world.y));
        let back = transform.mini_to_world(mini);
        assert!((back.x - world.x).abs() < 0.01);
        assert!((back.y - world.y).abs() < 0.01);
        let center = transform.mini_to_world(rect.center());
        assert!((center.x - 0.0).abs() < 0.01);
        assert!((center.y - -650.0).abs() < 0.01);
        let outside =
            transform.mini_to_world(Pos2::new(rect.left() - 100.0, rect.bottom() + 100.0));
        assert_eq!(outside.x, -500.0);
        assert_eq!(outside.y, 100.0);
    }

    #[test]
    fn minimap_rect_avoids_status_bar_and_inspector() {
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let status = Rect::from_min_size(Pos2::new(560.0, 755.0), Vec2::new(160.0, 32.0));
        let rect = layout_rect(viewport, None, status, MinimapCorner::TopRight);
        assert!(!rect.intersects(status));
        assert!(viewport.contains_rect(rect));
        let inspector = Rect::from_min_size(Pos2::new(850.0, 52.0), Vec2::new(300.0, 500.0));
        let shifted = layout_rect(viewport, Some(inspector), status, MinimapCorner::TopRight);
        assert!(!shifted.intersects(inspector));
        assert!(!shifted.intersects(status));
        assert!(viewport.contains_rect(shifted));
        let bottom_left = layout_rect(viewport, None, status, MinimapCorner::BottomLeft);
        assert_eq!(bottom_left.left(), viewport.left() + MINIMAP_MARGIN);
        assert_eq!(bottom_left.bottom(), viewport.bottom() - MINIMAP_MARGIN);
        assert!(!bottom_left.intersects(status));
    }
}
