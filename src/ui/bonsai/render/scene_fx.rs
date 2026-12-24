// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use eframe::egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use super::super::geom::{GP, hash_u};
use super::super::glyph::{Glyph, GlyphRole, branch_tint, draw_glyph_role};
use super::super::layout::Scene;
use super::{mix_color, smooth01, th, with_alpha};

pub(super) fn paint_mist<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    scene: &Scene,
    to_screen: &F,
    reveal: f32,
) {
    let (min_x, _, max_x, _) = scene.bounds;
    let bw = (max_x - min_x).max(1.0);
    let horizon = &scene.ground;
    let horizon_margin = bw * 0.035;
    let hx0 = min_x - horizon_margin;
    let hx1 = max_x + horizon_margin;
    let hspan = (hx1 - hx0).max(1.0);
    let hy = horizon.base.y;
    let soft_line = |y: f32, width: f32, base_alpha: f32, color: Color32| {
        let strips = 56;
        for i in 0..strips {
            let t0 = i as f32 / strips as f32;
            let t1 = (i + 1) as f32 / strips as f32;
            let u = (t0 + t1) * 0.5;
            let edge = (u.min(1.0 - u) / 0.16).clamp(0.0, 1.0);
            let profile = edge * edge * (3.0 - 2.0 * edge);
            let a = base_alpha * profile * reveal;
            if a <= 0.002 {
                continue;
            }
            let a_pt = to_screen(GP::new(hx0 + hspan * t0, y));
            let b_pt = to_screen(GP::new(hx0 + hspan * t1, y));
            painter.line_segment([a_pt, b_pt], Stroke::new(width, with_alpha(color, a)));
        }
    };
    // Soft mist band above and a faint reflection band below the ground line.
    for k in 0..4 {
        let off = (k as f32 + 1.0) * 3.0;
        let fade = 1.0 - k as f32 / 4.0;
        soft_line(hy - off, 1.4, 0.028 * fade, th().ground);
        soft_line(hy + off * 1.25, 1.6, 0.020 * fade, th().ground);
    }
    soft_line(hy, 7.0, 0.030, th().ground);
    soft_line(hy, 2.4, 0.060, th().ground);
    soft_line(hy, 1.0, 0.280, mix_color(th().ground, th().text, 0.35));
}

pub(super) fn paint_stars(
    painter: &Painter,
    viewport: Rect,
    scene: &Scene,
    time: f32,
    reveal: f32,
) {
    if !crate::config::config().scene.stars {
        return;
    }
    let theme = th();
    let seed = scene.seed ^ 0x57A2_5EED;
    let area = viewport.width() * viewport.height();
    let count = ((area / 13000.0) as usize).clamp(48, 170);
    let reveal = reveal.clamp(0.0, 1.0);
    for i in 0..count {
        let hx = hash_u(seed, i as u64 * 11 + 1);
        let hy = hash_u(seed, i as u64 * 11 + 2);
        let hs = hash_u(seed, i as u64 * 11 + 3);
        let hp = hash_u(seed, i as u64 * 11 + 4);
        let hb = hash_u(seed, i as u64 * 11 + 5);
        let hk = hash_u(seed, i as u64 * 11 + 6);
        let drift = (hx + time * 0.0018 * (0.35 + hs)) % 1.0;
        let x = viewport.left() + drift * viewport.width();
        let y = viewport.top() + hy * viewport.height() * 0.94;
        let twinkle = 0.5 + 0.5 * (time * (0.5 + 1.5 * hs) + hp * std::f32::consts::TAU).sin();
        let twinkle = 0.35 + 0.65 * twinkle;
        let alpha = reveal * (0.26 + 0.62 * hb) * twinkle;
        let color = if hk > 0.90 {
            mix_color(theme.accent, theme.text, 0.35)
        } else if hk > 0.45 {
            mix_color(theme.text, theme.leaf_light, 0.55)
        } else {
            theme.text
        };
        let center = Pos2::new(x, y);
        if hs > 0.84 {
            let size = 2.8 + 5.2 * hb;
            let c = with_alpha(color, alpha);
            painter.line_segment(
                [Pos2::new(x - size, y), Pos2::new(x + size, y)],
                Stroke::new(0.9, c),
            );
            painter.line_segment(
                [Pos2::new(x, y - size), Pos2::new(x, y + size)],
                Stroke::new(0.9, c),
            );
            painter.circle_filled(center, 1.1 + 0.7 * hb, c);
            if hs > 0.95 {
                painter.circle_filled(center, 4.4, with_alpha(color, alpha * 0.12));
            }
        } else {
            let radius = 0.55 + 1.05 * hb;
            painter.circle_filled(center, radius, with_alpha(color, alpha));
            if hs < 0.14 {
                painter.circle_filled(center, radius * 3.1, with_alpha(color, alpha * 0.12));
            }
        }
    }
}

pub(super) fn paint_comets(
    painter: &Painter,
    viewport: Rect,
    scene: &Scene,
    time: f32,
    reveal: f32,
    reduced: bool,
) {
    if reduced || !crate::config::config().scene.comets {
        return;
    }
    let theme = th();
    let seed = scene.seed ^ 0xC0AE_7500;
    for stream in 0..2u64 {
        let cycle = 4.9 + stream as f32 * 2.7;
        let offset = hash_u(seed, 100 + stream * 7) * cycle;
        let shifted = time + offset;
        let idx = (shifted / cycle).floor().max(0.0) as u64;
        let local = shifted - idx as f32 * cycle;
        let ev = seed ^ idx.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (stream << 8);
        let h0 = hash_u(ev, 1);
        let h1 = hash_u(ev, 2);
        let h2 = hash_u(ev, 3);
        let h3 = hash_u(ev, 4);
        let h4 = hash_u(ev, 5);
        let h5 = hash_u(ev, 6);
        let delay = 0.35 + h0 * (cycle - 3.1).max(0.2);
        let duration = 1.65 + 0.65 * h1;
        if local < delay || local > delay + duration {
            continue;
        }
        let q = (local - delay) / duration;
        let fade = smooth01(0.0, 0.14, q) * (1.0 - smooth01(0.72, 1.0, q)) * reveal;
        let from_left = h2 > 0.5;
        let dir_x = if from_left { 1.0 } else { -1.0 };
        let start_x = if from_left {
            viewport.left() + viewport.width() * (0.06 + 0.24 * h3)
        } else {
            viewport.left() + viewport.width() * (0.94 - 0.24 * h3)
        };
        let start_y = viewport.top() + viewport.height() * (0.06 + 0.24 * h4);
        let travel_x = viewport.width() * (0.34 + 0.22 * h5);
        let drop_y = viewport.height() * (0.10 + 0.12 * h1);
        let head = Pos2::new(start_x + dir_x * travel_x * q, start_y + drop_y * q);
        let tail_len = viewport.width() * (0.085 + 0.075 * q);
        let tx = travel_x * dir_x;
        let ty = drop_y;
        let tl = (tx * tx + ty * ty).sqrt().max(1.0);
        let unit = Vec2::new(tx / tl, ty / tl);
        let color = mix_color(theme.accent_soft(), theme.text, 0.55);
        let segments = 12;
        for k in 0..segments {
            let a0 = k as f32 / segments as f32;
            let a1 = (k + 1) as f32 / segments as f32;
            let p0 = head - unit * (tail_len * a0);
            let p1 = head - unit * (tail_len * a1);
            let a = (1.0 - a0).powf(1.7) * 0.68 * fade;
            painter.line_segment(
                [p0, p1],
                Stroke::new(1.9 * (1.0 - a0 * 0.65), with_alpha(color, a)),
            );
        }
        let head_color = mix_color(theme.text, theme.accent_soft(), 0.25);
        painter.circle_filled(head, 1.9, with_alpha(head_color, 0.95 * fade));
        painter.circle_filled(head, 5.5, with_alpha(theme.accent_soft(), 0.12 * fade));
    }
}

pub(crate) fn rising_sun_radius(bounds: &crate::ui::tree_layout::TreeBounds) -> f32 {
    let bh = (bounds.max_y - bounds.min_y).max(1.0);
    (bh * 0.055).clamp(32.0, 120.0)
}

pub(crate) fn rising_sun_x(bounds: &crate::ui::tree_layout::TreeBounds) -> f32 {
    bounds.max_x + rising_sun_radius(bounds) * 1.2
}

pub(super) fn paint_rising_sun<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    scene: &Scene,
    to_screen: &F,
    viewport: Rect,
    time: f32,
    reveal: f32,
    reduced: bool,
) {
    if !crate::config::config().scene.rising_sun {
        return;
    }
    let theme = th();
    let (min_x, min_y, max_x, max_y) = scene.bounds;
    let cx = (min_x + max_x) * 0.5;
    let bh = (max_y - min_y).max(1.0);
    let ground_y = scene.ground.base.y;
    let rise_duration = 28.0;
    let q = if reduced {
        1.0
    } else {
        (time / rise_duration).clamp(0.0, 1.0)
    };
    let ease = 1.0 - (1.0 - q).powf(1.8);
    let radius_world = (bh * 0.055).clamp(32.0, 120.0);
    let sun_x = max_x + radius_world * 1.2;
    let start_y = ground_y - radius_world * 1.05;
    let final_y = min_y + radius_world;
    let center_world = GP::new(sun_x, start_y + (final_y - start_y) * ease);
    let center = to_screen(center_world);
    let edge = to_screen(GP::new(center_world.x + radius_world, center_world.y));
    let radius = (edge.x - center.x).abs().max(1.0);
    let horizon_y = to_screen(GP::new(cx, ground_y)).y;
    let clip = Rect::from_min_max(
        viewport.min,
        Pos2::new(
            viewport.max.x,
            horizon_y.min(viewport.max.y).max(viewport.min.y),
        ),
    );
    let alpha = reveal * 0.88;
    if alpha <= 0.002 {
        return;
    }
    let sun_color = if theme.is_monochrome() {
        mix_color(theme.text, theme.background, 0.10)
    } else {
        mix_color(theme.error, crate::config::rgb(194, 32, 38), 0.55)
    };
    let clipped = painter.with_clip_rect(clip.intersect(viewport));
    clipped.add(Shape::ellipse_filled(
        center,
        Vec2::splat(radius),
        with_alpha(sun_color, alpha),
    ));
    // A very soft warm halo once the sun has risen.
    if ease > 0.35 {
        let halo = alpha * (ease - 0.35) / 0.65 * 0.10;
        clipped.add(Shape::ellipse_filled(
            center,
            Vec2::splat(radius * 1.35),
            with_alpha(sun_color, halo),
        ));
    }
}

pub(super) fn paint_lake<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    scene: &Scene,
    to_screen: &F,
    viewport: Rect,
    time: f32,
    reveal: f32,
    reduced: bool,
) {
    if !crate::config::config().scene.lake {
        return;
    }
    let theme = th();
    let (min_x, min_y, max_x, max_y) = scene.bounds;
    let cx = (min_x + max_x) * 0.5;
    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let ground_y = scene.ground.base.y;
    // The tree stands on the left bank; the lake opens to the right.
    let center_world = GP::new(cx + bw * 0.25, ground_y + bh * 0.050);
    let rx_world = bw * 0.255;
    let ry_world = bh * 0.078;
    let center = to_screen(center_world);
    let right = to_screen(GP::new(center_world.x + rx_world, center_world.y));
    let bottom = to_screen(GP::new(center_world.x, center_world.y + ry_world));
    let rx = (right.x - center.x).abs().max(1.0);
    let ry = (bottom.y - center.y).abs().max(1.0);
    if !viewport.expand(rx.max(ry) * 1.2 + 30.0).contains(center) {
        return;
    }
    let reveal = reveal.clamp(0.0, 1.0);
    let water = mix_color(theme.background, theme.leaf_dark, 0.48);
    let water_light = mix_color(water, theme.leaf_light, 0.16);
    let shore = mix_color(theme.ground, theme.leaf_light, 0.42);
    let glint = mix_color(theme.leaf_light, theme.text, 0.35);
    // Soft bank shadow and outer glow.
    painter.add(Shape::ellipse_filled(
        center + Vec2::new(0.0, ry * 0.06),
        Vec2::new(rx * 1.10, ry * 1.34),
        with_alpha(
            mix_color(theme.background, theme.leaf_dark, 0.20),
            0.55 * reveal,
        ),
    ));
    painter.add(Shape::ellipse_filled(
        center,
        Vec2::new(rx, ry),
        with_alpha(water, 0.90 * reveal),
    ));
    painter.add(Shape::ellipse_filled(
        center + Vec2::new(-rx * 0.06, -ry * 0.14),
        Vec2::new(rx * 0.78, ry * 0.56),
        with_alpha(water_light, 0.42 * reveal),
    ));
    painter.add(Shape::ellipse_stroke(
        center,
        Vec2::new(rx, ry),
        Stroke::new(1.1, with_alpha(shore, 0.46 * reveal)),
    ));
    painter.add(Shape::ellipse_stroke(
        center,
        Vec2::new(rx * 1.035, ry * 1.07),
        Stroke::new(0.8, with_alpha(shore, 0.18 * reveal)),
    ));
    let t = if reduced { 0.8 } else { time };
    // Minimal drifting highlight lines across the water.
    for k in 0..7 {
        let kf = k as f32;
        let dy = (kf - 3.0) / 3.4 * ry * 0.86;
        let y = center.y + dy;
        let frac = (1.0 - (dy / ry).clamp(-0.98, 0.98).powi(2)).sqrt();
        let half = rx * frac * 0.82;
        let shimmer = 0.5 + 0.5 * (t * (0.65 + 0.22 * kf) + kf * 1.31).sin();
        let alpha = (0.09 + 0.17 * shimmer) * reveal * (0.55 + 0.45 * frac);
        let shift = (kf * 0.37 + t * 0.055).sin() * rx * 0.08;
        let x0 = center.x - half * (0.55 + 0.20 * shimmer) + shift;
        let x1 = center.x + half * (0.55 + 0.20 * shimmer) + shift;
        if x1 > x0 + 2.0 {
            painter.line_segment(
                [Pos2::new(x0, y), Pos2::new(x1, y)],
                Stroke::new(0.85, with_alpha(glint, alpha)),
            );
        }
    }
    // Faint inner ripple rings breathing with the current.
    for k in 0..3 {
        let frac = 0.28 + 0.20 * k as f32;
        let breathe = 0.5 + 0.5 * (t * (0.55 + 0.25 * k as f32) + k as f32 * 2.1).sin();
        let offset = Vec2::new(
            -rx * 0.05 + (k as f32 - 1.0) * rx * 0.06,
            (k as f32 - 1.0) * ry * 0.16,
        );
        painter.add(Shape::ellipse_stroke(
            center + offset,
            Vec2::new(rx * frac, ry * frac),
            Stroke::new(0.8, with_alpha(shore, (0.07 + 0.09 * breathe) * reveal)),
        ));
    }
    let seed = scene.seed ^ 0x1A4E_0000;
    for i in 0..4u64 {
        let period = 7.2 + i as f32 * 1.9;
        let h1 = hash_u(seed, i * 17 + 1);
        let h2 = hash_u(seed, i * 17 + 2);
        let ph = ((t / period) + i as f32 * 0.27 + h1 * 0.22).fract();
        let impact = Pos2::new(
            center.x + (h2 * 1.25 - 0.38) * rx * 0.62,
            center.y + (h1 * 1.6 - 0.65) * ry * 0.55,
        );
        let impact_at = 0.68;
        if ph >= 0.40 && ph < impact_at {
            let q = (ph - 0.40) / (impact_at - 0.40);
            let fall_h = (ry * 4.6 + 26.0).max(34.0);
            let start = Pos2::new(impact.x + (h1 - 0.5) * rx * 0.26, impact.y - fall_h);
            let sway = (q * 5.0 + i as f32).sin() * rx * 0.06;
            let pos = Pos2::new(
                start.x + (impact.x - start.x) * q + sway,
                start.y + (impact.y - start.y) * q * q,
            );
            let size = (rx * 0.062).clamp(6.0, 13.0) * (0.75 + 0.35 * h1);
            let angle = (0.5 + q * 2.4 + h2).sin() * 0.9;
            draw_glyph_role(
                painter,
                GlyphRole::Leaf,
                if h1 > 0.5 {
                    Glyph::Comma
                } else {
                    Glyph::Backtick
                },
                pos,
                size * 0.55,
                size,
                angle,
                0.70 + 0.18 * h2,
                (0.90 - 0.22 * q) * reveal,
                0.95,
                branch_tint(0),
            );
        } else if ph >= impact_at || ph < 0.16 {
            let rp = if ph >= impact_at {
                (ph - impact_at) / (1.0 - impact_at)
            } else {
                (ph + 1.0 - impact_at) / (1.0 - impact_at)
            };
            for ring in 0..3 {
                let rr = rp - ring as f32 * 0.15;
                if rr <= 0.02 || rr >= 1.0 {
                    continue;
                }
                let alpha = (1.0 - rr).powf(1.5) * 0.62 * reveal;
                let color = mix_color(theme.leaf_light, theme.text, 0.30);
                painter.add(Shape::ellipse_stroke(
                    impact,
                    Vec2::new(
                        rx * 0.12 * (0.35 + rr * 1.45),
                        ry * 0.24 * (0.35 + rr * 1.45),
                    ),
                    Stroke::new(0.9, with_alpha(color, alpha)),
                ));
            }
        }
    }
}
