#![allow(dead_code)]
use std::f32::consts::TAU;
use std::ops::{Add, Mul, Sub};

use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke};

use super::canvas::CanvasCamera;
use super::tree_layout::{TreeBranchRoute, TreeLayout, TreeLayoutNode, TreePoint};

#[derive(Clone, Copy, Debug)]
struct GP {
    x: f32,
    y: f32,
}

impl GP {
    fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn len(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    fn normalized(self) -> Self {
        let length = self.len();
        if length <= f32::EPSILON {
            Self::new(0.0, 0.0)
        } else {
            self * (1.0 / length)
        }
    }
}

impl Add for GP {
    type Output = GP;
    fn add(self, other: GP) -> GP {
        GP::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for GP {
    type Output = GP;
    fn sub(self, other: GP) -> GP {
        GP::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for GP {
    type Output = GP;
    fn mul(self, other: f32) -> GP {
        GP::new(self.x * other, self.y * other)
    }
}

#[derive(Clone)]
struct Curve {
    points: Vec<GP>,
}

impl Curve {
    fn new(points: &[GP]) -> Self {
        Self {
            points: points.to_vec(),
        }
    }

    fn point(&self, t: f32) -> GP {
        let n = self.points.len().saturating_sub(1);
        if n == 0 {
            return self.points.first().copied().unwrap_or(GP::new(0.0, 0.0));
        }
        let scaled = t.clamp(0.0, 1.0) * n as f32;
        let index = (scaled.floor() as usize).min(n - 1);
        let u = scaled - index as f32;
        let p1 = self.points[index];
        let p2 = self.points[index + 1];
        let p0 = if index == 0 {
            p1 * 2.0 - p2
        } else {
            self.points[index - 1]
        };
        let p3 = if index + 2 >= self.points.len() {
            p2 * 2.0 - p1
        } else {
            self.points[index + 2]
        };
        let u2 = u * u;
        let u3 = u2 * u;
        let a = p1 * 2.0;
        let b = (p2 - p0) * u;
        let c = (p0 * 2.0 - p1 * 5.0 + p2 * 4.0 - p3) * u2;
        let d = (p1 * 3.0 - p0 - p2 * 3.0 + p3) * u3;
        (a + b + c + d) * 0.5
    }

    fn range(&self, t0: f32, t1: f32) -> Vec<GP> {
        let samples = 16usize;
        let mut length = 0.0;
        let mut prev = self.point(t0);
        for sample in 1..=samples {
            let t = t0 + (t1 - t0) * sample as f32 / samples as f32;
            let p = self.point(t);
            length += (p - prev).len();
            prev = p;
        }
        let steps = (length * 0.32).ceil().clamp(5.0, 40.0) as usize;
        (0..=steps)
            .map(|index| {
                let t = t0 + (t1 - t0) * index as f32 / steps as f32;
                self.point(t)
            })
            .collect()
    }
}

struct Bounds {
    min_x: f32,
    max_x: f32,
    min_y: f32,
    max_y: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Embryo,
    Sapling,
    Mature,
}

impl Stage {
    fn from_commits(count: usize) -> Self {
        if count <= 4 {
            Stage::Embryo
        } else if count <= 20 {
            Stage::Sapling
        } else {
            Stage::Mature
        }
    }
}

struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        Self { state: seed | 1 }
    }

    fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        (x >> 32) as u32
    }

    fn unit(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32
    }

    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.unit()
    }

    fn signed(&mut self) -> f32 {
        self.unit() * 2.0 - 1.0
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LeafStyle {
    Filled,
    Outlined,
    TwoTone,
}

#[derive(Clone)]
struct Leaf {
    base: GP,
    len: f32,
    width_ratio: f32,
    angle: f32,
    bend: f32,
    tone: u8,
    phase: f32,
    sway: f32,
    style: LeafStyle,
    vein: bool,
}

#[derive(Clone, Copy)]
enum SparkleKind {
    Star,
    Blossom,
    Dot,
}

#[derive(Clone)]
struct Sparkle {
    pos: GP,
    size: f32,
    phase: f32,
    tone: u8,
    kind: SparkleKind,
}

#[derive(Clone)]
struct FallingLeaf {
    start: GP,
    land_y: f32,
    len: f32,
    width_ratio: f32,
    bend: f32,
    tone: u8,
    phase: f32,
    period: f32,
    drift: f32,
    sway_amp: f32,
    cycles: f32,
    start_angle: f32,
    spin: f32,
}

#[derive(Clone)]
struct StrokeSpec {
    path: Vec<GP>,
    width_start: f32,
    width_end: f32,
    color: Color32,
}

#[derive(Clone, Copy)]
struct Pebble {
    pos: GP,
    radius: f32,
    tone: u8,
}

struct GroundDecor {
    fill: Vec<GP>,
    fill_color: Color32,
    ridge: StrokeSpec,
    roots: Vec<StrokeSpec>,
    grass: Vec<StrokeSpec>,
    pebbles: Vec<Pebble>,
}

#[derive(Clone, Copy)]
struct PerchedBird {
    anchor: GP,
    facing: f32,
    scale: f32,
    tone: u8,
    phase: f32,
}

#[derive(Clone, Copy)]
struct FlyingBird {
    kind: usize,
    phase: f32,
    span: f32,
    tone: u8,
    flap_speed: f32,
}

struct LeafCluster {
    anchor: GP,
    center: GP,
    rx: f32,
    ry: f32,
    count: usize,
    primary: bool,
    crown: bool,
    sprig: bool,
    fan_center: f32,
    fan_spread: f32,
    twig_count: usize,
    twig_len_min: f32,
    twig_len_max: f32,
}

fn extend_bounds(bounds: &mut Bounds, point: GP) {
    bounds.min_x = bounds.min_x.min(point.x);
    bounds.max_x = bounds.max_x.max(point.x);
    bounds.min_y = bounds.min_y.min(point.y);
    bounds.max_y = bounds.max_y.max(point.y);
}

fn leaf_center_local(len: f32, bend: f32, t: f32) -> (f32, f32) {
    let y = 4.0 * bend * len * t * (1.0 - t);
    (t * len, y)
}

fn leaf_normal_local(len: f32, bend: f32, t: f32) -> (f32, f32) {
    let dx = len;
    let dy = 4.0 * bend * len * (1.0 - 2.0 * t);
    let l = (dx * dx + dy * dy).sqrt().max(0.0001);
    (-dy / l, dx / l)
}

fn leaf_half_width(len: f32, width_ratio: f32, t: f32) -> f32 {
    if t <= 0.0 || t >= 1.0 {
        return 0.0;
    }
    let u = t.powf(0.82);
    (std::f32::consts::PI * u).sin().max(0.0).powf(0.86) * 0.5 * width_ratio * len
}

fn leaf_local_polygon(len: f32, width_ratio: f32, bend: f32, n: usize) -> Vec<(f32, f32)> {
    let mut pts = Vec::with_capacity(2 * n + 3);
    pts.push((0.0, 0.0));
    for i in 1..=n {
        let t = i as f32 / (n as f32 + 1.0);
        let (cx, cy) = leaf_center_local(len, bend, t);
        let (nx, ny) = leaf_normal_local(len, bend, t);
        let hw = leaf_half_width(len, width_ratio, t);
        pts.push((cx + nx * hw, cy + ny * hw));
    }
    pts.push((len, 0.0));
    for i in (1..=n).rev() {
        let t = i as f32 / (n as f32 + 1.0);
        let (cx, cy) = leaf_center_local(len, bend, t);
        let (nx, ny) = leaf_normal_local(len, bend, t);
        let hw = leaf_half_width(len, width_ratio, t);
        pts.push((cx - nx * hw, cy - ny * hw));
    }
    pts
}

fn xf_pos(base: Pos2, angle: f32, scale: f32, lx: f32, ly: f32) -> Pos2 {
    let (s, c) = angle.sin_cos();
    Pos2::new(
        base.x + (lx * c - ly * s) * scale,
        base.y + (lx * s + ly * c) * scale,
    )
}

fn xf_world(base: GP, angle: f32, lx: f32, ly: f32) -> GP {
    let (s, c) = angle.sin_cos();
    GP::new(base.x + lx * c - ly * s, base.y + lx * s + ly * c)
}

#[allow(clippy::too_many_arguments)]
fn draw_leaf_vein(
    painter: &Painter,
    base: Pos2,
    angle: f32,
    len: f32,
    bend: f32,
    t0: f32,
    t1: f32,
    color: Color32,
    width: f32,
) {
    let steps = if len < 18.0 {
        1
    } else if len < 32.0 {
        2
    } else {
        4
    };
    let points: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = t0 + (t1 - t0) * i as f32 / steps as f32;
            let (cx, cy) = leaf_center_local(len, bend, t);
            xf_pos(base, angle, 1.0, cx, cy)
        })
        .collect();
    painter.add(egui::Shape::line(points, Stroke::new(width, color)));
}

#[allow(clippy::too_many_arguments)]
fn draw_leaf_shape(
    painter: &Painter,
    base: Pos2,
    angle: f32,
    len: f32,
    width_ratio: f32,
    bend: f32,
    color: Color32,
    style: LeafStyle,
    line_width: f32,
    vein: Option<Color32>,
) {
    if len < 1.25 {
        return;
    }
    let n = if len < 15.0 {
        3
    } else if len < 28.0 {
        4
    } else {
        6
    };
    let local = leaf_local_polygon(len, width_ratio, bend, n);
    let poly: Vec<Pos2> = local
        .iter()
        .map(|&(lx, ly)| xf_pos(base, angle, 1.0, lx, ly))
        .collect();
    match style {
        LeafStyle::Filled => {
            painter.add(egui::Shape::convex_polygon(poly, color, Stroke::NONE));
            if let Some(v) = vein.filter(|_| len >= 5.2) {
                draw_leaf_vein(
                    painter,
                    base,
                    angle,
                    len,
                    bend,
                    0.14,
                    0.74,
                    v,
                    (line_width * 0.62).max(0.45),
                );
            }
        }
        LeafStyle::TwoTone => {
            let base_color = Color32::from_rgba_unmultiplied(
                color.r().saturating_sub(30),
                color.g().saturating_sub(30),
                color.b().saturating_sub(30),
                color.a(),
            );
            painter.add(egui::Shape::convex_polygon(
                poly.clone(),
                base_color,
                Stroke::NONE,
            ));
            let mut lit: Vec<(f32, f32)> = Vec::with_capacity(2 * n + 2);
            lit.push(local[0]);
            lit.extend_from_slice(&local[1..=n + 1]);
            for i in (1..=n).rev() {
                let t = i as f32 / (n as f32 + 1.0);
                lit.push(leaf_center_local(len, bend, t));
            }
            let lit_poly: Vec<Pos2> = lit
                .iter()
                .map(|&(lx, ly)| xf_pos(base, angle, 1.0, lx, ly))
                .collect();
            painter.add(egui::Shape::convex_polygon(lit_poly, color, Stroke::NONE));
            if let Some(v) = vein.filter(|_| len >= 5.2) {
                draw_leaf_vein(
                    painter,
                    base,
                    angle,
                    len,
                    bend,
                    0.12,
                    0.80,
                    v,
                    (line_width * 0.66).max(0.45),
                );
            }
        }
        LeafStyle::Outlined => {
            painter.add(egui::Shape::convex_polygon(
                poly,
                Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 54),
                Stroke::NONE,
            ));
            if let Some(v) = vein.filter(|_| len >= 5.2) {
                draw_leaf_vein(
                    painter,
                    base,
                    angle,
                    len,
                    bend,
                    0.10,
                    0.86,
                    v,
                    (line_width * 0.7).max(0.45),
                );
            }
        }
    }
}

fn random_leaf(
    rng: &mut Rng,
    base: GP,
    angle: f32,
    len_min: f32,
    len_max: f32,
    size_factor: f32,
    tone_boost: f32,
) -> Leaf {
    let len = rng.range(len_min, len_max) * size_factor;
    let width_ratio = rng.range(0.42, 0.66);
    let bend = rng.signed() * 0.16;
    let style_roll = rng.unit();
    let (style, tone) = if style_roll < 0.26 {
        (LeafStyle::Outlined, rng.range(156.0, 216.0) as u8)
    } else {
        let tone_roll = rng.unit();
        let mut t = if tone_roll < 0.52 {
            rng.range(68.0, 122.0)
        } else if tone_roll < 0.84 {
            rng.range(128.0, 172.0)
        } else {
            rng.range(176.0, 212.0)
        };
        t = (t + tone_boost).clamp(56.0, 220.0);
        if rng.unit() < 0.42 {
            (LeafStyle::TwoTone, (t + 8.0).min(226.0) as u8)
        } else {
            (LeafStyle::Filled, t as u8)
        }
    };
    Leaf {
        base,
        len,
        width_ratio,
        angle,
        bend,
        tone,
        phase: rng.range(0.0, TAU),
        sway: rng.range(0.70, 1.12),
        style,
        vein: rng.unit() < 0.76,
    }
}

fn add_cluster_sprig(
    rng: &mut Rng,
    leaves: &mut Vec<Leaf>,
    twigs: &mut Vec<StrokeSpec>,
    cluster: &LeafCluster,
    size_factor: f32,
    tone_boost: f32,
    k: f32,
) {
    let before = leaves.len();
    for twig_index in 0..cluster.twig_count {
        let u = if cluster.twig_count <= 1 {
            0.0
        } else {
            twig_index as f32 / (cluster.twig_count - 1) as f32 * 2.0 - 1.0
        };
        let angle = cluster.fan_center + cluster.fan_spread * u + rng.range(-0.09, 0.09);
        let len = rng.range(cluster.twig_len_min, cluster.twig_len_max)
            * if cluster.sprig { 0.92 } else { 1.0 };
        let dir = GP::new(angle.cos(), angle.sin());
        let perp = GP::new(-dir.y, dir.x);
        let bend = rng.signed() * len * 0.22;
        let lift = if cluster.crown {
            len * 0.03
        } else if cluster.sprig {
            len * 0.08
        } else {
            len * 0.10
        };
        let p0 = cluster.anchor + dir * (1.0 * k);
        let p1 = cluster.anchor + dir * (len * 0.34) + perp * bend;
        let p2 =
            cluster.anchor + dir * (len * 0.70) + perp * (bend * 0.55) + GP::new(0.0, -lift * 0.55);
        let p3 = cluster.anchor + dir * len + GP::new(0.0, -lift);
        let curve = Curve::new(&[p0, p1, p2, p3]);
        let path = curve.range(0.0, 1.0);
        let width_start = if cluster.sprig {
            1.15
        } else if cluster.crown {
            1.7
        } else if cluster.primary {
            2.1
        } else {
            1.45
        } * k;
        twigs.push(StrokeSpec {
            path,
            width_start,
            width_end: 0.42 * k,
            color: gray(rng.range(80.0, 110.0) as u8),
        });
        let mut ts = vec![0.36f32, 0.58, 0.80, 1.0];
        if rng.unit() < 0.58 {
            ts.push(0.47);
        }
        ts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        for (j, &t) in ts.iter().enumerate() {
            let p = curve.point(t);
            let ahead = curve.point((t + 0.03).min(1.0));
            let behind = curve.point((t - 0.03).max(0.0));
            let tangent = (ahead - behind).normalized();
            let tangent_angle = tangent.y.atan2(tangent.x);
            let (leaf_angle, len_min, len_max) = if t > 0.995 {
                (tangent_angle + rng.range(-0.34, 0.34), 9.6 * k, 14.6 * k)
            } else {
                let side_sign = if j % 2 == 0 { 1.0 } else { -1.0 };
                (
                    tangent_angle + side_sign * rng.range(0.62, 1.0),
                    8.2 * k,
                    13.6 * k,
                )
            };
            let base = p + tangent * (0.25 * size_factor * k);
            leaves.push(random_leaf(
                rng,
                base,
                leaf_angle,
                len_min,
                len_max,
                size_factor,
                tone_boost,
            ));
        }
    }
    let produced = leaves.len() - before;
    let remaining = cluster.count.saturating_sub(produced);
    for _ in 0..remaining {
        let theta = rng.range(0.0, TAU);
        let r = rng.unit().sqrt();
        let base = GP::new(
            cluster.center.x + theta.cos() * r * cluster.rx,
            cluster.center.y + theta.sin() * r * cluster.ry,
        );
        let angle = theta + rng.range(-0.85, 0.85);
        leaves.push(random_leaf(
            rng,
            base,
            angle,
            8.6 * k,
            14.2 * k,
            size_factor,
            tone_boost,
        ));
    }
}

fn gray(tone: u8) -> Color32 {
    Color32::from_rgb(tone, tone, tone)
}

#[allow(clippy::too_many_arguments)]
fn draw_edge_pass(
    painter: &Painter,
    points: &[Pos2],
    total: f32,
    width_start: f32,
    width_end: f32,
    zoom: f32,
    color: Color32,
    extra_width: f32,
    glow: bool,
) {
    let mut walked = 0.0f32;
    for pair in points.windows(2) {
        let delta = pair[1] - pair[0];
        let segment = delta.length();
        if segment <= 0.0001 {
            continue;
        }
        let t = (walked + segment * 0.5) / total;
        let base_width = ((width_start + (width_end - width_start) * t) * zoom).max(0.55);
        let full_width = (base_width + extra_width * zoom).max(0.55);
        painter.line_segment([pair[0], pair[1]], Stroke::new(full_width, color));
        if !glow {
            let radius = full_width * 0.5;
            painter.circle_filled(pair[0], radius, color);
            painter.circle_filled(pair[1], radius, color);
        }
        walked += segment;
    }
}

fn draw_world_stroke(
    painter: &Painter,
    camera: &Camera,
    rect: Rect,
    path: &[GP],
    width_start: f32,
    width_end: f32,
    color: Color32,
) {
    let points: Vec<Pos2> = path
        .iter()
        .map(|point| camera.world_to_screen(*point, rect))
        .collect();
    if points.len() < 2 {
        return;
    }
    let mut total = 0.0f32;
    for pair in points.windows(2) {
        total += (pair[1] - pair[0]).length();
    }
    if total <= 0.001 {
        return;
    }
    draw_edge_pass(
        painter,
        &points,
        total,
        width_start,
        width_end,
        camera.zoom,
        color,
        0.0,
        false,
    );
}

fn draw_ground(painter: &Painter, camera: &Camera, rect: Rect, ground: &GroundDecor, time: f32) {
    let fill_points: Vec<Pos2> = ground
        .fill
        .iter()
        .map(|point| camera.world_to_screen(*point, rect))
        .collect();
    if fill_points.len() >= 3 {
        painter.add(egui::Shape::convex_polygon(
            fill_points,
            ground.fill_color,
            Stroke::NONE,
        ));
    }
    draw_world_stroke(
        painter,
        camera,
        rect,
        &ground.ridge.path,
        ground.ridge.width_start,
        ground.ridge.width_end,
        ground.ridge.color,
    );
    for root in &ground.roots {
        draw_world_stroke(
            painter,
            camera,
            rect,
            &root.path,
            root.width_start,
            root.width_end,
            root.color,
        );
    }
    for pebble in &ground.pebbles {
        let screen = camera.world_to_screen(pebble.pos, rect);
        let radius = (pebble.radius * camera.zoom).max(0.65);
        painter.circle_filled(screen, radius, gray(pebble.tone));
    }
    for (index, blade) in ground.grass.iter().enumerate() {
        if blade.path.len() < 2 {
            continue;
        }
        let base_y = blade.path[0].y;
        let height = (base_y - blade.path[blade.path.len() - 1].y).abs().max(1.0);
        let phase = index as f32 * 0.83 + blade.path[0].x * 0.017;
        let sway = (time * 1.45 + phase).sin() * 0.15 + (time * 0.63 + phase * 1.7).sin() * 0.07;
        let count = blade.path.len();
        let path: Vec<GP> = blade
            .path
            .iter()
            .enumerate()
            .map(|(step, point)| {
                let t = step as f32 / (count - 1) as f32;
                GP::new(point.x + sway * height * t * t, point.y)
            })
            .collect();
        draw_world_stroke(
            painter,
            camera,
            rect,
            &path,
            blade.width_start,
            blade.width_end,
            blade.color,
        );
    }
}

fn draw_leaves(painter: &Painter, camera: &Camera, rect: Rect, leaves: &[Leaf], time: f32) {
    let zoom = camera.zoom;
    let line_width = (0.92 * zoom).clamp(0.58, 1.8);
    for leaf in leaves {
        let base = camera.world_to_screen(leaf.base, rect);
        if !rect.expand(44.0).contains(base) {
            continue;
        }
        let wind = (time * 0.55 + leaf.base.x * 0.012 + leaf.base.y * 0.006).sin();
        let angle = leaf.angle
            + leaf.sway
                * (0.050 * (time * 0.85 + leaf.phase).sin()
                    + 0.028 * (time * 0.37 + leaf.phase * 1.7).sin()
                    + 0.040 * wind);
        let len = leaf.len * zoom;
        if len < 1.15 {
            continue;
        }
        let color = gray(leaf.tone);
        let vein = match leaf.style {
            LeafStyle::Outlined => {
                if len >= 5.2 {
                    Some(Color32::from_rgba_unmultiplied(
                        leaf.tone, leaf.tone, leaf.tone, 128,
                    ))
                } else {
                    None
                }
            }
            LeafStyle::TwoTone => {
                if leaf.vein && len >= 5.6 {
                    Some(Color32::from_rgba_unmultiplied(11, 15, 12, 172))
                } else {
                    None
                }
            }
            LeafStyle::Filled => {
                if leaf.vein && len >= 6.4 {
                    Some(Color32::from_rgba_unmultiplied(11, 15, 12, 150))
                } else {
                    None
                }
            }
        };
        draw_leaf_shape(
            painter,
            base,
            angle,
            len,
            leaf.width_ratio,
            leaf.bend,
            color,
            leaf.style,
            line_width,
            vein,
        );
    }
}

fn draw_sparkles(painter: &Painter, camera: &Camera, rect: Rect, sparkles: &[Sparkle], time: f32) {
    let zoom = camera.zoom;
    for sparkle in sparkles {
        let pos = camera.world_to_screen(sparkle.pos, rect);
        if !rect.expand(18.0).contains(pos) {
            continue;
        }
        let pulse = 0.70 + 0.30 * (time * 0.9 + sparkle.phase).sin();
        let alpha = (pulse * 255.0).clamp(0.0, 255.0) as u8;
        let color =
            Color32::from_rgba_unmultiplied(sparkle.tone, sparkle.tone, sparkle.tone, alpha);
        let radius = (sparkle.size * zoom * (0.82 + 0.18 * pulse)).max(1.0);
        match sparkle.kind {
            SparkleKind::Star => {
                let long = radius * 1.5;
                let short = radius * 0.62;
                let width = (0.85 * zoom).clamp(0.55, 1.5);
                painter.line_segment(
                    [
                        Pos2::new(pos.x - long, pos.y),
                        Pos2::new(pos.x + long, pos.y),
                    ],
                    Stroke::new(width, color),
                );
                painter.line_segment(
                    [
                        Pos2::new(pos.x, pos.y - long),
                        Pos2::new(pos.x, pos.y + long),
                    ],
                    Stroke::new(width, color),
                );
                let diag = short * 0.7;
                let width2 = (0.62 * zoom).clamp(0.45, 1.1);
                for &(sx, sy) in &[(1.0f32, 1.0f32), (1.0, -1.0)] {
                    painter.line_segment(
                        [
                            Pos2::new(pos.x - short * sx, pos.y - short * sy),
                            Pos2::new(pos.x + short * sx, pos.y + short * sy),
                        ],
                        Stroke::new(width2, color),
                    );
                }
                let _ = diag;
                painter.circle_filled(pos, (width * 1.05).max(0.6), color);
            }
            SparkleKind::Blossom => {
                let petal_color = Color32::from_rgba_unmultiplied(
                    sparkle.tone,
                    sparkle.tone,
                    sparkle.tone,
                    alpha,
                );
                for i in 0..5 {
                    let angle = i as f32 / 5.0 * TAU + sparkle.phase * 0.3;
                    let center = Pos2::new(
                        pos.x + angle.cos() * radius * 1.05,
                        pos.y + angle.sin() * radius * 1.05,
                    );
                    painter.circle_filled(center, (radius * 0.62).max(0.55), petal_color);
                }
                painter.circle_filled(
                    pos,
                    (radius * 0.48).max(0.5),
                    Color32::from_rgba_unmultiplied(248, 248, 242, alpha),
                );
            }
            SparkleKind::Dot => {
                painter.circle_filled(pos, (radius * 0.72).max(0.55), color);
            }
        }
    }
}

fn draw_falling_leaves(
    painter: &Painter,
    camera: &Camera,
    rect: Rect,
    falling: &[FallingLeaf],
    time: f32,
) {
    let zoom = camera.zoom;
    for leaf in falling {
        let u = ((time / leaf.period) + leaf.phase).rem_euclid(1.0);
        let envelope = (std::f32::consts::PI * u).sin().max(0.0);
        let wind = 0.78 + 0.22 * (time * 0.31 + leaf.phase * 5.0).sin();
        let sway = (u * TAU * leaf.cycles + leaf.phase * TAU * 2.7).sin();
        let x =
            leaf.start.x + leaf.drift * u * wind + leaf.sway_amp * (0.32 + 0.68 * envelope) * sway;
        let y = leaf.start.y + (leaf.land_y - leaf.start.y) * u.powf(1.12);
        let angle = leaf.start_angle
            + leaf.spin * (u * 2.5 + 0.35 * (u * TAU * 1.55 + leaf.phase * 4.0).sin())
            + 0.20 * (time * 0.8 + leaf.phase * 6.0).sin();
        let fade_in = (u / 0.10).min(1.0);
        let fade_out = ((1.0 - u) / 0.14).min(1.0);
        let fade = fade_in.min(fade_out).clamp(0.0, 1.0);
        if fade <= 0.10 {
            continue;
        }
        let base = camera.world_to_screen(GP::new(x, y), rect);
        if !rect.expand(30.0).contains(base) {
            continue;
        }
        let len = leaf.len * zoom;
        if len < 1.2 {
            continue;
        }
        let alpha = (fade.clamp(0.0, 1.0) * 255.0) as u8;
        let color = Color32::from_rgba_unmultiplied(leaf.tone, leaf.tone, leaf.tone, alpha);
        let line_width = (0.8 * zoom).clamp(0.5, 1.4);
        let flutter = 0.58 + 0.42 * (time * 1.7 + leaf.phase * 6.0).sin().abs();
        draw_leaf_shape(
            painter,
            base,
            angle,
            len,
            leaf.width_ratio * flutter,
            leaf.bend,
            color,
            LeafStyle::Filled,
            line_width,
            None,
        );
    }
}

fn positive_winding(mut pts: Vec<Pos2>) -> Vec<Pos2> {
    let n = pts.len();
    if n < 3 {
        return pts;
    }
    let mut area = 0.0f32;
    for i in 0..n {
        let a = pts[i];
        let b = pts[(i + 1) % n];
        area += a.x * b.y - b.x * a.y;
    }
    if area < 0.0 {
        pts.reverse();
    }
    pts
}

fn ellipse_points(cx: f32, cy: f32, rx: f32, ry: f32, rot: f32, n: usize) -> Vec<(f32, f32)> {
    let (s, c) = rot.sin_cos();
    (0..n)
        .map(|i| {
            let a = i as f32 / n as f32 * TAU;
            let x = a.cos() * rx;
            let y = a.sin() * ry;
            (cx + x * c - y * s, cy + x * s + y * c)
        })
        .collect()
}

fn draw_perched_bird(
    painter: &Painter,
    camera: &Camera,
    rect: Rect,
    bird: &PerchedBird,
    time: f32,
) {
    let anchor = camera.world_to_screen(bird.anchor, rect);
    if !rect.expand(36.0).contains(anchor) {
        return;
    }
    let unit = bird.scale * camera.zoom;
    if unit < 0.45 {
        return;
    }
    let ox = anchor.x;
    let oy = anchor.y;
    let facing = bird.facing;
    let pt = |x: f32, y: f32| Pos2::new(ox + x * facing * unit, oy - y * unit);
    let bob = (time * 0.72 + bird.phase).sin() * 0.35;
    let hal_w = (1.15 * camera.zoom).clamp(0.8, 1.8);
    let hal_c = Color32::from_rgba_unmultiplied(11, 15, 12, 235);
    let fill = |pts: Vec<(f32, f32)>, y_off: f32, color: Color32| {
        let screen: Vec<Pos2> = pts.into_iter().map(|(x, y)| pt(x, y + y_off)).collect();
        painter.add(egui::Shape::convex_polygon(
            positive_winding(screen),
            color,
            Stroke::new(hal_w * 0.72, hal_c),
        ));
    };
    let body_color = gray(bird.tone);
    let tail_color = gray(bird.tone.saturating_sub(26));
    let wing_color = gray(bird.tone.saturating_sub(70));
    let beak_color = gray((bird.tone as u16 + 16).min(244) as u8);

    // Tail with a gentle twitch.
    let twitch = (time * 1.55 + bird.phase).sin() * 0.07;
    let (ts, tc) = twitch.sin_cos();
    let tail_root_x = -3.2f32;
    let tail_root_y = 5.1f32;
    let tail_local = [(-0.3f32, 0.3f32), (-6.8, -1.7), (-6.2, -0.2), (-0.5, 1.6)];
    let tail_pts: Vec<(f32, f32)> = tail_local
        .iter()
        .map(|&(dx, dy)| {
            let x = dx * tc - dy * ts;
            let y = dx * ts + dy * tc;
            (tail_root_x + x, tail_root_y + y)
        })
        .collect();
    fill(tail_pts, bob, tail_color);

    fill(
        ellipse_points(-0.2, 5.3, 4.1, 3.05, -0.16, 18),
        bob,
        body_color,
    );
    let head = pt(2.55, 8.8 + bob);
    painter.circle_filled(head, 2.38 * unit + hal_w * 0.72, hal_c);
    painter.circle_filled(head, 2.38 * unit, body_color);

    fill(
        vec![(4.45, 9.22), (7.15, 8.25), (4.62, 8.12)],
        bob,
        beak_color,
    );
    fill(
        ellipse_points(-0.85, 5.45, 3.0, 1.42, 0.27, 14),
        bob,
        wing_color,
    );
    // Two feather strokes on the wing.
    let feather = Stroke::new(
        (0.68 * camera.zoom).clamp(0.45, 1.2),
        Color32::from_rgba_unmultiplied(11, 15, 12, 150),
    );
    painter.line_segment([pt(-2.2, 5.45 + bob), pt(0.75, 5.9 + bob)], feather);
    painter.line_segment([pt(-2.0, 5.05 + bob), pt(0.45, 5.35 + bob)], feather);
    painter.circle_filled(
        pt(3.36, 9.28 + bob),
        (0.44 * unit).max(0.65),
        super::background(),
    );

    let leg_color = gray(bird.tone.saturating_sub(52));
    let leg_width = (0.82 * unit).max(0.6);
    let leg_stroke = Stroke::new(leg_width, leg_color);
    let leg_a = pt(-0.95, 2.72 + bob);
    let leg_b = pt(0.45, 2.72 + bob);
    let foot_a = pt(-0.95, 0.15);
    let foot_b = pt(0.45, 0.15);
    painter.line_segment([leg_a, foot_a], leg_stroke);
    painter.line_segment([leg_b, foot_b], leg_stroke);
    painter.line_segment([foot_a, pt(-1.85, 0.02)], leg_stroke);
    painter.line_segment([foot_a, pt(-0.18, 0.02)], leg_stroke);
    painter.line_segment([foot_b, pt(-0.28, 0.02)], leg_stroke);
    painter.line_segment([foot_b, pt(1.15, 0.02)], leg_stroke);
}

struct LocalXf {
    origin: Pos2,
    cos: f32,
    sin: f32,
    scale: f32,
}

impl LocalXf {
    fn new(origin: Pos2, angle: f32, scale: f32) -> Self {
        let (sin, cos) = angle.sin_cos();
        Self {
            origin,
            cos,
            sin,
            scale,
        }
    }

    fn p(&self, x: f32, y: f32) -> Pos2 {
        let sx = x * self.scale;
        let sy = y * self.scale;
        Pos2::new(
            self.origin.x + sx * self.cos - sy * self.sin,
            self.origin.y + sx * self.sin + sy * self.cos,
        )
    }
}

fn lens_polygon(base: (f32, f32), tip: (f32, f32), bend: f32, width_ratio: f32) -> Vec<(f32, f32)> {
    let dx = tip.0 - base.0;
    let dy = tip.1 - base.1;
    let len = (dx * dx + dy * dy).sqrt().max(0.0001);
    let dir = (dx / len, dy / len);
    let nrm = (-dir.1, dir.0);
    let n = 7usize;
    let center = |t: f32| -> (f32, f32, f32) {
        let off = 4.0 * bend * len * t * (1.0 - t);
        (
            base.0 + dir.0 * t * len + nrm.0 * off,
            base.1 + dir.1 * t * len + nrm.1 * off,
            (std::f32::consts::PI * t).sin().max(0.0).powf(0.82) * 0.5 * width_ratio * len,
        )
    };
    let mut pts = Vec::with_capacity(2 * n + 3);
    pts.push(base);
    for i in 1..=n {
        let t = i as f32 / (n as f32 + 1.0);
        let (cx, cy, hw) = center(t);
        pts.push((cx + nrm.0 * hw, cy + nrm.1 * hw));
    }
    pts.push(tip);
    for i in (1..=n).rev() {
        let t = i as f32 / (n as f32 + 1.0);
        let (cx, cy, hw) = center(t);
        pts.push((cx - nrm.0 * hw, cy - nrm.1 * hw));
    }
    pts
}

fn draw_flying_bird(
    painter: &Painter,
    camera: &Camera,
    rect: Rect,
    bird: &FlyingBird,
    time: f32,
    center: GP,
    k: f32,
) {
    let pos = flying_pos(bird.kind, time, center, k);
    let before = flying_pos(bird.kind, time - 0.035, center, k);
    let after = flying_pos(bird.kind, time + 0.035, center, k);
    let vx = after.x - before.x;
    let vy = after.y - before.y;
    let facing = if vx >= 0.0 { 1.0f32 } else { -1.0f32 };
    let tilt = facing * (vy / (vx.abs() + 80.0 * k)).clamp(-0.55, 0.55) * 0.62;
    let screen = camera.world_to_screen(pos, rect);
    if !rect.expand(56.0).contains(screen) {
        return;
    }
    let scale = (bird.span * camera.zoom).max(3.2);
    let xf = LocalXf::new(screen, tilt, scale);
    let map_pts = |pts: &[(f32, f32)]| -> Vec<Pos2> {
        let screen_pts: Vec<Pos2> = pts.iter().map(|&(x, y)| xf.p(x * facing, y)).collect();
        positive_winding(screen_pts)
    };
    let flap = time * bird.flap_speed + bird.phase;
    let halo = Stroke::new(
        (1.25 * camera.zoom).clamp(0.8, 2.0),
        Color32::from_rgba_unmultiplied(11, 15, 12, 232),
    );
    let body_color = gray(bird.tone);
    let wing_color = gray(bird.tone.saturating_sub(10));
    let wing_inner = gray(bird.tone.saturating_sub(42));
    let far_wing = gray(bird.tone.saturating_sub(62));
    let tail_color = gray(bird.tone.saturating_sub(26));
    let beak_color = gray((bird.tone as u16 + 12).min(248) as u8);

    // Far wing.
    let up_far = 0.5 + 0.50 * (flap + 0.8).sin();
    let far_tip = (-0.36 - 0.22 * up_far, -0.20 - 0.74 * up_far);
    let far = lens_polygon((-0.02, -0.05), far_tip, 0.18, 0.50);
    painter.add(egui::Shape::convex_polygon(map_pts(&far), far_wing, halo));

    // Forked swallow tail.
    let upper_tail = lens_polygon((-0.34, 0.11), (-1.00, -0.02), -0.24, 0.30);
    painter.add(egui::Shape::convex_polygon(
        map_pts(&upper_tail),
        tail_color,
        halo,
    ));
    let lower_tail = lens_polygon((-0.34, 0.17), (-0.96, 0.44), 0.22, 0.30);
    painter.add(egui::Shape::convex_polygon(
        map_pts(&lower_tail),
        tail_color,
        halo,
    ));

    // Body and head.
    let body = ellipse_points(0.0, 0.12, 0.52, 0.19, -0.04, 18);
    painter.add(egui::Shape::convex_polygon(
        map_pts(&body),
        body_color,
        halo,
    ));
    let head = ellipse_points(0.43, 0.02, 0.165, 0.145, 0.0, 12);
    painter.add(egui::Shape::convex_polygon(
        map_pts(&head),
        body_color,
        halo,
    ));
    painter.add(egui::Shape::convex_polygon(
        map_pts(&[(0.55, -0.06), (0.82, 0.015), (0.55, 0.085)]),
        beak_color,
        halo,
    ));
    let eye = xf.p(0.47 * facing, 0.0);
    painter.circle_filled(eye, (0.042 * scale).clamp(0.65, 1.8), super::background());

    // Near wing, raised and lowered smoothly with the wind.
    let up_main = 0.5 + 0.55 * flap.sin();
    let tip = (-0.42 - 0.25 * up_main, -0.10 - 0.98 * up_main);
    let wing = lens_polygon((0.05, -0.04), tip, 0.22, 0.62);
    painter.add(egui::Shape::convex_polygon(
        map_pts(&wing),
        wing_color,
        halo,
    ));
    let inner = lens_polygon((0.02, -0.03), (tip.0 * 0.84, tip.1 * 0.84), 0.22, 0.34);
    painter.add(egui::Shape::convex_polygon(
        map_pts(&inner),
        wing_inner,
        Stroke::NONE,
    ));
}

fn push_sparkle(
    sparkles: &mut Vec<Sparkle>,
    rng: &mut Rng,
    cluster: &LeafCluster,
    size_scale: f32,
    k: f32,
) {
    let theta = rng.range(0.0, TAU);
    let r = rng.range(0.20, 0.95);
    let pos = GP::new(
        cluster.center.x + theta.cos() * cluster.rx * r,
        cluster.center.y + theta.sin() * cluster.ry * r,
    );
    let roll = rng.unit();
    let kind = if roll < 0.42 {
        SparkleKind::Star
    } else if roll < 0.74 {
        SparkleKind::Blossom
    } else {
        SparkleKind::Dot
    };
    sparkles.push(Sparkle {
        pos,
        size: rng.range(2.8, 4.3) * size_scale * k,
        phase: rng.range(0.0, TAU),
        tone: rng.range(158.0, 214.0) as u8,
        kind,
    });
}

#[derive(Clone, Copy)]
struct Camera {
    center: GP,
    zoom: f32,
}

impl Camera {
    fn world_to_screen(&self, world: GP, rect: Rect) -> Pos2 {
        let center = rect.center();
        Pos2::new(
            center.x + (world.x - self.center.x) * self.zoom,
            center.y + (world.y - self.center.y) * self.zoom,
        )
    }
}

impl GP {
    fn from_tree(point: TreePoint) -> Self {
        Self::new(point.x, point.y)
    }
}

fn flying_pos(kind: usize, time: f32, center: GP, k: f32) -> GP {
    match kind {
        0 => {
            let a = time * 0.145 + 0.4;
            GP::new(
                center.x + (a.cos() * 235.0 + (a * 2.0 + 0.7).sin() * 12.0) * k,
                center.y + (a.sin() * 78.0 + (a * 2.0 + 0.4).cos() * 10.0) * k,
            )
        }
        1 => {
            let a = time * 0.185 + 2.2;
            GP::new(
                center.x + (a.sin() * 215.0 + (a * 2.0 + 0.9).sin() * 18.0) * k,
                center.y + ((a * 2.0 + 0.35).sin() * 42.0 + (a * 3.0 + 1.0).cos() * 9.0) * k,
            )
        }
        _ => {
            let a = time * 0.24 + 4.1;
            GP::new(
                center.x + (a.cos() * 165.0 + (a * 2.0 + 1.2).sin() * 11.0) * k,
                center.y + ((a * 2.0 + 1.2).sin() * 30.0 + (a * 2.0).sin() * 10.0) * k,
            )
        }
    }
}

fn stable_hash(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn branch_point(branch: &super::tree_layout::TreeBranch, t: f32) -> GP {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    GP::new(
        uu * u * branch.start.x
            + 3.0 * uu * t * branch.control1.x
            + 3.0 * u * tt * branch.control2.x
            + tt * t * branch.end.x,
        uu * u * branch.start.y
            + 3.0 * uu * t * branch.control1.y
            + 3.0 * u * tt * branch.control2.y
            + tt * t * branch.end.y,
    )
}

#[derive(Clone, Copy, Default)]
struct RootExtent {
    min_x: f32,
    max_x: f32,
    max_y: f32,
}

impl RootExtent {
    fn include(&mut self, point: GP) {
        self.min_x = self.min_x.min(point.x);
        self.max_x = self.max_x.max(point.x);
        self.max_y = self.max_y.max(point.y);
    }
}

#[allow(clippy::too_many_arguments)]
fn grow_root(
    rng: &mut Rng,
    start: GP,
    angle: f32,
    length: f32,
    width: f32,
    depth: usize,
    max_depth: usize,
    k: f32,
    out: &mut Vec<StrokeSpec>,
    extent: &mut RootExtent,
) {
    let segments = 7usize;
    let dir = GP::new(angle.cos(), angle.sin());
    let perp = GP::new(-dir.y, dir.x);
    let curve = rng.signed() * 0.55;
    let mut pts: Vec<GP> = Vec::with_capacity(segments + 1);
    pts.push(start);
    for i in 1..=segments {
        let t = i as f32 / segments as f32;
        let bend = (t * std::f32::consts::PI * 0.9).sin() * curve * length * 0.30;
        let droop = GP::new(0.0, t * t * length * 0.11);
        let point = start + dir * (length * t) + perp * bend + droop;
        extent.include(point);
        pts.push(point);
    }
    extent.include(start);
    let color = if depth == 0 {
        Color32::from_rgb(174, 164, 144)
    } else if depth == 1 {
        Color32::from_rgb(154, 148, 132)
    } else {
        Color32::from_rgb(132, 132, 120)
    };
    out.push(StrokeSpec {
        path: pts.clone(),
        width_start: width,
        width_end: (width * 0.22).max(0.35 * k),
        color,
    });
    if depth >= max_depth {
        return;
    }
    let child_count = if depth == 0 {
        3
    } else if rng.unit() < 0.62 {
        2
    } else {
        1
    };
    for child in 0..child_count {
        let t = 0.30 + 0.55 * ((child as f32 + rng.range(0.15, 0.85)) / child_count as f32);
        let idx = ((t * segments as f32).round() as usize).clamp(1, segments);
        let from = pts[idx];
        let prev = pts[idx - 1];
        let tan = from - prev;
        let tangent_angle = tan.y.atan2(tan.x);
        let spread = if child % 2 == 0 { 1.0 } else { -1.0 };
        let child_angle = (tangent_angle + spread * rng.range(0.34, 0.72))
            .clamp(0.10, std::f32::consts::PI - 0.10);
        let child_len = length * rng.range(0.34, 0.56);
        let child_width = width * rng.range(0.46, 0.62);
        grow_root(
            rng,
            from,
            child_angle,
            child_len,
            child_width,
            depth + 1,
            max_depth,
            k,
            out,
            extent,
        );
    }
}

pub(crate) struct Decor {
    stage: Stage,
    ground: GroundDecor,
    twigs: Vec<StrokeSpec>,
    leaves: Vec<Leaf>,
    sparkles: Vec<Sparkle>,
    falling: Vec<FallingLeaf>,
    perched: Vec<PerchedBird>,
    flying: Vec<FlyingBird>,
    flight_center: GP,
    flight_scale: f32,
    unit_k: f32,
    frame_bounds: Bounds,
}

impl Decor {
    pub(crate) fn paint_ground(
        &self,
        painter: &Painter,
        camera: &CanvasCamera,
        rect: Rect,
        time: f32,
    ) {
        let camera = Camera {
            center: GP::new(camera.center.x, camera.center.y),
            zoom: camera.zoom,
        };
        draw_ground(painter, &camera, rect, &self.ground, time);
    }

    pub(crate) fn paint_foliage(
        &self,
        painter: &Painter,
        camera: &CanvasCamera,
        rect: Rect,
        time: f32,
    ) {
        let camera = Camera {
            center: GP::new(camera.center.x, camera.center.y),
            zoom: camera.zoom,
        };
        for twig in &self.twigs {
            draw_world_stroke(
                painter,
                &camera,
                rect,
                &twig.path,
                twig.width_start,
                twig.width_end,
                twig.color,
            );
        }
        draw_leaves(painter, &camera, rect, &self.leaves, time);
        draw_sparkles(painter, &camera, rect, &self.sparkles, time);
        draw_falling_leaves(painter, &camera, rect, &self.falling, time);
        for bird in &self.perched {
            draw_perched_bird(painter, &camera, rect, bird, time);
        }
        for bird in &self.flying {
            draw_flying_bird(
                painter,
                &camera,
                rect,
                bird,
                time,
                self.flight_center,
                self.flight_scale,
            );
        }
    }

    pub(crate) fn branch_screen_width(&self, depth: usize, girth: f32, zoom: f32) -> f32 {
        let (design, base) = match (self.stage, depth) {
            (Stage::Mature, 0) => (8.8, 4.5),
            (Stage::Sapling, 0) => (4.2, 4.5),
            (Stage::Embryo, 0) => (2.2, 4.5),
            (Stage::Mature, 1) => (2.8, 1.2),
            (Stage::Sapling, 1) => (2.0, 1.2),
            (_, 1) => (1.4, 1.2),
            (Stage::Mature, _) => (1.5, 0.8),
            (Stage::Sapling, _) => (1.1, 0.8),
            (Stage::Embryo, _) => (0.9, 0.8),
        };
        let profile = (girth / base).clamp(0.45, 1.4);
        design * profile * (self.unit_k * zoom).clamp(0.35, 3.2)
    }

    pub(crate) fn twig_screen_width(&self, depth: usize, zoom: f32) -> f32 {
        let design = match (self.stage, depth) {
            (Stage::Mature, 0) => 2.2,
            (Stage::Sapling, 0) => 1.8,
            (Stage::Embryo, 0) => 1.4,
            (Stage::Mature, 1) => 1.6,
            (Stage::Sapling, 1) => 1.3,
            (Stage::Embryo, 1) => 1.0,
            (Stage::Mature, _) => 1.25,
            (Stage::Sapling, _) => 1.0,
            (Stage::Embryo, _) => 0.85,
        };
        (design * (self.unit_k * zoom).clamp(0.45, 2.4)).clamp(0.7, 4.5)
    }

    pub(crate) fn fit_bounds(&self) -> super::tree_layout::TreeBounds {
        let bounds = &self.frame_bounds;
        super::tree_layout::TreeBounds {
            min_x: bounds.min_x,
            min_y: bounds.min_y,
            max_x: bounds.max_x,
            max_y: bounds.max_y,
        }
    }

    pub(crate) fn build(layout: &TreeLayout, head_id: Option<&str>) -> Self {
        use crate::git::{GraphEdgeKind, GraphNodeKind};

        let stage = Stage::from_commits(layout.nodes.len());
        let dense: f32 = if layout.nodes.len() > 50 { 0.50 } else { 1.0 };
        if layout.nodes.is_empty() {
            let bounds = layout.bounds;
            let ground = GroundDecor {
                fill: Vec::new(),
                fill_color: Color32::TRANSPARENT,
                ridge: StrokeSpec {
                    path: Vec::new(),
                    width_start: 0.0,
                    width_end: 0.0,
                    color: Color32::TRANSPARENT,
                },
                roots: Vec::new(),
                grass: Vec::new(),
                pebbles: Vec::new(),
            };
            return Self {
                stage,
                ground,
                twigs: Vec::new(),
                leaves: Vec::new(),
                sparkles: Vec::new(),
                falling: Vec::new(),
                perched: Vec::new(),
                flying: Vec::new(),
                flight_center: GP::new(0.0, 0.0),
                flight_scale: 1.0,
                unit_k: 1.0,
                frame_bounds: Bounds {
                    min_x: bounds.min_x,
                    max_x: bounds.max_x,
                    min_y: bounds.min_y,
                    max_y: bounds.max_y,
                },
            };
        }

        let first_id = layout.nodes[0].commit_id.as_str();
        let last_id = layout.nodes[layout.nodes.len() - 1].commit_id.as_str();
        let seed = stable_hash(first_id)
            ^ stable_hash(last_id).rotate_left(21)
            ^ (layout.nodes.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut rng = Rng::new(seed ^ 0xD3C5_7711);

        let width = (layout.bounds.max_x - layout.bounds.min_x).max(1.0);
        let height = (layout.bounds.max_y - layout.bounds.min_y).max(1.0);
        let fit_zoom = ((900.0 - 112.0) / width)
            .min((600.0 - 112.0) / height)
            .clamp(0.06, 3.0);
        let k = (0.9 / fit_zoom).clamp(0.45, 10.0) * 1.35;

        let head_node = head_id
            .and_then(|id| layout.node(id))
            .or_else(|| {
                layout
                    .nodes
                    .iter()
                    .min_by(|a, b| a.position.y.total_cmp(&b.position.y))
            })
            .unwrap_or(&layout.nodes[0]);
        let root_node = layout
            .nodes
            .iter()
            .filter(|node| node.branch_index == 0)
            .max_by(|a, b| a.position.y.total_cmp(&b.position.y))
            .or_else(|| {
                layout
                    .nodes
                    .iter()
                    .filter(|node| node.kind == GraphNodeKind::Root)
                    .max_by(|a, b| a.position.y.total_cmp(&b.position.y))
            })
            .or_else(|| {
                layout
                    .nodes
                    .iter()
                    .max_by(|a, b| a.position.y.total_cmp(&b.position.y))
            })
            .unwrap_or(&layout.nodes[0]);
        let root = GP::from_tree(root_node.position);
        let head_gp = GP::from_tree(head_node.position);

        let main_nodes: Vec<&TreeLayoutNode> = layout
            .nodes
            .iter()
            .filter(|node| node.graph_position.lane == 0)
            .collect();
        let trunk_x_at = |y: f32| -> f32 {
            if main_nodes.is_empty() {
                return root.x;
            }
            let mut best = main_nodes[0];
            let mut best_d = (best.position.y - y).abs();
            for node in &main_nodes {
                let d = (node.position.y - y).abs();
                if d < best_d {
                    best = node;
                    best_d = d;
                }
            }
            best.position.x
        };

        // Ground and a procedural root system whose size and branching follow the tree.
        let tree_height = (layout.bounds.max_y - layout.bounds.min_y).max(1.0);
        let commits = layout.nodes.len();
        let root_ratio = match stage {
            Stage::Embryo => 0.14,
            Stage::Sapling => 0.26,
            Stage::Mature => 0.32 + 0.28 * ((commits as f32 - 20.0) / 60.0).clamp(0.0, 1.0),
        };
        let root_depth = (tree_height * root_ratio).max(18.0 * k);
        let soil_scale = match stage {
            Stage::Embryo => 0.21,
            Stage::Sapling => 0.50,
            Stage::Mature => 1.0,
        };
        let soil = soil_scale * k;
        let trunk_scale = match stage {
            Stage::Embryo => 0.62,
            Stage::Sapling => 0.80,
            Stage::Mature => 1.32,
        };
        let root_half_width = 15.8 * trunk_scale * 0.5 * k;
        let ground_y = root.y + 0.78 * root_half_width;
        let thick = match stage {
            Stage::Embryo => 0.72,
            Stage::Sapling => 0.82,
            Stage::Mature => 1.0,
        };
        let root_base_width = 4.9
            * k
            * match stage {
                Stage::Embryo => 0.48,
                Stage::Sapling => 0.76,
                Stage::Mature => 1.0,
            }
            * (0.88 + 0.10 * (commits as f32).sqrt().min(2.4));
        let root_max_depth = match stage {
            Stage::Embryo => 1,
            Stage::Sapling => 2,
            Stage::Mature => {
                if commits >= 60 {
                    4
                } else {
                    3
                }
            }
        };
        let primary_count = match stage {
            Stage::Embryo => 2,
            Stage::Sapling => 3,
            _ => 5,
        };
        let mut root_specs: Vec<StrokeSpec> = Vec::new();
        let mut root_extent = RootExtent {
            min_x: root.x,
            max_x: root.x,
            max_y: ground_y,
        };
        for index in 0..primary_count {
            let u = if primary_count <= 1 {
                0.5
            } else {
                index as f32 / (primary_count - 1) as f32
            };
            let angle = (0.28 + u * (std::f32::consts::PI - 0.56)) + rng.signed() * 0.08;
            let length = root_depth
                * rng.range(0.68, 1.0)
                * (0.82 + 0.30 * (std::f32::consts::PI * u).sin());
            let start = GP::new(
                root.x + (u - 0.5) * 14.0 * k + rng.signed() * 2.5 * k,
                ground_y + 0.5 * soil,
            );
            let width = root_base_width * rng.range(0.78, 1.06);
            grow_root(
                &mut rng,
                start,
                angle.clamp(0.18, std::f32::consts::PI - 0.18),
                length,
                width,
                0,
                root_max_depth,
                k,
                &mut root_specs,
                &mut root_extent,
            );
        }
        let root_reach = (root.x - root_extent.min_x)
            .max(root_extent.max_x - root.x)
            .max(root_depth * 0.55);
        let hw = (root_reach * 0.62).max(108.0 * soil).max(52.0 * k);
        let top_y = |u: f32| ground_y - 1.2 * soil + 1.8 * soil * u * u;
        let mound_depth = (12.5 * soil).max(root_depth * 0.085).max(6.0 * k);
        let bottom_y = |u: f32| ground_y + 0.6 * soil + mound_depth * (1.0 - u.powi(4));
        let ridge = Curve::new(
            &(-12..=12)
                .map(|i| {
                    let u = i as f32 / 12.0;
                    GP::new(root.x + u * hw, top_y(u))
                })
                .collect::<Vec<_>>(),
        )
        .range(0.0, 1.0);
        let mut fill: Vec<GP> = Vec::new();
        for i in 0..=20 {
            let u = -1.0 + 2.0 * i as f32 / 20.0;
            fill.push(GP::new(root.x + u * hw, top_y(u)));
        }
        for i in (0..=20).rev() {
            let u = -1.0 + 2.0 * i as f32 / 20.0;
            if i == 20 || i == 0 {
                continue;
            }
            fill.push(GP::new(root.x + u * hw, bottom_y(u)));
        }
        let mut grass = Vec::new();
        let blade_count = match stage {
            Stage::Embryo => 3,
            Stage::Sapling => 5,
            Stage::Mature => 9,
        };
        for i in 0..blade_count {
            let side = if i % 2 == 0 { -1.0f32 } else { 1.0 };
            let u = side * (0.42 + 0.50 * (i as f32 + rng.range(0.15, 0.85)) / blade_count as f32);
            let u = u.clamp(-0.94, 0.94);
            let base = GP::new(root.x + u * hw, top_y(u) + 0.15 * soil);
            let height = match stage {
                Stage::Embryo => rng.range(2.3, 3.5),
                Stage::Sapling => rng.range(4.2, 7.0),
                _ => rng.range(7.0, 12.0),
            } * k;
            let lean = side * rng.range(0.18, 0.52) * height + rng.signed() * height * 0.10;
            let p1 = GP::new(base.x + lean * 0.16, base.y - height * 0.36);
            let p2 = GP::new(base.x + lean * 0.54, base.y - height * 0.80);
            let p3 = GP::new(base.x + lean, base.y - height);
            let tone = match stage {
                Stage::Embryo => rng.range(86.0, 114.0) as u8,
                Stage::Sapling => rng.range(90.0, 128.0) as u8,
                _ => rng.range(94.0, 140.0) as u8,
            };
            grass.push(StrokeSpec {
                path: Curve::new(&[base, p1, p2, p3]).range(0.0, 1.0),
                width_start: (0.95 * thick * k).max(0.55 * k),
                width_end: 0.3 * k,
                color: gray(tone),
            });
        }
        let mut pebbles = Vec::new();
        let pebble_count = match stage {
            Stage::Embryo => 2,
            Stage::Sapling => 4,
            Stage::Mature => 10,
        };
        for _ in 0..pebble_count {
            let u = rng.range(-0.88, 0.88);
            let x = root.x + u * hw;
            let low = top_y(u) + 1.0 * soil;
            let high = (bottom_y(u) - 1.0 * soil).max(low + 0.2 * soil);
            pebbles.push(Pebble {
                pos: GP::new(x, rng.range(low, high)),
                radius: rng.range(0.85, 1.4) * soil_scale.max(0.6) * k,
                tone: rng.range(64.0, 104.0) as u8,
            });
        }
        let ground = GroundDecor {
            fill,
            fill_color: Color32::from_rgb(17, 28, 23),
            ridge: StrokeSpec {
                path: ridge,
                width_start: (1.0 * thick * k).max(0.6 * k),
                width_end: (1.0 * thick * k).max(0.6 * k),
                color: Color32::from_rgba_unmultiplied(96, 116, 103, 240),
            },
            roots: root_specs,
            grass,
            pebbles,
        };

        // Leaf clusters: crown over HEAD, clusters at every side-limb tip, and
        // small leafy sprigs around commit twigs so the canopy follows the real branches.
        let pi = std::f32::consts::PI;
        let half_pi = std::f32::consts::FRAC_PI_2;
        let mut clusters: Vec<LeafCluster> = Vec::new();
        let mut limb_tip_positions: Vec<GP> = Vec::new();
        if stage != Stage::Embryo {
            let mut child_tips: Vec<(GP, f32)> = layout
                .limbs
                .iter()
                .enumerate()
                .filter(|(index, limb)| *index != 0 && limb.parent.is_some())
                .filter_map(|(_, limb)| {
                    let tip = limb.path.last()?;
                    Some((GP::from_tree(*tip), limb.side))
                })
                .collect();
            child_tips.sort_by(|a, b| a.0.y.total_cmp(&b.0.y));
            let max_tips = match stage {
                Stage::Sapling => 8,
                _ if dense < 1.0 => 12,
                _ => 16,
            };
            if child_tips.len() > max_tips {
                let last = child_tips.len() - 1;
                child_tips = (0..max_tips)
                    .map(|i| child_tips[i * last / (max_tips - 1).max(1)])
                    .collect();
            }
            for (index, (tip, raw_side)) in child_tips.into_iter().enumerate() {
                let side = if raw_side == 0.0 {
                    if index % 2 == 0 { -1.0 } else { 1.0 }
                } else {
                    raw_side.signum()
                };
                let fan_center = if side < 0.0 { pi } else { 0.0 };
                let (rx, ry, count, twigs, len_min, len_max, outward) = if stage == Stage::Mature {
                    (
                        30.0,
                        23.0,
                        ((40.0 * dense).round() as usize).max(18),
                        ((8.0 * dense).round() as usize).max(4),
                        20.0,
                        33.0,
                        6.0,
                    )
                } else {
                    (25.0, 20.0, 32, 7, 17.0, 27.0, 5.5)
                };
                clusters.push(LeafCluster {
                    anchor: tip,
                    center: tip + GP::new(side * outward * k, -3.0 * k),
                    rx: rx * k,
                    ry: ry * k,
                    count,
                    primary: true,
                    crown: false,
                    sprig: false,
                    fan_center,
                    fan_spread: 1.9,
                    twig_count: twigs,
                    twig_len_min: len_min * k,
                    twig_len_max: len_max * k,
                });
                limb_tip_positions.push(tip);
            }
            for (limb_index, limb) in layout.limbs.iter().enumerate() {
                let path = &limb.path;
                if path.len() < 3 {
                    continue;
                }
                if limb_index == 0 {
                    let cluster_count: usize = match stage {
                        Stage::Mature => {
                            if dense < 1.0 {
                                4
                            } else {
                                6
                            }
                        }
                        _ => 3,
                    };
                    for j in 0..cluster_count {
                        let t = 0.20
                            + 0.72 * (j as f32 / cluster_count.saturating_sub(1).max(1) as f32);
                        let idx =
                            ((t * (path.len() - 1) as f32).round() as usize).min(path.len() - 1);
                        let core = GP::from_tree(path[idx]);
                        let side = if j % 2 == 0 { -1.0 } else { 1.0 };
                        clusters.push(LeafCluster {
                            anchor: core,
                            center: core + GP::new(side * 9.0 * k, -5.0 * k),
                            rx: 12.0 * k,
                            ry: 9.0 * k,
                            count: if stage == Stage::Mature {
                                ((8.0 * dense).round() as usize).max(5)
                            } else {
                                7
                            },
                            primary: false,
                            crown: false,
                            sprig: true,
                            fan_center: if side < 0.0 { -pi + 0.6 } else { -0.6 },
                            fan_spread: 1.65,
                            twig_count: if dense < 1.0 { 2 } else { 3 },
                            twig_len_min: 10.0 * k,
                            twig_len_max: 18.0 * k,
                        });
                    }
                } else {
                    let cluster_count: usize = if dense < 1.0 { 2 } else { 3 };
                    for j in 0..cluster_count {
                        let t = 0.26 + 0.56 * ((j as f32 + 0.5) / cluster_count as f32);
                        let idx =
                            ((t * (path.len() - 1) as f32).round() as usize).min(path.len() - 1);
                        let core = GP::from_tree(path[idx]);
                        let side = if limb.side.abs() < 0.01 {
                            if (limb_index + j) % 2 == 0 { -1.0 } else { 1.0 }
                        } else {
                            limb.side.signum()
                        };
                        clusters.push(LeafCluster {
                            anchor: core,
                            center: core + GP::new(side * 8.0 * k, -5.0 * k),
                            rx: 11.5 * k,
                            ry: 8.5 * k,
                            count: if stage == Stage::Mature {
                                ((8.0 * dense).round() as usize).max(5)
                            } else {
                                6
                            },
                            primary: false,
                            crown: false,
                            sprig: true,
                            fan_center: if side < 0.0 { -pi + 0.55 } else { -0.55 },
                            fan_spread: 1.7,
                            twig_count: if dense < 1.0 { 2 } else { 3 },
                            twig_len_min: 10.0 * k,
                            twig_len_max: 17.0 * k,
                        });
                    }
                }
            }
            let (rx, ry, count, twigs, len_min, len_max, center_off) = if stage == Stage::Mature {
                (
                    31.0,
                    24.0,
                    ((44.0 * dense).round() as usize).max(24),
                    ((9.0 * dense).round() as usize).max(5),
                    21.0,
                    34.5,
                    4.0,
                )
            } else {
                (23.0, 19.0, 40, 8, 16.0, 26.0, 3.0)
            };
            clusters.push(LeafCluster {
                anchor: head_gp,
                center: head_gp + GP::new(0.0, -center_off * k),
                rx: rx * k,
                ry: ry * k,
                count,
                primary: true,
                crown: true,
                sprig: false,
                fan_center: -half_pi,
                fan_spread: 2.05,
                twig_count: twigs,
                twig_len_min: len_min * k,
                twig_len_max: len_max * k,
            });
            let max_sprigs = match stage {
                Stage::Mature => ((28.0 * dense).round() as usize).max(12),
                _ => 10,
            };
            let mut sprig_nodes: Vec<&TreeLayoutNode> = layout
                .nodes
                .iter()
                .filter(|node| {
                    node.commit_id != head_node.commit_id && node.commit_id != root_node.commit_id
                })
                .filter(|node| {
                    let pos = GP::from_tree(node.position);
                    !limb_tip_positions
                        .iter()
                        .any(|tip| (*tip - pos).len() < 18.0 * k)
                })
                .collect();
            sprig_nodes.sort_by(|a, b| a.position.y.total_cmp(&b.position.y));
            let len = sprig_nodes.len();
            if len > 0 {
                let stride = (len / max_sprigs).max(1);
                let mut picked: Vec<&TreeLayoutNode> = Vec::new();
                let mut idx = stride / 2;
                while idx < len && picked.len() < max_sprigs {
                    picked.push(sprig_nodes[idx]);
                    idx += stride;
                }
                for node in picked {
                    let pos = GP::from_tree(node.position);
                    let anchor = GP::from_tree(node.twig_anchor);
                    let mut dir = pos - anchor;
                    if dir.len() < 1.0 * k {
                        dir = GP::new(0.0, -1.0);
                    } else {
                        dir = dir.normalized();
                    }
                    let fan_center = dir.y.atan2(dir.x);
                    let twig_span = pos - anchor;
                    let sprout = anchor + twig_span * 0.62;
                    let center =
                        anchor + twig_span * 0.70 + dir * (2.5 * k) + GP::new(0.0, -3.0 * k);
                    clusters.push(LeafCluster {
                        anchor: sprout,
                        center,
                        rx: 13.5 * k,
                        ry: 9.5 * k,
                        count: if stage == Stage::Mature {
                            ((9.0 * dense).round() as usize).max(5)
                        } else {
                            7
                        },
                        primary: false,
                        crown: false,
                        sprig: true,
                        fan_center,
                        fan_spread: 1.8,
                        twig_count: if dense < 1.0 { 2 } else { 3 },
                        twig_len_min: 12.0 * k,
                        twig_len_max: 20.0 * k,
                    });
                }
            }
        }

        let mut leaves: Vec<Leaf> = Vec::new();
        let mut twigs: Vec<StrokeSpec> = Vec::new();
        if stage == Stage::Embryo {
            let tip = head_gp;
            leaves.push(Leaf {
                base: tip + GP::new(0.0, -4.8 * k),
                len: 10.5 * k,
                width_ratio: 0.52,
                angle: -1.57,
                bend: 0.05,
                tone: 140,
                phase: 4.0,
                sway: 0.85,
                style: LeafStyle::Filled,
                vein: false,
            });
            leaves.push(Leaf {
                base: tip + GP::new(-2.5 * k, -4.0 * k),
                len: 17.0 * k,
                width_ratio: 0.60,
                angle: -2.10,
                bend: -0.20,
                tone: 202,
                phase: 0.4,
                sway: 1.0,
                style: LeafStyle::Outlined,
                vein: true,
            });
            leaves.push(Leaf {
                base: tip + GP::new(2.5 * k, -4.0 * k),
                len: 16.0 * k,
                width_ratio: 0.60,
                angle: -1.04,
                bend: 0.20,
                tone: 192,
                phase: 2.1,
                sway: 1.0,
                style: LeafStyle::TwoTone,
                vein: true,
            });
        } else {
            let base_size = if stage == Stage::Mature { 1.04 } else { 1.0 };
            for cluster in &clusters {
                let size_factor = base_size
                    * if cluster.sprig {
                        0.88
                    } else if cluster.primary || cluster.crown {
                        1.0
                    } else {
                        0.98
                    };
                let tone_boost = if stage == Stage::Sapling {
                    7.0
                } else if cluster.sprig {
                    -4.0
                } else {
                    0.0
                };
                add_cluster_sprig(
                    &mut rng,
                    &mut leaves,
                    &mut twigs,
                    cluster,
                    size_factor,
                    tone_boost,
                    k,
                );
            }
            leaves.sort_by_key(|leaf| leaf.tone);
        }

        let mut sparkles: Vec<Sparkle> = Vec::new();
        if stage == Stage::Embryo {
            sparkles.push(Sparkle {
                pos: head_gp + GP::new(-16.0 * k, -17.0 * k),
                size: 3.4 * k,
                phase: 0.6,
                tone: 192,
                kind: SparkleKind::Star,
            });
            sparkles.push(Sparkle {
                pos: head_gp + GP::new(15.5 * k, -10.0 * k),
                size: 2.2 * k,
                phase: 2.4,
                tone: 162,
                kind: SparkleKind::Dot,
            });
        } else {
            let size_scale = if stage == Stage::Mature { 1.0 } else { 0.88 };
            for cluster in &clusters {
                if cluster.sprig {
                    if rng.unit() < 0.30 {
                        push_sparkle(&mut sparkles, &mut rng, cluster, size_scale * 0.82, k);
                    }
                } else if cluster.crown || cluster.primary {
                    push_sparkle(&mut sparkles, &mut rng, cluster, size_scale, k);
                    push_sparkle(&mut sparkles, &mut rng, cluster, size_scale, k);
                    if rng.unit() < 0.55 {
                        push_sparkle(&mut sparkles, &mut rng, cluster, size_scale, k);
                    }
                } else {
                    push_sparkle(&mut sparkles, &mut rng, cluster, size_scale, k);
                    if rng.unit() < 0.42 {
                        push_sparkle(&mut sparkles, &mut rng, cluster, size_scale, k);
                    }
                }
            }
        }

        let falling_count = match stage {
            Stage::Embryo => 1,
            Stage::Sapling => 8,
            Stage::Mature => 24,
        };
        let fall_clusters: Vec<&LeafCluster> = clusters.iter().collect();
        let mut falling = Vec::new();
        for i in 0..falling_count {
            let anchor = if stage == Stage::Embryo || fall_clusters.is_empty() {
                head_gp + GP::new(5.0 * k, -1.5 * k)
            } else {
                let cluster = fall_clusters[(i * 5 + 1) % fall_clusters.len()];
                let theta = rng.range(0.0, TAU);
                let r = rng.range(0.10, 0.82);
                GP::new(
                    cluster.center.x + theta.cos() * r * cluster.rx,
                    cluster.center.y + theta.sin() * r * cluster.ry,
                )
            };
            let land_y = ground_y + rng.range(0.8, 5.0) * soil;
            let fall_dist = (land_y - anchor.y).max(18.0 * k);
            let period = if stage == Stage::Embryo {
                5.2
            } else {
                (fall_dist / (26.0 * k)).clamp(5.5, 15.0)
            };
            let (len, drift, sway_amp) = match stage {
                Stage::Embryo => (5.6 * k, 5.0 * k, 2.8 * k),
                Stage::Sapling => (
                    rng.range(5.2, 7.4) * k,
                    rng.range(7.0, 20.0) * k,
                    rng.range(6.0, 12.0) * k,
                ),
                Stage::Mature => (
                    rng.range(6.0, 8.8) * k,
                    rng.range(12.0, 38.0) * k,
                    rng.range(10.0, 24.0) * k,
                ),
            };
            let phase = (i as f32 / falling_count as f32 + rng.range(-0.03, 0.03)).rem_euclid(1.0);
            falling.push(FallingLeaf {
                start: anchor,
                land_y,
                len,
                width_ratio: rng.range(0.46, 0.58),
                bend: rng.signed() * 0.13,
                tone: rng.range(156.0, 214.0) as u8,
                phase,
                period,
                drift,
                sway_amp,
                cycles: rng.range(0.85, 1.45),
                start_angle: rng.range(0.0, TAU),
                spin: rng.range(0.55, 1.25),
            });
        }

        let mut perched = Vec::new();
        let mut flying = Vec::new();
        let mut perch_obstacles = Vec::new();
        let flight_center = head_gp + GP::new(0.0, 105.0 * k);
        if stage == Stage::Mature {
            let mut anchors: Vec<(GP, f32)> = Vec::new();
            let mut side_branches: Vec<&super::tree_layout::TreeBranch> = layout
                .branches
                .iter()
                .filter(|branch| {
                    branch.route == TreeBranchRoute::Direct
                        && !branch.is_connector
                        && branch.depth >= 1
                })
                .collect();
            side_branches.sort_by(|a, b| a.start.y.total_cmp(&b.start.y));
            if !side_branches.is_empty() {
                let count = side_branches.len();
                let picks = if count >= 3 {
                    vec![
                        count * 3 / 10,
                        count * 6 / 10,
                        (count * 9 / 10).min(count - 1),
                    ]
                } else {
                    (0..count).collect()
                };
                for idx in picks {
                    let branch = side_branches[idx];
                    let anchor = branch_point(branch, 0.55);
                    if anchors.iter().any(|(p, _)| (*p - anchor).len() < 40.0 * k) {
                        continue;
                    }
                    let ahead = branch_point(branch, 0.60);
                    let behind = branch_point(branch, 0.50);
                    let dx = ahead.x - behind.x;
                    let facing = if dx.abs() > 0.01 {
                        if dx > 0.0 { 1.0 } else { -1.0 }
                    } else if anchor.x < trunk_x_at(anchor.y) {
                        -1.0
                    } else {
                        1.0
                    };
                    anchors.push((anchor, facing));
                }
            }
            if anchors.len() < 3 {
                let mut trunk_branches: Vec<&super::tree_layout::TreeBranch> = layout
                    .branches
                    .iter()
                    .filter(|branch| {
                        branch.route == TreeBranchRoute::Direct
                            && !branch.is_connector
                            && branch.depth == 0
                            && branch.kind == GraphEdgeKind::FirstParent
                    })
                    .collect();
                trunk_branches.sort_by(|a, b| a.start.y.total_cmp(&b.start.y));
                let count = trunk_branches.len();
                if count > 0 {
                    for frac in [0.32f32, 0.56, 0.78] {
                        if anchors.len() >= 3 {
                            break;
                        }
                        let idx = ((count - 1) as f32 * frac).round() as usize;
                        let branch = trunk_branches[idx.min(count - 1)];
                        let anchor = branch_point(branch, 0.5);
                        if anchors.iter().any(|(p, _)| (*p - anchor).len() < 60.0 * k) {
                            continue;
                        }
                        let facing = if anchors.len().is_multiple_of(2) {
                            1.0
                        } else {
                            -1.0
                        };
                        anchors.push((anchor, facing));
                    }
                }
            }
            let base_scales = [2.6f32, 2.45, 2.3];
            let tones = [232u8, 222, 214];
            let phases = [0.3f32, 1.7, 3.1];
            for (index, (anchor, facing)) in anchors.iter().take(3).enumerate() {
                perched.push(PerchedBird {
                    anchor: *anchor,
                    facing: *facing,
                    scale: base_scales[index] * k,
                    tone: tones[index],
                    phase: phases[index],
                });
            }
            for bird in &perched {
                let s = bird.scale;
                perch_obstacles.push([
                    GP::new(bird.anchor.x - 8.8 * s, bird.anchor.y - 14.5 * s),
                    GP::new(bird.anchor.x + 8.8 * s, bird.anchor.y + 2.0 * s),
                ]);
            }
            let spans = [20.0f32, 17.5, 15.5];
            let flying_tones = [234u8, 224, 216];
            let flying_phases = [0.2f32, 2.1, 4.2];
            let speeds = [5.1f32, 5.9, 6.6];
            for kind in 0..3 {
                flying.push(FlyingBird {
                    kind,
                    phase: flying_phases[kind],
                    span: spans[kind] * k,
                    tone: flying_tones[kind],
                    flap_speed: speeds[kind],
                });
            }
        }

        let mut frame_bounds = Bounds {
            min_x: layout.bounds.min_x,
            max_x: layout.bounds.max_x,
            min_y: layout.bounds.min_y,
            max_y: layout.bounds.max_y,
        };
        for &point in &ground.fill {
            extend_bounds(&mut frame_bounds, point);
        }
        extend_bounds(
            &mut frame_bounds,
            GP::new(root.x - hw * 1.10, ground_y + 13.8 * soil),
        );
        extend_bounds(
            &mut frame_bounds,
            GP::new(root.x + hw * 1.10, ground_y + 13.8 * soil),
        );
        for root_spec in &ground.roots {
            for &point in &root_spec.path {
                extend_bounds(&mut frame_bounds, point);
            }
        }
        for pebble in &ground.pebbles {
            let low = pebble.pos + GP::new(pebble.radius, pebble.radius);
            extend_bounds(&mut frame_bounds, low);
        }
        for leaf in &leaves {
            let poly = leaf_local_polygon(leaf.len, leaf.width_ratio, leaf.bend, 9);
            for &(lx, ly) in &poly {
                extend_bounds(&mut frame_bounds, xf_world(leaf.base, leaf.angle, lx, ly));
            }
        }
        for sparkle in &sparkles {
            let pad = sparkle.size * 1.6;
            extend_bounds(
                &mut frame_bounds,
                GP::new(sparkle.pos.x - pad, sparkle.pos.y - pad),
            );
            extend_bounds(
                &mut frame_bounds,
                GP::new(sparkle.pos.x + pad, sparkle.pos.y + pad),
            );
        }
        for grass in &ground.grass {
            for &point in &grass.path {
                extend_bounds(&mut frame_bounds, point);
            }
        }
        for [min, max] in &perch_obstacles {
            extend_bounds(&mut frame_bounds, *min);
            extend_bounds(&mut frame_bounds, *max);
        }

        Decor {
            stage,
            ground,
            twigs,
            leaves,
            sparkles,
            falling,
            perched,
            flying,
            flight_center,
            flight_scale: k,
            unit_k: k / 0.9,
            frame_bounds,
        }
    }
}
