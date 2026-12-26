// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use albero_core::geom::GP;
use albero_core::layout::{Scene, WoodRibbon};
use albero_core::tree_layout::TreePoint;
use ratatui::buffer::Buffer;

use super::super::camera::CanvasCamera;
use super::grid::{GlyphRole, branch_tint, tone_color};
use super::lod::Lod;
use super::{blend_background, line_char, put_colored, screen_to_cell};
use crate::config;
use crate::geom2d::{Pos2, Vec2};
use crate::tui::color_depth::ColorDepth;

fn plot_segment(
    buf: &mut Buffer,
    viewport: crate::geom2d::Rect,
    a: Pos2,
    b: Pos2,
    glyph: Option<char>,
    color: crate::color::Color32,
    depth: ColorDepth,
) {
    let len = a.distance(b);
    if len <= 0.01 {
        return;
    }
    let steps = ((len / 3.0).ceil() as usize).clamp(1, 512);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let p = a.lerp(b, t);
        let (x, y) = screen_to_cell(buf, viewport, p);
        let ch = glyph.unwrap_or_else(|| line_char(b.x - a.x, b.y - a.y));
        put_colored(buf, x, y, ch, color, depth);
    }
}

fn to_screen(camera: &CanvasCamera, viewport: crate::geom2d::Rect, p: GP) -> Pos2 {
    camera.world_to_screen(TreePoint { x: p.x, y: p.y }, viewport)
}

pub(super) fn paint_silhouette(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    alpha: f32,
    depth: ColorDepth,
) {
    if alpha <= 0.001 {
        return;
    }
    let theme = config::theme();
    let crown = config::mix(theme.leaf_dark, theme.leaf_light, 0.45);
    let crown_color = blend_background(crown, alpha * 0.55);
    for pad in &scene.pads {
        let center = camera.world_to_screen(
            TreePoint {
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
        if center.x + rx < viewport.left()
            || center.x - rx > viewport.right()
            || center.y + ry < viewport.top()
            || center.y - ry > viewport.bottom()
        {
            continue;
        }
        let mut prev = Pos2::new(center.x + rx, center.y);
        for i in 1..=48 {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            let next = Pos2::new(center.x + a.cos() * rx, center.y + a.sin() * ry);
            plot_segment(buf, viewport, prev, next, Some('.'), crown_color, depth);
            prev = next;
        }
    }
    let base = config::mix(theme.wood_dark, theme.wood_light, 0.40);
    let (color, alpha) = if theme.is_monochrome() {
        (theme.muted, (alpha * 6.0).min(0.62))
    } else {
        (base, alpha)
    };
    let color = blend_background(color, alpha);
    for ribbon in scene.ribbons.iter().chain(scene.roots.iter()) {
        add_ribbon_silhouette(buf, camera, viewport, ribbon, color, depth);
    }
}

fn add_ribbon_silhouette(
    buf: &mut Buffer,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    ribbon: &WoodRibbon,
    color: crate::color::Color32,
    depth: ColorDepth,
) {
    if ribbon.pts.len() < 2 {
        return;
    }
    for pair in ribbon.pts.windows(2) {
        let a = to_screen(camera, viewport, pair[0]);
        let b = to_screen(camera, viewport, pair[1]);
        if a.x.max(b.x) < viewport.left()
            || a.x.min(b.x) > viewport.right()
            || a.y.max(b.y) < viewport.top()
            || a.y.min(b.y) > viewport.bottom()
        {
            continue;
        }
        plot_segment(buf, viewport, a, b, Some('.'), color, depth);
    }
}

pub(super) fn paint_leaves_and_merges(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    lod: &Lod,
    alpha: f32,
    depth: ColorDepth,
) {
    if alpha <= 0.001 {
        return;
    }
    let reveal = 1.0f32;
    for leaf in &scene.leaves {
        let base = to_screen(camera, viewport, leaf.base);
        let tip = to_screen(camera, viewport, leaf.tip);
        if !viewport.expanded(80.0).contains(base) && !viewport.expanded(80.0).contains(tip) {
            continue;
        }
        draw_leaf(
            buf,
            viewport,
            base,
            tip,
            leaf.width * camera.zoom,
            0.66,
            0.94 * reveal * alpha,
            branch_tint(leaf.branch),
            depth,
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
        let a = to_screen(camera, viewport, scene.commit_pos[tip]);
        let b = to_screen(camera, viewport, scene.commit_pos[target]);
        if !viewport.expanded(120.0).contains(a) && !viewport.expanded(120.0).contains(b) {
            continue;
        }
        let d = b - a;
        let len = d.length();
        if len < 10.0 {
            continue;
        }
        let mut n = Vec2::new(-d.y, d.x) * (1.0 / len);
        if n.y > 0.0 {
            n *= -1.0;
        }
        let bow = n * (len * 0.20).min(64.0);
        let c1 = Pos2::new(a.x + d.x * 0.34 + bow.x, a.y + d.y * 0.34 + bow.y);
        let c2 = Pos2::new(
            a.x + d.x * 0.68 + bow.x * 0.82,
            a.y + d.y * 0.68 + bow.y * 0.82,
        );
        let tone = 0.66 + 0.10 * close;
        let merge_alpha = (0.40 + 0.30 * close) * reveal * alpha;
        let color = tone_color(GlyphRole::Wood, tone, merge_alpha, [0, 0, 0]);
        let steps = ((len * 1.05) / (super::CELL_W * 1.65)).clamp(6.0, 30.0) as usize;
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
            let tan = p - prev;
            prev = p;
            let ch = if i % 5 == 0 {
                '.'
            } else {
                line_char(tan.x, tan.y)
            };
            let (x, y) = screen_to_cell(buf, viewport, p);
            put_colored(buf, x, y, ch, color, depth);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_leaf(
    buf: &mut Buffer,
    viewport: crate::geom2d::Rect,
    base: Pos2,
    tip: Pos2,
    width: f32,
    tone: f32,
    alpha: f32,
    tint: [i16; 3],
    depth: ColorDepth,
) {
    if alpha <= 0.006 || width <= 0.4 {
        return;
    }
    let axis = tip - base;
    let len = axis.length();
    if len < 6.0 {
        return;
    }
    let dir = axis * (1.0 / len);
    let normal = Vec2::new(-dir.y, dir.x);
    let petiole = len * 0.27;
    let blade_base = Pos2::new(base.x + dir.x * petiole, base.y + dir.y * petiole);
    let blade_len = len - petiole;
    let outline = tone_color(GlyphRole::Leaf, tone, alpha, tint);
    let vein = tone_color(GlyphRole::Leaf, (tone - 0.16).max(0.0), alpha * 0.85, tint);
    plot_segment(buf, viewport, base, blade_base, None, outline, depth);
    const STEPS: usize = 16;
    let mut top = [Pos2::ZERO; STEPS + 1];
    let mut bottom = [Pos2::ZERO; STEPS + 1];
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let profile = (std::f32::consts::PI * t.powf(0.85))
            .sin()
            .max(0.0)
            .powf(0.85);
        let center = Pos2::new(
            blade_base.x + dir.x * (blade_len * t),
            blade_base.y + dir.y * (blade_len * t),
        );
        let half = width * profile;
        top[i] = Pos2::new(center.x + normal.x * half, center.y + normal.y * half);
        bottom[i] = Pos2::new(center.x - normal.x * half, center.y - normal.y * half);
    }
    for i in 0..STEPS {
        plot_segment(buf, viewport, top[i], top[i + 1], None, outline, depth);
        plot_segment(
            buf,
            viewport,
            bottom[i],
            bottom[i + 1],
            None,
            outline,
            depth,
        );
    }
    plot_segment(buf, viewport, blade_base, tip, None, vein, depth);
    for i in 1..=3 {
        let t = i as f32 / 4.0;
        let dist = blade_len * (t * 0.72 + 0.10);
        let at = Pos2::new(blade_base.x + dir.x * dist, blade_base.y + dir.y * dist);
        let reach = width * (0.52 - 0.12 * i as f32);
        let p = Pos2::new(at.x + normal.x * reach, at.y + normal.y * reach);
        let q = Pos2::new(at.x - normal.x * reach, at.y - normal.y * reach);
        plot_segment(buf, viewport, at, p, None, vein, depth);
        plot_segment(buf, viewport, at, q, None, vein, depth);
    }
}
