// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use std::sync::Arc;

use eframe::egui::{Color32, Context, Mesh, Pos2, Rect, Vec2};

use super::super::geom::GP;
use super::super::glyph::{
    CELL_H, CELL_W, Glyph, GlyphGrid, GlyphRole, branch_tint, draw_glyph_role_to,
    draw_leaf_shape_to,
};
use super::super::layout::{Scene, WoodRibbon};
use super::super::lod::Lod;
use super::mesh::{MeshBuilder, ShapeCollector};
use crate::ui::canvas::CanvasCamera;

fn with_alpha(c: Color32, a: f32) -> Color32 {
    let a = (a.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_legacy_tree_mesh(
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: Rect,
    lod: &Lod,
    reveal: f32,
    time: f32,
    reduced: bool,
    alpha: f32,
    grid: &mut GlyphGrid,
    ctx: &Context,
    ppp: f32,
) -> Arc<Mesh> {
    let mut shapes = ShapeCollector::new(alpha);
    if alpha <= 0.001 || reveal <= 0.001 {
        return shapes.tessellate(ctx, viewport, ppp);
    }
    let cam_c = GP::new(camera.center.x, camera.center.y);
    grid.build(scene, cam_c, camera.zoom, viewport, time, lod);
    grid.draw_to(&mut shapes, lod, time, reduced, reveal);

    for leaf in &scene.leaves {
        let base = camera.world_to_screen(
            crate::ui::tree_layout::TreePoint {
                x: leaf.base.x,
                y: leaf.base.y,
            },
            viewport,
        );
        let tip = camera.world_to_screen(
            crate::ui::tree_layout::TreePoint {
                x: leaf.tip.x,
                y: leaf.tip.y,
            },
            viewport,
        );
        if !viewport.expand(80.0).contains(base) && !viewport.expand(80.0).contains(tip) {
            continue;
        }
        draw_leaf_shape_to(
            &mut shapes,
            base,
            tip,
            leaf.width * camera.zoom,
            0.66,
            0.94 * reveal,
            branch_tint(leaf.branch),
        );
    }

    let close = lod.close_t;
    let merges = &scene.merge_edges;
    let stride = if merges.len() > 40 && lod.zoom_rel < 1.3 {
        (merges.len() / 32).max(1)
    } else {
        1
    };
    for (mi, &(tip, target)) in merges.iter().enumerate() {
        if stride > 1 && mi % stride != 0 {
            continue;
        }
        let a = camera.world_to_screen(
            crate::ui::tree_layout::TreePoint {
                x: scene.commit_pos[tip].x,
                y: scene.commit_pos[tip].y,
            },
            viewport,
        );
        let b = camera.world_to_screen(
            crate::ui::tree_layout::TreePoint {
                x: scene.commit_pos[target].x,
                y: scene.commit_pos[target].y,
            },
            viewport,
        );
        if !viewport.expand(120.0).contains(a) && !viewport.expand(120.0).contains(b) {
            continue;
        }
        let d = b - a;
        let len = d.length();
        if len < 10.0 {
            continue;
        }
        let mut n = Vec2::new(-d.y, d.x) / len;
        if n.y > 0.0 {
            n = -n;
        }
        let bow = n * (len * 0.20).min(64.0);
        let c1 = a + d * 0.34 + bow;
        let c2 = a + d * 0.68 + bow * 0.82;
        let tone = 0.66 + 0.10 * close;
        let alpha = (0.40 + 0.30 * close) * reveal;
        let steps = ((len * 1.05) / (CELL_W * 1.65)).clamp(6.0, 30.0) as usize;
        let mut prev = a;
        for i in 1..steps {
            let t = i as f32 / steps as f32;
            let u = 1.0 - t;
            let p = Pos2::new(
                u * u * u * a.x + 3.0 * u * u * t * c1.x + 3.0 * u * t * t * c2.x + t * t * t * b.x,
                u * u * u * a.y + 3.0 * u * u * t * c1.y + 3.0 * u * t * t * c2.y + t * t * t * b.y,
            );
            if p.distance(a) < 10.0 || p.distance(b) < 10.0 {
                prev = p;
                continue;
            }
            let tan = (p - prev).normalized();
            prev = p;
            let glyph = if i % 5 == 0 { Glyph::Dot } else { Glyph::Dash };
            draw_glyph_role_to(
                &mut shapes,
                GlyphRole::Wood,
                glyph,
                p,
                CELL_W * 1.15,
                CELL_H * 0.86,
                tan.y.atan2(tan.x),
                tone,
                alpha,
                1.0,
                [0, 0, 0],
            );
        }
    }
    shapes.tessellate(ctx, viewport, ppp)
}

fn ribbon_silhouette_style(
    theme: &crate::config::Theme,
    color: Color32,
    alpha: f32,
) -> (Color32, f32, f32) {
    if theme.is_monochrome() {
        (theme.muted, (alpha * 6.0).min(0.62), 1.2)
    } else {
        (color, alpha, 1.1)
    }
}

fn add_ribbon_silhouette(
    mesh: &mut MeshBuilder,
    ribbon: &WoodRibbon,
    camera: &CanvasCamera,
    viewport: Rect,
    color: Color32,
    alpha: f32,
    width: f32,
) {
    let pts = &ribbon.pts;
    if pts.len() < 2 {
        return;
    }
    let screen: Vec<Pos2> = pts
        .iter()
        .map(|&p| {
            camera.world_to_screen(
                crate::ui::tree_layout::TreePoint { x: p.x, y: p.y },
                viewport,
            )
        })
        .collect();
    let view = viewport.expand(4.0);
    let color = with_alpha(color, alpha);
    for pair in screen.windows(2) {
        let [a, b] = [pair[0], pair[1]];
        let min_x = a.x.min(b.x);
        let max_x = a.x.max(b.x);
        let min_y = a.y.min(b.y);
        let max_y = a.y.max(b.y);
        if max_x < view.left()
            || min_x > view.right()
            || max_y < view.top()
            || min_y > view.bottom()
        {
            continue;
        }
        mesh.line_segment([a, b], eframe::egui::Stroke::new(width, color));
    }
}

pub(super) fn build_silhouette_mesh(
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: Rect,
    alpha: f32,
) -> Arc<Mesh> {
    let mut mesh = MeshBuilder::new();
    if alpha <= 0.001 {
        return mesh.finish();
    }
    let theme = crate::config::theme();
    let crown_color = crate::config::mix(theme.leaf_dark, theme.leaf_light, 0.45);
    let crown_alpha = alpha * 0.55;
    let view = viewport.expand(4.0);
    for pad in &scene.pads {
        let center = camera.world_to_screen(
            crate::ui::tree_layout::TreePoint {
                x: pad.center.x,
                y: pad.center.y,
            },
            viewport,
        );
        let rx = pad.rx * camera.zoom;
        let ry = pad.ry * camera.zoom;
        if rx <= 0.0 || ry <= 0.0 {
            continue;
        }
        let bounds = Rect::from_center_size(center, Vec2::new(rx * 2.0, ry * 2.0));
        if !view.intersects(bounds) {
            continue;
        }
        let color = with_alpha(crown_color, crown_alpha);
        let mut prev = Pos2::new(center.x + rx, center.y);
        for i in 1..=48 {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            let next = Pos2::new(center.x + a.cos() * rx, center.y + a.sin() * ry);
            mesh.line_segment([prev, next], eframe::egui::Stroke::new(0.9, color));
            prev = next;
        }
    }
    let color = crate::config::mix(theme.wood_dark, theme.wood_light, 0.40);
    let (ribbon_color, ribbon_alpha, ribbon_width) = ribbon_silhouette_style(theme, color, alpha);
    for ribbon in scene.ribbons.iter().chain(scene.roots.iter()) {
        add_ribbon_silhouette(
            &mut mesh,
            ribbon,
            camera,
            viewport,
            ribbon_color,
            ribbon_alpha,
            ribbon_width,
        );
    }
    mesh.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monochrome_skeleton_ribbons_use_visible_muted_grey() {
        let mono = crate::config::theme_by_name("default").expect("default theme");
        let base = crate::config::rgb(140, 140, 140);
        let (color, alpha, width) = ribbon_silhouette_style(&mono, base, 0.10);
        assert_eq!(color, mono.muted);
        assert_eq!(color.r(), color.g());
        assert_eq!(color.g(), color.b());
        assert!(alpha > 0.10 && alpha <= 0.62);
        assert!(width >= 1.2);
        let classic = crate::config::theme_by_name("classic").expect("classic theme");
        let (color, alpha, width) = ribbon_silhouette_style(&classic, base, 0.10);
        assert_eq!(color, base);
        assert_eq!(alpha, 0.10);
        assert_eq!(width, 1.1);
    }
}
