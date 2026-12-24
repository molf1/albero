// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use eframe::egui::{self, Rect};

use super::bonsai::render::RenderCache;
use super::bonsai::spatial::SpatialGrid;
use super::canvas::CanvasCamera;
use super::tree_layout::TreeLayout;

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint_scene(
    ui: &egui::Ui,
    layout: &TreeLayout,
    normal_spatial: &SpatialGrid,
    normal_indices: &[usize],
    cache: &mut RenderCache,
    generation: u64,
    repo_path: &str,
    camera: &CanvasCamera,
    initial_zoom: f32,
    viewport: Rect,
    minimap_rect: Option<Rect>,
    selected_commit_id: Option<&str>,
    head_commit_id: Option<&str>,
    hovered_commit_id: Option<&str>,
    reveal: f32,
    motion_time: f32,
    time: f32,
    debug_point_px: f32,
) {
    let reveal = reveal.clamp(0.0, 1.0);
    if reveal <= 0.001 {
        return;
    }
    let painter = ui.painter().with_clip_rect(viewport);
    crate::ui::bonsai::render::paint(
        &painter,
        layout,
        normal_spatial,
        normal_indices,
        cache,
        generation,
        repo_path,
        camera,
        viewport,
        minimap_rect,
        selected_commit_id,
        head_commit_id,
        hovered_commit_id,
        reveal,
        time,
        motion_time <= 0.001 || !crate::config::config().scene.motion,
        debug_point_px,
        initial_zoom,
    );
}
