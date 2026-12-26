// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use albero_core::geom::{GP, hash_u};
use albero_core::layout::{Scene, WoodRibbon, WoodRole};
use albero_core::tree_layout::TreePoint;
use ratatui::buffer::Buffer;

use super::super::camera::CanvasCamera;
use super::grid::{Glyph, GlyphRole, branch_tint, tone_color};
use super::lod::Lod;
use super::{blend_background, line_char, put_colored, screen_to_cell};
use crate::config;
use crate::geom2d::{Pos2, Vec2};
use crate::tui::color_depth::{ColorDepth, ratatui_color};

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

fn smooth01(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn put_fg(
    buf: &mut Buffer,
    x: i32,
    y: i32,
    ch: char,
    color: crate::color::Color32,
    depth: ColorDepth,
) {
    let area = buf.area;
    if x < i32::from(area.left())
        || x >= i32::from(area.right())
        || y < i32::from(area.top())
        || y >= i32::from(area.bottom())
    {
        return;
    }
    if let Some(cell) = buf.cell_mut((x as u16, y as u16)) {
        let mut bytes = [0u8; 4];
        cell.set_symbol(ch.encode_utf8(&mut bytes));
        cell.fg = ratatui_color(color, depth);
    }
}

fn put_bg(buf: &mut Buffer, x: i32, y: i32, color: crate::color::Color32, depth: ColorDepth) {
    let area = buf.area;
    if x < i32::from(area.left())
        || x >= i32::from(area.right())
        || y < i32::from(area.top())
        || y >= i32::from(area.bottom())
    {
        return;
    }
    if let Some(cell) = buf.cell_mut((x as u16, y as u16)) {
        cell.set_symbol(" ");
        cell.bg = ratatui_color(color, depth);
    }
}

fn cell_center_screen(buf: &Buffer, viewport: crate::geom2d::Rect, col: i32, row: i32) -> Pos2 {
    let area = buf.area;
    Pos2::new(
        viewport.left() + ((col - i32::from(area.left())) as f32 + 0.5) * super::CELL_W,
        viewport.top() + ((row - i32::from(area.top())) as f32 + 0.5) * super::CELL_H,
    )
}

#[allow(clippy::too_many_arguments)]
fn put_world_glyph(
    buf: &mut Buffer,
    viewport: crate::geom2d::Rect,
    camera: &CanvasCamera,
    world: GP,
    ch: char,
    role: GlyphRole,
    tone: f32,
    alpha: f32,
    tint: [i16; 3],
    depth: ColorDepth,
) {
    let screen = to_screen(camera, viewport, world);
    if !viewport.expanded(40.0).contains(screen) {
        return;
    }
    let (col, row) = screen_to_cell(buf, viewport, screen);
    put_fg(
        buf,
        col,
        row,
        ch,
        tone_color(role, tone, alpha, tint),
        depth,
    );
}

fn paint_mist(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    reveal: f32,
    depth: ColorDepth,
) {
    if reveal <= 0.001 {
        return;
    }
    let theme = config::theme();
    let (min_x, _, max_x, _) = scene.bounds;
    let bw = (max_x - min_x).max(1.0);
    let margin = bw * 0.035;
    let hx0 = min_x - margin;
    let hx1 = max_x + margin;
    let hspan = (hx1 - hx0).max(1.0);
    let ground_y = scene.ground.base.y;
    let center_x = (min_x + max_x) * 0.5;
    let horizon_screen = to_screen(camera, viewport, GP::new(center_x, ground_y));
    let (_, horizon_row) = screen_to_cell(buf, viewport, horizon_screen);
    let ground = theme.ground;
    let center_color = config::mix(ground, theme.text, 0.35);
    let area = buf.area;
    let bands = [
        (-2, 0.05, false),
        (-1, 0.08, false),
        (0, 0.22, true),
        (1, 0.08, false),
        (2, 0.05, false),
    ];
    for (offset, base_alpha, is_center) in bands {
        let row = horizon_row + offset;
        if row < i32::from(area.top()) || row >= i32::from(area.bottom()) {
            continue;
        }
        for col in i32::from(area.left())..i32::from(area.right()) {
            let p = cell_center_screen(buf, viewport, col, row);
            let wx = camera.screen_to_world(p, viewport).x;
            if wx < hx0 || wx > hx1 {
                continue;
            }
            let u = (wx - hx0) / hspan;
            let edge = (u.min(1.0 - u) / 0.16).clamp(0.0, 1.0);
            let profile = edge * edge * (3.0 - 2.0 * edge);
            let alpha = base_alpha * profile * reveal;
            if alpha <= 0.003 {
                continue;
            }
            let color = blend_background(if is_center { center_color } else { ground }, alpha);
            let period = if is_center { 3 } else { 2 };
            let ch = if (col + offset).rem_euclid(period) == 0 {
                '~'
            } else {
                '-'
            };
            put_fg(buf, col, row, ch, color, depth);
        }
    }
}

fn paint_stars(
    buf: &mut Buffer,
    viewport: crate::geom2d::Rect,
    scene: &Scene,
    time: f32,
    reveal: f32,
    depth: ColorDepth,
) {
    let theme = config::theme();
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
        if alpha <= 0.015 {
            continue;
        }
        let color = if hk > 0.90 {
            config::mix(theme.accent, theme.text, 0.35)
        } else if hk > 0.45 {
            config::mix(theme.text, theme.leaf_light, 0.55)
        } else {
            theme.text
        };
        let (col, row) = screen_to_cell(buf, viewport, Pos2::new(x, y));
        let ch = if hs > 0.84 {
            '+'
        } else if hs < 0.14 {
            '.'
        } else {
            '·'
        };
        put_fg(buf, col, row, ch, blend_background(color, alpha), depth);
    }
}

fn paint_comets(
    buf: &mut Buffer,
    viewport: crate::geom2d::Rect,
    scene: &Scene,
    time: f32,
    reveal: f32,
    depth: ColorDepth,
) {
    let theme = config::theme();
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
        let color = config::mix(theme.accent_soft(), theme.text, 0.55);
        let head_color = config::mix(theme.text, theme.accent_soft(), 0.25);
        let segments = 12;
        for k in 0..segments {
            let a0 = k as f32 / segments as f32;
            let a1 = (k + 1) as f32 / segments as f32;
            let p0 = head - unit * (tail_len * a0);
            let p1 = head - unit * (tail_len * a1);
            let alpha = (1.0 - a0).powf(1.7) * 0.68 * fade;
            if alpha <= 0.01 {
                continue;
            }
            let ch = if k == 0 {
                '*'
            } else if k < 4 {
                '-'
            } else {
                '.'
            };
            plot_segment(
                buf,
                viewport,
                p0,
                p1,
                Some(ch),
                blend_background(color, alpha),
                depth,
            );
        }
        let (col, row) = screen_to_cell(buf, viewport, head);
        put_fg(
            buf,
            col,
            row,
            '*',
            blend_background(head_color, 0.95 * fade),
            depth,
        );
    }
}

const BRAILLE_BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];

fn braille_glyph(bits: u8) -> char {
    if bits == 0xff {
        '█'
    } else {
        char::from_u32(0x2800 + u32::from(bits)).unwrap_or('█')
    }
}

fn put_disc_cell(
    buf: &mut Buffer,
    x: i32,
    y: i32,
    ch: char,
    fg: crate::color::Color32,
    bg: crate::color::Color32,
    depth: ColorDepth,
) {
    let area = buf.area;
    if x < i32::from(area.left())
        || x >= i32::from(area.right())
        || y < i32::from(area.top())
        || y >= i32::from(area.bottom())
    {
        return;
    }
    if let Some(cell) = buf.cell_mut((x as u16, y as u16)) {
        let mut bytes = [0u8; 4];
        cell.set_symbol(ch.encode_utf8(&mut bytes));
        cell.fg = ratatui_color(fg, depth);
        cell.bg = ratatui_color(bg, depth);
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_disc(
    buf: &mut Buffer,
    viewport: crate::geom2d::Rect,
    center: Pos2,
    radius: f32,
    alpha: f32,
    halo: f32,
    sun_color: crate::color::Color32,
    bg: crate::color::Color32,
    horizon_y: f32,
    depth: ColorDepth,
) {
    let outer = radius * 1.35;
    let (c0, r0) = screen_to_cell(buf, viewport, Pos2::new(center.x - outer, center.y - outer));
    let (c1, r1) = screen_to_cell(buf, viewport, Pos2::new(center.x + outer, center.y + outer));
    let area = buf.area;
    let c0 = c0.max(i32::from(area.left()));
    let c1 = c1.min(i32::from(area.right()) - 1);
    let r0 = r0.max(i32::from(area.top()));
    let r1 = r1.min(i32::from(area.bottom()) - 1);
    let core_radius2 = radius * radius;
    let halo_radius2 = outer * outer;
    let core_fg = blend_background(sun_color, alpha);
    let halo_fg = blend_background(sun_color, halo);
    for row in r0..=r1 {
        for col in c0..=c1 {
            let mid = cell_center_screen(buf, viewport, col, row);
            let mut core_bits = 0u8;
            let mut halo_bits = 0u8;
            for (sx, column) in BRAILLE_BITS.iter().enumerate() {
                for (sy, bit) in column.iter().enumerate() {
                    let p = Pos2::new(
                        mid.x + ((sx as f32 + 0.5) / 2.0 - 0.5) * super::CELL_W,
                        mid.y + ((sy as f32 + 0.5) / 4.0 - 0.5) * super::CELL_H,
                    );
                    if p.y > horizon_y {
                        continue;
                    }
                    let dx = p.x - center.x;
                    let dy = p.y - center.y;
                    let d2 = dx * dx + dy * dy;
                    if d2 <= core_radius2 {
                        core_bits |= bit;
                    }
                    if halo > 0.003 && d2 <= halo_radius2 {
                        halo_bits |= bit;
                    }
                }
            }
            if core_bits != 0 {
                put_disc_cell(buf, col, row, braille_glyph(core_bits), core_fg, bg, depth);
            } else if halo_bits != 0 {
                put_disc_cell(buf, col, row, braille_glyph(halo_bits), halo_fg, bg, depth);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_rising_sun(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    time: f32,
    reveal: f32,
    reduced: bool,
    depth: ColorDepth,
) {
    if !config::config().scene.rising_sun {
        return;
    }
    let theme = config::theme();
    let (min_x, min_y, max_x, max_y) = scene.bounds;
    let cx = (min_x + max_x) * 0.5;
    let bh = (max_y - min_y).max(1.0);
    let ground_y = scene.ground.base.y;
    let q = if reduced {
        1.0
    } else {
        (time / 28.0).clamp(0.0, 1.0)
    };
    let ease = 1.0 - (1.0 - q).powf(1.8);
    let radius_world = (bh * 0.055).clamp(32.0, 120.0);
    let sun_x = max_x + radius_world * 1.2;
    let start_y = ground_y - radius_world * 1.05;
    let final_y = min_y + radius_world;
    let center_world = GP::new(sun_x, start_y + (final_y - start_y) * ease);
    let center = to_screen(camera, viewport, center_world);
    let edge = to_screen(
        camera,
        viewport,
        GP::new(center_world.x + radius_world, center_world.y),
    );
    let radius = (edge.x - center.x).abs().max(1.0);
    let horizon_y = to_screen(camera, viewport, GP::new(cx, ground_y)).y;
    let alpha = reveal.clamp(0.0, 1.0) * 0.88;
    if alpha <= 0.002 {
        return;
    }
    let sun_color = if theme.is_monochrome() {
        config::mix(theme.text, theme.background, 0.10)
    } else {
        config::mix(theme.error, config::rgb(194, 32, 38), 0.55)
    };
    let halo = if ease > 0.35 {
        alpha * (ease - 0.35) / 0.65 * 0.10
    } else {
        0.0
    };
    paint_disc(
        buf,
        viewport,
        center,
        radius,
        alpha,
        halo,
        sun_color,
        theme.background,
        horizon_y,
        depth,
    );
}

#[allow(clippy::too_many_arguments)]
fn paint_lake(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    time: f32,
    reveal: f32,
    reduced: bool,
    depth: ColorDepth,
) {
    if !config::config().scene.lake {
        return;
    }
    let theme = config::theme();
    let (min_x, min_y, max_x, max_y) = scene.bounds;
    let cx = (min_x + max_x) * 0.5;
    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let ground_y = scene.ground.base.y;
    let center_world = GP::new(cx + bw * 0.25, ground_y + bh * 0.050);
    let rx_world = bw * 0.255;
    let ry_world = bh * 0.078;
    let center = to_screen(camera, viewport, center_world);
    let right = to_screen(
        camera,
        viewport,
        GP::new(center_world.x + rx_world, center_world.y),
    );
    let bottom = to_screen(
        camera,
        viewport,
        GP::new(center_world.x, center_world.y + ry_world),
    );
    let rx = (right.x - center.x).abs().max(1.0);
    let ry = (bottom.y - center.y).abs().max(1.0);
    if !viewport.expanded(rx.max(ry) * 1.2 + 30.0).contains(center) {
        return;
    }
    let reveal = reveal.clamp(0.0, 1.0);
    let t = if reduced { 0.8 } else { time };
    let water = config::mix(theme.background, theme.leaf_dark, 0.48);
    let water_light = config::mix(water, theme.leaf_light, 0.16);
    let bank = config::mix(theme.background, theme.leaf_dark, 0.20);
    let glint = config::mix(theme.leaf_light, theme.text, 0.35);
    let outer_rx = rx * 1.10;
    let outer_ry = ry * 1.34;
    let (c0, r0) = screen_to_cell(
        buf,
        viewport,
        Pos2::new(center.x - outer_rx, center.y - outer_ry),
    );
    let (c1, r1) = screen_to_cell(
        buf,
        viewport,
        Pos2::new(center.x + outer_rx, center.y + outer_ry),
    );
    let area = buf.area;
    let c0 = c0.max(i32::from(area.left()));
    let c1 = c1.min(i32::from(area.right()) - 1);
    let r0 = r0.max(i32::from(area.top()));
    let r1 = r1.min(i32::from(area.bottom()) - 1);
    for row in r0..=r1 {
        for col in c0..=c1 {
            let p = cell_center_screen(buf, viewport, col, row);
            let bx = (p.x - center.x) / outer_rx;
            let by = (p.y - center.y) / outer_ry;
            let mut color = None;
            if bx * bx + by * by <= 1.0 {
                color = Some(blend_background(bank, 0.55 * reveal));
            }
            let wx = (p.x - center.x) / rx;
            let wy = (p.y - center.y) / ry;
            if wx * wx + wy * wy <= 1.0 {
                let water_bg = blend_background(water, 0.90 * reveal);
                color = Some(water_bg);
                let hx = (p.x - (center.x - rx * 0.06)) / (rx * 0.78);
                let hy = (p.y - (center.y - ry * 0.14)) / (ry * 0.56);
                if hx * hx + hy * hy <= 1.0 {
                    color = Some(config::mix(water_bg, water_light, 0.42 * reveal));
                }
            }
            if let Some(color) = color {
                put_bg(buf, col, row, color, depth);
            }
        }
    }
    for k in 0..7 {
        let kf = k as f32;
        let dy = (kf - 3.0) / 3.4 * ry * 0.86;
        let frac = (1.0 - (dy / ry).clamp(-0.98, 0.98).powi(2)).sqrt();
        let half = rx * frac * 0.82;
        let shimmer = 0.5 + 0.5 * (t * (0.65 + 0.22 * kf) + kf * 1.31).sin();
        let alpha = (0.09 + 0.17 * shimmer) * reveal * (0.55 + 0.45 * frac);
        if alpha <= 0.01 {
            continue;
        }
        let shift = (kf * 0.37 + t * 0.055).sin() * rx * 0.08;
        let x0 = center.x - half * (0.55 + 0.20 * shimmer) + shift;
        let x1 = center.x + half * (0.55 + 0.20 * shimmer) + shift;
        if x1 <= x0 + 2.0 {
            continue;
        }
        let y = center.y + dy;
        let (col0, row) = screen_to_cell(buf, viewport, Pos2::new(x0, y));
        let (col1, _) = screen_to_cell(buf, viewport, Pos2::new(x1, y));
        let color = blend_background(glint, alpha);
        let ch = if k % 2 == 0 { '~' } else { '-' };
        for col in col0..=col1 {
            if (col + k).rem_euclid(2) == 0 {
                put_fg(buf, col, row, ch, color, depth);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_scene_fx(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    time: f32,
    reveal: f32,
    reduced: bool,
    depth: ColorDepth,
) {
    let t = if reduced { 0.0 } else { time };
    paint_mist(buf, scene, camera, viewport, reveal, depth);
    if config::config().scene.stars {
        paint_stars(buf, viewport, scene, t, reveal, depth);
    }
    if config::config().scene.comets && !reduced {
        paint_comets(buf, viewport, scene, time, reveal, depth);
    }
    if config::config().scene.rising_sun {
        paint_rising_sun(buf, scene, camera, viewport, time, reveal, reduced, depth);
    }
    if config::config().scene.lake {
        paint_lake(buf, scene, camera, viewport, time, reveal, reduced, depth);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_ambient(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    reveal: f32,
    time: f32,
    decor: f32,
    reduced: bool,
    depth: ColorDepth,
) {
    let ambient_reveal = smooth01(0.30, 1.0, reveal);
    if ambient_reveal <= 0.001 {
        return;
    }
    let t = if reduced { 0.0 } else { time };
    let cfg = config::config();
    let (min_x, min_y, max_x, max_y) = scene.bounds;
    let bh = (max_y - min_y).max(1.0);
    let cx = (min_x + max_x) * 0.5;
    let canopy_y = min_y + bh * 0.30;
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
        let alpha = ambient_reveal * (0.58 + 0.26 * h5) * (0.72 + 0.28 * decor);
        put_world_glyph(
            buf,
            viewport,
            camera,
            GP::new(wx, wy),
            'X',
            GlyphRole::Ink,
            0.58 + 0.16 * h2,
            alpha,
            [0, 0, 0],
            depth,
        );
    }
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
            let fade = smooth01(0.0, 0.08, prog) * (1.0 - smooth01(0.84, 1.0, prog));
            let alpha = ambient_reveal * fade * (0.55 + 0.25 * h5) * (0.75 + 0.25 * decor);
            let glyph = if h4 > 0.55 {
                Glyph::Comma
            } else {
                Glyph::Backtick
            };
            let leaf_tint = branch_tint(pad.branch);
            let tint = [
                (leaf_tint[0] as f32 * 0.9) as i16,
                (leaf_tint[1] as f32 * 0.9) as i16,
                (leaf_tint[2] as f32 * 0.9) as i16,
            ];
            put_world_glyph(
                buf,
                viewport,
                camera,
                GP::new(wx, wy),
                glyph.char(),
                GlyphRole::Leaf,
                0.62 + 0.16 * h4,
                alpha,
                tint,
                depth,
            );
        }
    }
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
}

#[allow(clippy::too_many_arguments)]
fn stamp_skeleton_ribbon(
    buf: &mut Buffer,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    ribbon: &WoodRibbon,
    base_tone: f32,
    min_cells: i32,
    max_cells: i32,
    depth: ColorDepth,
) {
    if ribbon.pts.len() < 2 {
        return;
    }
    let zoom = camera.zoom.max(1e-6);
    let width_px = ribbon.w0.max(ribbon.w1).max(1.0) * zoom;
    let cells = ((width_px / super::CELL_W * 0.35).round() as i32).clamp(min_cells, max_cells);
    for pair in ribbon.pts.windows(2) {
        let a = to_screen(camera, viewport, pair[0]);
        let b = to_screen(camera, viewport, pair[1]);
        if a.x.max(b.x) < viewport.left() - 32.0
            || a.x.min(b.x) > viewport.right() + 32.0
            || a.y.max(b.y) < viewport.top() - 32.0
            || a.y.min(b.y) > viewport.bottom() + 32.0
        {
            continue;
        }
        let delta = b - a;
        let len = delta.length();
        if len < 0.1 {
            continue;
        }
        let tangent = delta * (1.0 / len);
        let normal = Vec2::new(-tangent.y, tangent.x);
        let nx = normal.x / super::CELL_W;
        let ny = normal.y / super::CELL_H;
        let nl = (nx * nx + ny * ny).sqrt().max(1e-4);
        let step = Vec2::new(nx / nl * super::CELL_W, ny / nl * super::CELL_H);
        let lit_sign = if normal.x * -0.72 + normal.y * -0.69 >= 0.0 {
            1.0
        } else {
            -1.0
        };
        let steps = ((len / (super::CELL_H * 0.38)).ceil() as usize).clamp(1, 512);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let p = a.lerp(b, t);
            for idx in 0..cells {
                let frac = if cells <= 1 {
                    0.0
                } else {
                    (idx as f32 / (cells - 1) as f32) * 2.0 - 1.0
                };
                let lateral = step * (idx as f32 - (cells - 1) as f32 * 0.5);
                let q = p + lateral;
                let (col, row) = screen_to_cell(buf, viewport, q);
                let tone = (base_tone + 0.16 * frac * lit_sign).clamp(0.35, 0.95);
                let color = tone_color(GlyphRole::Wood, tone, 1.0, [0, 0, 0]);
                put_colored(buf, col, row, '█', color, depth);
            }
        }
    }
}

pub(super) fn paint_skeleton(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    depth: ColorDepth,
) {
    let zoom = camera.zoom.max(1e-6);
    let margin = 120.0 / zoom;
    let min_x = camera.center.x - viewport.width() * 0.5 / zoom - margin;
    let max_x = camera.center.x + viewport.width() * 0.5 / zoom + margin;
    let min_y = camera.center.y - viewport.height() * 0.5 / zoom - margin;
    let max_y = camera.center.y + viewport.height() * 0.5 / zoom + margin;
    for ribbon in &scene.ribbons {
        if ribbon.max.x < min_x
            || ribbon.min.x > max_x
            || ribbon.max.y < min_y
            || ribbon.min.y > max_y
        {
            continue;
        }
        let (tone, min_cells, max_cells) = match ribbon.role {
            WoodRole::Trunk => (0.84, 3, 5),
            WoodRole::Limb => (0.78, 2, 4),
            WoodRole::Bough => (0.68, 1, 3),
            WoodRole::Twig => continue,
        };
        stamp_skeleton_ribbon(
            buf, camera, viewport, ribbon, tone, min_cells, max_cells, depth,
        );
    }
    for ribbon in &scene.roots {
        if ribbon.max.x < min_x
            || ribbon.min.x > max_x
            || ribbon.max.y < min_y
            || ribbon.min.y > max_y
        {
            continue;
        }
        stamp_skeleton_ribbon(buf, camera, viewport, ribbon, 0.58, 1, 2, depth);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_leaves_and_merges(
    buf: &mut Buffer,
    scene: &Scene,
    camera: &CanvasCamera,
    viewport: crate::geom2d::Rect,
    lod: &Lod,
    alpha: f32,
    reveal: f32,
    time: f32,
    reduced: bool,
    depth: ColorDepth,
) {
    if alpha <= 0.001 {
        return;
    }
    let reveal = reveal.clamp(0.0, 1.0);
    for leaf in &scene.leaves {
        let phase = leaf.base.x * 0.011 + leaf.base.y * 0.017;
        let sway = if reduced {
            0.0
        } else {
            (time * 1.15 + phase).sin() * 10.0
        };
        let base = to_screen(camera, viewport, leaf.base);
        let tip = to_screen(camera, viewport, GP::new(leaf.tip.x + sway, leaf.tip.y));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sun_disc_uses_blocks_and_braille_for_a_round_shape() {
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 24, 12));
        let viewport = crate::geom2d::Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(
                24.0 * crate::tui::tree::CELL_W,
                12.0 * crate::tui::tree::CELL_H,
            ),
        );
        let center = viewport.center();
        paint_disc(
            &mut buf,
            viewport,
            center,
            48.0,
            0.9,
            0.0,
            crate::config::rgb(200, 40, 40),
            crate::config::theme().background,
            viewport.bottom(),
            ColorDepth::Rgb,
        );
        let mut full = 0usize;
        let mut braille = 0usize;
        for y in 0..12 {
            for x in 0..24 {
                let symbol = buf[(x, y)].symbol();
                if symbol == "█" {
                    full += 1;
                } else if symbol
                    .chars()
                    .next()
                    .is_some_and(|ch| (0x2801..=0x28ff).contains(&(ch as u32)))
                {
                    braille += 1;
                }
            }
        }
        assert!(full > 0, "expected solid block cells in the sun core");
        assert!(braille > 0, "expected braille cells on the rounded edge");
        assert_eq!(buf[(0, 0)].symbol(), " ");
        assert_eq!(buf[(23, 11)].symbol(), " ");
    }
}
