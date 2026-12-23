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

fn ribbon_point(t: f32, len: usize) -> f32 {
    if len <= 1 {
        0.0
    } else {
        (t / (len - 1) as f32).clamp(0.0, 1.0)
    }
}

fn add_ribbon_silhouette(
    mesh: &mut MeshBuilder,
    ribbon: &WoodRibbon,
    camera: &CanvasCamera,
    viewport: Rect,
    color: Color32,
    alpha: f32,
) {
    let pts = &ribbon.pts;
    if pts.len() < 2 {
        return;
    }
    let zoom = camera.zoom;
    let screen: Vec<Pos2> = pts
        .iter()
        .map(|&p| {
            camera.world_to_screen(
                crate::ui::tree_layout::TreePoint { x: p.x, y: p.y },
                viewport,
            )
        })
        .collect();
    let n = pts.len();
    let mut normals: Vec<Vec2> = Vec::with_capacity(n);
    for i in 0..n {
        let prev = if i > 0 {
            (screen[i] - screen[i - 1]).normalized()
        } else {
            (screen[1] - screen[0]).normalized()
        };
        let next = if i + 1 < n {
            (screen[i + 1] - screen[i]).normalized()
        } else {
            (screen[n - 1] - screen[n - 2]).normalized()
        };
        let tangent = if i == 0 {
            next
        } else if i + 1 == n {
            prev
        } else {
            (prev + next).normalized()
        };
        normals.push(Vec2::new(-tangent.y, tangent.x));
    }
    let half_width = |i: usize| -> f32 {
        let t = ribbon_point(i as f32, n);
        let world_w = ribbon.w1 + (ribbon.w0 - ribbon.w1) * (1.0 - t).max(0.0).powf(ribbon.taper);
        (world_w * zoom * 0.5).max(0.5)
    };
    let mut left: Vec<Pos2> = Vec::with_capacity(n);
    let mut right: Vec<Pos2> = Vec::with_capacity(n);
    for i in 0..n {
        let half = half_width(i);
        left.push(screen[i] + normals[i] * half);
        right.push(screen[i] - normals[i] * half);
    }
    let color = with_alpha(color, alpha);
    let view = viewport.expand(4.0);
    for i in 0..n - 1 {
        let min_x = left[i]
            .x
            .min(left[i + 1].x)
            .min(right[i].x)
            .min(right[i + 1].x);
        let max_x = left[i]
            .x
            .max(left[i + 1].x)
            .max(right[i].x)
            .max(right[i + 1].x);
        let min_y = left[i]
            .y
            .min(left[i + 1].y)
            .min(right[i].y)
            .min(right[i + 1].y);
        let max_y = left[i]
            .y
            .max(left[i + 1].y)
            .max(right[i].y)
            .max(right[i + 1].y);
        if max_x < view.left()
            || min_x > view.right()
            || max_y < view.top()
            || min_y > view.bottom()
        {
            continue;
        }
        let a = left[i];
        let b = left[i + 1];
        let c = right[i + 1];
        let d = right[i];
        mesh.add_quad(a, b, c, d, color);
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
    let crown_alpha = alpha * 0.6;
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
        let mut points = Vec::with_capacity(48);
        for i in 0..48 {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            points.push(Pos2::new(center.x + a.cos() * rx, center.y + a.sin() * ry));
        }
        mesh.convex_polygon(&points, with_alpha(crown_color, crown_alpha));
    }
    let color = crate::config::mix(theme.wood_dark, theme.wood_light, 0.40);
    for ribbon in scene.ribbons.iter().chain(scene.roots.iter()) {
        add_ribbon_silhouette(&mut mesh, ribbon, camera, viewport, color, alpha);
    }
    mesh.finish()
}
