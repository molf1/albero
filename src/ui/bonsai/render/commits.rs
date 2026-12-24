use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{Color32, FontId, Id, Mesh, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use super::super::geom::GP;
use super::super::layout::{Kind, Scene};
use super::super::lod::Lod;
use super::super::spatial::{CellAgg, SpatialGrid};
use super::{
    accent, accent_soft, age_color, anim_secs, ink, mix_color, pulse01, smooth01, text, th,
    tint_color, with_alpha,
};
use crate::git::Repository;
use crate::ui::canvas::CanvasCamera;
use crate::ui::tree_layout::{TreeBounds, TreeLayout, TreePoint};

use super::DrawnCommit;
use super::mesh::MeshBuilder;

pub(super) const COMMIT_CELL_PX: f32 = 3.0;
const LABEL_GAP: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CommitLod {
    pub appear: f32,
    pub dot: f32,
    pub diamond: f32,
    pub hash: f32,
    pub subject: f32,
}

impl CommitLod {
    pub fn from_relative_zoom(rel_zoom: f32) -> Self {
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

    pub fn label_alpha(&self) -> f32 {
        ((self.hash + self.subject) * self.appear).clamp(0.0, 1.0)
    }

    pub fn diamond_radius(count: u32) -> f32 {
        (4.0 + 0.55 * (count.max(1) as f32).ln_1p()) * crate::config::config().commit_size
    }

    pub fn label_marker_radius(count: u32) -> f32 {
        (3.6 + 0.45 * (count.max(1) as f32).ln_1p()) * crate::config::config().commit_size
    }
}

#[derive(Default)]
pub(super) struct SubjectStore {
    generation: Option<u64>,
    path: Option<String>,
    repo: Option<Repository>,
    subjects: HashMap<String, String>,
}

impl SubjectStore {
    pub fn subject(&mut self, generation: u64, repo_path: &str, commit_id: &str) -> &str {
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CommitKey {
    pub generation: u64,
    pub center_x: u32,
    pub center_y: u32,
    pub zoom: u32,
    pub viewport: [u32; 4],
    pub marker_reveal: u32,
    pub rel_zoom: u32,
    pub hovered_branch: u32,
    pub revision: u64,
}

impl CommitKey {
    pub fn new(
        generation: u64,
        camera: &CanvasCamera,
        viewport: Rect,
        marker_reveal: f32,
        rel_zoom: f32,
        hovered_branch: Option<u32>,
    ) -> Self {
        Self {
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
            marker_reveal: (marker_reveal.clamp(0.0, 1.0) * 4096.0).round() as u32,
            rel_zoom: rel_zoom.to_bits(),
            hovered_branch: hovered_branch.unwrap_or(u32::MAX),
            revision: crate::config::revision(),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct CommitCell {
    pub index: usize,
    pub agg: CellAgg,
}

pub(super) struct CommitLayer {
    pub mesh: Arc<Mesh>,
    pub cells: Vec<CommitCell>,
    pub markers: Vec<DrawnCommit>,
    pub lod: CommitLod,
    pub camera: CanvasCamera,
    pub viewport: Rect,
    pub marker_reveal: f32,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_layer(
    layout: &TreeLayout,
    scene: &Scene,
    spatial: &SpatialGrid,
    normal_indices: &[usize],
    camera: &CanvasCamera,
    viewport: Rect,
    rel_zoom: f32,
    marker_reveal: f32,
    hovered_branch: Option<u32>,
) -> CommitLayer {
    let lod = CommitLod::from_relative_zoom(rel_zoom);
    let size = crate::config::config().commit_size;
    let brightness = crate::config::config().commit_brightness;
    let mut mesh = MeshBuilder::new();
    let mut cells = Vec::new();
    let mut markers = Vec::new();
    if lod.appear <= 0.001 {
        return CommitLayer {
            mesh: mesh.finish(),
            cells,
            markers,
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
        if !viewport.expand(4.0).contains(screen) {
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
            base = mix_color(base, th().text, 0.30);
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
        let mut color = mix_color(base, th().text, 0.20 * density);
        let mut alpha0 = (0.80 + 0.16 * (1.0 - age) + if is_head { 0.04 } else { 0.0 })
            * marker_reveal
            * bright
            * lod.appear
            * branch_focus;
        if is_branch {
            color = tint_color(mix_color(color, th().text, 0.24), branch);
            alpha0 = (alpha0 * 1.20).clamp(0.0, 1.0);
        }
        if branch_focus > 1.0 {
            color = mix_color(color, th().text, 0.24);
        }
        alpha0 = alpha0.clamp(0.0, 1.0);
        alpha0 = (alpha0 * brightness).clamp(0.0, 1.0);
        let mut marker_radius = 0.0f32;
        if lod.dot > 0.01 {
            let r =
                (1.12 + 0.24 * (count as f32).ln_1p()) * if is_head { 1.25 } else { 1.0 } * size;
            marker_radius = marker_radius.max(r);
            let dot_base = if is_head {
                base
            } else {
                mix_color(th().muted, th().text, 0.35)
            };
            mesh.circle_filled(screen, r, with_alpha(dot_base, alpha0 * lod.dot));
        }
        if lod.diamond > 0.01 {
            let r = CommitLod::diamond_radius(count) + if is_head { 0.7 * size } else { 0.0 };
            marker_radius = marker_radius.max(r + 2.0 * size);
            mesh.diamond(
                screen,
                r + 2.0 * size,
                with_alpha(
                    th().background,
                    0.72 * lod.diamond * marker_reveal * lod.appear,
                ),
            );
            mesh.diamond(screen, r, with_alpha(color, alpha0 * lod.diamond));
        }
        let label_a = lod.label_alpha();
        if label_a > 0.01 {
            let r = CommitLod::label_marker_radius(count);
            marker_radius = marker_radius.max(r + 1.4 * size);
            mesh.diamond(
                screen,
                r + 1.4 * size,
                with_alpha(th().background, 0.62 * label_a * marker_reveal),
            );
            mesh.diamond(screen, r, with_alpha(color, alpha0 * label_a));
            if label_active {
                cells.push(CommitCell { index: rep, agg });
            }
        }
        if marker_radius > 0.0 {
            markers.push(DrawnCommit {
                id: node.commit_id.clone(),
                pos: screen,
                radius: marker_radius,
            });
        }
        let _ = node;
    }
    CommitLayer {
        mesh: mesh.finish(),
        cells,
        markers,
        lod,
        camera: *camera,
        viewport,
        marker_reveal,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_overlay(
    painter: &Painter,
    layer: &CommitLayer,
    selected_id: Option<&str>,
    hovered_id: Option<&str>,
    marker_reveal: f32,
    time: f32,
) {
    if marker_reveal <= 0.001 || layer.lod.appear <= 0.01 {
        return;
    }
    let pulse = (time * 2.6).sin();
    if let Some(id) = selected_id
        && let Some(marker) = layer.markers.iter().find(|marker| marker.id == id)
    {
        painter.circle_stroke(
            marker.pos,
            9.2 + pulse * 0.6,
            Stroke::new(1.2, with_alpha(ink(), 0.92 * marker_reveal)),
        );
    }
    if let Some(id) = hovered_id
        && selected_id != Some(id)
        && let Some(marker) = layer.markers.iter().find(|marker| marker.id == id)
    {
        painter.circle_stroke(
            marker.pos,
            8.2 + pulse * 0.45,
            Stroke::new(1.0, with_alpha(text(), 0.72 * marker_reveal)),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_labels(
    painter: &Painter,
    layout: &TreeLayout,
    layer: &CommitLayer,
    selected_id: Option<&str>,
    head_id: Option<&str>,
    hovered_id: Option<&str>,
    hovered_branch: Option<u32>,
    generation: u64,
    repo_path: &str,
    subjects: &mut SubjectStore,
    reserved_rects: &mut Vec<Rect>,
    label_hits: &mut Vec<(Rect, String)>,
    skeleton_symbols: &[(usize, Rect)],
) {
    if layer.cells.is_empty() || layer.lod.label_alpha() <= 0.01 || layer.marker_reveal <= 0.001 {
        return;
    }
    let mut symbol_rects: Vec<(usize, Rect)> = layer
        .cells
        .iter()
        .map(|cell| {
            let s = layer.camera.world_to_screen(
                TreePoint {
                    x: cell.agg.center.x,
                    y: cell.agg.center.y,
                },
                layer.viewport,
            );
            let count = cell.agg.count.max(1);
            let size = crate::config::config().commit_size;
            let r = CommitLod::label_marker_radius(count) + (1.4 + 1.5) * size;
            (cell.index, Rect::from_center_size(s, Vec2::splat(r * 2.0)))
        })
        .collect();
    symbol_rects.extend_from_slice(skeleton_symbols);
    let subject_mode = layer.lod.subject >= layer.lod.hash;
    let base_alpha = if subject_mode {
        layer.lod.subject
    } else {
        layer.lod.hash
    };
    if base_alpha <= 0.01 {
        return;
    }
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
        } else if hovered_id == Some(id) {
            2
        } else {
            3
        };
        (rank, std::cmp::Reverse(cell.agg.count), cell.index)
    });
    let safe_left = viewport.left() + 8.0;
    let safe_right = viewport.right() - 8.0;
    let safe_top = viewport.top() + 42.0;
    let safe_bottom = viewport.bottom() - 42.0;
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
        if !viewport.expand(-4.0).contains(screen) {
            continue;
        }
        let label_text = if subject_mode {
            let subject = first_line(subjects.subject(generation, repo_path, id));
            if subject.is_empty() {
                short_hash(id).to_owned()
            } else {
                truncate_chars(subject, 36)
            }
        } else {
            short_hash(id).to_owned()
        };
        if label_text.is_empty() {
            continue;
        }
        let selected = selected_id == Some(id);
        let head = head_id == Some(id);
        let hovered = hovered_id == Some(id);
        let count = cell.agg.count.max(1);
        let density = 1.0 - (-((count as f32 - 1.0).max(0.0)) * 0.45).exp();
        let branch = node.branch_index as u32;
        let is_branch = branch != 0;
        let branch_focus: f32 = match hovered_branch {
            None => 1.0,
            Some(target) if target == branch => 1.25,
            Some(_) => 0.18,
        };
        let alpha = (base_alpha
            * layer.lod.appear
            * layer.marker_reveal
            * (0.72 + 0.28 * density)
            * if is_branch { 1.18 } else { 1.0 }
            * branch_focus)
            .clamp(0.0, 1.0);
        let mut color = if selected {
            ink()
        } else if head {
            accent_soft()
        } else if hovered {
            text()
        } else if subject_mode {
            mix_color(
                text(),
                th().secondary(),
                if is_branch { 0.18 } else { 0.35 },
            )
        } else {
            mix_color(th().muted, text(), if is_branch { 0.78 } else { 0.55 })
        };
        if is_branch {
            color = tint_color(color, branch);
        }
        if branch_focus > 1.0 {
            color = mix_color(color, th().text, 0.25);
        }
        let color = with_alpha(color, alpha * if subject_mode { 0.92 } else { 0.95 });
        let font_size = if subject_mode { 9.4 } else { 9.0 };
        let galley = painter.layout_no_wrap(label_text, FontId::monospace(font_size), color);
        let size = galley.size();
        if size.x > 224.0 {
            continue;
        }
        let pad = Vec2::new(4.0, 1.8);
        let box_size = size + pad * 2.0;
        let marker_r = CommitLod::label_marker_radius(count);
        let mut chosen: Option<Rect> = None;
        'search: for gap in [LABEL_GAP, LABEL_GAP + 5.0, LABEL_GAP + 11.0] {
            let candidates = [
                Pos2::new(screen.x + marker_r + gap, screen.y - box_size.y * 0.5),
                Pos2::new(
                    screen.x - marker_r - gap - box_size.x,
                    screen.y - box_size.y * 0.5,
                ),
                Pos2::new(
                    screen.x - box_size.x * 0.5,
                    screen.y - marker_r - gap - box_size.y,
                ),
                Pos2::new(screen.x - box_size.x * 0.5, screen.y + marker_r + gap),
            ];
            for raw in candidates {
                let x = raw
                    .x
                    .clamp(safe_left, (safe_right - box_size.x).max(safe_left));
                let y = raw
                    .y
                    .clamp(safe_top, (safe_bottom - box_size.y).max(safe_top));
                let bg = Rect::from_min_size(Pos2::new(x, y), box_size);
                let covers_symbol = symbol_rects.iter().any(|(index, rect)| {
                    *index != cell.index && rect_overlap(rect.expand(1.0), bg) > 0.01
                });
                if !covers_symbol
                    && reserved_rects
                        .iter()
                        .all(|r| rect_overlap(r.expand(2.0), bg) <= 0.01)
                {
                    chosen = Some(bg);
                    break 'search;
                }
            }
        }
        let Some(bg) = chosen else {
            continue;
        };
        painter.rect_filled(
            bg,
            3.0,
            with_alpha(
                th().surface,
                (if selected || hovered { 0.90 } else { 0.82 }) * alpha,
            ),
        );
        if selected || hovered {
            painter.rect_stroke(
                bg,
                3.0,
                Stroke::new(1.0, with_alpha(ink(), 0.55 * alpha)),
                eframe::egui::StrokeKind::Inside,
            );
        }
        painter.galley(bg.min + pad, galley, color);
        reserved_rects.push(bg.expand2(Vec2::new(2.0, 1.5)));
        let hit_w = bg.width().max(16.0) + 2.0;
        let hit_h = bg.height().max(16.0) + 2.0;
        label_hits.push((
            Rect::from_center_size(bg.center(), Vec2::new(hit_w, hit_h)),
            id.to_owned(),
        ));
    }
}

fn rect_overlap(a: Rect, b: Rect) -> f32 {
    let w = (a.right().min(b.right()) - a.left().max(b.left())).max(0.0);
    let h = (a.bottom().min(b.bottom()) - a.top().max(b.top())).max(0.0);
    w * h
}

fn short_hash(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn first_line(text: &str) -> &str {
    text.lines()
        .next()
        .unwrap_or("")
        .trim_end_matches('\r')
        .trim()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_skeleton_commits<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    layout: &TreeLayout,
    scene: &Scene,
    to_screen: &F,
    viewport: Rect,
    camera: &CanvasCamera,
    selected_id: Option<&str>,
    head_id: Option<&str>,
    hovered_id: Option<&str>,
    hovered_branch: Option<u32>,
    lod: &Lod,
    marker_reveal: f32,
    time: f32,
    reserved_rects: &mut Vec<Rect>,
    label_hits: &mut Vec<(Rect, String)>,
    symbol_rects: &mut Vec<(usize, Rect)>,
    markers: &mut Vec<DrawnCommit>,
) {
    // Commit markers.
    let far = lod.marker_t < 0.04;
    let close = lod.close_t;
    let size = crate::config::config().commit_size;
    let brightness = crate::config::config().commit_brightness;
    let total = layout.nodes.len();
    let node_stride = if total > 500 && lod.zoom_rel < 2.2 {
        (total / 240).max(1)
    } else {
        1
    };
    let zscale = (camera.zoom / 0.72).clamp(0.35, 1.0);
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
    for (idx, node) in layout.nodes.iter().enumerate() {
        if scene.chain_of.get(idx).copied() == Some(usize::MAX) {
            continue;
        }
        let c = &scene.dag.commits[idx];
        let branch = node.branch_index as u32;
        let branch_focus: f32 = match hovered_branch {
            None => 1.0,
            Some(target) if target == branch => 1.25,
            Some(_) => 0.16,
        };
        let selected = selected_id == Some(node.commit_id.as_str());
        let head = head_id == Some(node.commit_id.as_str());
        let hovered = hovered_id == Some(node.commit_id.as_str());
        let is_default = scene.chain_of.get(idx).copied().unwrap_or(0) == 0;
        let is_merge = c.kind == Kind::Merge;
        let key = selected || hovered || head || is_default || is_merge || c.kind == Kind::Root;
        if far && !(is_default || is_merge || selected || hovered || head) {
            continue;
        }
        if is_merge
            && merge_stride > 1
            && idx % merge_stride != 0
            && !(selected || hovered || head || ref_tips[idx])
        {
            continue;
        }
        if node_stride > 1 && !key && !is_default && !is_merge && idx % node_stride != 0 {
            continue;
        }
        let s = to_screen(scene.commit_pos[idx]);
        if !viewport.expand(34.0).contains(s) {
            continue;
        }
        if marker_reveal <= 0.001 {
            continue;
        }
        let hover_t = painter.ctx().animate_bool_with_time(
            Id::unique(("albero-node-hover", node.commit_id.as_str())),
            hovered,
            anim_secs(painter.ctx(), 0.16),
        );
        let select_t = painter.ctx().animate_bool_with_time(
            Id::unique(("albero-node-select", node.commit_id.as_str())),
            selected,
            anim_secs(painter.ctx(), 0.22),
        );
        let sel_scale = 1.0 + 0.30 * select_t + 0.14 * hover_t;
        let scale = if selected { 1.0 } else { zscale };
        let zoom_scale = 1.0 + 0.14 * lod.marker_t + 0.28 * close;
        let base_r = match c.kind {
            Kind::Merge => 5.6,
            Kind::Root => 4.8,
            Kind::Normal => 4.4,
        } * size;
        let r = base_r * zoom_scale * sel_scale * scale * (0.55 + 0.45 * marker_reveal);
        let halo = (2.4 + 0.7 * lod.marker_t + 0.8 * close + if head { 1.5 } else { 0.0 })
            * (0.95 + 0.05 * sel_scale)
            * (1.0 + 0.18 * close)
            * scale
            * (0.6 + 0.4 * marker_reveal)
            * size;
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
        let mut base_col = if selected {
            ink()
        } else if is_merge {
            mix_color(aged, th().text, 0.30)
        } else {
            aged
        };
        if branch != 0 {
            base_col = tint_color(base_col, branch);
        }
        if branch_focus > 1.0 {
            base_col = mix_color(base_col, ink(), 0.18);
        }
        let focus_min = branch_focus.min(1.0);
        let mut marker_a = if selected || hovered {
            1.0
        } else {
            (0.76 + 0.22 * (1.0 - age) + 0.04 * lod.marker_t).clamp(0.0, 1.0)
        };
        marker_a = (marker_a
            * marker_reveal
            * focus_min
            * brightness
            * if hovered_branch == Some(branch) {
                1.15
            } else {
                1.0
            })
        .clamp(0.0, 1.0);
        let col = with_alpha(base_col, marker_a);
        let glow = fresh.max(select_t * 0.5) * focus_min;
        if glow > 0.02 {
            let gl = (0.55 + 0.45 * pulse01(time, idx as f32 * 0.37 + 1.3)) * glow * marker_reveal;
            painter.circle_filled(s, r + halo + 10.0 * size, with_alpha(accent(), 0.035 * gl));
            painter.circle_filled(s, r + halo + 4.0 * size, with_alpha(accent(), 0.075 * gl));
        }
        painter.circle_filled(
            s,
            r + halo,
            with_alpha(th().background, 0.90 * marker_reveal * focus_min),
        );
        let diamond = |rad: f32| {
            vec![
                Pos2::new(s.x, s.y - rad),
                Pos2::new(s.x + rad, s.y),
                Pos2::new(s.x, s.y + rad),
                Pos2::new(s.x - rad, s.y),
            ]
        };
        let outline_diamond = |rad: f32, width: f32, color: Color32| {
            let pts = diamond(rad);
            for i in 0..4 {
                painter.line_segment([pts[i], pts[(i + 1) % 4]], Stroke::new(width, color));
            }
        };
        if is_merge {
            let d = r * 1.32;
            painter.add(Shape::convex_polygon(diamond(d), col, Stroke::NONE));
            outline_diamond(d + 2.5 * size, 1.05, with_alpha(base_col, 0.55 * marker_a));
        } else if far {
            if head || selected || hovered {
                painter.add(Shape::convex_polygon(diamond(r * 1.35), col, Stroke::NONE));
            } else {
                outline_diamond(r * 1.35, 1.25, col);
            }
        } else {
            if head {
                painter.circle_filled(s, r, col);
            } else {
                painter.circle_stroke(s, r, Stroke::new((r * 0.30).clamp(1.1, 1.8), col));
            }
            if scale >= 0.55 && !head {
                let d0 = r + 2.0 * scale * size;
                let d1 = d0 + (1.5 + 0.7 * lod.marker_t) * scale * size;
                for (dx, dy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    painter.line_segment(
                        [
                            Pos2::new(s.x + dx * d0, s.y + dy * d0),
                            Pos2::new(s.x + dx * d1, s.y + dy * d1),
                        ],
                        Stroke::new(1.05 * scale, col),
                    );
                }
            }
            if selected || hovered {
                painter.circle_filled(s, (r * 0.30).max(0.6), col);
            }
        }
        let ring = (if selected {
            6.2
        } else if hovered {
            5.0
        } else if head {
            5.6
        } else {
            0.0
        }) * size;
        let reach = (r + halo).max(r * 1.35 + size).max(r + ring) + 1.5 * size;
        symbol_rects.push((idx, Rect::from_center_size(s, Vec2::splat(reach * 2.0))));
        markers.push(DrawnCommit {
            id: node.commit_id.clone(),
            pos: s,
            radius: reach,
        });
        let pulse = (time * 2.6 + idx as f32 * 0.7).sin();
        if selected {
            painter.circle_stroke(
                s,
                r + (5.2 + pulse * 0.6) * size,
                Stroke::new(
                    1.2,
                    with_alpha(ink(), (0.84 + 0.12 * pulse) * select_t * marker_reveal),
                ),
            );
        }
        if hovered && !selected {
            painter.circle_stroke(
                s,
                r + (4.4 + pulse * 0.45) * size,
                Stroke::new(1.0, with_alpha(text(), 0.70 * hover_t * marker_reveal)),
            );
        }
        if head {
            painter.circle_stroke(
                s,
                r + (5.0 + pulse * 0.55 * (0.4 + 0.6 * close)) * size,
                Stroke::new(
                    1.1,
                    with_alpha(
                        accent_soft(),
                        (0.58 + 0.16 * close + 0.10 * pulse) * marker_reveal * focus_min,
                    ),
                ),
            );
        }
        if head {
            let label = scene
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
                .unwrap_or_else(|| "main".to_owned());
            let g = painter.layout_no_wrap(
                "HEAD".to_owned(),
                FontId::monospace(9.2),
                with_alpha(accent_soft(), 0.96 * marker_reveal * focus_min),
            );
            let g2 = painter.layout_no_wrap(
                label,
                FontId::monospace(8.2),
                with_alpha(text(), 0.88 * marker_reveal * focus_min),
            );
            let w = g.size().x.max(g2.size().x) + 12.0;
            let h = g.size().y + g2.size().y + 3.0;
            let bx = (s.x + r + 10.0).min(viewport.right() - 12.0 - w);
            let by = s.y - h * 0.5 - 1.0 + (1.0 - marker_reveal) * 4.0;
            let bg = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(w, h));
            painter.rect_filled(
                bg,
                3.0,
                with_alpha(th().surface, 0.78 * marker_reveal * focus_min),
            );
            let g1h = g.size().y;
            painter.galley(
                Pos2::new(bx + (w - g.size().x) * 0.5, by + 1.5),
                g,
                with_alpha(accent_soft(), 0.96 * marker_reveal * focus_min),
            );
            painter.galley(
                Pos2::new(bx + (w - g2.size().x) * 0.5, by + 1.5 + g1h),
                g2,
                with_alpha(text(), 0.88 * marker_reveal * focus_min),
            );
            reserved_rects.push(bg.expand2(Vec2::new(5.0, 4.0)));
            let hit_w = bg.width().max(16.0) + 2.0;
            let hit_h = bg.height().max(16.0) + 2.0;
            label_hits.push((
                Rect::from_center_size(bg.center(), Vec2::new(hit_w, hit_h)),
                node.commit_id.clone(),
            ));
        }
        if (selected || hovered) && close > 0.25 {
            let g = painter.layout_no_wrap(
                node.commit_id.clone(),
                FontId::monospace(8.4),
                with_alpha(ink(), 0.92 * close * marker_reveal),
            );
            let size = g.size();
            let bw = size.x + 10.0;
            let bh = size.y + 4.0;
            let bx = (s.x + r + 11.0).min(viewport.right() - bw - 6.0);
            let by = s.y - bh - 2.0;
            let bg = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(bw, bh));
            painter.rect_filled(
                bg,
                3.0,
                with_alpha(th().surface, 0.78 * close * marker_reveal),
            );
            painter.galley(
                Pos2::new(bx + 5.0, by + 2.0),
                g,
                with_alpha(ink(), 0.92 * close * marker_reveal),
            );
            reserved_rects.push(bg.expand2(Vec2::new(4.0, 3.0)));
            let hit_w = bg.width().max(16.0) + 2.0;
            let hit_h = bg.height().max(16.0) + 2.0;
            label_hits.push((
                Rect::from_center_size(bg.center(), Vec2::new(hit_w, hit_h)),
                node.commit_id.clone(),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::{CompactCommit, FullHistory};
    use crate::ui::bonsai::geom::GP;
    use crate::ui::bonsai::render::{RenderCache, paint};
    use crate::ui::bonsai::scale::tree_maturity;
    use crate::ui::bonsai::spatial::SpatialGrid;
    use crate::ui::canvas::{min_neighbor_distance, zoom_limits};
    use crate::ui::tree_layout::{TreeLayout, TreePoint};
    use eframe::egui;

    fn oid(n: usize) -> gix::ObjectId {
        gix::ObjectId::from_hex(format!("{:040x}", n + 1).as_bytes()).unwrap()
    }

    fn layout_from_parents(parents: &[Vec<usize>], tips: &[usize]) -> (TreeLayout, String) {
        let n = parents.len();
        let ids: Vec<gix::ObjectId> = (0..n).map(oid).collect();
        let mut flat = Vec::new();
        let mut commits = Vec::with_capacity(n);
        for (i, ps) in parents.iter().enumerate() {
            let first_parent = flat.len() as u32;
            flat.extend(ps.iter().map(|&p| p as u32));
            commits.push(CompactCommit {
                id: ids[i],
                time: (n - i) as i64,
                author: 0,
                first_parent,
                parent_count: ps.len() as u16,
            });
        }
        let history = FullHistory {
            commits,
            parents: flat,
            authors: vec!["A <a@e>".to_owned()],
            refs: Vec::new(),
        };
        let head_id = ids[0].to_string();
        let mut branches = Vec::new();
        for (i, &tip) in tips.iter().enumerate() {
            let name = if i == 0 {
                "main".to_owned()
            } else {
                format!("branch-{i}")
            };
            branches.push((name, ids[tip].to_string()));
        }
        (
            TreeLayout::build_from_history(&history, &head_id, &branches),
            head_id,
        )
    }

    fn linear_parents(n: usize) -> Vec<Vec<usize>> {
        (0..n)
            .map(|i| if i + 1 < n { vec![i + 1] } else { Vec::new() })
            .collect()
    }

    #[test]
    fn max_zoom_commit_markers_do_not_overlap() {
        let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let mut cases: Vec<(String, Vec<Vec<usize>>, Vec<usize>)> = Vec::new();
        for n in [12usize, 24, 68] {
            cases.push((format!("linear-{n}"), linear_parents(n), vec![0]));
        }
        for (name, parents, tips) in cases {
            let (layout, head_id) = layout_from_parents(&parents, &tips);
            let count = layout.nodes.len();
            let points: Vec<TreePoint> = layout.nodes.iter().map(|node| node.position).collect();
            let min_neighbor = min_neighbor_distance(&points);
            let (initial, _, max_zoom) = zoom_limits(
                &layout.bounds,
                viewport,
                tree_maturity(count),
                count,
                min_neighbor,
            );
            let head_pos = layout
                .node(&head_id)
                .map(|node| node.position)
                .unwrap_or(points[0]);
            let camera = CanvasCamera::new(head_pos, max_zoom);
            let scene = layout.bonsai.as_ref().expect("bonsai scene");
            let mut normal_indices = Vec::new();
            let mut normal_points = Vec::new();
            for (index, node) in layout.nodes.iter().enumerate() {
                if scene.chain_of.get(index).copied() == Some(usize::MAX) {
                    normal_indices.push(index);
                    normal_points.push(GP::new(node.position.x, node.position.y));
                }
            }
            let normal_spatial = SpatialGrid::build_with_meta(&normal_points, &[], &[]);
            let ctx = egui::Context::default();
            ctx.set_pixels_per_point(1.0);
            let raw = egui::RawInput {
                screen_rect: Some(viewport),
                time: Some(0.0),
                focused: true,
                ..Default::default()
            };
            let mut cache = RenderCache::default();
            let mut output = ctx.run_ui(raw, |ui| {
                let painter = ui.painter().with_clip_rect(viewport);
                paint(
                    &painter,
                    &layout,
                    &normal_spatial,
                    &normal_indices,
                    &mut cache,
                    1,
                    "repo",
                    &camera,
                    viewport,
                    None,
                    None,
                    Some(head_id.as_str()),
                    None,
                    1.0,
                    0.0,
                    false,
                    0.0,
                    initial.zoom,
                );
            });
            output.textures_delta.clear();
            let markers = &cache.markers;
            assert!(!markers.is_empty(), "{name}: expected drawn markers");
            let mut worst_overlap = f32::NEG_INFINITY;
            let mut worst_pair = (0usize, 0usize);
            let mut worst_dist = f32::INFINITY;
            for (i, a) in markers.iter().enumerate() {
                for (j, b) in markers.iter().enumerate().skip(i + 1) {
                    let dist = a.pos.distance(b.pos);
                    let overlap = a.radius + b.radius - dist;
                    if overlap > worst_overlap {
                        worst_overlap = overlap;
                        worst_dist = dist;
                        worst_pair = (i, j);
                    }
                }
            }
            eprintln!(
                "MAXZOOM {name}: n={count} zoom={max_zoom:.3} rel={:.2} markers={} pair={:?} ids={:?}/{:?} dist={worst_dist:.2} radii={:.2}/{:.2} overlap={worst_overlap:.2}",
                max_zoom / initial.zoom.max(1e-6),
                markers.len(),
                worst_pair,
                &markers[worst_pair.0].id[..7.min(markers[worst_pair.0].id.len())],
                &markers[worst_pair.1].id[..7.min(markers[worst_pair.1].id.len())],
                markers[worst_pair.0].radius,
                markers[worst_pair.1].radius
            );
            assert!(
                worst_overlap <= 1e-3,
                "{name}: drawn commit markers overlap at max zoom: dist {worst_dist:.2}px < radii+radii {:.2}px (pair {:?} ids {:?}/{:?} pos {:?}/{:?})",
                markers[worst_pair.0].radius + markers[worst_pair.1].radius,
                worst_pair,
                markers[worst_pair.0].id,
                markers[worst_pair.1].id,
                markers[worst_pair.0].pos,
                markers[worst_pair.1].pos
            );
        }
    }

    #[test]
    fn commit_lod_progresses_dot_diamond_hash_subject() {
        let start = CommitLod::from_relative_zoom(1.0);
        assert_eq!(start.appear, 0.0);
        assert_eq!(start.dot, 1.0);
        assert_eq!(start.diamond, 0.0);
        let two = CommitLod::from_relative_zoom(2.0);
        assert_eq!(two.appear, 0.0);
        let three = CommitLod::from_relative_zoom(3.0);
        assert!(three.appear > 0.2 && three.appear < 0.8);
        let four = CommitLod::from_relative_zoom(4.0);
        assert!(four.appear > 0.99);
        assert!(four.diamond > 0.99);
        assert!(four.dot < 0.01);
        assert!(four.hash < 0.01);
        let eight = CommitLod::from_relative_zoom(8.0);
        assert!(eight.hash > 0.99);
        assert!(eight.subject < 0.01);
        let far = CommitLod::from_relative_zoom(30.0);
        assert!(far.subject > 0.99);
        assert!(far.hash < 0.01);
        let hashes = CommitLod::from_relative_zoom(6.0);
        assert!(hashes.dot + hashes.diamond + hashes.hash + hashes.subject > 0.99);
    }

    #[test]
    fn high_zoom_symbols_are_at_least_seven_pixels_across() {
        for count in [1, 2, 5, 20] {
            assert!(CommitLod::diamond_radius(count) * 2.0 >= 7.0);
            assert!(CommitLod::label_marker_radius(count) * 2.0 >= 7.0);
        }
    }

    #[test]
    fn short_hash_and_first_line_are_safe() {
        assert_eq!(short_hash("abcdef0123456789"), "abcdef0");
        assert_eq!(short_hash("abc"), "abc");
        assert_eq!(first_line("hello\r\nsecond line"), "hello");
        assert_eq!(truncate_chars("abcdef", 4), "abc…");
        assert_eq!(truncate_chars("abc", 4), "abc");
    }
}
