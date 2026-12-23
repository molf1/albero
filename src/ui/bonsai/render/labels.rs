use eframe::egui::{FontId, Painter, Pos2, Rect, Stroke, Vec2};

use super::super::geom::GP;
use super::{accent_soft, ink, mix_color, muted, text, th, tint_color, with_alpha};
use crate::ui::tree_layout::{LABEL_DEFAULT, LABEL_TAG, TreeLayout};

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_labels<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    layout: &TreeLayout,
    to_screen: &F,
    viewport: Rect,
    selected_id: Option<&str>,
    hovered_id: Option<&str>,
    hovered_branch: Option<u32>,
    close: f32,
    marker_reveal: f32,
    reserved_rects: &mut Vec<Rect>,
    label_hits: &mut Vec<(Rect, String)>,
) {
    if marker_reveal <= 0.001 {
        return;
    }
    for lbl in &layout.labels {
        let is_default = lbl.priority == LABEL_DEFAULT;
        let is_tag = lbl.priority == LABEL_TAG;
        let anchor = to_screen(GP::new(lbl.position.x, lbl.position.y));
        if !viewport.expand(90.0).contains(anchor) {
            continue;
        }
        let branch_focus = match hovered_branch {
            None => 1.0,
            Some(target) if target == lbl.branch_index => 1.0,
            Some(_) => 0.22,
        };
        let hot = selected_id == Some(lbl.commit_id.as_str())
            || hovered_id == Some(lbl.commit_id.as_str())
            || hovered_branch == Some(lbl.branch_index);
        let font_size = if is_default {
            9.8 + 1.0 * close
        } else if is_tag {
            8.2 + 0.6 * close
        } else {
            8.5 + 0.8 * close
        };
        let base = if hot {
            ink()
        } else if is_default {
            mix_color(text(), accent_soft(), 0.18 + 0.16 * close)
        } else if is_tag {
            mix_color(muted(), accent_soft(), 0.25 + 0.15 * close)
        } else {
            mix_color(muted(), text(), 0.48 + 0.32 * close)
        };
        let colored = tint_color(base, lbl.branch_index);
        let col = with_alpha(
            colored,
            (if is_default { 0.98 } else { 0.90 }) * marker_reveal * branch_focus,
        );
        let galley = painter.layout_no_wrap(lbl.name.clone(), FontId::monospace(font_size), col);
        let size = galley.size();
        let pad = if is_default {
            Vec2::new(6.5, 3.0)
        } else {
            Vec2::new(5.5, 2.4)
        };
        let box_size = size + pad * 2.0;
        let preferred_side = if lbl.side >= 0.0 { 1.0 } else { -1.0 };
        let sides = [preferred_side, -preferred_side];
        let mut chosen: Option<Rect> = None;
        'search: for gap in [16.0f32, 24.0, 34.0] {
            for &side in &sides {
                for dy in [
                    0.0f32, -15.0, 15.0, -30.0, 30.0, -45.0, 45.0, -62.0, 62.0, -80.0, 80.0,
                ] {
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
                    if bg.expand(2.0).contains(anchor) {
                        continue;
                    }
                    let overlap: f32 = reserved_rects
                        .iter()
                        .map(|r| rect_overlap(r.expand(2.5), bg))
                        .sum();
                    if overlap <= 0.01 {
                        chosen = Some(bg);
                        break 'search;
                    }
                }
            }
        }
        let Some(bg) = chosen else {
            continue;
        };
        let lp = bg.min + pad;
        let end = Pos2::new(
            anchor.x.clamp(bg.left() + 1.0, bg.right() - 1.0),
            anchor.y.clamp(bg.top() + 1.0, bg.bottom() - 1.0),
        );
        let leader_base = if is_default {
            mix_color(accent_soft(), colored, 0.35)
        } else {
            mix_color(muted(), colored, 0.55)
        };
        let leader = with_alpha(leader_base, 0.72 * marker_reveal * branch_focus);
        painter.line_segment(
            [anchor, end],
            Stroke::new(if is_default { 1.0 } else { 0.85 }, leader),
        );
        painter.circle_filled(anchor, if is_default { 1.8 } else { 1.4 }, leader);
        painter.rect_filled(
            bg,
            3.0,
            with_alpha(
                th().surface,
                (if is_default { 0.78 } else { 0.72 }) * marker_reveal * branch_focus,
            ),
        );
        if hot {
            painter.rect_stroke(
                bg,
                3.0,
                Stroke::new(1.0, with_alpha(colored, 0.52 * marker_reveal)),
                eframe::egui::StrokeKind::Inside,
            );
        }
        painter.galley(lp, galley, col);
        reserved_rects.push(bg.expand2(Vec2::new(2.0, 1.5)));
        let hit_w = bg.width().max(16.0) + 2.0;
        let hit_h = bg.height().max(16.0) + 2.0;
        label_hits.push((
            Rect::from_center_size(bg.center(), Vec2::new(hit_w, hit_h)),
            lbl.commit_id.clone(),
        ));
    }
}

fn rect_overlap(a: Rect, b: Rect) -> f32 {
    let w = (a.right().min(b.right()) - a.left().max(b.left())).max(0.0);
    let h = (a.bottom().min(b.bottom()) - a.top().max(b.top())).max(0.0);
    w * h
}
