mod commits;
mod foliage;
mod labels;
mod scene_fx;
mod wood;

use eframe::egui::{Color32, Painter, Pos2, Rect, Vec2};

use super::geom::GP;
use super::lod::Lod;
use crate::ui::canvas::CanvasCamera;
use crate::ui::tree_layout::TreeLayout;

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

fn accent() -> Color32 {
    th().accent
}

fn accent_soft() -> Color32 {
    th().accent_soft()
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

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn paint(
    painter: &Painter,
    layout: &TreeLayout,
    camera: &CanvasCamera,
    viewport: Rect,
    selected_id: Option<&str>,
    head_id: Option<&str>,
    hovered_id: Option<&str>,
    reveal: f32,
    time: f32,
    reduced: bool,
    debug_point_px: f32,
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
    let to_screen = |p: GP| -> Pos2 {
        camera.world_to_screen(
            crate::ui::tree_layout::TreePoint { x: p.x, y: p.y },
            viewport,
        )
    };

    scene_fx::paint_mist(painter, scene, &to_screen, reveal);
    let bg_time = if reduced { 0.0 } else { time };
    scene_fx::paint_stars(painter, viewport, scene, bg_time, reveal);
    scene_fx::paint_comets(painter, viewport, scene, time, reveal, reduced);
    scene_fx::paint_rising_sun(painter, scene, &to_screen, viewport, time, reveal, reduced);
    scene_fx::paint_lake(painter, scene, &to_screen, viewport, time, reveal, reduced);
    wood::paint_tree(
        painter, scene, &to_screen, viewport, camera, time, &lod, reduced, reveal,
    );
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
    let mut reserved_rects: Vec<Rect> = Vec::new();
    commits::paint_commits(
        painter,
        layout,
        scene,
        &to_screen,
        viewport,
        camera,
        selected_id,
        head_id,
        hovered_id,
        &lod,
        marker_reveal,
        time,
        &mut reserved_rects,
    );
    labels::paint_labels(
        painter,
        layout,
        scene,
        &to_screen,
        viewport,
        selected_id,
        lod.close_t,
        marker_reveal,
        &mut reserved_rects,
    );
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
