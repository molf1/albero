use eframe::egui::{Color32, FontId, Id, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use super::super::geom::GP;
use super::super::layout::{Kind, Scene};
use super::super::lod::Lod;
use super::{
    accent, accent_soft, age_color, anim_secs, ink, mix_color, pulse01, smooth01, text, th,
    with_alpha,
};
use crate::ui::canvas::CanvasCamera;
use crate::ui::tree_layout::TreeLayout;

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_commits<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    layout: &TreeLayout,
    scene: &Scene,
    to_screen: &F,
    viewport: Rect,
    camera: &CanvasCamera,
    selected_id: Option<&str>,
    head_id: Option<&str>,
    hovered_id: Option<&str>,
    lod: &Lod,
    marker_reveal: f32,
    time: f32,
    reserved_rects: &mut Vec<Rect>,
) {
    // Commit markers.
    let far = lod.marker_t < 0.04;
    let close = lod.close_t;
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
        };
        let r = base_r * zoom_scale * sel_scale * scale * (0.55 + 0.45 * marker_reveal);
        let halo = (2.4 + 0.7 * lod.marker_t + 0.8 * close + if head { 1.5 } else { 0.0 })
            * (0.95 + 0.05 * sel_scale)
            * (1.0 + 0.18 * close)
            * scale
            * (0.6 + 0.4 * marker_reveal);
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
        let base_col = if selected {
            ink()
        } else if is_merge {
            mix_color(aged, th().text, 0.30)
        } else {
            aged
        };
        let marker_a = if selected || hovered {
            1.0
        } else {
            (0.76 + 0.22 * (1.0 - age) + 0.04 * lod.marker_t).clamp(0.0, 1.0)
        };
        let marker_a = marker_a * marker_reveal;
        let col = with_alpha(base_col, marker_a);
        let glow = fresh.max(select_t * 0.5);
        if glow > 0.02 {
            let gl = (0.55 + 0.45 * pulse01(time, idx as f32 * 0.37 + 1.3)) * glow * marker_reveal;
            painter.circle_filled(s, r + halo + 10.0, with_alpha(accent(), 0.035 * gl));
            painter.circle_filled(s, r + halo + 4.0, with_alpha(accent(), 0.075 * gl));
        }
        painter.circle_filled(
            s,
            r + halo,
            with_alpha(th().marker_bg(), 0.90 * marker_reveal),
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
            outline_diamond(d + 2.5, 1.05, with_alpha(base_col, 0.55 * marker_a));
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
                let d0 = r + 2.0 * scale;
                let d1 = d0 + (1.5 + 0.7 * lod.marker_t) * scale;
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
        let pulse = (time * 2.6 + idx as f32 * 0.7).sin();
        if selected {
            painter.circle_stroke(
                s,
                r + 5.2 + pulse * 0.6,
                Stroke::new(
                    1.2,
                    with_alpha(ink(), (0.84 + 0.12 * pulse) * select_t * marker_reveal),
                ),
            );
        }
        if hovered && !selected {
            painter.circle_stroke(
                s,
                r + 4.4 + pulse * 0.45,
                Stroke::new(1.0, with_alpha(text(), 0.70 * hover_t * marker_reveal)),
            );
        }
        if head {
            painter.circle_stroke(
                s,
                r + 5.0 + pulse * 0.55 * (0.4 + 0.6 * close),
                Stroke::new(
                    1.1,
                    with_alpha(
                        accent_soft(),
                        (0.58 + 0.16 * close + 0.10 * pulse) * marker_reveal,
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
                with_alpha(accent_soft(), 0.96 * marker_reveal),
            );
            let g2 = painter.layout_no_wrap(
                label,
                FontId::monospace(8.2),
                with_alpha(text(), 0.88 * marker_reveal),
            );
            let w = g.size().x.max(g2.size().x) + 12.0;
            let h = g.size().y + g2.size().y + 3.0;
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
                with_alpha(th().surface, 0.86 * close * marker_reveal),
            );
            painter.galley(
                Pos2::new(bx + 5.0, by + 2.0),
                g,
                with_alpha(ink(), 0.92 * close * marker_reveal),
            );
            reserved_rects.push(bg.expand2(Vec2::new(4.0, 3.0)));
        }
    }
}
