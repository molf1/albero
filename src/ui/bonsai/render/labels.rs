use eframe::egui::{FontId, Painter, Pos2, Rect, Stroke, Vec2};

use super::super::geom::GP;
use super::super::layout::Scene;
use super::{accent_soft, ink, mix_color, muted, text, th, with_alpha};
use crate::ui::tree_layout::TreeLayout;

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_labels<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    layout: &TreeLayout,
    scene: &Scene,
    to_screen: &F,
    viewport: Rect,
    selected_id: Option<&str>,
    close: f32,
    marker_reveal: f32,
    reserved_rects: &mut Vec<Rect>,
) {
    // Branch labels: collision-aware, with a short leader back to the tip.
    if marker_reveal > 0.001 {
        let mut order: Vec<usize> = (0..scene.branch_labels.len()).collect();
        order.sort_by_key(|&i| (i != 0, i));
        for lbl_idx in order {
            let lbl = &scene.branch_labels[lbl_idx];
            let is_main = lbl_idx == 0;
            let Some(pos) = scene.commit_pos.get(lbl.commit).copied() else {
                continue;
            };
            let hot = selected_id == Some(layout.nodes[lbl.commit].commit_id.as_str());
            let anchor = to_screen(pos);
            if !viewport.expand(90.0).contains(anchor) {
                continue;
            }
            let font_size = if is_main {
                9.8 + 1.0 * close
            } else {
                8.5 + 0.8 * close
            };
            let col = with_alpha(
                if hot {
                    ink()
                } else if is_main {
                    mix_color(text(), accent_soft(), 0.18 + 0.16 * close)
                } else {
                    mix_color(muted(), text(), 0.42 + 0.34 * close)
                },
                (if is_main { 0.98 } else { 0.86 }) * marker_reveal,
            );
            let galley =
                painter.layout_no_wrap(lbl.name.clone(), FontId::monospace(font_size), col);
            let size = galley.size();
            let pad = if is_main {
                Vec2::new(6.5, 3.0)
            } else {
                Vec2::new(5.5, 2.4)
            };
            let box_size = size + pad * 2.0;
            let preferred_side = if lbl.side >= 0.0 { 1.0 } else { -1.0 };
            let sides = [preferred_side, -preferred_side];
            let mut chosen: Option<Rect> = None;
            let mut best_overlap = f32::INFINITY;
            let mut best_rect: Option<Rect> = None;
            'search: for gap in [16.0f32, 24.0, 34.0] {
                for &side in &sides {
                    for dy in [0.0f32, -15.0, 15.0, -30.0, 30.0, -45.0, 45.0, -62.0, 62.0] {
                        let raw_x = if side > 0.0 {
                            anchor.x + gap
                        } else {
                            anchor.x - gap - box_size.x
                        };
                        let x = raw_x.clamp(
                            viewport.left() + 8.0,
                            (viewport.right() - 8.0 - box_size.x).max(viewport.left() + 8.0),
                        );
                        let label_dy = (1.0 - marker_reveal) * 4.0;
                        let y = (anchor.y - box_size.y * 0.5 + dy + label_dy).clamp(
                            viewport.top() + 34.0,
                            (viewport.bottom() - 34.0 - box_size.y).max(viewport.top() + 34.0),
                        );
                        let bg = Rect::from_min_size(Pos2::new(x, y), box_size);
                        let hit_area: f32 = reserved_rects
                            .iter()
                            .map(|r| rect_overlap(r.expand(2.5), bg))
                            .sum();
                        if hit_area <= 0.01 {
                            chosen = Some(bg);
                            break 'search;
                        }
                        if hit_area < best_overlap {
                            best_overlap = hit_area;
                            best_rect = Some(bg);
                        }
                    }
                }
            }
            let bg = chosen.or_else(|| {
                (best_overlap < box_size.x * box_size.y * 0.22)
                    .then_some(best_rect)
                    .flatten()
            });
            let Some(bg) = bg else {
                continue;
            };
            let lp = bg.min + pad;
            let end = Pos2::new(
                anchor.x.clamp(bg.left() + 1.0, bg.right() - 1.0),
                anchor.y.clamp(bg.top() + 1.0, bg.bottom() - 1.0),
            );
            let leader = if is_main {
                with_alpha(accent_soft(), 0.56 * marker_reveal)
            } else {
                with_alpha(th().secondary(), 0.42 * marker_reveal)
            };
            if anchor.distance(end) > 2.0 {
                painter.line_segment(
                    [anchor, end],
                    Stroke::new(if is_main { 0.95 } else { 0.75 }, leader),
                );
            }
            painter.circle_filled(anchor, if is_main { 1.7 } else { 1.3 }, leader);
            painter.rect_filled(
                bg,
                3.0,
                with_alpha(
                    th().surface,
                    (if is_main { 0.80 } else { 0.64 }) * marker_reveal,
                ),
            );
            painter.galley(lp, galley, col);
            reserved_rects.push(bg);
        }
    }
}

fn rect_overlap(a: Rect, b: Rect) -> f32 {
    let w = (a.right().min(b.right()) - a.left().max(b.left())).max(0.0);
    let h = (a.bottom().min(b.bottom()) - a.top().max(b.top())).max(0.0);
    w * h
}
