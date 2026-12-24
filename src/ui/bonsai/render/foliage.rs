// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use eframe::egui::{Painter, Pos2, Rect};

use super::super::geom::{GP, hash_u};
use super::super::glyph::{Glyph, GlyphRole, branch_tint, draw_glyph_role};
use super::super::layout::Scene;
use super::smooth01;

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_ambient<F: Fn(GP) -> Pos2>(
    painter: &Painter,
    scene: &Scene,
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
        draw_glyph_role(
            painter,
            GlyphRole::Ink,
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
            let leaf_tint = branch_tint(pad.branch);
            draw_glyph_role(
                painter,
                GlyphRole::Leaf,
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
