use std::sync::Arc;

use eframe::egui::{Mesh, Pos2, Rect, Vec2};

use super::super::geom::GP;
use super::super::glyph::{
    CELL_H, CELL_W, Glyph, GlyphGrid, GlyphRole, branch_tint, draw_glyph_role_to,
    draw_leaf_shape_to,
};
use super::super::layout::Scene;
use super::super::lod::Lod;
use super::mesh::MeshBuilder;
use crate::ui::canvas::CanvasCamera;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_tree_mesh(
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: Rect,
    lod: &Lod,
    reveal: f32,
    static_alpha: f32,
    grid: &mut GlyphGrid,
) -> Arc<Mesh> {
    let mut mesh = MeshBuilder::new();
    if static_alpha <= 0.001 || reveal <= 0.001 {
        return mesh.finish();
    }
    mesh.set_opacity(static_alpha);
    let cam_c = GP::new(camera.center.x, camera.center.y);
    grid.build(scene, cam_c, camera.zoom, viewport, 0.0, lod);
    grid.draw_to(&mut mesh, lod, 0.0, true, reveal);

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
            &mut mesh,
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
                &mut mesh,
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
    mesh.finish()
}
