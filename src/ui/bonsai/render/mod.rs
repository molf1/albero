// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod commits;
mod foliage;
mod labels;
mod mesh;
mod scene_fx;
pub(crate) use scene_fx::{rising_sun_radius, rising_sun_x};
mod wood;

use std::sync::Arc;

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Vec2};

use super::geom::GP;
use super::glyph::GlyphGrid;
use super::lod::{Lod, silhouette_alpha, static_layer_alpha};
use super::spatial::SpatialGrid;
use crate::ui::canvas::CanvasCamera;
use crate::ui::tree_layout::{TreeLayout, TreePoint};

// Frozen sway/pulse phase of the cached Task-7 glyph layer at the start frame.
const LEGACY_TREE_PHASE: f32 = 1.822;

fn th() -> &'static crate::config::Theme {
    crate::config::theme()
}

fn ink() -> Color32 {
    th().selected_text()
}

fn text() -> Color32 {
    th().text
}

fn muted() -> Color32 {
    th().muted
}

fn accent_soft() -> Color32 {
    th().accent_soft()
}

fn accent() -> Color32 {
    th().accent
}

fn pulse01(time: f32, phase: f32) -> f32 {
    ((time * 1.6 + phase).sin() * 0.5 + 0.5).clamp(0.0, 1.0)
}

fn age_color(age: f32, fresh: f32) -> Color32 {
    let theme = th();
    let base = mix_color(
        theme.wood_dark,
        theme.wood_light,
        (1.0 - age.clamp(0.0, 1.0)).powf(0.85),
    );
    mix_color(base, theme.accent, (fresh * 0.88).clamp(0.0, 1.0))
}

fn a8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn with_alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a8(a))
}

fn anim_secs(ctx: &eframe::egui::Context, seconds: f32) -> f32 {
    if ctx.global_style().animation_time <= 0.0 {
        0.0
    } else {
        seconds
    }
}

fn smooth01(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(super) fn tint_color(color: Color32, branch: u32) -> Color32 {
    let tint = super::glyph::branch_tint(branch as usize);
    Color32::from_rgb(
        (color.r() as i16 + tint[0]).clamp(0, 255) as u8,
        (color.g() as i16 + tint[1]).clamp(0, 255) as u8,
        (color.b() as i16 + tint[2]).clamp(0, 255) as u8,
    )
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct TreeKey {
    generation: u64,
    center_x: u32,
    center_y: u32,
    zoom: u32,
    viewport: [u32; 4],
    reveal: u32,
    rel_zoom: u32,
    ppp: u32,
    theme: usize,
    revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DrawnCommit {
    pub id: String,
    pub pos: Pos2,
    pub radius: f32,
}

#[derive(Default)]
pub(crate) struct RenderCache {
    pub(crate) static_only: bool,
    pub(crate) tree_only: bool,
    tree_key: Option<TreeKey>,
    tree_mesh: Option<Arc<Mesh>>,
    silhouette_mesh: Option<Arc<Mesh>>,
    grid: GlyphGrid,
    commit_key: Option<commits::CommitKey>,
    commit_layer: Option<commits::CommitLayer>,
    subjects: commits::SubjectStore,
    label_hits: Vec<(Rect, String)>,
    pub(crate) markers: Vec<DrawnCommit>,
    label_camera: Option<CanvasCamera>,
    label_viewport: Option<Rect>,
}

impl RenderCache {
    pub(crate) fn marker_hit(
        &self,
        camera: &CanvasCamera,
        viewport: Rect,
        pos: Pos2,
    ) -> Option<&DrawnCommit> {
        if self.label_camera != Some(*camera) || self.label_viewport != Some(viewport) {
            return None;
        }
        let mut best: Option<(f32, usize)> = None;
        for (index, marker) in self.markers.iter().enumerate() {
            let dx = pos.x - marker.pos.x;
            let dy = pos.y - marker.pos.y;
            let d2 = dx * dx + dy * dy;
            if d2 > marker.radius * marker.radius {
                continue;
            }
            if best.is_none_or(|(best_d2, best_index)| {
                d2 < best_d2 || (d2 == best_d2 && index > best_index)
            }) {
                best = Some((d2, index));
            }
        }
        best.map(|(_, index)| &self.markers[index])
    }

    pub(crate) fn label_hit(
        &self,
        camera: &CanvasCamera,
        viewport: Rect,
        pos: Pos2,
    ) -> Option<&str> {
        if self.label_camera != Some(*camera) || self.label_viewport != Some(viewport) {
            return None;
        }
        self.label_hits
            .iter()
            .find(|(rect, _)| rect.contains(pos))
            .map(|(_, id)| id.as_str())
    }

    #[cfg(test)]
    pub(crate) fn label_hit_count(&self) -> usize {
        self.label_hits.len()
    }

    #[cfg(test)]
    pub(crate) fn has_tree_mesh(&self) -> bool {
        self.tree_mesh.as_ref().is_some_and(|mesh| !mesh.is_empty())
    }
}

pub(crate) fn paint_ambient_overlay(
    painter: &Painter,
    layout: &TreeLayout,
    camera: &CanvasCamera,
    viewport: Rect,
    time: f32,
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
    let to_screen = |p: GP| camera.world_to_screen(TreePoint { x: p.x, y: p.y }, viewport);
    foliage::paint_ambient(
        painter,
        scene,
        &to_screen,
        viewport,
        camera.zoom,
        1.0,
        time,
        lod.decor_t,
        !crate::config::config().scene.motion,
    );
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    painter: &Painter,
    layout: &TreeLayout,
    normal_spatial: &SpatialGrid,
    normal_indices: &[usize],
    cache: &mut RenderCache,
    generation: u64,
    repo_path: &str,
    camera: &CanvasCamera,
    viewport: Rect,
    minimap_rect: Option<Rect>,
    selected_id: Option<&str>,
    head_id: Option<&str>,
    hovered_id: Option<&str>,
    reveal: f32,
    time: f32,
    reduced: bool,
    debug_point_px: f32,
    initial_zoom: f32,
) {
    let Some(scene) = layout.bonsai.as_ref() else {
        return;
    };
    let reveal = reveal.clamp(0.0, 1.0);
    let marker_reveal = {
        let t = ((reveal - 0.10) / 0.90).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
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
    let silhouette_alpha = silhouette_alpha(rel_zoom);
    let ppp = painter.pixels_per_point().max(0.1);
    let to_screen = |p: GP| -> Pos2 {
        camera.world_to_screen(
            crate::ui::tree_layout::TreePoint { x: p.x, y: p.y },
            viewport,
        )
    };
    let hovered_branch = hovered_id
        .and_then(|id| layout.node(id))
        .map(|node| node.branch_index as u32);

    scene_fx::paint_mist(painter, scene, &to_screen, reveal);
    let bg_time = if reduced { 0.0 } else { time };
    scene_fx::paint_stars(painter, viewport, scene, bg_time, reveal);
    scene_fx::paint_comets(painter, viewport, scene, time, reveal, reduced);
    scene_fx::paint_rising_sun(painter, scene, &to_screen, viewport, time, reveal, reduced);
    scene_fx::paint_lake(painter, scene, &to_screen, viewport, time, reveal, reduced);

    let tree_key = TreeKey {
        generation,
        center_x: camera.center.x.to_bits(),
        center_y: camera.center.y.to_bits(),
        zoom: camera.zoom.to_bits(),
        viewport: [
            viewport.min.x.to_bits(),
            viewport.min.y.to_bits(),
            viewport.max.x.to_bits(),
            viewport.max.y.to_bits(),
        ],
        reveal: reveal.to_bits(),
        rel_zoom: rel_zoom.to_bits(),
        ppp: ppp.to_bits(),
        theme: th() as *const _ as usize,
        revision: crate::config::revision(),
    };
    if cache.tree_key != Some(tree_key) {
        cache.tree_key = Some(tree_key);
        cache.tree_mesh = (static_alpha > 0.001 && marker_reveal > 0.001).then(|| {
            wood::build_legacy_tree_mesh(
                scene,
                camera,
                viewport,
                &lod,
                reveal,
                LEGACY_TREE_PHASE,
                reduced,
                static_alpha,
                &mut cache.grid,
                painter.ctx(),
                ppp,
            )
        });
        cache.silhouette_mesh = (silhouette_alpha > 0.001)
            .then(|| wood::build_silhouette_mesh(scene, camera, viewport, silhouette_alpha));
    }
    if let Some(mesh) = &cache.silhouette_mesh
        && !mesh.is_empty()
    {
        painter.add(Shape::mesh(mesh.clone()));
    }
    if let Some(mesh) = &cache.tree_mesh
        && !mesh.is_empty()
    {
        painter.add(Shape::mesh(mesh.clone()));
    }

    if !cache.static_only {
        foliage::paint_ambient(
            painter,
            scene,
            &to_screen,
            viewport,
            camera.zoom,
            reveal,
            time,
            lod.decor_t,
            reduced,
        );
    }

    if cache.tree_only {
        cache.commit_key = None;
        cache.commit_layer = None;
        cache.markers.clear();
        cache.label_hits.clear();
        cache.label_camera = None;
        cache.label_viewport = None;
        return;
    }
    let commit_key = commits::CommitKey::new(
        generation,
        camera,
        viewport,
        marker_reveal,
        rel_zoom,
        hovered_branch,
    );
    if cache.commit_key != Some(commit_key) {
        cache.commit_key = Some(commit_key);
        cache.commit_layer = Some(commits::build_layer(
            layout,
            scene,
            normal_spatial,
            normal_indices,
            camera,
            viewport,
            rel_zoom,
            marker_reveal,
            hovered_branch,
        ));
        cache.label_hits.clear();
        cache.label_camera = None;
        cache.label_viewport = None;
    }
    let mut markers: Vec<DrawnCommit> = Vec::new();
    if let Some(layer) = cache.commit_layer.as_ref() {
        markers.extend(layer.markers.iter().cloned());
        if !layer.mesh.is_empty() {
            painter.add(Shape::mesh(layer.mesh.clone()));
        }
        commits::paint_overlay(painter, layer, selected_id, hovered_id, marker_reveal, time);
    }
    let mut reserved_rects: Vec<Rect> = Vec::new();
    if let Some(rect) = minimap_rect {
        reserved_rects.push(rect.expand(4.0));
    }
    let mut label_hits = Vec::new();
    let mut symbol_rects: Vec<(usize, Rect)> = Vec::new();
    commits::paint_skeleton_commits(
        painter,
        layout,
        scene,
        &to_screen,
        viewport,
        camera,
        selected_id,
        head_id,
        hovered_id,
        hovered_branch,
        &lod,
        marker_reveal,
        time,
        &mut reserved_rects,
        &mut label_hits,
        &mut symbol_rects,
        &mut markers,
    );
    labels::paint_labels(
        painter,
        layout,
        &to_screen,
        viewport,
        selected_id,
        hovered_id,
        hovered_branch,
        lod.close_t,
        marker_reveal,
        &mut reserved_rects,
        &mut label_hits,
    );
    if let Some(layer) = cache.commit_layer.as_ref() {
        commits::paint_labels(
            painter,
            layout,
            layer,
            selected_id,
            head_id,
            hovered_id,
            hovered_branch,
            generation,
            repo_path,
            &mut cache.subjects,
            &mut reserved_rects,
            &mut label_hits,
            &symbol_rects,
        );
    }
    cache.label_hits = label_hits;
    cache.markers = markers;
    cache.label_camera = Some(*camera);
    cache.label_viewport = Some(viewport);

    if debug_point_px > 0.0 {
        let color = with_alpha(muted(), 0.94 * marker_reveal);
        for node in &layout.nodes {
            let p = to_screen(GP::new(node.position.x, node.position.y));
            if viewport.expand(4.0).contains(p) {
                painter.rect_filled(
                    Rect::from_center_size(p, Vec2::splat(debug_point_px)),
                    0.0,
                    color,
                );
            }
        }
    }
}
