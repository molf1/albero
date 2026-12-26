// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod grid;
// remove in T4
#[allow(dead_code)]
mod lod;

pub(crate) use grid::{CELL_H, CELL_W, GlyphGrid};

use albero_core::geom::GP;
use albero_core::tree_layout::TreeLayout;
use ratatui::buffer::Buffer;

use super::camera::CanvasCamera;
use super::color_depth::ColorDepth;
use crate::geom2d::Rect;
use lod::{Lod, static_layer_alpha};

pub(crate) fn paint(
    buf: &mut Buffer,
    layout: &TreeLayout,
    camera: &CanvasCamera,
    initial_zoom: f32,
    viewport: Rect,
    grid: &mut GlyphGrid,
    depth: ColorDepth,
) {
    let Some(scene) = layout.bonsai.as_ref() else {
        return;
    };
    let (min_x, min_y, max_x, max_y) = scene.bounds;
    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let fit = ((viewport.width() - 112.0).max(40.0) / bw)
        .min((viewport.height() - 112.0).max(40.0) / bh)
        .max(1e-4);
    let zoom_rel = (camera.zoom / fit).clamp(0.15, 12.0);
    let lod = Lod::from_zoom(zoom_rel, 1.0);
    let rel_zoom = camera.zoom / initial_zoom.max(1e-6);
    let static_alpha = static_layer_alpha(rel_zoom);
    let cam_c = GP::new(camera.center.x, camera.center.y);
    grid.build(scene, cam_c, camera.zoom, viewport, 0.0, &lod);
    // T9 adds animation; render the static first frame for now.
    grid.draw_to(buf, 1.0, static_alpha, depth);
}
