// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::collections::HashMap;

use albero_core::git::Repository;
use albero_core::layout::{Kind, Scene};
use albero_core::spatial::{CellAgg, SpatialGrid};
use albero_core::tree_layout::{TreeBounds, TreeLayout, TreePoint};
use ratatui::buffer::Buffer;

use super::super::camera::CanvasCamera;
use super::lod::Lod;
use super::{
    CellRect, age_color, background_style, blend_background, colored_style, mix_color, put_colored,
    screen_to_cell, tint_color,
};
use crate::config;
use crate::geom2d::Rect;
use crate::tui::color_depth::ColorDepth;
use crate::tui::text::{
    display_width, fill_rect, first_line, sanitize_text, truncate_width, write_text,
};

fn smooth01(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

struct CommitLod {
    appear: f32,
    dot: f32,
    diamond: f32,
    hash: f32,
    subject: f32,
}

impl CommitLod {
    fn from_relative_zoom(rel_zoom: f32) -> Self {
        let rel = if rel_zoom.is_finite() {
            rel_zoom.max(0.0)
        } else {
            0.0
        };
        let appear = smooth01(2.0, 4.0, rel);
        let to_diamond = smooth01(2.0, 3.6, rel);
        let to_hash = smooth01(5.0, 6.5, rel);
        let to_subject = smooth01(10.0, 13.0, rel);
        Self {
            appear,
            dot: 1.0 - to_diamond,
            diamond: to_diamond * (1.0 - to_hash),
            hash: to_hash * (1.0 - to_subject),
            subject: to_subject,
        }
    }

    fn label_alpha(&self) -> f32 {
        ((self.hash + self.subject) * self.appear).clamp(0.0, 1.0)
    }
}

#[derive(Default)]
pub(crate) struct SubjectStore {
    generation: Option<u64>,
    path: Option<String>,
    repo: Option<Repository>,
    subjects: HashMap<String, String>,
}

impl SubjectStore {
    pub(crate) fn subject(&mut self, generation: u64, repo_path: &str, commit_id: &str) -> &str {
        if self.generation != Some(generation) || self.path.as_deref() != Some(repo_path) {
            self.generation = Some(generation);
            self.path = Some(repo_path.to_owned());
            self.repo = None;
            self.subjects.clear();
        }
        if !self.subjects.contains_key(commit_id) {
            if self.repo.is_none() {
                self.repo = Repository::open(repo_path).ok();
            }
            let subject = self
                .repo
                .as_ref()
                .and_then(|repo| repo.commit_subject(commit_id).ok())
                .unwrap_or_default();
            self.subjects.insert(commit_id.to_owned(), subject);
        }
        self.subjects
            .get(commit_id)
            .map(String::as_str)
            .unwrap_or("")
    }
}

const COMMIT_CELL_PX: f32 = 3.0;

#[derive(Clone)]
pub(super) struct Marker {
    pub(super) id: String,
    pub(super) cell: (i32, i32),
}

pub(super) struct CommitCell {
    pub index: usize,
    pub agg: CellAgg,
}

fn marker_rect(cx: i32, cy: i32, reach: i32) -> CellRect {
    CellRect::new(cx - reach, cy, reach * 2 + 1, 1)
}

pub(super) struct CommitLayer {
    pub markers: Vec<Marker>,
    pub cells: Vec<CommitCell>,
    lod: CommitLod,
    camera: CanvasCamera,
    viewport: Rect,
    marker_reveal: f32,
}

fn short_hash(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

fn label_text(raw_subject: &str, commit_id: &str, subject_mode: bool, max_width: i32) -> String {
    if subject_mode {
        let clean = sanitize_text(first_line(raw_subject));
        let clean = clean.trim();
        if clean.is_empty() {
            short_hash(commit_id).to_owned()
        } else {
            truncate_width(clean, max_width)
        }
    } else {
        short_hash(commit_id).to_owned()
    }
}

fn head_branch_name(scene: &Scene, layout: &TreeLayout) -> String {
    scene
        .branch_labels
        .iter()
        .find(|label| label.commit == scene.dag.head)
        .map(|label| label.name.clone())
        .or_else(|| {
            scene
                .chain_of
                .get(scene.dag.head)
                .and_then(|&cid| layout.limbs.get(cid))
                .and_then(|limb| limb.name.clone())
        })
        .unwrap_or_else(|| "main".to_owned())
}

fn paint_head_label(
    buf: &mut Buffer,
    anchor: (i32, i32),
    scene: &Scene,
    layout: &TreeLayout,
    area: CellRect,
    reserved: &mut Vec<CellRect>,
    depth: ColorDepth,
) {
    if area.w <= 4 || area.h <= 2 {
        return;
    }
    let max_name = (area.w - 4).clamp(1, 20);
    let branch = truncate_width(&sanitize_text(&head_branch_name(scene, layout)), max_name);
    let width = display_width("HEAD").max(display_width(&branch)) + 2;
    let height = 2;
    if width + 2 > area.w || height >= area.h {
        return;
    }
    let right_x = anchor.0 + 2;
    let left_x = anchor.0 - 2 - width;
    let max_x = (area.right() - width - 1).max(area.x + 1);
    let x = if right_x <= max_x {
        right_x.clamp(area.x + 1, max_x)
    } else {
        left_x.clamp(area.x + 1, max_x)
    };
    let min_y = (area.y + 1).min((area.bottom() - height).max(area.y));
    let max_y = (area.bottom() - height - 1).max(min_y);
    let y = (anchor.1 - 1).clamp(min_y, max_y);
    let rect = CellRect::new(x, y, width, height);
    if reserved.iter().any(|r| r.intersects(rect)) {
        return;
    }
    fill_rect(buf, x, y, width, height, background_style(depth));
    let theme = config::theme();
    let head_color = blend_background(theme.accent_soft(), 0.96);
    let branch_color = blend_background(theme.text, 0.88);
    write_text(
        buf,
        x + 1,
        y,
        width - 2,
        "HEAD",
        colored_style(head_color, depth),
    );
    write_text(
        buf,
        x + 1,
        y + 1,
        width - 2,
        &branch,
        colored_style(branch_color, depth),
    );
    reserved.push(rect);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_markers(
    buf: &mut Buffer,
    layout: &TreeLayout,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: Rect,
    lod: &Lod,
    rel_zoom: f32,
    marker_reveal: f32,
    selected_id: Option<&str>,
    head_id: Option<&str>,
    time: f32,
    depth: ColorDepth,
    reserved: &mut Vec<CellRect>,
    symbol_rects: &mut Vec<(usize, CellRect)>,
) -> Vec<Marker> {
    let total = layout.nodes.len();
    if total == 0 || marker_reveal <= 0.001 {
        return Vec::new();
    }
    let area = CellRect::from_buffer(buf);
    if area.w <= 0 || area.h <= 0 {
        return Vec::new();
    }
    let commit_lod = CommitLod::from_relative_zoom(rel_zoom);
    let theme = config::theme();
    let size = config::config().commit_size;
    let brightness = config::config().commit_brightness;
    let far = lod.marker_t < 0.04;
    let close = lod.close_t;
    let node_stride = if total > 500 && lod.zoom_rel < 2.2 {
        (total / 240).max(1)
    } else {
        1
    };
    let merge_stride = if total > 80 && far {
        (total / 28).clamp(2, 6)
    } else {
        1
    };
    let mut ref_tips = vec![false; total];
    for branch in &scene.dag.branches {
        if branch.tip < total {
            ref_tips[branch.tip] = true;
        }
    }
    let mut markers = Vec::new();
    for (idx, node) in layout.nodes.iter().enumerate() {
        if scene.chain_of.get(idx).copied() == Some(usize::MAX) {
            continue;
        }
        let Some(c) = scene.dag.commits.get(idx) else {
            continue;
        };
        let branch = node.branch_index as u32;
        let selected = selected_id == Some(node.commit_id.as_str());
        let head = head_id == Some(node.commit_id.as_str());
        let is_default = scene.chain_of.get(idx).copied().unwrap_or(0) == 0;
        let is_merge = c.kind == Kind::Merge;
        let key = selected || head || is_default || is_merge || c.kind == Kind::Root;
        if far && !(is_default || is_merge || selected || head) {
            continue;
        }
        if is_merge
            && merge_stride > 1
            && idx % merge_stride != 0
            && !(selected || head || ref_tips[idx])
        {
            continue;
        }
        if node_stride > 1 && !key && !is_default && !is_merge && idx % node_stride != 0 {
            continue;
        }
        let screen = camera.world_to_screen(
            TreePoint {
                x: scene.commit_pos[idx].x,
                y: scene.commit_pos[idx].y,
            },
            viewport,
        );
        if !viewport.expanded(34.0).contains(screen) {
            continue;
        }
        let (cx, cy) = screen_to_cell(buf, viewport, screen);
        if !area.contains(cx, cy) {
            continue;
        }
        let age = if total > 1 {
            idx as f32 / (total - 1) as f32
        } else {
            0.0
        };
        let fresh = if head {
            1.0
        } else {
            1.0 - smooth01(0.0, 0.16, age)
        };
        let aged = age_color(age, fresh);
        let mut base = if selected {
            theme.selected_text()
        } else if is_merge {
            mix_color(aged, theme.text, 0.30)
        } else {
            aged
        };
        if branch != 0 {
            base = tint_color(base, branch);
        }
        let mut alpha = if selected {
            1.0
        } else {
            (0.76 + 0.22 * (1.0 - age) + 0.04 * lod.marker_t).clamp(0.0, 1.0)
        };
        alpha = (alpha * brightness * size.min(1.0) * (1.0 + 0.08 * close)).clamp(0.0, 1.0);
        alpha *= marker_reveal;
        if head {
            let pulse = ((time * 1.6 + idx as f32 * 0.37 + 1.3).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            base = mix_color(base, theme.accent_soft(), 0.12 + 0.20 * pulse);
            alpha = (alpha * (0.88 + 0.12 * pulse)).clamp(0.0, 1.0);
        }
        let color = blend_background(base, alpha);
        let ch = if is_merge {
            '◆'
        } else if head || selected {
            '●'
        } else if far {
            '◇'
        } else if commit_lod.label_alpha() > 0.01 || commit_lod.diamond > 0.01 {
            '◆'
        } else if commit_lod.dot > 0.01 {
            '○'
        } else {
            '·'
        };
        put_colored(buf, cx, cy, ch, color, depth);
        let reach = if head || selected || is_merge { 2 } else { 1 };
        symbol_rects.push((idx, marker_rect(cx, cy, reach)));
        markers.push(Marker {
            id: node.commit_id.clone(),
            cell: (cx, cy),
        });
        if head && marker_reveal > 0.6 {
            paint_head_label(buf, (cx, cy), scene, layout, area, reserved, depth);
        }
    }
    markers
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_layer(
    buf: &mut Buffer,
    layout: &TreeLayout,
    scene: &Scene,
    spatial: &SpatialGrid,
    normal_indices: &[usize],
    camera: &CanvasCamera,
    viewport: Rect,
    rel_zoom: f32,
    marker_reveal: f32,
    hovered_branch: Option<u32>,
    time: f32,
    depth: ColorDepth,
    symbol_rects: &mut Vec<(usize, CellRect)>,
) -> CommitLayer {
    let lod = CommitLod::from_relative_zoom(rel_zoom);
    let theme = config::theme();
    let brightness = config::config().commit_brightness;
    let mut markers = Vec::new();
    let mut cells = Vec::new();
    if lod.appear <= 0.001 {
        return CommitLayer {
            markers,
            cells,
            lod,
            camera: *camera,
            viewport,
            marker_reveal,
        };
    }
    let area = CellRect::from_buffer(buf);
    if area.w <= 0 || area.h <= 0 {
        return CommitLayer {
            markers,
            cells,
            lod,
            camera: *camera,
            viewport,
            marker_reveal,
        };
    }
    let zoom = camera.zoom.max(1e-6);
    let half_w = viewport.width() * 0.5 / zoom;
    let half_h = viewport.height() * 0.5 / zoom;
    let view = TreeBounds {
        min_x: camera.center.x - half_w,
        min_y: camera.center.y - half_h,
        max_x: camera.center.x + half_w,
        max_y: camera.center.y + half_h,
    };
    let total = layout.nodes.len().max(1);
    let head_idx = scene.dag.head;
    let label_active = lod.label_alpha() > 0.01;
    let items = spatial.visible_cells_indexed(view, COMMIT_CELL_PX, zoom);
    for (agg, sub_rep) in items {
        let Some(&rep) = normal_indices.get(sub_rep) else {
            continue;
        };
        let Some(node) = layout.nodes.get(rep) else {
            continue;
        };
        let screen = camera.world_to_screen(
            TreePoint {
                x: agg.center.x,
                y: agg.center.y,
            },
            viewport,
        );
        if !viewport.expanded(4.0).contains(screen) {
            continue;
        }
        let (cx, cy) = screen_to_cell(buf, viewport, screen);
        if !area.contains(cx, cy) {
            continue;
        }
        let age = rep as f32 / (total - 1).max(1) as f32;
        let is_head = rep == head_idx;
        let is_merge = scene
            .dag
            .commits
            .get(rep)
            .is_some_and(|c| c.kind == Kind::Merge);
        let fresh = if is_head {
            1.0
        } else {
            1.0 - smooth01(0.0, 0.16, age)
        };
        let mut base = age_color(age, fresh);
        if is_merge {
            base = mix_color(base, theme.text, 0.30);
        }
        let count = agg.count.max(1);
        let density = 1.0 - (-((count as f32 - 1.0).max(0.0)) * 0.45).exp();
        let bright = 0.64 + 0.36 * density;
        let branch = node.branch_index as u32;
        let is_branch = branch != 0;
        let branch_focus: f32 = match hovered_branch {
            None => 1.0,
            Some(target) if target == branch => 1.25,
            Some(_) => 0.16,
        };
        let mut color = mix_color(base, theme.text, 0.20 * density);
        let mut alpha0 = (0.80 + 0.16 * (1.0 - age) + if is_head { 0.04 } else { 0.0 })
            * marker_reveal
            * bright
            * lod.appear
            * branch_focus;
        if is_branch {
            color = tint_color(mix_color(color, theme.text, 0.24), branch);
            alpha0 = (alpha0 * 1.20).clamp(0.0, 1.0);
        }
        if branch_focus > 1.0 {
            color = mix_color(color, theme.text, 0.24);
        }
        alpha0 = alpha0.clamp(0.0, 1.0);
        alpha0 = (alpha0 * brightness).clamp(0.0, 1.0);
        if is_head {
            let pulse = ((time * 1.6 + rep as f32 * 0.37 + 1.3).sin() * 0.5 + 0.5).clamp(0.0, 1.0);
            color = mix_color(color, theme.accent_soft(), 0.12 + 0.20 * pulse);
            alpha0 = (alpha0 * (0.88 + 0.12 * pulse)).clamp(0.0, 1.0);
        }

        let dot_active = lod.dot > 0.01;
        let diamond_active = lod.diamond > 0.01;
        let label_alpha = lod.label_alpha();
        let (ch, marker_color, reach) = if label_alpha > 0.01 || diamond_active {
            let active = if label_alpha > 0.01 {
                label_alpha
            } else {
                lod.diamond
            };
            ('◆', blend_background(color, alpha0 * active), 1i32)
        } else if dot_active {
            let dot_base = if is_head {
                base
            } else {
                mix_color(theme.muted, theme.text, 0.35)
            };
            ('·', blend_background(dot_base, alpha0 * lod.dot), 0i32)
        } else {
            continue;
        };
        put_colored(buf, cx, cy, ch, marker_color, depth);
        symbol_rects.push((rep, marker_rect(cx, cy, reach)));
        markers.push(Marker {
            id: node.commit_id.clone(),
            cell: (cx, cy),
        });
        if label_active {
            cells.push(CommitCell { index: rep, agg });
        }
    }
    CommitLayer {
        markers,
        cells,
        lod,
        camera: *camera,
        viewport,
        marker_reveal,
    }
}

pub(super) fn paint_overlay(
    buf: &mut Buffer,
    markers: &[Marker],
    selected_id: Option<&str>,
    time: f32,
    depth: ColorDepth,
) {
    let Some(id) = selected_id else {
        return;
    };
    let Some(marker) = markers.iter().find(|marker| marker.id == id) else {
        return;
    };
    let pulse = (time * 2.6).sin();
    let color = blend_background(config::theme().accent_soft(), 0.84 + 0.10 * pulse);
    let (x, y) = marker.cell;
    put_colored(buf, x - 1, y, '(', color, depth);
    put_colored(buf, x + 1, y, ')', color, depth);
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_labels(
    buf: &mut Buffer,
    layout: &TreeLayout,
    layer: &CommitLayer,
    selected_id: Option<&str>,
    head_id: Option<&str>,
    generation: u64,
    repo_path: &str,
    subjects: &mut SubjectStore,
    depth: ColorDepth,
    reserved: &mut Vec<CellRect>,
    symbol_rects: &[(usize, CellRect)],
) {
    let label_alpha = layer.lod.label_alpha();
    if layer.cells.is_empty() || label_alpha <= 0.01 || layer.marker_reveal <= 0.001 {
        return;
    }
    let area = CellRect::from_buffer(buf);
    if area.w <= 2 || area.h <= 1 {
        return;
    }
    let subject_mode = layer.lod.subject >= layer.lod.hash;
    let base_alpha = if subject_mode {
        layer.lod.subject
    } else {
        layer.lod.hash
    };
    if base_alpha <= 0.01 {
        return;
    }
    let theme = config::theme();
    let max_label_width = (area.w - 6).clamp(1, 28);
    let safe_right = area.right() - 1;
    let safe_top = (area.y + 2).min(area.bottom() - 1);
    let max_y = (area.bottom() - 1).max(safe_top);
    let viewport = layer.viewport;
    let mut cells: Vec<&CommitCell> = layer.cells.iter().collect();
    cells.sort_by_key(|cell| {
        let id = layout
            .nodes
            .get(cell.index)
            .map(|n| n.commit_id.as_str())
            .unwrap_or("");
        let rank = if selected_id == Some(id) {
            0u8
        } else if head_id == Some(id) {
            1
        } else {
            2
        };
        (rank, std::cmp::Reverse(cell.agg.count), cell.index)
    });
    for cell in cells {
        let Some(node) = layout.nodes.get(cell.index) else {
            continue;
        };
        let id = node.commit_id.as_str();
        let screen = layer.camera.world_to_screen(
            TreePoint {
                x: cell.agg.center.x,
                y: cell.agg.center.y,
            },
            viewport,
        );
        if !viewport.expanded(-4.0).contains(screen) {
            continue;
        }
        let anchor = screen_to_cell(buf, viewport, screen);
        if !area.contains(anchor.0, anchor.1) {
            continue;
        }
        let text = if subject_mode {
            let raw = subjects.subject(generation, repo_path, id).to_owned();
            label_text(&raw, id, true, max_label_width)
        } else {
            label_text("", id, false, max_label_width)
        };
        if text.is_empty() {
            continue;
        }
        let box_w = display_width(&text) + 2;
        if box_w > area.w - 2 {
            continue;
        }
        let selected = selected_id == Some(id);
        let head = head_id == Some(id);
        let branch = node.branch_index as u32;
        let is_branch = branch != 0;
        let count = cell.agg.count.max(1);
        let density = 1.0 - (-((count as f32 - 1.0).max(0.0)) * 0.45).exp();
        let alpha = (base_alpha
            * layer.lod.appear
            * layer.marker_reveal
            * (0.72 + 0.28 * density)
            * if is_branch { 1.18 } else { 1.0 })
        .clamp(0.0, 1.0);
        let mut color = if selected {
            theme.selected_text()
        } else if head {
            theme.accent_soft()
        } else if subject_mode {
            mix_color(
                theme.text,
                theme.secondary(),
                if is_branch { 0.18 } else { 0.35 },
            )
        } else {
            mix_color(theme.muted, theme.text, if is_branch { 0.78 } else { 0.55 })
        };
        if is_branch {
            color = tint_color(color, branch);
        }
        let color = blend_background(color, alpha * if subject_mode { 0.92 } else { 0.95 });
        let max_x = safe_right - box_w;
        let mut chosen = None;
        'search: for gap in [1i32, 2, 3] {
            let x = anchor.0 + gap;
            if x > max_x || x <= anchor.0 {
                continue;
            }
            for dy in [0i32, -1, 1, -2, 2] {
                let y = (anchor.1 + dy).clamp(safe_top, max_y);
                let rect = CellRect::new(x, y, box_w, 1);
                if rect.x <= anchor.0 || rect.contains(anchor.0, anchor.1) {
                    continue;
                }
                if reserved.iter().any(|r| r.intersects(rect)) {
                    continue;
                }
                if symbol_rects
                    .iter()
                    .any(|(other, r)| *other != cell.index && r.intersects(rect))
                {
                    continue;
                }
                chosen = Some(rect);
                break 'search;
            }
        }
        let Some(rect) = chosen else {
            continue;
        };
        fill_rect(buf, rect.x, rect.y, rect.w, rect.h, background_style(depth));
        write_text(
            buf,
            rect.x + 1,
            rect.y,
            rect.w - 2,
            &text,
            colored_style(color, depth),
        );
        reserved.push(rect);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

    use albero_core::geom::GP;
    use albero_core::history::state::RepositoryInfo;
    use albero_core::scale::tree_maturity;
    use gix::bstr::BStr;
    use gix::refs::FullName;
    use gix::refs::transaction::{PreviousValue, RefEdit};

    use super::*;
    use crate::geom2d::{Pos2, Vec2};
    use crate::tui::camera::initial_camera;

    static NEXT_DIR: AtomicU64 = AtomicU64::new(0);

    struct TempRepo {
        path: PathBuf,
    }

    impl TempRepo {
        fn new() -> Self {
            let id = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("albero-layer-test-{}-{id}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn create_commit(
        repo: &gix::Repository,
        parents: Vec<gix::ObjectId>,
        subject: &str,
        time: i64,
    ) -> gix::ObjectId {
        let time = format!("{time} +0000");
        let sign = gix::actor::SignatureRef {
            name: BStr::new("Author"),
            email: BStr::new("author@example.com"),
            time: &time,
        };
        repo.new_commit_as(sign, sign, subject, repo.empty_tree().id, parents)
            .unwrap()
            .id
    }

    fn set_ref(repo: &gix::Repository, name: &str, id: gix::ObjectId) {
        let full: FullName = name.try_into().unwrap();
        let edit = RefEdit::update(full, id, PreviousValue::Any, "");
        let time = "0 +0000";
        let sign = gix::actor::SignatureRef {
            name: BStr::new("Author"),
            email: BStr::new("author@example.com"),
            time,
        };
        repo.edit_references_as(Some(edit), Some(sign)).unwrap();
    }

    fn make_repo_layout(temp: &TempRepo) -> (TreeLayout, PathBuf) {
        let repo = gix::init(&temp.path).unwrap();
        fs::write(repo.git_dir().join("HEAD"), "ref: refs/heads/main\n").unwrap();
        let root = create_commit(&repo, Vec::new(), "root commit", 100);
        let main = create_commit(&repo, vec![root], "main tip", 200);
        set_ref(&repo, "refs/heads/main", main);
        for i in 0..20 {
            let id = create_commit(
                &repo,
                vec![root],
                &format!("hidden subject {i:02}"),
                300 + i64::from(i),
            );
            set_ref(&repo, &format!("refs/heads/branch-{i:02}"), id);
        }
        let core = Repository::open(&temp.path).unwrap();
        let overview = core.overview().unwrap();
        let info = RepositoryInfo {
            input_path: temp.path.to_string_lossy().into_owned(),
            worktree: overview.worktree,
            git_dir: overview.git_dir,
            is_bare: overview.is_bare,
            head: overview.head,
            branches: overview.branches,
            tags: overview.tags,
        };
        let cancel = AtomicBool::new(false);
        let history = core.walk_all(&cancel, &mut |_| {}).unwrap();
        let layout = TreeLayout::build_from_repository(&info, &history, 0);
        (layout, temp.path.clone())
    }

    fn normal_index(layout: &TreeLayout) -> (SpatialGrid, Vec<usize>) {
        let scene = layout.bonsai.as_ref().unwrap();
        let mut points = Vec::new();
        let mut times = Vec::new();
        let mut branches = Vec::new();
        let mut indices = Vec::new();
        for (index, node) in layout.nodes.iter().enumerate() {
            if scene.chain_of.get(index).copied() != Some(usize::MAX) {
                continue;
            }
            points.push(GP::new(node.position.x, node.position.y));
            times.push(index as i64);
            branches.push(node.branch_index as u32);
            indices.push(index);
        }
        (
            SpatialGrid::build_with_meta(&points, &times, &branches),
            indices,
        )
    }

    #[test]
    fn close_zoom_non_skeleton_commit_has_marker_before_subject() {
        let temp = TempRepo::new();
        let (layout, path) = make_repo_layout(&temp);
        let (spatial, indices) = normal_index(&layout);
        assert!(!indices.is_empty(), "expected non-skeleton commits");
        let rep = *indices.last().unwrap();
        let node = &layout.nodes[rep];
        let width = 120u16;
        let height = 40u16;
        let viewport = Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(f32::from(width) * 8.8, f32::from(height) * 17.6),
        );
        let initial = initial_camera(
            &layout.bounds,
            viewport,
            None,
            tree_maturity(layout.nodes.len()),
        );
        let camera = CanvasCamera::new(node.position, initial.zoom * 13.0);
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, width, height));
        let mut symbol_rects = Vec::new();
        let scene = layout.bonsai.as_ref().unwrap();
        let layer = build_layer(
            &mut buf,
            &layout,
            scene,
            &spatial,
            &indices,
            &camera,
            viewport,
            13.0,
            1.0,
            None,
            0.0,
            ColorDepth::Rgb,
            &mut symbol_rects,
        );
        let marker = layer
            .markers
            .iter()
            .find(|marker| marker.id == node.commit_id)
            .expect("marker for non-skeleton commit");
        let marker_cell = marker.cell;
        assert_eq!(
            buf[(marker_cell.0 as u16, marker_cell.1 as u16)].symbol(),
            "◆"
        );
        let subject = Repository::open(&path)
            .unwrap()
            .commit_subject(&node.commit_id)
            .unwrap();
        let mut reserved = Vec::new();
        let mut subjects = SubjectStore::default();
        paint_labels(
            &mut buf,
            &layout,
            &layer,
            None,
            None,
            1,
            path.to_str().unwrap(),
            &mut subjects,
            ColorDepth::Rgb,
            &mut reserved,
            &symbol_rects,
        );
        assert_eq!(
            buf[(marker_cell.0 as u16, marker_cell.1 as u16)].symbol(),
            "◆",
            "subject label must not overwrite its marker"
        );
        let mut row = String::new();
        for x in 0..width {
            row.push_str(buf[(x, marker_cell.1 as u16)].symbol());
        }
        let pos = row.find(&subject).expect("subject label not drawn");
        assert!(
            pos > marker_cell.0 as usize,
            "marker must sit left of subject: marker x={}, subject x={pos}",
            marker_cell.0
        );
    }

    #[test]
    fn adjacent_row_commits_keep_labels_on_their_marker_rows() {
        let temp = TempRepo::new();
        let (layout, path) = make_repo_layout(&temp);
        let width = 80u16;
        let height = 24u16;
        let viewport = Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(
                f32::from(width) * super::super::grid::CELL_W,
                f32::from(height) * super::super::grid::CELL_H,
            ),
        );
        let camera = CanvasCamera::new(TreePoint { x: 0.0, y: 0.0 }, 1.0);
        let center = viewport.center();
        let cell_world = |col: i32, row: i32| {
            let x = viewport.left() + (col as f32 + 0.5) * super::super::grid::CELL_W - center.x;
            let y = viewport.top() + (row as f32 + 0.5) * super::super::grid::CELL_H - center.y;
            GP::new(x, y)
        };
        let cells = vec![
            CommitCell {
                index: 0,
                agg: CellAgg {
                    center: cell_world(20, 10),
                    count: 1,
                    newest: 0,
                    branch: 0,
                },
            },
            CommitCell {
                index: 1,
                agg: CellAgg {
                    center: cell_world(20, 11),
                    count: 1,
                    newest: 0,
                    branch: 0,
                },
            },
        ];
        let layer = CommitLayer {
            markers: Vec::new(),
            cells,
            lod: CommitLod {
                appear: 1.0,
                dot: 0.0,
                diamond: 0.0,
                hash: 0.0,
                subject: 1.0,
            },
            camera,
            viewport,
            marker_reveal: 1.0,
        };
        let symbol_rects = vec![(0, marker_rect(20, 10, 1)), (1, marker_rect(20, 11, 1))];
        let repo = Repository::open(&path).unwrap();
        let subjects = [
            repo.commit_subject(&layout.nodes[0].commit_id).unwrap(),
            repo.commit_subject(&layout.nodes[1].commit_id).unwrap(),
        ];
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, width, height));
        let mut reserved = Vec::new();
        let mut store = SubjectStore::default();
        paint_labels(
            &mut buf,
            &layout,
            &layer,
            None,
            None,
            1,
            path.to_str().unwrap(),
            &mut store,
            ColorDepth::Rgb,
            &mut reserved,
            &symbol_rects,
        );
        let find_row = |buf: &Buffer, needle: &str| {
            (0..height).find(|&y| {
                let mut row = String::new();
                for x in 0..width {
                    row.push_str(buf[(x, y)].symbol());
                }
                row.contains(needle)
            })
        };
        assert_eq!(find_row(&buf, &subjects[0]), Some(10), "{subjects:?}");
        assert_eq!(find_row(&buf, &subjects[1]), Some(11), "{subjects:?}");
    }

    #[test]
    fn cjk_and_emoji_subject_labels_stay_within_width() {
        let raw = "\u{1b}[31m功能🚀 subject\u{1b}[0m";
        let label = label_text(raw, "abcdef0123456789", true, 8);
        assert!(display_width(&label) <= 8);
        assert!(!label.contains('\u{1b}'));
        assert!(label.contains('…'));
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 20, 2));
        let style = ratatui::style::Style::default();
        let used = write_text(&mut buf, 0, 0, 8, &label, style);
        assert_eq!(used, display_width(&label));
        assert_eq!(buf[(used as u16, 0)].symbol(), " ");
        for x in 0..20 {
            assert_eq!(buf[(x, 1)].symbol(), " ");
        }
        assert_eq!(label_text("clean", "abcdef0123456789", false, 8), "abcdef0");
    }
}
