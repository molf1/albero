// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use albero_core::layout::Scene;
use albero_core::tree_layout::TreePoint;
use ratatui::buffer::Buffer;
use ratatui::style::Style;
use ratatui::widgets::{Block, BorderType, Borders, Widget};

use super::camera::CanvasCamera;
use super::color_depth::{ColorDepth, ratatui_color};
use super::text::fill_rect;
use super::tree::{CELL_H, CELL_W, CellRect};
use crate::color::Color32;
use crate::config;
use crate::config::MinimapCorner;
use crate::geom2d::{Pos2, Rect, Vec2};

pub(crate) const MINIMAP_MIN_REL_ZOOM: f32 = 3.0;
pub(crate) const MINIMAP_WIDTH: i32 = 20;
pub(crate) const MINIMAP_HEIGHT: i32 = 8;
const MINIMAP_MARGIN: i32 = 1;
const MINIMAP_SHRINK: f32 = 10.0;
const MINIMAP_MIN_WIDTH: i32 = 6;
const MINIMAP_MIN_HEIGHT: i32 = 3;

pub(crate) fn should_show(rel_zoom: f32) -> bool {
    rel_zoom.is_finite() && rel_zoom >= MINIMAP_MIN_REL_ZOOM
}

fn virtual_rect(rect: CellRect) -> Rect {
    Rect::from_min_size(
        Pos2::new(rect.x as f32 * CELL_W, rect.y as f32 * CELL_H),
        Vec2::new(rect.w as f32 * CELL_W, rect.h as f32 * CELL_H),
    )
}

fn corner_rect(area: CellRect, corner: MinimapCorner, width: i32, height: i32) -> CellRect {
    let x = match corner {
        MinimapCorner::TopRight | MinimapCorner::BottomRight => {
            area.right() - MINIMAP_MARGIN - width
        }
        MinimapCorner::TopLeft | MinimapCorner::BottomLeft => area.x + MINIMAP_MARGIN,
    };
    let y = match corner {
        MinimapCorner::TopRight | MinimapCorner::TopLeft => area.y + MINIMAP_MARGIN,
        MinimapCorner::BottomRight | MinimapCorner::BottomLeft => {
            area.bottom() - MINIMAP_MARGIN - height
        }
    };
    CellRect::new(x, y, width, height)
}

fn available(area: CellRect, rect: CellRect, exclusions: &[CellRect]) -> bool {
    rect.x >= area.x
        && rect.y >= area.y
        && rect.right() <= area.right()
        && rect.bottom() <= area.bottom()
        && !exclusions.iter().any(|other| rect.intersects(*other))
}

pub(crate) fn layout_rect(
    area: CellRect,
    exclusions: &[CellRect],
    corner: MinimapCorner,
) -> CellRect {
    let max_w = area.w - MINIMAP_MARGIN * 2;
    let max_h = area.h - MINIMAP_MARGIN * 2;
    if max_w < MINIMAP_MIN_WIDTH || max_h < MINIMAP_MIN_HEIGHT {
        return CellRect::new(area.x, area.y, 0, 0);
    }
    let width = MINIMAP_WIDTH.min(max_w);
    let height = MINIMAP_HEIGHT.min(max_h);
    for candidate in [
        corner,
        MinimapCorner::TopRight,
        MinimapCorner::TopLeft,
        MinimapCorner::BottomRight,
        MinimapCorner::BottomLeft,
    ] {
        let rect = corner_rect(area, candidate, width, height);
        if available(area, rect, exclusions) {
            return rect;
        }
    }
    let preferred = corner_rect(area, corner, width, height);
    let min_x = area.x + MINIMAP_MARGIN;
    let min_y = area.y + MINIMAP_MARGIN;
    let max_x = (area.right() - MINIMAP_MARGIN - width).max(min_x);
    let max_y = (area.bottom() - MINIMAP_MARGIN - height).max(min_y);
    let fallback = CellRect::new(
        preferred.x.clamp(min_x, max_x),
        preferred.y.clamp(min_y, max_y),
        width,
        height,
    );
    if exclusions.iter().any(|other| fallback.intersects(*other)) {
        CellRect::new(area.x, area.y, 0, 0)
    } else {
        fallback
    }
}

#[derive(Clone, Copy)]
struct MiniMapTransform {
    center: Pos2,
    world_center: Pos2,
    scale: f32,
    bounds: (f32, f32, f32, f32),
}

impl MiniMapTransform {
    fn new(bounds: (f32, f32, f32, f32), rect: CellRect) -> Self {
        let area = virtual_rect(rect);
        let inner_w = (area.width() - MINIMAP_SHRINK * 2.0).max(1.0);
        let inner_h = (area.height() - MINIMAP_SHRINK * 2.0).max(1.0);
        let (min_x, min_y, max_x, max_y) = bounds;
        let bw = (max_x - min_x).max(1.0);
        let bh = (max_y - min_y).max(1.0);
        let scale = (inner_w / bw).min(inner_h / bh).max(1e-4);
        Self {
            center: area.center(),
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

pub(crate) fn click_to_world(scene: &Scene, rect: CellRect, pointer: Pos2) -> Option<TreePoint> {
    if !virtual_rect(rect).contains(pointer) {
        return None;
    }
    let transform = MiniMapTransform::new(scene.bounds, rect);
    Some(transform.mini_to_world(pointer))
}

fn put_fg(buf: &mut Buffer, x: i32, y: i32, ch: char, color: Color32, depth: ColorDepth) {
    if let Some(cell) = buf.cell_mut((x as u16, y as u16)) {
        let mut bytes = [0u8; 4];
        cell.set_symbol(ch.encode_utf8(&mut bytes));
        cell.fg = ratatui_color(color, depth);
    }
}

fn line_char(dx: i32, dy: i32) -> char {
    if dx == 0 && dy == 0 {
        '.'
    } else if dx.abs() > dy.abs() * 2 {
        '-'
    } else if dy.abs() > dx.abs() * 2 {
        '|'
    } else if (dx > 0) == (dy > 0) {
        '\\'
    } else {
        '/'
    }
}

fn draw_segment(
    buf: &mut Buffer,
    clip: CellRect,
    from: (i32, i32),
    to: (i32, i32),
    color: Color32,
    depth: ColorDepth,
) {
    let dx = to.0 - from.0;
    let dy = to.1 - from.1;
    let steps = dx.abs().max(dy.abs());
    let ch = line_char(dx, dy);
    if steps == 0 {
        if clip.contains(from.0, from.1) {
            put_fg(buf, from.0, from.1, ch, color, depth);
        }
        return;
    }
    let mut last = None;
    for step in 0..=steps {
        let t = step as f32 / steps as f32;
        let x = (from.0 as f32 + dx as f32 * t).round() as i32;
        let y = (from.1 as f32 + dy as f32 * t).round() as i32;
        if last == Some((x, y)) {
            continue;
        }
        last = Some((x, y));
        if clip.contains(x, y) {
            put_fg(buf, x, y, ch, color, depth);
        }
    }
}

fn world_to_cell(transform: &MiniMapTransform, point: Pos2, clip: CellRect) -> (i32, i32) {
    let mini = transform.world_to_mini(point);
    let col = (mini.x / CELL_W).floor() as i32;
    let row = (mini.y / CELL_H).floor() as i32;
    (
        col.clamp(clip.x, clip.right() - 1),
        row.clamp(clip.y, clip.bottom() - 1),
    )
}

pub(crate) fn paint(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    canvas_viewport: Rect,
    rect: CellRect,
    depth: ColorDepth,
) {
    let area = buf.area;
    if rect.w < 2
        || rect.h < 2
        || rect.x < i32::from(area.left())
        || rect.y < i32::from(area.top())
        || rect.right() > i32::from(area.right())
        || rect.bottom() > i32::from(area.bottom())
    {
        return;
    }
    let theme = config::theme();
    let fill = ratatui_color(theme.background, depth);
    fill_rect(
        buf,
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        Style::default().bg(fill),
    );
    let area_rect =
        ratatui::layout::Rect::new(rect.x as u16, rect.y as u16, rect.w as u16, rect.h as u16);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(
            Style::default()
                .fg(ratatui_color(theme.border, depth))
                .bg(fill),
        );
    Widget::render(block, area_rect, buf);
    let inner = CellRect::new(rect.x + 1, rect.y + 1, rect.w - 2, rect.h - 2);
    if inner.w <= 0 || inner.h <= 0 {
        return;
    }
    let transform = MiniMapTransform::new(scene.bounds, rect);
    let leaf = config::mix(theme.leaf_dark, theme.leaf_light, 0.55);
    let leaf_bg = config::mix(theme.background, leaf, 0.34);
    let leaf_bg = ratatui_color(leaf_bg, depth);
    for pad in &scene.pads {
        if !pad.rx.is_finite() || !pad.ry.is_finite() || pad.rx <= 0.0 || pad.ry <= 0.0 {
            continue;
        }
        let center = transform.world_to_mini(Pos2::new(pad.center.x, pad.center.y));
        let rx = pad.rx * transform.scale;
        let ry = pad.ry * transform.scale;
        if rx <= 0.1 || ry <= 0.1 {
            continue;
        }
        let min_col = (((center.x - rx) / CELL_W).floor() as i32).max(inner.x);
        let max_col = (((center.x + rx) / CELL_W).ceil() as i32).min(inner.right() - 1);
        let min_row = (((center.y - ry) / CELL_H).floor() as i32).max(inner.y);
        let max_row = (((center.y + ry) / CELL_H).ceil() as i32).min(inner.bottom() - 1);
        for row in min_row..=max_row {
            for col in min_col..=max_col {
                let cx = (col as f32 + 0.5) * CELL_W;
                let cy = (row as f32 + 0.5) * CELL_H;
                let nx = (cx - center.x) / rx;
                let ny = (cy - center.y) / ry;
                if nx * nx + ny * ny <= 1.0
                    && let Some(cell) = buf.cell_mut((col as u16, row as u16))
                {
                    cell.bg = leaf_bg;
                }
            }
        }
    }
    let wood = config::mix(theme.wood_dark, theme.wood_light, 0.55);
    let wood_fg = config::mix(theme.background, wood, 0.62);
    for ribbon in scene.ribbons.iter().chain(scene.roots.iter()) {
        for pair in ribbon.pts.windows(2) {
            let from = world_to_cell(&transform, Pos2::new(pair[0].x, pair[0].y), inner);
            let to = world_to_cell(&transform, Pos2::new(pair[1].x, pair[1].y), inner);
            draw_segment(buf, inner, from, to, wood_fg, depth);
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
    let mut x0 = (view_min.x / CELL_W).floor() as i32;
    let mut x1 = ((view_max.x / CELL_W).ceil() as i32 - 1).max(x0);
    let mut y0 = (view_min.y / CELL_H).floor() as i32;
    let mut y1 = ((view_max.y / CELL_H).ceil() as i32 - 1).max(y0);
    if x1 < inner.x || x0 >= inner.right() || y1 < inner.y || y0 >= inner.bottom() {
        return;
    }
    x0 = x0.clamp(inner.x, inner.right() - 1);
    x1 = x1.clamp(inner.x, inner.right() - 1);
    y0 = y0.clamp(inner.y, inner.bottom() - 1);
    y1 = y1.clamp(inner.y, inner.bottom() - 1);
    let view_fg = config::mix(theme.background, theme.accent_soft(), 0.96);
    if x0 == x1 && y0 == y1 {
        put_fg(buf, x0, y0, '+', view_fg, depth);
    } else if y0 == y1 {
        for x in x0..=x1 {
            put_fg(buf, x, y0, '-', view_fg, depth);
        }
    } else if x0 == x1 {
        for y in y0..=y1 {
            put_fg(buf, x0, y, '|', view_fg, depth);
        }
    } else {
        for x in x0 + 1..x1 {
            put_fg(buf, x, y0, '-', view_fg, depth);
            put_fg(buf, x, y1, '-', view_fg, depth);
        }
        for y in y0 + 1..y1 {
            put_fg(buf, x0, y, '|', view_fg, depth);
            put_fg(buf, x1, y, '|', view_fg, depth);
        }
        put_fg(buf, x0, y0, '+', view_fg, depth);
        put_fg(buf, x1, y0, '+', view_fg, depth);
        put_fg(buf, x0, y1, '+', view_fg, depth);
        put_fg(buf, x1, y1, '+', view_fg, depth);
    }
}

#[cfg(test)]
mod tests {
    use albero_core::git::{CompactCommit, FullHistory};
    use albero_core::tree_layout::TreeLayout;

    use super::*;

    fn bounds() -> (f32, f32, f32, f32) {
        (-500.0, -1400.0, 500.0, 100.0)
    }

    fn test_scene() -> Scene {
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
        layout.bonsai.expect("scene")
    }

    #[test]
    fn should_show_threshold_matches_three_times_initial_zoom() {
        assert!(!should_show(0.0));
        assert!(!should_show(1.0));
        assert!(!should_show(2.0));
        assert!(!should_show(2.99));
        assert!(should_show(3.0));
        assert!(should_show(12.0));
        assert!(!should_show(f32::NAN));
        assert!(!should_show(f32::INFINITY));
    }

    #[test]
    fn minimap_transform_roundtrips_and_clamps() {
        let rect = CellRect::new(10, 3, MINIMAP_WIDTH, MINIMAP_HEIGHT);
        let transform = MiniMapTransform::new(bounds(), rect);
        let world = TreePoint {
            x: 120.0,
            y: -300.0,
        };
        let mini = transform.world_to_mini(Pos2::new(world.x, world.y));
        let back = transform.mini_to_world(mini);
        assert!((back.x - world.x).abs() < 0.01);
        assert!((back.y - world.y).abs() < 0.01);
        let center = transform.mini_to_world(transform.center);
        assert!((center.x - 0.0).abs() < 0.01);
        assert!((center.y - -650.0).abs() < 0.01);
        let outside = transform.mini_to_world(Pos2::new(
            rect.x as f32 * CELL_W - 100.0,
            (rect.y + rect.h) as f32 * CELL_H + 100.0,
        ));
        assert_eq!(outside.x, -500.0);
        assert_eq!(outside.y, 100.0);
    }

    #[test]
    fn click_to_world_maps_inside_and_ignores_outside() {
        let scene = test_scene();
        let rect = CellRect::new(10, 3, MINIMAP_WIDTH, MINIMAP_HEIGHT);
        let center = virtual_rect(rect).center();
        let world = click_to_world(&scene, rect, center).expect("inside click");
        assert!(world.x.is_finite() && world.y.is_finite());
        let (min_x, min_y, max_x, max_y) = scene.bounds;
        assert!(world.x >= min_x && world.x <= max_x);
        assert!(world.y >= min_y && world.y <= max_y);
        let outside = Pos2::new(virtual_rect(rect).left() - 1.0, center.y);
        assert!(click_to_world(&scene, rect, outside).is_none());
    }

    #[test]
    fn minimap_rect_avoids_status_bar_and_inspector() {
        let viewport = CellRect::new(0, 0, 128, 40);
        let status = CellRect::new(0, 39, 128, 1);
        let rect = layout_rect(viewport, &[status], MinimapCorner::BottomRight);
        assert!(!rect.intersects(status));
        assert!(available(viewport, rect, &[status]));
        let inspector = CellRect::new(85, 3, 30, 30);
        let shifted = layout_rect(viewport, &[inspector, status], MinimapCorner::TopRight);
        assert!(!shifted.intersects(inspector));
        assert!(!shifted.intersects(status));
        assert!(available(viewport, shifted, &[inspector, status]));
        let bottom_left = layout_rect(viewport, &[status], MinimapCorner::BottomLeft);
        assert_eq!(bottom_left.x, viewport.x + MINIMAP_MARGIN);
        assert_eq!(bottom_left.bottom(), viewport.bottom() - MINIMAP_MARGIN);
        assert!(!bottom_left.intersects(status));
    }

    #[test]
    fn minimap_uses_all_four_configured_corners() {
        let area = CellRect::new(0, 0, 100, 40);
        let top_right = layout_rect(area, &[], MinimapCorner::TopRight);
        let top_left = layout_rect(area, &[], MinimapCorner::TopLeft);
        let bottom_right = layout_rect(area, &[], MinimapCorner::BottomRight);
        let bottom_left = layout_rect(area, &[], MinimapCorner::BottomLeft);
        assert_eq!(top_right.right(), area.right() - MINIMAP_MARGIN);
        assert_eq!(top_right.y, area.y + MINIMAP_MARGIN);
        assert_eq!(top_left.x, area.x + MINIMAP_MARGIN);
        assert_eq!(top_left.y, area.y + MINIMAP_MARGIN);
        assert_eq!(bottom_right.right(), area.right() - MINIMAP_MARGIN);
        assert_eq!(bottom_right.bottom(), area.bottom() - MINIMAP_MARGIN);
        assert_eq!(bottom_left.x, area.x + MINIMAP_MARGIN);
        assert_eq!(bottom_left.bottom(), area.bottom() - MINIMAP_MARGIN);
    }

    #[test]
    fn minimap_paints_frame_and_tree_without_panicking() {
        let scene = test_scene();
        let camera = CanvasCamera::default();
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(80.0 * CELL_W, 24.0 * CELL_H));
        for (width, height) in [(80u16, 24u16), (20, 5), (1, 1)] {
            let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, width, height));
            let area = CellRect::from_buffer(&buf);
            let rect = layout_rect(area, &[], MinimapCorner::TopRight);
            paint(&mut buf, &scene, &camera, viewport, rect, ColorDepth::Rgb);
        }
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 80, 24));
        let area = CellRect::from_buffer(&buf);
        let rect = layout_rect(area, &[], MinimapCorner::TopRight);
        paint(&mut buf, &scene, &camera, viewport, rect, ColorDepth::Rgb);
        assert_eq!(buf[(rect.x as u16, rect.y as u16)].symbol(), "┌");
        assert_eq!(
            buf[((rect.right() - 1) as u16, (rect.bottom() - 1) as u16)].symbol(),
            "┘"
        );
    }
}
