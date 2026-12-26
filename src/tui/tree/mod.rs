// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod commits;
mod effects;
mod grid;
mod labels;
mod lod;

pub(crate) use commits::SubjectStore;
pub(crate) use grid::{CELL_H, CELL_W, GlyphGrid};

use albero_core::geom::GP;
use albero_core::spatial::SpatialGrid;
use albero_core::tree_layout::TreeLayout;
use ratatui::buffer::Buffer;
use ratatui::style::Style;

use super::camera::CanvasCamera;
use super::color_depth::{ColorDepth, ratatui_color};
use super::text;
use crate::color::Color32;
use crate::config;
use crate::geom2d::{Pos2, Rect};
use lod::{Lod, silhouette_alpha, static_layer_alpha};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct CellRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl CellRect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn right(self) -> i32 {
        self.x + self.w
    }

    pub fn bottom(self) -> i32 {
        self.y + self.h
    }

    pub fn expanded(self, dx: i32, dy: i32) -> Self {
        Self {
            x: self.x - dx,
            y: self.y - dy,
            w: self.w + dx * 2,
            h: self.h + dy * 2,
        }
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn from_buffer(buf: &Buffer) -> Self {
        let area = buf.area;
        Self {
            x: i32::from(area.left()),
            y: i32::from(area.top()),
            w: i32::from(area.width),
            h: i32::from(area.height),
        }
    }
}

pub(crate) struct TreePaint<'a> {
    pub layout: &'a TreeLayout,
    pub camera: &'a CanvasCamera,
    pub initial_zoom: f32,
    pub viewport: Rect,
    pub generation: u64,
    pub repo_path: &'a str,
    pub selected_id: Option<&'a str>,
    pub head_id: Option<&'a str>,
    pub normal_spatial: Option<&'a SpatialGrid>,
    pub normal_indices: &'a [usize],
    pub tree_only: bool,
    pub reveal: f32,
    pub time: f32,
    pub reduced: bool,
    pub reserved: &'a [CellRect],
}

pub(super) fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    config::mix(a, b, t)
}

pub(super) fn tint_color(color: Color32, branch: u32) -> Color32 {
    let tint = grid::branch_tint(branch as usize);
    Color32::from_rgb(
        (color.r() as i16 + tint[0]).clamp(0, 255) as u8,
        (color.g() as i16 + tint[1]).clamp(0, 255) as u8,
        (color.b() as i16 + tint[2]).clamp(0, 255) as u8,
    )
}

pub(super) fn age_color(age: f32, fresh: f32) -> Color32 {
    let theme = config::theme();
    let base = mix_color(
        theme.wood_dark,
        theme.wood_light,
        (1.0 - age.clamp(0.0, 1.0)).powf(0.85),
    );
    mix_color(base, theme.accent, (fresh * 0.88).clamp(0.0, 1.0))
}

pub(super) fn blend_background(color: Color32, alpha: f32) -> Color32 {
    config::mix(config::theme().background, color, alpha.clamp(0.0, 1.0))
}

pub(super) fn background_style(depth: ColorDepth) -> Style {
    Style::default().bg(ratatui_color(config::theme().background, depth))
}

pub(super) fn colored_style(color: Color32, depth: ColorDepth) -> Style {
    Style::default()
        .bg(ratatui_color(config::theme().background, depth))
        .fg(ratatui_color(color, depth))
}

pub(super) fn put_colored(
    buf: &mut Buffer,
    x: i32,
    y: i32,
    ch: char,
    color: Color32,
    depth: ColorDepth,
) {
    text::put_char(buf, x, y, ch, colored_style(color, depth));
}

pub(super) fn screen_to_cell(buf: &Buffer, viewport: Rect, point: Pos2) -> (i32, i32) {
    let area = buf.area;
    let col = ((point.x - viewport.left()) / CELL_W - 0.5).round() as i32;
    let row = ((point.y - viewport.top()) / CELL_H - 0.5).round() as i32;
    (i32::from(area.left()) + col, i32::from(area.top()) + row)
}

pub(super) fn line_char(dx: f32, dy: f32) -> char {
    let ax = (dx / CELL_W).abs();
    let ay = (dy / CELL_H).abs();
    if ax < 1e-4 && ay < 1e-4 {
        return '.';
    }
    let ratio = ax / (ay + 1e-4);
    if ratio > 1.8 {
        '-'
    } else if ratio > 0.55 {
        if dx * dy > 0.0 { '\\' } else { '/' }
    } else {
        '|'
    }
}

pub(crate) fn paint(
    buf: &mut Buffer,
    grid: &mut GlyphGrid,
    subjects: &mut SubjectStore,
    ctx: &TreePaint<'_>,
    depth: ColorDepth,
) {
    let Some(scene) = ctx.layout.bonsai.as_ref() else {
        return;
    };
    grid::fill_background(buf, depth);
    let (min_x, min_y, max_x, max_y) = scene.bounds;
    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let fit = ((ctx.viewport.width() - 112.0).max(40.0) / bw)
        .min((ctx.viewport.height() - 112.0).max(40.0) / bh)
        .max(1e-4);
    let zoom_rel = (ctx.camera.zoom / fit).clamp(0.15, 12.0);
    let lod = Lod::from_zoom(zoom_rel, 1.0);
    let rel_zoom = ctx.camera.zoom / ctx.initial_zoom.max(1e-6);
    let static_alpha = static_layer_alpha(rel_zoom);
    let silhouette = silhouette_alpha(rel_zoom);
    let cam_c = GP::new(ctx.camera.center.x, ctx.camera.center.y);

    let reveal = ctx.reveal.clamp(0.0, 1.0);
    let marker_reveal = {
        let t = ((reveal - 0.10) / 0.90).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let time = if ctx.reduced { 0.0 } else { ctx.time };
    effects::paint_scene_fx(
        buf,
        scene,
        ctx.camera,
        ctx.viewport,
        time,
        reveal,
        ctx.reduced,
        depth,
    );
    if silhouette > 0.001 {
        effects::paint_silhouette(buf, scene, ctx.camera, ctx.viewport, silhouette, depth);
    }
    if static_alpha > 0.001 {
        grid.build(scene, cam_c, ctx.camera.zoom, ctx.viewport, time, &lod);
        grid.draw_to(buf, reveal, static_alpha, depth, time, ctx.reduced);
        effects::paint_leaves_and_merges(
            buf,
            scene,
            ctx.camera,
            ctx.viewport,
            &lod,
            static_alpha,
            reveal,
            time,
            ctx.reduced,
            depth,
        );
    }
    if rel_zoom >= 4.0 && rel_zoom.is_finite() {
        effects::paint_skeleton(buf, scene, ctx.camera, ctx.viewport, depth);
    }
    effects::paint_ambient(
        buf,
        scene,
        ctx.camera,
        ctx.viewport,
        reveal,
        time,
        lod.decor_t,
        ctx.reduced,
        depth,
    );
    if ctx.tree_only {
        return;
    }

    let mut reserved = ctx.reserved.to_vec();
    let mut symbol_rects = Vec::new();
    let mut markers = commits::paint_markers(
        buf,
        ctx.layout,
        scene,
        ctx.camera,
        ctx.viewport,
        &lod,
        rel_zoom,
        marker_reveal,
        ctx.selected_id,
        ctx.head_id,
        time,
        depth,
        &mut reserved,
        &mut symbol_rects,
    );
    let layer = ctx.normal_spatial.map(|spatial| {
        commits::build_layer(
            buf,
            ctx.layout,
            scene,
            spatial,
            ctx.normal_indices,
            ctx.camera,
            ctx.viewport,
            rel_zoom,
            marker_reveal,
            None,
            time,
            depth,
            &mut symbol_rects,
        )
    });
    if let Some(layer) = &layer {
        markers.extend(layer.markers.iter().cloned());
    }
    commits::paint_overlay(buf, &markers, ctx.selected_id, time, depth);
    labels::paint_labels(
        buf,
        ctx.layout,
        ctx.camera,
        ctx.viewport,
        lod.close_t,
        ctx.selected_id,
        depth,
        &mut reserved,
    );
    if let Some(layer) = &layer {
        commits::paint_labels(
            buf,
            ctx.layout,
            layer,
            ctx.selected_id,
            ctx.head_id,
            ctx.generation,
            ctx.repo_path,
            subjects,
            depth,
            &mut reserved,
            &symbol_rects,
        );
    }
}

#[cfg(test)]
mod tests {
    use albero_core::git::{CompactCommit, FullHistory};
    use albero_core::scale::tree_maturity;

    use super::*;
    use crate::geom2d::Vec2;
    use crate::tui::camera::{initial_camera, min_neighbor_distance};

    fn tiny_layout() -> TreeLayout {
        let id = gix::ObjectId::from_hex(b"0000000000000000000000000000000000000001").unwrap();
        let history = FullHistory {
            commits: vec![CompactCommit {
                id,
                time: 1,
                author: 0,
                first_parent: 0,
                parent_count: 0,
            }],
            parents: Vec::new(),
            authors: vec!["A <a@e>".to_owned()],
            refs: vec![("main".to_owned(), 0)],
        };
        TreeLayout::build_from_history(
            &history,
            &id.to_string(),
            &[("main".to_owned(), id.to_string())],
        )
    }

    fn layered_layout() -> TreeLayout {
        let n = 30usize;
        let ids: Vec<String> = (0..n).map(|i| format!("{:040x}", i + 1)).collect();
        let history = FullHistory {
            commits: (0..n)
                .map(|i| CompactCommit {
                    id: gix::ObjectId::from_hex(ids[i].as_bytes()).unwrap(),
                    time: (n - i) as i64,
                    author: 0,
                    first_parent: i as u32,
                    parent_count: if i + 1 < n { 1 } else { 0 },
                })
                .collect(),
            parents: (1..n).map(|i| i as u32).collect(),
            authors: vec!["A <a@e>".to_owned()],
            refs: vec![("main".to_owned(), 0)],
        };
        TreeLayout::build_from_history(&history, &ids[0], &[("main".to_owned(), ids[0].clone())])
    }

    fn render_at(layout: &TreeLayout, time: f32, reduced: bool) -> Buffer {
        let width = 100u16;
        let height = 30u16;
        let viewport = Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(f32::from(width) * CELL_W, f32::from(height) * CELL_H),
        );
        let camera = initial_camera(
            &layout.bounds,
            viewport,
            None,
            tree_maturity(layout.nodes.len()),
        );
        let head = layout.nodes[0].commit_id.as_str();
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, width, height));
        let mut grid = GlyphGrid::default();
        let mut subjects = SubjectStore::default();
        let ctx = TreePaint {
            layout,
            camera: &camera,
            initial_zoom: camera.zoom,
            viewport,
            generation: 1,
            repo_path: "",
            selected_id: Some(head),
            head_id: Some(head),
            normal_spatial: None,
            normal_indices: &[],
            tree_only: false,
            reveal: 1.0,
            time,
            reduced,
            reserved: &[],
        };
        paint(&mut buf, &mut grid, &mut subjects, &ctx, ColorDepth::Rgb);
        buf
    }

    fn cells(buf: &Buffer) -> Vec<(String, ratatui::style::Color, ratatui::style::Color)> {
        let area = buf.area;
        let mut out = Vec::new();
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                let cell = &buf[(x, y)];
                out.push((cell.symbol().to_owned(), cell.fg, cell.bg));
            }
        }
        out
    }

    #[test]
    fn motion_false_frames_are_identical_for_different_times() {
        let layout = layered_layout();
        let first = render_at(&layout, 0.25, true);
        let second = render_at(&layout, 7.75, true);
        assert_eq!(cells(&first), cells(&second));
        let moving_a = render_at(&layout, 0.25, false);
        let moving_b = render_at(&layout, 7.75, false);
        assert_ne!(cells(&moving_a), cells(&moving_b));
    }

    #[test]
    fn max_zoom_keeps_muted_braille_skeleton_glyphs() {
        let layout = layered_layout();
        let width = 80u16;
        let height = 24u16;
        let viewport = Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(f32::from(width) * CELL_W, f32::from(height) * CELL_H),
        );
        let initial = initial_camera(
            &layout.bounds,
            viewport,
            None,
            tree_maturity(layout.nodes.len()),
        );
        let node = layout
            .nodes
            .iter()
            .find(|n| n.commit_id == layout.nodes[0].commit_id)
            .unwrap();
        let camera = CanvasCamera::new(node.position, initial.zoom * 4.0);
        let head = layout.nodes[0].commit_id.as_str();
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, width, height));
        let mut grid = GlyphGrid::default();
        let mut subjects = SubjectStore::default();
        let ctx = TreePaint {
            layout: &layout,
            camera: &camera,
            initial_zoom: initial.zoom,
            viewport,
            generation: 1,
            repo_path: "",
            selected_id: Some(head),
            head_id: Some(head),
            normal_spatial: None,
            normal_indices: &[],
            tree_only: false,
            reveal: 1.0,
            time: 0.0,
            reduced: true,
            reserved: &[],
        };
        paint(&mut buf, &mut grid, &mut subjects, &ctx, ColorDepth::Rgb);
        let expected: Vec<ratatui::style::Color> = [0.22_f32, 0.21, 0.20, 0.16]
            .iter()
            .map(|&tone| {
                crate::tui::color_depth::ratatui_color(
                    super::grid::tone_color(super::grid::GlyphRole::Wood, tone, 1.0, [0, 0, 0]),
                    ColorDepth::Rgb,
                )
            })
            .collect();
        let mut skeleton_cells = 0usize;
        for cell in &buf.content {
            let Some(ch) = cell.symbol().chars().next() else {
                continue;
            };
            if !(0x2801..=0x28ff).contains(&(ch as u32)) {
                continue;
            }
            skeleton_cells += 1;
            if let ratatui::style::Color::Rgb(r, g, b) = cell.fg {
                assert!(
                    r.max(g).max(b) < 175,
                    "skeleton color should be muted and dark, got #{r:02x}{g:02x}{b:02x}"
                );
            }
            assert!(
                expected.contains(&cell.fg),
                "skeleton color should come from the wood palette tones"
            );
        }
        assert!(
            skeleton_cells > 0,
            "expected Braille skeleton glyphs at max zoom"
        );
    }

    #[test]
    fn tiny_area_does_not_panic() {
        let layout = tiny_layout();
        let width = 1u16;
        let height = 1u16;
        let viewport = Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(f32::from(width) * CELL_W, f32::from(height) * CELL_H),
        );
        let points: Vec<_> = layout.nodes.iter().map(|node| node.position).collect();
        let camera = initial_camera(&layout.bounds, viewport, None, tree_maturity(1));
        let _ = min_neighbor_distance(&points);
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, width, height));
        let mut grid = GlyphGrid::default();
        let mut subjects = SubjectStore::default();
        let head = layout.nodes[0].commit_id.as_str();
        let ctx = TreePaint {
            layout: &layout,
            camera: &camera,
            initial_zoom: camera.zoom,
            viewport,
            generation: 1,
            repo_path: "",
            selected_id: Some(head),
            head_id: Some(head),
            normal_spatial: None,
            normal_indices: &[],
            tree_only: false,
            reveal: 1.0,
            time: 0.0,
            reduced: true,
            reserved: &[],
        };
        paint(&mut buf, &mut grid, &mut subjects, &ctx, ColorDepth::Rgb);
    }
}
