// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use eframe::egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2};

use super::geom::{GP, PI, hash_u};
use super::layout::{Scene, WoodRole};
use super::lod::Lod;

pub const CELL_W: f32 = 8.8;
pub const CELL_H: f32 = 11.6;

const PRIO_CANOPY: u8 = 1;
const PRIO_GROUND: u8 = 2;
const PRIO_ROOT: u8 = 3;
const PRIO_TWIG: u8 = 4;
const PRIO_BOUGH: u8 = 5;
const PRIO_LIMB: u8 = 6;
const PRIO_TRUNK: u8 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Glyph {
    Dot = 0,
    Comma,
    Quote,
    Backtick,
    Colon,
    Semi,
    Star,
    Plus,
    X,
    Slash,
    Backslash,
    Pipe,
    Underscore,
    Dash,
    Tilde,
    LowerO,
    UpperO,
    At,
    Caret,
    Equals,
}

impl Glyph {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Comma,
            2 => Self::Quote,
            3 => Self::Backtick,
            4 => Self::Colon,
            5 => Self::Semi,
            6 => Self::Star,
            7 => Self::Plus,
            8 => Self::X,
            9 => Self::Slash,
            10 => Self::Backslash,
            11 => Self::Pipe,
            12 => Self::Underscore,
            13 => Self::Dash,
            14 => Self::Tilde,
            15 => Self::LowerO,
            16 => Self::UpperO,
            17 => Self::At,
            18 => Self::Caret,
            19 => Self::Equals,
            _ => Self::Dot,
        }
    }
}

fn a8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

pub fn branch_tint(branch: usize) -> [i16; 3] {
    let cfg = crate::config::config();
    if !cfg.theme.branch_tints {
        return [0, 0, 0];
    }
    let raw = if branch == 0 {
        [3, 1, -2]
    } else {
        let h = (branch as f32 * 0.618_034 + 0.18).fract() * std::f32::consts::TAU;
        [
            (h.cos() * 24.0).round() as i16,
            ((h - 2.094_395).cos() * 24.0).round() as i16,
            ((h - 4.188_79).cos() * 24.0).round() as i16,
        ]
    };
    let scale = cfg.branch_tint_strength;
    raw.map(|value| (value as f32 * scale).round() as i16)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphRole {
    Wood,
    Leaf,
    Ground,
    Ink,
}

fn tone_color(role: GlyphRole, tone: f32, alpha: f32, tint: [i16; 3]) -> Color32 {
    let theme = crate::config::theme();
    let (dark, light) = match role {
        GlyphRole::Wood => (theme.wood_dark, theme.wood_light),
        GlyphRole::Leaf => (theme.leaf_dark, theme.leaf_light),
        GlyphRole::Ground => (theme.ground_dark(), theme.ground),
        GlyphRole::Ink => (theme.muted, theme.text),
    };
    let base = crate::config::mix(dark, light, tone.clamp(0.0, 1.0));
    let t = if crate::config::config().theme.branch_tints {
        tint
    } else {
        [0, 0, 0]
    };
    Color32::from_rgba_unmultiplied(
        (base.r() as i16 + t[0]).clamp(0, 255) as u8,
        (base.g() as i16 + t[1]).clamp(0, 255) as u8,
        (base.b() as i16 + t[2]).clamp(0, 255) as u8,
        a8(alpha),
    )
}

pub trait GlyphSink {
    fn line_segment(&mut self, points: [Pos2; 2], stroke: Stroke);
    fn circle_filled(&mut self, center: Pos2, radius: f32, color: Color32);
}

pub struct PainterSink<'a>(pub &'a Painter);

impl GlyphSink for PainterSink<'_> {
    fn line_segment(&mut self, points: [Pos2; 2], stroke: Stroke) {
        self.0.line_segment(points, stroke);
    }

    fn circle_filled(&mut self, center: Pos2, radius: f32, color: Color32) {
        self.0.circle_filled(center, radius, color);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_glyph_role(
    painter: &Painter,
    role: GlyphRole,
    glyph: Glyph,
    center: Pos2,
    w: f32,
    h: f32,
    rot: f32,
    tone: f32,
    alpha: f32,
    thick: f32,
    tint: [i16; 3],
) {
    draw_glyph_role_to(
        &mut PainterSink(painter),
        role,
        glyph,
        center,
        w,
        h,
        rot,
        tone,
        alpha,
        thick,
        tint,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_glyph_role_to<S: GlyphSink>(
    sink: &mut S,
    role: GlyphRole,
    glyph: Glyph,
    center: Pos2,
    w: f32,
    h: f32,
    rot: f32,
    tone: f32,
    alpha: f32,
    thick: f32,
    tint: [i16; 3],
) {
    if alpha <= 0.006 || w <= 0.1 || h <= 0.1 {
        return;
    }
    let col = tone_color(role, tone, alpha, tint);
    let (sr, cr) = if rot == 0.0 {
        (0.0, 1.0)
    } else {
        (rot.sin(), rot.cos())
    };
    let pt = |u: f32, v: f32| -> Pos2 {
        let x = u * w;
        let y = v * h;
        Pos2::new(center.x + x * cr - y * sr, center.y + x * sr + y * cr)
    };
    macro_rules! seg {
        ($u1:expr, $v1:expr, $u2:expr, $v2:expr) => {
            sink.line_segment([pt($u1, $v1), pt($u2, $v2)], Stroke::new(thick, col))
        };
    }
    macro_rules! dot {
        ($u:expr, $v:expr, $r:expr) => {
            sink.circle_filled(pt($u, $v), $r, col)
        };
    }
    let dot_r = (thick * 0.66).max(0.55);
    macro_rules! ring {
        ($cy:expr, $rad:expr, $sides:expr) => {{
            let mut prev = pt($rad, $cy);
            for i in 1..=$sides {
                let a = i as f32 / $sides as f32 * 2.0 * PI + 0.26;
                let p = pt($rad * a.cos(), $cy + $rad * a.sin());
                sink.line_segment([prev, p], Stroke::new(thick, col));
                prev = p;
            }
        }};
    }
    match glyph {
        Glyph::Dot => dot!(-0.12, 0.30, dot_r),
        Glyph::Comma => {
            dot!(-0.10, 0.24, dot_r);
            seg!(0.02, 0.28, -0.10, 0.49);
        }
        Glyph::Quote => seg!(0.10, -0.44, 0.04, -0.25),
        Glyph::Backtick => seg!(-0.22, -0.42, 0.03, -0.23),
        Glyph::Colon => {
            dot!(-0.08, -0.18, dot_r);
            dot!(-0.08, 0.20, dot_r);
        }
        Glyph::Semi => {
            dot!(-0.08, -0.18, dot_r);
            dot!(-0.08, 0.16, dot_r);
            seg!(-0.04, 0.24, -0.17, 0.46);
        }
        Glyph::Star => {
            seg!(-0.29, 0.0, 0.29, 0.0);
            seg!(-0.15, -0.35, 0.15, 0.35);
            seg!(-0.15, 0.35, 0.15, -0.35);
        }
        Glyph::Plus => {
            seg!(-0.29, 0.0, 0.29, 0.0);
            seg!(0.0, -0.42, 0.0, 0.42);
        }
        Glyph::X => {
            seg!(-0.27, -0.36, 0.27, 0.36);
            seg!(-0.27, 0.36, 0.27, -0.36);
        }
        Glyph::Slash => seg!(-0.30, 0.41, 0.30, -0.41),
        Glyph::Backslash => seg!(-0.30, -0.41, 0.30, 0.41),
        Glyph::Pipe => seg!(0.0, -0.42, 0.0, 0.42),
        Glyph::Underscore => seg!(-0.36, 0.41, 0.36, 0.41),
        Glyph::Dash => seg!(-0.27, 0.02, 0.27, 0.02),
        Glyph::Tilde => {
            seg!(-0.35, 0.08, -0.17, -0.06);
            seg!(-0.17, -0.06, 0.02, 0.08);
            seg!(0.02, 0.08, 0.35, -0.05);
        }
        Glyph::LowerO => ring!(0.0, 0.23, 6),
        Glyph::UpperO => ring!(0.0, 0.36, 7),
        Glyph::At => {
            ring!(0.0, 0.37, 7);
            dot!(0.0, 0.0, dot_r * 1.05);
        }
        Glyph::Caret => {
            seg!(-0.28, 0.22, 0.0, -0.27);
            seg!(0.0, -0.27, 0.28, 0.22);
        }
        Glyph::Equals => {
            seg!(-0.26, -0.10, 0.26, -0.10);
            seg!(-0.26, 0.14, 0.26, 0.14);
        }
    }
}

pub fn draw_leaf_shape_to<S: GlyphSink>(
    sink: &mut S,
    base: Pos2,
    tip: Pos2,
    width: f32,
    tone: f32,
    alpha: f32,
    tint: [i16; 3],
) {
    if alpha <= 0.006 || width <= 0.4 {
        return;
    }
    let axis = tip - base;
    let len = axis.length();
    if len < 6.0 {
        return;
    }
    let dir = axis / len;
    let normal = Vec2::new(-dir.y, dir.x);
    let petiole = len * 0.27;
    let blade_base = base + dir * petiole;
    let blade_len = len - petiole;
    let outline = tone_color(GlyphRole::Leaf, tone, alpha, tint);
    let vein = tone_color(GlyphRole::Leaf, (tone - 0.16).max(0.0), alpha * 0.85, tint);
    let outline_w = (width * 0.065).clamp(1.05, 1.8);
    let vein_w = (width * 0.045).clamp(0.8, 1.3);
    sink.line_segment([base, blade_base], Stroke::new(outline_w * 0.9, outline));
    const STEPS: usize = 16;
    let mut top: [Pos2; STEPS + 1] = [Pos2::ZERO; STEPS + 1];
    let mut bottom: [Pos2; STEPS + 1] = [Pos2::ZERO; STEPS + 1];
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let profile = (std::f32::consts::PI * t.powf(0.85))
            .sin()
            .max(0.0)
            .powf(0.85);
        let center = blade_base + dir * (blade_len * t);
        let half = width * profile;
        top[i] = center + normal * half;
        bottom[i] = center - normal * half;
    }
    for i in 0..STEPS {
        sink.line_segment([top[i], top[i + 1]], Stroke::new(outline_w, outline));
        sink.line_segment([bottom[i], bottom[i + 1]], Stroke::new(outline_w, outline));
    }
    let vein_end = tip;
    sink.line_segment([blade_base, vein_end], Stroke::new(vein_w, vein));
    for i in 1..=3 {
        let t = i as f32 / 4.0;
        let at = blade_base + dir * (blade_len * (t * 0.72 + 0.10));
        let reach = width * (0.52 - 0.12 * i as f32);
        sink.line_segment([at, at + normal * reach], Stroke::new(vein_w * 0.8, vein));
        sink.line_segment([at, at - normal * reach], Stroke::new(vein_w * 0.8, vein));
    }
}

#[derive(Clone, Copy, Default)]
struct Cell {
    prio: u8,
    glyph: u8,
    tone: f32,
    alpha: f32,
    tint: [i16; 3],
    dx: f32,
    dy: f32,
}

struct Lobe {
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
}

fn screen_of(p: GP, cam_c: GP, zoom: f32, rect: Rect) -> Pos2 {
    Pos2::new(
        rect.center().x + (p.x - cam_c.x) * zoom,
        rect.center().y + (p.y - cam_c.y) * zoom,
    )
}

fn vnoise(x: f32, y: f32) -> f32 {
    let xi = x.floor();
    let yi = y.floor();
    let xf = x - xi;
    let yf = y - yi;
    let u = xf * xf * (3.0 - 2.0 * xf);
    let v = yf * yf * (3.0 - 2.0 * yf);
    let h = |ix: i32, iy: i32| -> f32 {
        let key = (ix as i64)
            .wrapping_mul(374_761_393)
            .wrapping_add((iy as i64).wrapping_mul(668_265_263));
        hash_u(0x9E37_79B9, key as u64)
    };
    let x0 = xi as i32;
    let y0 = yi as i32;
    let a = h(x0, y0);
    let b = h(x0 + 1, y0);
    let c = h(x0, y0 + 1);
    let d = h(x0 + 1, y0 + 1);
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}

pub struct GlyphGrid {
    cols: usize,
    rows: usize,
    cw: f32,
    ch: f32,
    ox: f32,
    oy: f32,
    rect: Rect,
    cells: Vec<Cell>,
    field: Vec<f32>,
    field_pad: Vec<usize>,
    lobes: Vec<Lobe>,
}

impl Default for GlyphGrid {
    fn default() -> Self {
        Self {
            cols: 0,
            rows: 0,
            cw: CELL_W,
            ch: CELL_H,
            ox: 0.0,
            oy: 0.0,
            rect: Rect::NOTHING,
            cells: Vec::new(),
            field: Vec::new(),
            field_pad: Vec::new(),
            lobes: Vec::new(),
        }
    }
}

const BASE_LOBES: [(f32, f32, f32); 5] = [
    (-0.56, 0.06, 0.46),
    (-0.18, -0.10, 0.50),
    (0.22, 0.08, 0.48),
    (0.58, -0.04, 0.42),
    (0.02, 0.20, 0.40),
];

const SET_A: [Glyph; 5] = [
    Glyph::Dash,
    Glyph::Comma,
    Glyph::Quote,
    Glyph::Backtick,
    Glyph::Dot,
];
const SET_B: [Glyph; 6] = [
    Glyph::Tilde,
    Glyph::Colon,
    Glyph::Semi,
    Glyph::Comma,
    Glyph::Dot,
    Glyph::Dash,
];
const SET_C: [Glyph; 6] = [
    Glyph::Semi,
    Glyph::Colon,
    Glyph::Star,
    Glyph::Plus,
    Glyph::Tilde,
    Glyph::Comma,
];
const SET_D: [Glyph; 6] = [
    Glyph::Star,
    Glyph::Plus,
    Glyph::X,
    Glyph::Colon,
    Glyph::Tilde,
    Glyph::LowerO,
];
const SET_E: [Glyph; 6] = [
    Glyph::Star,
    Glyph::Plus,
    Glyph::LowerO,
    Glyph::X,
    Glyph::UpperO,
    Glyph::Caret,
];
const SET_F: [Glyph; 6] = [
    Glyph::UpperO,
    Glyph::At,
    Glyph::Star,
    Glyph::Plus,
    Glyph::LowerO,
    Glyph::Caret,
];
const SET_SPROUT: [Glyph; 6] = [
    Glyph::LowerO,
    Glyph::Comma,
    Glyph::UpperO,
    Glyph::Star,
    Glyph::Tilde,
    Glyph::Semi,
];

impl GlyphGrid {
    #[allow(clippy::too_many_arguments)]
    fn write_cell(
        &mut self,
        col: i32,
        row: i32,
        prio: u8,
        glyph: Glyph,
        tone: f32,
        alpha: f32,
        overwrite_same: bool,
        tint: [i16; 3],
        dx: f32,
        dy: f32,
    ) {
        if col < 0
            || row < 0
            || col >= self.cols as i32
            || row >= self.rows as i32
            || alpha <= 0.012
        {
            return;
        }
        let idx = row as usize * self.cols + col as usize;
        let cell = &mut self.cells[idx];
        if prio > cell.prio || (prio == cell.prio && overwrite_same) {
            *cell = Cell {
                prio,
                glyph: glyph as u8,
                tone: tone.clamp(0.12, 1.0),
                alpha: alpha.clamp(0.0, 1.0),
                tint,
                dx: dx.clamp(-self.cw * 0.48, self.cw * 0.48),
                dy: dy.clamp(-self.ch * 0.48, self.ch * 0.48),
            };
        }
    }

    fn write_empty(&mut self, col: i32, row: i32, prio: u8, glyph: Glyph, tone: f32, alpha: f32) {
        if col < 0
            || row < 0
            || col >= self.cols as i32
            || row >= self.rows as i32
            || alpha <= 0.012
        {
            return;
        }
        let idx = row as usize * self.cols + col as usize;
        if self.cells[idx].prio == 0 {
            self.cells[idx] = Cell {
                prio,
                glyph: glyph as u8,
                tone: tone.clamp(0.12, 1.0),
                alpha: alpha.clamp(0.0, 1.0),
                tint: [0, 0, 0],
                dx: 0.0,
                dy: 0.0,
            };
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stamp_ribbon(
        &mut self,
        ribbon: &super::layout::WoodRibbon,
        prio: u8,
        base_tone: f32,
        alpha: f32,
        cam_c: GP,
        zoom: f32,
        rect: Rect,
        seed: u64,
        lod: &Lod,
        tint: [i16; 3],
    ) {
        let pts = &ribbon.pts;
        if pts.len() < 2 || alpha <= 0.012 {
            return;
        }
        let scr: Vec<Pos2> = pts
            .iter()
            .map(|&p| screen_of(p, cam_c, zoom, rect))
            .collect();
        let mut cum = Vec::with_capacity(scr.len());
        let mut total = 0.0f32;
        cum.push(0.0);
        for i in 1..scr.len() {
            total += scr[i].distance(scr[i - 1]);
            cum.push(total);
        }
        if total < 1.0 {
            return;
        }
        let step = self.ch * 0.36;
        let steps = (total / step).ceil().max(1.0) as usize;
        let mut seg = 0usize;
        for s in 0..=steps {
            let target = total * s as f32 / steps as f32;
            while seg + 2 < scr.len() && cum[seg + 1] < target {
                seg += 1;
            }
            let seg_len = (cum[seg + 1] - cum[seg]).max(1e-4);
            let u = ((target - cum[seg]) / seg_len).clamp(0.0, 1.0);
            let sp = scr[seg].lerp(scr[seg + 1], u);

            let tangent = (scr[seg + 1] - scr[seg]).normalized();
            let normal = Vec2::new(-tangent.y, tangent.x);
            let t = ((seg as f32 + u) / (scr.len() - 1) as f32).clamp(0.0, 1.0);
            let world_w =
                ribbon.w1 + (ribbon.w0 - ribbon.w1) * (1.0 - t).max(0.0).powf(ribbon.taper);
            let far = 1.0 - lod.decor_t;
            let bold = match prio {
                PRIO_TRUNK => 1.0 + 0.06 * far,
                PRIO_LIMB => 1.0 + 0.04 * far,
                _ => 1.0,
            };
            let width_px =
                (world_w * zoom * bold * if prio == PRIO_ROOT { 1.75 } else { 1.0 }).max(1.4);
            let nc = ((width_px / self.cw).round() as i32).max(1);
            let lit_dot = normal.x * -0.72 + normal.y * -0.69;
            let lit_sign = if lit_dot >= 0.0 { 1.0 } else { -1.0 };
            let tx = tangent.x;
            let ty = tangent.y;
            let ratio = tx.abs() / (ty.abs() + 1e-4);
            let orientation = if ratio > if prio == PRIO_ROOT { 1.45 } else { 1.65 } {
                0usize
            } else if tx * ty < -0.015 && tx.abs() > 0.28 * ty.abs() {
                1
            } else if tx * ty > 0.015 && tx.abs() > 0.28 * ty.abs() {
                2
            } else {
                3
            };
            let prim = match orientation {
                0 => {
                    if (s + 1) % 5 == 0 {
                        Glyph::Tilde
                    } else if (s + 2) % 7 == 0 && prio >= PRIO_LIMB {
                        Glyph::Underscore
                    } else {
                        Glyph::Dash
                    }
                }
                1 => Glyph::Slash,
                2 => Glyph::Backslash,
                _ => Glyph::Pipe,
            };
            for c in 0..nc {
                let cf = if nc == 1 {
                    0.5
                } else {
                    c as f32 / (nc - 1) as f32
                };
                let lateral = (cf - 0.5) * width_px;
                let p = Pos2::new(sp.x + normal.x * lateral, sp.y + normal.y * lateral);
                let col = ((p.x - self.ox) / self.cw - 0.5).round() as i32;
                let row = ((p.y - self.oy) / self.ch - 0.5).round() as i32;
                let edge = c == 0 || c == nc - 1;
                let side_lit = (cf * 2.0 - 1.0) * lit_sign;
                let mut bright = (0.50 + 0.50 * side_lit).clamp(0.0, 1.0);
                let mut glyph = prim;
                if !edge && nc >= 3 {
                    let pat_idx = (s * 3 + (c as usize) * 5 + (seed as usize & 7)) % 12;
                    let pat: [Glyph; 12] = match orientation {
                        0 => [
                            Glyph::Dash,
                            Glyph::Dash,
                            Glyph::Tilde,
                            Glyph::Colon,
                            Glyph::Dash,
                            Glyph::Underscore,
                            Glyph::Dash,
                            Glyph::Dot,
                            Glyph::Tilde,
                            Glyph::Dash,
                            Glyph::Colon,
                            Glyph::Dash,
                        ],
                        1 => [
                            Glyph::Slash,
                            Glyph::Colon,
                            Glyph::Slash,
                            Glyph::Semi,
                            Glyph::Slash,
                            Glyph::Quote,
                            Glyph::Slash,
                            Glyph::Dot,
                            Glyph::Slash,
                            Glyph::Colon,
                            Glyph::Slash,
                            Glyph::Comma,
                        ],
                        2 => [
                            Glyph::Backslash,
                            Glyph::Colon,
                            Glyph::Backslash,
                            Glyph::Semi,
                            Glyph::Backslash,
                            Glyph::Backtick,
                            Glyph::Backslash,
                            Glyph::Dot,
                            Glyph::Backslash,
                            Glyph::Colon,
                            Glyph::Backslash,
                            Glyph::Comma,
                        ],
                        _ => [
                            Glyph::Pipe,
                            Glyph::Backslash,
                            Glyph::Colon,
                            Glyph::X,
                            Glyph::Pipe,
                            Glyph::Slash,
                            Glyph::Semi,
                            Glyph::Plus,
                            Glyph::Slash,
                            Glyph::Pipe,
                            Glyph::Colon,
                            Glyph::Backslash,
                        ],
                    };
                    glyph = pat[pat_idx];
                    if matches!(prio, PRIO_ROOT | PRIO_BOUGH | PRIO_LIMB | PRIO_TRUNK) {
                        let far_pat: [Glyph; 12] = match orientation {
                            0 => [
                                Glyph::Dash,
                                Glyph::Equals,
                                Glyph::Tilde,
                                Glyph::Colon,
                                Glyph::Dash,
                                Glyph::Dash,
                                Glyph::Plus,
                                Glyph::Dash,
                                Glyph::Tilde,
                                Glyph::Colon,
                                Glyph::Dash,
                                Glyph::Equals,
                            ],
                            1 => [
                                Glyph::Slash,
                                Glyph::Colon,
                                Glyph::Slash,
                                Glyph::Semi,
                                Glyph::Slash,
                                Glyph::Plus,
                                Glyph::Slash,
                                Glyph::Colon,
                                Glyph::Slash,
                                Glyph::X,
                                Glyph::Slash,
                                Glyph::Semi,
                            ],
                            2 => [
                                Glyph::Backslash,
                                Glyph::Colon,
                                Glyph::Backslash,
                                Glyph::Semi,
                                Glyph::Backslash,
                                Glyph::Plus,
                                Glyph::Backslash,
                                Glyph::Colon,
                                Glyph::Backslash,
                                Glyph::X,
                                Glyph::Backslash,
                                Glyph::Semi,
                            ],
                            _ => [
                                Glyph::Pipe,
                                Glyph::X,
                                Glyph::Colon,
                                Glyph::Plus,
                                Glyph::Pipe,
                                Glyph::Backslash,
                                Glyph::Colon,
                                Glyph::X,
                                Glyph::Pipe,
                                Glyph::Slash,
                                Glyph::Plus,
                                Glyph::Colon,
                            ],
                        };
                        let hsel = hash_u(
                            seed ^ (seg as u64).wrapping_mul(0x9E37_79B9),
                            (c as u64) * 131 + pat_idx as u64,
                        );
                        if hsel > lod.decor_t {
                            glyph = far_pat[pat_idx];
                        }
                    }
                    match glyph {
                        Glyph::Dot
                        | Glyph::Comma
                        | Glyph::Colon
                        | Glyph::Semi
                        | Glyph::Quote
                        | Glyph::Backtick => bright -= 0.05,
                        _ => bright += 0.02,
                    }
                } else if edge && nc >= 3 && side_lit < 0.0 {
                    bright = (bright.max(0.30) + 0.12).min(1.0);
                }
                let cell_tint = if tint == [0, 0, 0] {
                    tint
                } else {
                    let k = if prio == PRIO_ROOT { 0.75 } else { 0.70 };
                    [
                        (tint[0] as f32 * k) as i16,
                        (tint[1] as f32 * k) as i16,
                        (tint[2] as f32 * k) as i16,
                    ]
                };
                let tone = (base_tone * (0.50 + 0.50 * bright.clamp(0.0, 1.0))).clamp(0.16, 1.0);
                self.write_cell(
                    col, row, prio, glyph, tone, alpha, true, cell_tint, 0.0, 0.0,
                );
            }
        }
    }

    pub fn build(
        &mut self,
        scene: &Scene,
        cam_c: GP,
        zoom: f32,
        rect: Rect,
        _time: f32,
        lod: &Lod,
    ) {
        let huge_scene = scene.ribbons.len() > 120;
        let dens_t = if huge_scene && lod.zoom_rel < 1.3 {
            0.0
        } else {
            1.0 - lod.decor_t
        };
        let dens = 1.0 + 0.60 * dens_t;
        let cw = CELL_W / dens;
        let ch = CELL_H / dens;
        let ox = rect.left() - 2.0 * cw;
        let oy = rect.top() - 2.0 * ch;
        let cols = ((rect.width() + 4.0 * cw) / cw).ceil() as usize + 1;
        let rows = ((rect.height() + 4.0 * ch) / ch).ceil() as usize + 1;
        let n = cols * rows;
        self.cols = cols;
        self.rows = rows;
        self.cw = cw;
        self.ch = ch;
        self.ox = ox;
        self.oy = oy;
        self.rect = rect;
        self.cells.resize(n, Cell::default());
        self.cells.fill(Cell::default());
        self.field.resize(n, 0.0);
        self.field.fill(0.0);
        self.field_pad.resize(n, 0);
        self.field_pad.fill(0);
        let seed = scene.seed;
        let hw = rect.width() * 0.5 / zoom;
        let hh = rect.height() * 0.5 / zoom;
        let margin = 70.0 / zoom;
        let vx0 = cam_c.x - hw - margin;
        let vx1 = cam_c.x + hw + margin;
        let vy0 = cam_c.y - hh - margin;
        let vy1 = cam_c.y + hh + margin;
        let huge = scene.ribbons.len() > 120;
        let max_level = if lod.zoom_rel < 1.25 && huge { 3 } else { 9 };

        // 1. Roots: branching character strokes.
        for (ri, root) in scene.roots.iter().enumerate() {
            if root.max.x < vx0
                || root.min.x > vx1
                || root.max.y < vy0
                || root.min.y > vy1
                || lod.zoom_rel < root.lod_min
            {
                continue;
            }
            self.stamp_ribbon(
                root,
                PRIO_ROOT,
                0.98,
                1.0,
                cam_c,
                zoom,
                rect,
                seed ^ (ri as u64).wrapping_mul(0x9E37),
                lod,
                [-1, 1, -3],
            );
        }

        // 2. Wood: trunk, limbs, boughs, and twigs (twigs fade in from medium zoom).
        let twig_a = lod.twig_t;
        for (ri, ribbon) in scene.ribbons.iter().enumerate() {
            if ribbon.level > max_level
                || lod.zoom_rel < ribbon.lod_min
                || ribbon.max.x < vx0
                || ribbon.min.x > vx1
                || ribbon.max.y < vy0
                || ribbon.min.y > vy1
            {
                continue;
            }
            let (prio, tone, alpha) = match ribbon.role {
                WoodRole::Trunk => (PRIO_TRUNK, 1.0, 1.0),
                WoodRole::Limb => (PRIO_LIMB, 0.98, 1.0),
                WoodRole::Bough => (PRIO_BOUGH, 0.80, 1.0),
                WoodRole::Twig => (PRIO_TWIG, 0.80, twig_a),
            };
            if ribbon.role == WoodRole::Twig && twig_a <= 0.012 {
                continue;
            }
            self.stamp_ribbon(
                ribbon,
                prio,
                tone * ribbon.shade,
                alpha,
                cam_c,
                zoom,
                rect,
                seed ^ 0x51A7 ^ (ri as u64).wrapping_mul(131),
                lod,
                match ribbon.role {
                    WoodRole::Trunk | WoodRole::Limb => [8, 2, -4],
                    _ => [5, 2, -3],
                },
            );
        }

        // 3. Canopy glyph field: irregular lobes, tonal clusters, negative space.
        let mut active: Vec<usize> = Vec::new();
        let pad_stride = if scene.pads.len() > 90 && lod.zoom_rel < 1.35 {
            (scene.pads.len() / 90).max(1)
        } else {
            1
        };
        for (pi, pad) in scene.pads.iter().enumerate() {
            if pad.center.x + pad.rx < vx0
                || pad.center.x - pad.rx > vx1
                || pad.center.y + pad.ry < vy0
                || pad.center.y - pad.ry > vy1
            {
                continue;
            }
            if pad_stride > 1 && pad.level > 3 && pi % pad_stride != 0 {
                continue;
            }
            active.push(pi);
        }
        let sprout_scene = scene.dag.commits.len() < 10;
        self.lobes.clear();
        for &pi in &active {
            let pad = &scene.pads[pi];
            if sprout_scene {
                for _ in 0..5 {
                    self.lobes.push(Lobe {
                        cx: pad.center.x,
                        cy: pad.center.y,
                        rx: pad.rx,
                        ry: pad.ry,
                    });
                }
                continue;
            }
            for (li, &(bx, by, br)) in BASE_LOBES.iter().enumerate() {
                let hx = hash_u(seed, 9000 + pi as u64 * 37 + li as u64);
                let hy = hash_u(seed, 9500 + pi as u64 * 41 + li as u64);
                let hr = hash_u(seed, 9900 + pi as u64 * 13 + li as u64);
                let jr = 0.93 + 0.14 * hr;
                self.lobes.push(Lobe {
                    cx: pad.center.x + (bx + (hx - 0.5) * 0.10) * pad.rx,
                    cy: pad.center.y + (by + (hy - 0.5) * 0.10) * pad.ry,
                    rx: br * jr * pad.rx,
                    ry: br * jr * pad.ry * 1.10,
                });
            }
        }
        let (mut cmin_x, mut cmax_x, mut cmin_y, mut cmax_y) = (
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        );
        for pad in &scene.pads {
            cmin_x = cmin_x.min(pad.center.x - pad.rx);
            cmax_x = cmax_x.max(pad.center.x + pad.rx);
            cmin_y = cmin_y.min(pad.center.y - pad.ry);
            cmax_y = cmax_y.max(pad.center.y + pad.ry);
        }
        let (crown_cx, crown_cy, crown_rx, crown_ry) = if scene.pads.is_empty() {
            (0.0, -300.0, 1.0, 1.0)
        } else {
            (
                (cmin_x + cmax_x) * 0.5,
                (cmin_y + cmax_y) * 0.5,
                ((cmax_x - cmin_x) * 0.5).max(1.0),
                ((cmax_y - cmin_y) * 0.5).max(1.0),
            )
        };

        for (ai, _pi) in active.iter().enumerate() {
            let ls = &self.lobes[ai * 5..ai * 5 + 5];
            let mut wx0 = f32::INFINITY;
            let mut wx1 = f32::NEG_INFINITY;
            let mut wy0 = f32::INFINITY;
            let mut wy1 = f32::NEG_INFINITY;
            for l in ls {
                wx0 = wx0.min(l.cx - l.rx);
                wx1 = wx1.max(l.cx + l.rx);
                wy0 = wy0.min(l.cy - l.ry);
                wy1 = wy1.max(l.cy + l.ry);
            }
            let s0 = screen_of(GP::new(wx0, wy0), cam_c, zoom, rect);
            let s1 = screen_of(GP::new(wx1, wy1), cam_c, zoom, rect);
            let col0 = (((s0.x - self.ox) / self.cw).floor() as i32 - 1).max(0);
            let col1 = (((s1.x - self.ox) / self.cw).ceil() as i32 + 1).min(cols as i32 - 1);
            let row0 = (((s0.y - self.oy) / self.ch).floor() as i32 - 1).max(0);
            let row1 = (((s1.y - self.oy) / self.ch).ceil() as i32 + 1).min(rows as i32 - 1);
            for row in row0..=row1 {
                let cy = self.oy + (row as f32 + 0.5) * self.ch;
                let wy = cam_c.y + (cy - rect.center().y) / zoom;
                for col in col0..=col1 {
                    let idx = row as usize * cols + col as usize;
                    if self.cells[idx].prio != 0 {
                        continue;
                    }
                    let cx = self.ox + (col as f32 + 0.5) * self.cw;
                    let wx = cam_c.x + (cx - rect.center().x) / zoom;
                    let mut f = 0.0f32;
                    for l in ls {
                        let dx = (wx - l.cx) / l.rx;
                        let dy = (wy - l.cy) / l.ry;
                        if sprout_scene && l.rx > l.ry * 1.25 {
                            let d = dx.abs().powf(1.6) + dy.abs().powf(1.6);
                            if d < 1.0 {
                                let v = 1.0 - d.powf(1.0 / 1.6);
                                if v > f {
                                    f = v;
                                }
                            }
                        } else {
                            let d2 = dx * dx + dy * dy;
                            if d2 < 1.0 {
                                let v = 1.0 - d2.sqrt();
                                if v > f {
                                    f = v;
                                }
                            }
                        }
                    }
                    if f > self.field[idx] {
                        self.field[idx] = f;
                        self.field_pad[idx] = *_pi;
                    }
                }
            }
        }

        let decor = lod.decor_t;
        let age_t = ((scene.dag.commits.len() as f32 - 30.0) / 70.0).clamp(0.0, 1.0);
        let max_weight = scene
            .pads
            .iter()
            .map(|p| p.weight.max(0.0))
            .fold(1.0f32, f32::max)
            .max(2.0);
        let hole_cut = 0.68 - 0.45 * age_t;
        // Occupancy is zoom-independent: only glyph detail changes with zoom, never canopy volume.
        let edge_cut = -0.10f32 - 0.14 * age_t;
        let edge_noise = 0.12f32;
        for row in 0..rows {
            let cy = self.oy + (row as f32 + 0.5) * self.ch;
            let wy = cam_c.y + (cy - rect.center().y) / zoom;
            for col in 0..cols {
                let idx = row * cols + col;
                let f = self.field[idx];
                if f <= 0.01 || self.cells[idx].prio != 0 || f < edge_cut - 0.13 {
                    continue;
                }
                let cx = self.ox + (col as f32 + 0.5) * self.cw;
                let wx = cam_c.x + (cx - rect.center().x) / zoom;
                let qx = wx * 0.060 + 3.1;
                let qy = wy * 0.074 + 1.7;
                let n1 = vnoise(qx, qy);
                let n2 = vnoise(qx * 0.53 + 9.2, qy * 0.47 + 4.4);
                let n3 = vnoise(qx * 1.17 + 2.3, qy * 1.29 + 8.8);
                let (weight, branch) = scene
                    .pads
                    .get(self.field_pad[idx])
                    .map(|pad| (pad.weight.max(0.0), pad.branch))
                    .unwrap_or((1.0, 0));
                let wnorm = (weight.max(1.0).ln() / max_weight.ln())
                    .sqrt()
                    .clamp(0.0, 1.0);
                let shape = f + edge_noise * (n1 - 0.5) + (wnorm - 0.36) * 0.14;
                if shape < edge_cut {
                    continue;
                }
                if n2 < 0.01 && f < hole_cut {
                    continue;
                }
                let dxn = (wx - crown_cx) / crown_rx;
                let dyn_ = (wy - crown_cy) / crown_ry;
                let light = (-dxn * 0.62 - dyn_ * 0.68).clamp(-1.0, 1.0);
                let dens = (f * 0.82 + 0.22 * n2 + 0.10 * (n1 - 0.5)).clamp(0.0, 1.0);
                let t = (0.48 * dens + 0.26 * (0.5 + 0.5 * light) + 0.18 * n1 + 0.08 * n3)
                    .clamp(0.0, 1.0);
                let leaf_bright = 0.74 + 0.26 * wnorm;
                let tone = (0.40 + 0.60 * ((t - 0.20) / 0.62).clamp(0.0, 1.0))
                    * (1.0 - 0.12 * decor)
                    * leaf_bright;
                let alpha = (0.82 + 0.16 * wnorm) - 0.06 * decor;
                let tsel = ((t + 0.10 * (n3 - 0.5)).clamp(0.0, 1.0)) * (0.44 + 0.56 * decor);
                let set: &[Glyph] = if sprout_scene {
                    &SET_SPROUT
                } else if tsel < 0.34 {
                    &SET_A
                } else if tsel < 0.46 {
                    &SET_B
                } else if tsel < 0.58 {
                    &SET_C
                } else if tsel < 0.70 {
                    &SET_D
                } else if tsel < 0.82 {
                    &SET_E
                } else {
                    &SET_F
                };
                let var = ((col as u32).wrapping_mul(3)
                    ^ (row as u32).wrapping_mul(5)
                    ^ ((n3 * 17.0) as u32)) as usize;
                let glyph = set[var % set.len()];
                let tint_base = branch_tint(branch);
                let tint_k = 0.55 + 0.45 * wnorm;
                let tint = [
                    (tint_base[0] as f32 * tint_k) as i16,
                    (tint_base[1] as f32 * tint_k) as i16,
                    (tint_base[2] as f32 * tint_k) as i16,
                ];
                self.cells[idx] = Cell {
                    prio: PRIO_CANOPY,
                    glyph: glyph as u8,
                    tone: tone.clamp(0.14, 1.0),
                    alpha: alpha.clamp(0.0, 1.0),
                    tint,
                    dx: 0.0,
                    dy: 0.0,
                };
            }
        }

        // 4. Ground: mound contour, pebble glyphs and grass tufts.
        let g = &scene.ground;
        let contour_n = 56;
        let mut prev_cell: Option<(i32, i32)> = None;
        for i in 0..=contour_n {
            let a = PI * i as f32 / contour_n as f32;
            let wp = GP::new(
                g.base.x + g.rx * 0.94 * a.cos(),
                g.base.y - g.mound_ry * a.sin(),
            );
            let sp = screen_of(wp, cam_c, zoom, rect);
            let col = ((sp.x - self.ox) / self.cw - 0.5).round() as i32;
            let row = ((sp.y - self.oy) / self.ch - 0.5).round() as i32;
            if prev_cell == Some((col, row)) {
                continue;
            }
            prev_cell = Some((col, row));
            let edge_t = (a - PI * 0.5).abs();
            let glyph = if edge_t > 0.82 {
                Glyph::Dot
            } else if edge_t > 0.55 {
                Glyph::Dash
            } else {
                Glyph::Underscore
            };
            self.write_empty(col, row, PRIO_GROUND, glyph, 0.34, 0.80);
        }
        for peb in &g.pebbles {
            let sp = screen_of(peb.pos, cam_c, zoom, rect);
            let col = ((sp.x - self.ox) / self.cw - 0.5).round() as i32;
            let row = ((sp.y - self.oy) / self.ch - 0.5).round() as i32;
            let glyph = if peb.rx > 8.0 && peb.ry > 3.0 {
                Glyph::UpperO
            } else if peb.rx > 5.0 || peb.seed % 3 == 0 {
                Glyph::LowerO
            } else {
                Glyph::Dot
            };
            self.write_empty(col, row, PRIO_GROUND, glyph, 0.46 + peb.tone * 0.6, 0.72);
        }
        for blade in &g.grass {
            let sway = (_time * 1.05 + blade.phase).sin() * 2.2
                + (_time * 0.5 + blade.phase * 1.7).sin() * 1.1;
            let base_w = blade.base;
            let top_w = GP::new(base_w.x + blade.lean + sway, base_w.y - blade.height);
            let sb = screen_of(base_w, cam_c, zoom, rect);
            let st = screen_of(top_w, cam_c, zoom, rect);
            let len = sb.distance(st);
            if len < 2.0 {
                continue;
            }
            let steps = (len / (self.ch * 1.02)).round().clamp(1.0, 9.0) as usize;
            let dx = st.x - sb.x;
            let dy = st.y - sb.y;
            let slope = dx.abs() / (dy.abs() + 1e-4);
            let blade_tone = blade.tone * (0.88 + 0.12 * blade.tone);
            for k in 1..=steps {
                let fr = k as f32 / steps as f32;
                let p = Pos2::new(sb.x + dx * fr, sb.y + dy * fr);
                let col = ((p.x - self.ox) / self.cw - 0.5).round() as i32;
                let row = ((p.y - self.oy) / self.ch - 0.5).round() as i32;
                let glyph = if k == steps {
                    if slope < 0.35 {
                        Glyph::Quote
                    } else if dx > 0.0 {
                        Glyph::Slash
                    } else {
                        Glyph::Backslash
                    }
                } else if slope < 0.35 {
                    Glyph::Pipe
                } else if dx > 0.0 {
                    Glyph::Slash
                } else {
                    Glyph::Backslash
                };
                let a = if k == steps { 0.86 } else { 0.72 };
                self.write_empty(col, row, PRIO_GROUND, glyph, blade_tone, a);
            }
        }
    }

    pub fn draw_to<S: GlyphSink>(
        &self,
        sink: &mut S,
        lod: &Lod,
        time: f32,
        reduced: bool,
        reveal: f32,
    ) {
        let reveal = reveal.clamp(0.0, 1.0);
        for row in 0..self.rows {
            let cy0 = self.oy + (row as f32 + 0.5) * self.ch;
            for col in 0..self.cols {
                let cell = self.cells[row * self.cols + col];
                if cell.prio == 0 {
                    continue;
                }
                let local = if reveal >= 0.999 {
                    1.0
                } else {
                    let phase =
                        0.08 + 0.58 * ((self.rows - 1 - row) as f32 / self.rows.max(1) as f32);
                    let raw = ((reveal * 1.35 - phase) / 0.42).clamp(0.0, 1.0);
                    raw * raw * (3.0 - 2.0 * raw)
                };
                if local <= 0.001 {
                    continue;
                }
                let cx0 = self.ox + (col as f32 + 0.5) * self.cw;
                let (mut ox, mut oy) = (0.0f32, 0.0f32);
                if !reduced {
                    let amp = match cell.prio {
                        PRIO_CANOPY => 0.85 * (1.0 + 0.25 * lod.decor_t),
                        PRIO_TWIG => 0.30,
                        _ => 0.0,
                    };
                    if amp > 0.0 {
                        let phase = col as f32 * 0.37 + row as f32 * 0.23;
                        let sway = (time * 0.9 + phase).sin() * amp;
                        ox = sway;
                        oy = sway * 0.22;
                    }
                }
                let decor = lod.decor_t;
                let far_j = 1.0 - decor;
                let hk = (col as u64).wrapping_mul(0x9E37_79B9)
                    ^ (row as u64).wrapping_mul(0x85EB_CA6B)
                    ^ ((cell.glyph as u64) << 8);
                let mut scale = 0.86 + 0.14 * decor;
                let mut alpha = cell.alpha;
                if !reduced {
                    let pulse =
                        ((time * (1.1 + hash_u(hk, 53) * 0.8) + hash_u(hk, 59) * 8.0).sin() * 0.5
                            + 0.5)
                            .clamp(0.0, 1.0);
                    match cell.prio {
                        PRIO_CANOPY => {
                            alpha *= 0.86 + 0.14 * pulse;
                        }
                        PRIO_GROUND => {
                            alpha *= 0.90 + 0.10 * pulse;
                        }
                        _ => {}
                    }
                }
                scale *= 0.78 + 0.22 * local;
                alpha *= local;
                let jx = (hash_u(hk, 17) - 0.5) * self.cw * 0.30 * far_j;
                let jy = (hash_u(hk, 29) - 0.5) * self.ch * 0.26 * far_j
                    + (1.0 - local) * self.ch * 0.18;
                let thick = match cell.prio {
                    PRIO_CANOPY => 1.02 + 0.12 * decor,
                    PRIO_GROUND => 0.86 + 0.12 * decor,
                    PRIO_ROOT => 1.18 - 0.10 * (1.0 - decor),
                    PRIO_TWIG => 1.12 - 0.06 * (1.0 - decor),
                    PRIO_BOUGH => 1.18 - 0.10 * (1.0 - decor),
                    PRIO_LIMB => 1.30 + 0.10 * lod.close_t - 0.16 * (1.0 - decor),
                    PRIO_TRUNK => 1.42 + 0.10 * lod.close_t - 0.16 * (1.0 - decor),
                    _ => 1.0,
                };
                let (gw, gh) = if cell.prio == PRIO_CANOPY {
                    (self.cw * 1.02 * scale, self.ch * 0.98 * scale)
                } else {
                    (self.cw * 0.92 * scale, self.ch * 0.90 * scale)
                };
                let px = cx0 + cell.dx + ox + jx;
                let py = cy0 + cell.dy + oy + jy;
                let role = match cell.prio {
                    PRIO_CANOPY => GlyphRole::Leaf,
                    PRIO_GROUND => GlyphRole::Ground,
                    _ => GlyphRole::Wood,
                };
                draw_glyph_role_to(
                    sink,
                    role,
                    Glyph::from_u8(cell.glyph),
                    Pos2::new(px, py),
                    gw,
                    gh,
                    0.0,
                    cell.tone,
                    alpha,
                    thick,
                    cell.tint,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_mapping_and_noise_are_stable() {
        assert_eq!(Glyph::from_u8(Glyph::Star as u8), Glyph::Star);
        assert_eq!(Glyph::from_u8(250), Glyph::Dot);
        let a = vnoise(3.2, 7.4);
        assert!((0.0..=1.0).contains(&a));
        assert_eq!(a.to_bits(), vnoise(3.2, 7.4).to_bits());
        assert!((vnoise(3.2, 7.4) - vnoise(3.21, 7.4)).abs() < 0.05);
    }
}
