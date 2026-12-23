use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{FontId, Mesh, Painter, Pos2, Rect, Stroke, Vec2};

use super::super::layout::{Kind, Scene};
use super::super::spatial::{CellAgg, SpatialGrid};
use super::{accent_soft, age_color, ink, mix_color, smooth01, text, th, with_alpha};
use crate::git::Repository;
use crate::ui::canvas::CanvasCamera;
use crate::ui::tree_layout::{TreeBounds, TreeLayout, TreePoint};

use super::mesh::MeshBuilder;

pub(super) const COMMIT_CELL_PX: f32 = 3.0;
const LABEL_GAP: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct CommitLod {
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
        let to_diamond = smooth01(1.6, 2.7, rel);
        let to_hash = smooth01(5.0, 6.5, rel);
        let to_subject = smooth01(10.0, 13.0, rel);
        Self {
            dot: 1.0 - to_diamond,
            diamond: to_diamond * (1.0 - to_hash),
            hash: to_hash * (1.0 - to_subject),
            subject: to_subject,
        }
    }

    pub fn label_alpha(&self) -> f32 {
        (self.hash + self.subject).clamp(0.0, 1.0)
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
}

impl CommitKey {
    pub fn new(
        generation: u64,
        camera: &CanvasCamera,
        viewport: Rect,
        marker_reveal: f32,
        rel_zoom: f32,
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
    camera: &CanvasCamera,
    viewport: Rect,
    rel_zoom: f32,
    marker_reveal: f32,
) -> CommitLayer {
    let lod = CommitLod::from_relative_zoom(rel_zoom);
    let mut mesh = MeshBuilder::new();
    let mut cells = Vec::new();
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
    for (agg, rep) in items {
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
        let color = mix_color(base, th().text, 0.20 * density);
        let alpha0 =
            (0.80 + 0.16 * (1.0 - age) + if is_head { 0.04 } else { 0.0 }) * marker_reveal * bright;
        if lod.dot > 0.01 {
            let r = (1.12 + 0.24 * (count as f32).ln_1p()) * if is_head { 1.25 } else { 1.0 };
            let dot_base = if is_head {
                base
            } else {
                mix_color(th().muted, th().text, 0.35)
            };
            mesh.circle_filled(screen, r, with_alpha(dot_base, alpha0 * lod.dot));
        }
        if lod.diamond > 0.01 {
            let r = 3.9 + 0.55 * (count as f32).ln_1p() + if is_head { 0.7 } else { 0.0 };
            mesh.diamond(
                screen,
                r + 2.0,
                with_alpha(th().background, 0.72 * lod.diamond * marker_reveal),
            );
            mesh.diamond(screen, r, with_alpha(color, alpha0 * lod.diamond));
        }
        let label_a = lod.label_alpha();
        if label_a > 0.01 {
            let r = 2.1 + 0.45 * (count as f32).ln_1p();
            mesh.diamond(
                screen,
                r + 1.4,
                with_alpha(th().background, 0.62 * label_a * marker_reveal),
            );
            mesh.diamond(screen, r, with_alpha(color, alpha0 * label_a));
            if label_active {
                cells.push(CommitCell { index: rep, agg });
            }
        }
        let _ = node;
    }
    CommitLayer {
        mesh: mesh.finish(),
        cells,
        lod,
        camera: *camera,
        viewport,
        marker_reveal,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_overlay(
    painter: &Painter,
    layout: &TreeLayout,
    scene: &Scene,
    layer: &CommitLayer,
    selected_id: Option<&str>,
    head_id: Option<&str>,
    hovered_id: Option<&str>,
    marker_reveal: f32,
    time: f32,
    reserved_rects: &mut Vec<Rect>,
) {
    if marker_reveal <= 0.001 {
        return;
    }
    let viewport = layer.viewport;
    let pulse = (time * 2.6).sin();
    if let Some(id) = selected_id
        && let Some(node) = layout.node(id)
    {
        let s = layer.camera.world_to_screen(node.position, viewport);
        if viewport.expand(40.0).contains(s) {
            painter.circle_stroke(
                s,
                9.2 + pulse * 0.6,
                Stroke::new(1.2, with_alpha(ink(), 0.92 * marker_reveal)),
            );
        }
    }
    if let Some(id) = hovered_id
        && selected_id != Some(id)
        && let Some(node) = layout.node(id)
    {
        let s = layer.camera.world_to_screen(node.position, viewport);
        if viewport.expand(40.0).contains(s) {
            painter.circle_stroke(
                s,
                8.2 + pulse * 0.45,
                Stroke::new(1.0, with_alpha(text(), 0.72 * marker_reveal)),
            );
        }
    }
    let Some(head) = layout.nodes.get(scene.dag.head) else {
        return;
    };
    let s = layer.camera.world_to_screen(head.position, viewport);
    if !viewport.expand(40.0).contains(s) {
        return;
    }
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
        with_alpha(accent_soft(), 0.96 * marker_reveal),
    );
    let g2 = painter.layout_no_wrap(
        label,
        FontId::monospace(8.2),
        with_alpha(text(), 0.88 * marker_reveal),
    );
    let w = g.size().x.max(g2.size().x) + 12.0;
    let h = g.size().y + g2.size().y + 3.0;
    let r = if head_id == Some(head.commit_id.as_str()) {
        5.2
    } else {
        4.4
    };
    let bx = (s.x + r + 10.0).min(viewport.right() - 12.0 - w);
    let by = s.y - h * 0.5 - 1.0 + (1.0 - marker_reveal) * 4.0;
    let bg = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(w, h));
    painter.rect_filled(bg, 3.0, with_alpha(th().surface, 0.78 * marker_reveal));
    let g1h = g.size().y;
    painter.galley(
        Pos2::new(bx + (w - g.size().x) * 0.5, by + 1.5),
        g,
        with_alpha(accent_soft(), 0.96 * marker_reveal),
    );
    painter.galley(
        Pos2::new(bx + (w - g2.size().x) * 0.5, by + 1.5 + g1h),
        g2,
        with_alpha(text(), 0.88 * marker_reveal),
    );
    reserved_rects.push(bg.expand2(Vec2::new(5.0, 4.0)));
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_labels(
    painter: &Painter,
    layout: &TreeLayout,
    layer: &CommitLayer,
    selected_id: Option<&str>,
    head_id: Option<&str>,
    hovered_id: Option<&str>,
    generation: u64,
    repo_path: &str,
    subjects: &mut SubjectStore,
    reserved_rects: &mut Vec<Rect>,
    label_hits: &mut Vec<(Rect, String)>,
) {
    if layer.cells.is_empty() || layer.lod.label_alpha() <= 0.01 || layer.marker_reveal <= 0.001 {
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
        let alpha = (base_alpha * layer.marker_reveal * (0.72 + 0.28 * density)).clamp(0.0, 1.0);
        let color = if selected {
            with_alpha(ink(), alpha)
        } else if head {
            with_alpha(accent_soft(), alpha)
        } else if hovered {
            with_alpha(text(), alpha)
        } else if subject_mode {
            with_alpha(mix_color(text(), th().secondary(), 0.35), alpha * 0.92)
        } else {
            with_alpha(mix_color(th().muted, text(), 0.55), alpha * 0.95)
        };
        let font_size = if subject_mode { 9.4 } else { 9.0 };
        let galley = painter.layout_no_wrap(label_text, FontId::monospace(font_size), color);
        let size = galley.size();
        if size.x > 224.0 {
            continue;
        }
        let pad = Vec2::new(4.0, 1.8);
        let box_size = size + pad * 2.0;
        let marker_r = 2.1 + 0.45 * (count as f32).ln_1p();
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
                if reserved_rects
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
        label_hits.push((bg, id.to_owned()));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_lod_progresses_dot_diamond_hash_subject() {
        let start = CommitLod::from_relative_zoom(1.0);
        assert_eq!(start.dot, 1.0);
        assert_eq!(start.diamond, 0.0);
        let four = CommitLod::from_relative_zoom(4.0);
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
    fn short_hash_and_first_line_are_safe() {
        assert_eq!(short_hash("abcdef0123456789"), "abcdef0");
        assert_eq!(short_hash("abc"), "abc");
        assert_eq!(first_line("hello\r\nsecond line"), "hello");
        assert_eq!(truncate_chars("abcdef", 4), "abc…");
        assert_eq!(truncate_chars("abc", 4), "abc");
    }
}
