use eframe::egui::{Color32, FontId, Id, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use super::geom::{GP, hash_u};
use super::glyph::{CELL_H, CELL_W, Glyph, GlyphGrid};
use super::layout::Kind;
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

fn paint_stars(
    painter: &Painter,
    viewport: Rect,
    scene: &super::layout::Scene,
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

fn paint_comets(
    painter: &Painter,
    viewport: Rect,
    scene: &super::layout::Scene,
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

fn paint_rising_sun<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    scene: &super::layout::Scene,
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
    let bw = (max_x - min_x).max(1.0);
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
    let sun_x = cx + bw * 0.33;
    let start_y = ground_y + radius_world * 1.2;
    let final_y = min_y + bh * 0.055;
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
    let sun_color = mix_color(theme.error, crate::config::rgb(194, 32, 38), 0.55);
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

fn paint_lake<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    scene: &super::layout::Scene,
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
            super::glyph::draw_glyph_role(
                painter,
                super::glyph::GlyphRole::Leaf,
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
                super::glyph::branch_tint(0),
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
    let cam_c = GP::new(camera.center.x, camera.center.y);
    let to_screen = |p: GP| -> Pos2 {
        camera.world_to_screen(
            crate::ui::tree_layout::TreePoint { x: p.x, y: p.y },
            viewport,
        )
    };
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
    let bg_time = if reduced { 0.0 } else { time };
    paint_stars(painter, viewport, scene, bg_time, reveal);
    paint_comets(painter, viewport, scene, time, reveal, reduced);
    paint_rising_sun(painter, scene, &to_screen, viewport, time, reveal, reduced);
    paint_lake(painter, scene, &to_screen, viewport, time, reveal, reduced);
    let mut grid = GlyphGrid::default();
    grid.build(scene, cam_c, camera.zoom, viewport, time, &lod);
    grid.draw(painter, &lod, time, reduced, reveal);

    // Merge arcs (genuine Git parent edges, drawn after the tree).
    let far = lod.marker_t < 0.04;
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
        let a = to_screen(scene.commit_pos[tip]);
        let b = to_screen(scene.commit_pos[target]);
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
            super::glyph::draw_glyph_role(
                painter,
                super::glyph::GlyphRole::Wood,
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

    paint_ambient(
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

    // Commit markers.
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
    let mut reserved_rects: Vec<Rect> = Vec::new();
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

fn smooth01(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[allow(clippy::too_many_arguments)]
fn paint_ambient<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    scene: &super::layout::Scene,
    to_screen: &F,
    viewport: Rect,
    zoom: f32,
    reveal: f32,
    time: f32,
    decor: f32,
    reduced: bool,
) {
    let ambient_reveal = smooth01(0.30, 1.0, reveal);
    if ambient_reveal <= 0.001 {
        return;
    }
    let t = if reduced { 0.0 } else { time };
    let (min_x, min_y, max_x, max_y) = scene.bounds;
    let bh = (max_y - min_y).max(1.0);
    let cx = (min_x + max_x) * 0.5;
    let canopy_y = min_y + bh * 0.30;

    // Insects: tiny crosses flitting around the foliage pads.
    let cfg = crate::config::config();
    let pads = &scene.pads;
    let fallback = GP::new(cx, canopy_y);
    let insect_count = if cfg.scene.insects {
        (6 + scene.dag.commits.len() / 8).clamp(6, 12)
    } else {
        0
    };
    for i in 0..insect_count {
        let seed = scene.seed ^ 0x1A5E_C700u64 ^ ((i as u64 + 1) * 0x85EB_CA6B);
        let h0 = hash_u(seed, 1);
        let h1 = hash_u(seed, 2);
        let h2 = hash_u(seed, 3);
        let h3 = hash_u(seed, 4);
        let h4 = hash_u(seed, 5);
        let h5 = hash_u(seed, 6);
        let pad = if pads.is_empty() {
            None
        } else {
            pads.get(((h0 * pads.len() as f32) as usize + i) % pads.len())
        };
        let (center, rx, ry) = pad
            .map(|pad| (pad.center, pad.rx, pad.ry))
            .unwrap_or((fallback, 34.0, 24.0));
        let phase = h1 * std::f32::consts::TAU;
        let rate = 1.5 + 1.3 * h2;
        let orbit = (rx.min(54.0) * 0.62 + 7.0) * (0.65 + 0.50 * h3);
        let bob = (ry.min(36.0) * 0.52 + 5.0) * (0.65 + 0.50 * h4);
        let ox = (h3 - 0.5) * rx * 0.9;
        let oy = (h4 - 0.5) * ry * 0.7;
        let wx = center.x
            + ox
            + orbit
                * ((t * rate + phase).sin() * 0.62 + (t * rate * 2.17 + phase * 1.7).sin() * 0.38);
        let wy = center.y
            + oy
            + bob
                * ((t * rate * 1.31 + phase * 2.1).cos() * 0.60
                    + (t * rate * 0.73 + phase * 0.5).sin() * 0.40);
        let sp = to_screen(GP::new(wx, wy));
        if !viewport.expand(40.0).contains(sp) {
            continue;
        }
        let size = (zoom * 5.6).clamp(2.8, 7.5) * (0.80 + 0.30 * h5);
        let rot = (t * (0.7 + 0.6 * h3) + phase).sin() * 0.55;
        let breathe = 0.75 + 0.25 * (t * (3.0 + 2.0 * h4) + phase).sin().abs();
        let alpha = ambient_reveal * (0.58 + 0.26 * h5) * (0.72 + 0.28 * decor);
        super::glyph::draw_glyph_role(
            painter,
            super::glyph::GlyphRole::Ink,
            Glyph::X,
            sp,
            size * breathe,
            size * breathe,
            rot,
            0.58 + 0.16 * h2,
            alpha,
            0.86,
            [0, 0, 0],
        );
    }

    // Falling leaves: only from foliage pads, sparse and minimal glyphs.
    if cfg.scene.leaves && !pads.is_empty() {
        let leaf_count = (2 + pads.len() / 4).clamp(2, 5);
        let ground_y = scene.ground.base.y + scene.ground.mound_ry * 0.22 + 3.0;
        for i in 0..leaf_count {
            let seed = scene.seed ^ 0x1EAF_0000u64 ^ ((i as u64 + 1) * 0x94D0_49BB);
            let h0 = hash_u(seed, 1);
            let h1 = hash_u(seed, 2);
            let h2 = hash_u(seed, 3);
            let h3 = hash_u(seed, 4);
            let h4 = hash_u(seed, 5);
            let h5 = hash_u(seed, 6);
            let h6 = hash_u(seed, 7);
            let pad = &pads[((h0 * pads.len() as f32) as usize + i * 2) % pads.len()];
            let duration = 9.0 + 7.0 * h3;
            let raw = (t / duration + h4).rem_euclid(1.0);
            if raw > 0.68 {
                continue;
            }
            let prog = raw / 0.68;
            let start_angle = h1 * std::f32::consts::TAU;
            let start_rad = (h2.sqrt() * 0.68).min(0.72);
            let start_x = pad.center.x + start_angle.cos() * pad.rx * start_rad;
            let start_y = pad.center.y + start_angle.sin() * pad.ry * start_rad;
            let fall_dist = (ground_y - start_y).max(36.0);
            let fall = prog.powf(1.12);
            let wind = (h5 - 0.5) * 30.0;
            let sway = (8.0 + 11.0 * h6) * (0.35 + 0.65 * prog);
            let wx = start_x + wind * prog + (prog * 6.5 + h6 * std::f32::consts::TAU).sin() * sway;
            let wy = start_y + fall_dist * fall;
            let sp = to_screen(GP::new(wx, wy));
            if !viewport.expand(40.0).contains(sp) {
                continue;
            }
            let fade = smooth01(0.0, 0.08, prog) * (1.0 - smooth01(0.84, 1.0, prog));
            let alpha = ambient_reveal * fade * (0.55 + 0.25 * h5) * (0.75 + 0.25 * decor);
            let size = (zoom * 8.5).clamp(4.2, 10.0) * (0.82 + 0.25 * h0);
            let angle = h6 * std::f32::consts::TAU
                + prog * (1.6 + 2.2 * h2) * std::f32::consts::TAU
                + (t * (1.9 + 1.5 * h3) + h1 * std::f32::consts::TAU).sin() * 0.45;
            let flutter = (prog * (1.8 + 2.6 * h1) * std::f32::consts::TAU
                + h6 * std::f32::consts::TAU)
                .cos()
                .abs();
            let glyph = if h4 > 0.55 {
                Glyph::Comma
            } else {
                Glyph::Backtick
            };
            let leaf_tint = super::glyph::branch_tint(pad.branch);
            super::glyph::draw_glyph_role(
                painter,
                super::glyph::GlyphRole::Leaf,
                glyph,
                sp,
                size * (0.55 + 0.45 * flutter),
                size,
                angle,
                0.62 + 0.16 * h4,
                alpha,
                0.95,
                [
                    (leaf_tint[0] as f32 * 0.9) as i16,
                    (leaf_tint[1] as f32 * 0.9) as i16,
                    (leaf_tint[2] as f32 * 0.9) as i16,
                ],
            );
        }
    }
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
