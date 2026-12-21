use eframe::egui::{Color32, FontId, Id, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use super::geom::{GP, hash_u};
use super::glyph::{CELL_H, CELL_W, Glyph, GlyphGrid};
use super::layout::Kind;
use super::lod::Lod;
use crate::ui::canvas::CanvasCamera;
use crate::ui::tree_layout::TreeLayout;

const INK: Color32 = Color32::from_rgb(246, 249, 246);
const TEXT: Color32 = Color32::from_rgb(206, 214, 208);
const MUTED: Color32 = Color32::from_rgb(132, 138, 134);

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
    let mut grid = GlyphGrid::default();
    grid.build(scene, cam_c, camera.zoom, viewport, time, &lod);
    grid.draw(painter, &lod, time, reduced, reveal);

    let to_screen = |p: GP| -> Pos2 {
        camera.world_to_screen(
            crate::ui::tree_layout::TreePoint { x: p.x, y: p.y },
            viewport,
        )
    };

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
            super::glyph::draw_glyph(
                painter,
                glyph,
                p,
                CELL_W * 1.15,
                CELL_H * 0.86,
                tan.y.atan2(tan.x),
                tone,
                alpha,
                1.0,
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
    let zscale = (camera.zoom / 0.5).clamp(0.35, 1.0);
    for (idx, node) in layout.nodes.iter().enumerate() {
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
        let zoom_scale = 0.92 + 0.18 * lod.marker_t + 0.30 * close;
        let base_r = match c.kind {
            Kind::Merge => 4.6,
            Kind::Root => 4.2,
            Kind::Normal => 3.9,
        };
        let r = base_r * zoom_scale * sel_scale * scale * (0.55 + 0.45 * marker_reveal);
        let halo = (2.2 + 0.6 * lod.marker_t + 0.8 * close + if head { 1.5 } else { 0.0 })
            * (0.95 + 0.05 * sel_scale)
            * (1.0 + 0.18 * close)
            * scale
            * (0.6 + 0.4 * marker_reveal);
        let base_col = if selected {
            Color32::from_rgb(255, 254, 246)
        } else if head {
            Color32::from_rgb(252, 252, 244)
        } else if is_merge {
            Color32::from_rgb(240, 245, 238)
        } else {
            Color32::from_rgb(226, 234, 226)
        };
        let marker_a = if selected {
            1.0
        } else if hovered {
            0.98
        } else {
            0.88 + 0.10 * lod.marker_t
        };
        let marker_a = marker_a * marker_reveal;
        let col = with_alpha(base_col, marker_a);
        let hole = Color32::from_rgba_unmultiplied(6, 8, 7, a8(0.97 * marker_a));
        painter.circle_filled(
            s,
            r + halo,
            Color32::from_rgba_unmultiplied(5, 7, 6, a8(0.90 * marker_reveal)),
        );
        let diamond = |rad: f32| {
            vec![
                Pos2::new(s.x, s.y - rad),
                Pos2::new(s.x + rad, s.y),
                Pos2::new(s.x, s.y + rad),
                Pos2::new(s.x - rad, s.y),
            ]
        };
        if far && !is_merge {
            painter.add(Shape::convex_polygon(diamond(r * 1.28), col, Stroke::NONE));
            painter.add(Shape::convex_polygon(diamond(r * 0.66), hole, Stroke::NONE));
            painter.add(Shape::convex_polygon(diamond(r * 0.26), col, Stroke::NONE));
        } else if is_merge {
            let d = r * 1.22;
            painter.add(Shape::convex_polygon(diamond(d), col, Stroke::NONE));
            painter.add(Shape::convex_polygon(diamond(r * 0.68), hole, Stroke::NONE));
            painter.add(Shape::convex_polygon(diamond(r * 0.27), col, Stroke::NONE));
            let outer = diamond(d + 2.6);
            for i in 0..4 {
                painter.line_segment([outer[i], outer[(i + 1) % 4]], Stroke::new(1.1, col));
            }
        } else {
            painter.circle_filled(s, r, col);
            painter.circle_filled(s, (r - 1.35).max(0.4), hole);
            if scale >= 0.55 {
                let d0 = r + 2.3 * scale;
                let d1 = d0 + (2.0 + 0.8 * lod.marker_t) * scale;
                for (dx, dy) in [(1.0f32, 0.0f32), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                    painter.line_segment(
                        [
                            Pos2::new(s.x + dx * d0, s.y + dy * d0),
                            Pos2::new(s.x + dx * d1, s.y + dy * d1),
                        ],
                        Stroke::new(1.15 * scale, col),
                    );
                }
            }
            if selected || hovered {
                painter.circle_filled(s, (r * 0.32).max(0.6), col);
            }
        }
        let pulse = (time * 2.6 + idx as f32 * 0.7).sin();
        if selected {
            painter.circle_stroke(
                s,
                r + 5.2 + pulse * 0.6,
                Stroke::new(
                    1.2,
                    with_alpha(INK, (0.84 + 0.12 * pulse) * select_t * marker_reveal),
                ),
            );
        }
        if hovered && !selected {
            painter.circle_stroke(
                s,
                r + 4.4 + pulse * 0.45,
                Stroke::new(1.0, with_alpha(TEXT, 0.70 * hover_t * marker_reveal)),
            );
        }
        if head && !far {
            painter.circle_stroke(
                s,
                r + 5.0 + pulse * 0.55 * (0.4 + 0.6 * close),
                Stroke::new(
                    1.1,
                    with_alpha(INK, (0.72 + 0.10 * close + 0.08 * pulse) * marker_reveal),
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
                with_alpha(INK, 0.9 * marker_reveal),
            );
            let g2 = painter.layout_no_wrap(
                label,
                FontId::monospace(8.2),
                with_alpha(MUTED, 0.9 * marker_reveal),
            );
            let w = g.size().x.max(g2.size().x) + 12.0;
            let h = g.size().y + g2.size().y + 3.0;
            let bx = (s.x + r + 10.0).min(viewport.right() - 12.0 - w);
            let by = s.y - h * 0.5 - 1.0 + (1.0 - marker_reveal) * 4.0;
            let bg = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(w, h));
            painter.rect_filled(
                bg,
                4.0,
                Color32::from_rgba_unmultiplied(8, 11, 9, a8(0.84 * marker_reveal)),
            );
            painter.rect_stroke(
                bg,
                4.0,
                Stroke::new(
                    1.0,
                    with_alpha(Color32::from_rgb(66, 81, 72), 0.9 * marker_reveal),
                ),
                eframe::egui::StrokeKind::Inside,
            );
            let g1h = g.size().y;
            painter.galley(Pos2::new(bx + (w - g.size().x) * 0.5, by + 1.5), g, INK);
            painter.galley(
                Pos2::new(bx + (w - g2.size().x) * 0.5, by + 1.5 + g1h),
                g2,
                MUTED,
            );
        }
        if (selected || hovered) && close > 0.25 {
            let g = painter.layout_no_wrap(
                node.commit_id.clone(),
                FontId::monospace(8.4),
                with_alpha(INK, 0.92 * close * marker_reveal),
            );
            let size = g.size();
            let bw = size.x + 10.0;
            let bh = size.y + 4.0;
            let bx = (s.x + r + 11.0).min(viewport.right() - bw - 6.0);
            let by = s.y - bh - 2.0;
            let bg = Rect::from_min_size(Pos2::new(bx, by), Vec2::new(bw, bh));
            painter.rect_filled(
                bg,
                4.0,
                Color32::from_rgba_unmultiplied(8, 11, 9, a8(0.92 * close * marker_reveal)),
            );
            painter.rect_stroke(
                bg,
                4.0,
                Stroke::new(
                    1.0,
                    with_alpha(Color32::from_rgb(72, 88, 78), close * marker_reveal),
                ),
                eframe::egui::StrokeKind::Inside,
            );
            painter.galley(
                Pos2::new(bx + 5.0, by + 2.0),
                g,
                with_alpha(INK, 0.92 * close * marker_reveal),
            );
        }
    }

    // Branch labels attached to actual reference tip commits.
    if layout.nodes.len() <= 160 && marker_reveal > 0.001 {
        let mut placed: Vec<Rect> = Vec::new();
        let font_size = 9.1 + 1.1 * close;
        for lbl in &scene.branch_labels {
            let Some(pos) = scene.commit_pos.get(lbl.commit).copied() else {
                continue;
            };
            let hot = selected_id == Some(layout.nodes[lbl.commit].commit_id.as_str());
            let s = to_screen(pos + GP::new(lbl.side * 14.0, -4.0));
            if !viewport.expand(110.0).contains(s) {
                continue;
            }
            let col = with_alpha(
                if hot {
                    INK
                } else {
                    crate::ui::bonsai::render::mix_color(MUTED, TEXT, 0.4 + 0.3 * close)
                },
                0.95 * marker_reveal,
            );
            let galley =
                painter.layout_no_wrap(lbl.name.clone(), FontId::monospace(font_size), col);
            let size = galley.size();
            let x = if lbl.side >= 0.0 {
                s.x + 16.0
            } else {
                s.x - 16.0 - size.x
            };
            let x = x.clamp(
                viewport.left() + 8.0,
                (viewport.right() - 8.0 - size.x).max(viewport.left() + 8.0),
            );
            let mut chosen = None;
            let label_dy = (1.0 - marker_reveal) * 5.0;
            for dy in [0.0f32, -16.0, 16.0, -32.0, 32.0] {
                let lp = Pos2::new(x, s.y + 3.0 - size.y * 0.5 + dy + label_dy);
                let bg = Rect::from_min_size(lp, size).expand2(Vec2::new(5.0, 2.6));
                if !placed.iter().any(|r| r.intersects(bg.expand(2.0))) {
                    chosen = Some((lp, bg));
                    break;
                }
            }
            let Some((lp, bg)) = chosen else {
                continue;
            };
            placed.push(bg);
            painter.line_segment(
                [s, Pos2::new(bg.left(), bg.center().y)],
                Stroke::new(
                    0.8,
                    with_alpha(Color32::from_rgb(128, 139, 131), 0.38 * marker_reveal),
                ),
            );
            painter.rect_filled(
                bg,
                4.0,
                Color32::from_rgba_unmultiplied(8, 11, 9, a8(0.88 * marker_reveal)),
            );
            painter.rect_stroke(
                bg,
                4.0,
                Stroke::new(
                    0.9,
                    with_alpha(Color32::from_rgb(54, 66, 58), 0.72 * marker_reveal),
                ),
                eframe::egui::StrokeKind::Inside,
            );
            painter.galley(lp, galley, col);
        }
    }
}

fn smooth01(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn gray_color(tone: f32, alpha: f32) -> Color32 {
    let g = (tone.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color32::from_rgba_unmultiplied(g, g, g, a8(alpha))
}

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
    let bw = (max_x - min_x).max(1.0);
    let bh = (max_y - min_y).max(1.0);
    let cx = (min_x + max_x) * 0.5;
    let canopy_y = min_y + bh * 0.30;

    // Birds: small checkmarks circling and flapping above the canopy.
    let bird_count = (4 + scene.pads.len() / 6).clamp(4, 7);
    for i in 0..bird_count {
        let seed = scene.seed ^ 0xB1D5_0000u64 ^ (i as u64 + 1) * 0x9E37_79B9;
        let h0 = hash_u(seed, 1);
        let h1 = hash_u(seed, 2);
        let h2 = hash_u(seed, 3);
        let h3 = hash_u(seed, 4);
        let h4 = hash_u(seed, 5);
        let h5 = hash_u(seed, 6);
        let dir = if h0 > 0.5 { 1.0 } else { -1.0 };
        let ang = t * (0.16 + 0.13 * h1) * dir + h2 * std::f32::consts::TAU;
        let rx = bw * (0.30 + 0.22 * h3) + 26.0;
        let ry = bh * (0.07 + 0.07 * h4) + 12.0;
        let wx = cx + rx * ang.cos() * (0.82 + 0.28 * h5) + (h4 - 0.5) * bw * 0.10;
        let wy = canopy_y
            + ry * ang.sin()
            + (h5 - 0.5) * bh * 0.08
            + (t * (0.65 + 0.5 * h1) + h2 * 6.28).sin() * 3.5;
        let sp = to_screen(GP::new(wx, wy));
        if !viewport.expand(70.0).contains(sp) {
            continue;
        }
        let size = (zoom * 5.8).clamp(3.2, 8.0) * (0.82 + 0.25 * h3);
        let flap = (t * (4.4 + 2.4 * h1) + h2 * 6.28 + (t * 0.8).sin() * 0.7).sin();
        let alpha = ambient_reveal * (0.55 + 0.20 * h4) * (0.78 + 0.22 * decor);
        draw_bird(painter, sp, size, flap, alpha, 0.74 + 0.12 * h5);
    }

    // Insects: tiny crosses flitting around the foliage pads.
    let pads = &scene.pads;
    let fallback = GP::new(cx, canopy_y);
    let insect_count = (6 + scene.dag.commits.len() / 8).clamp(6, 12);
    for i in 0..insect_count {
        let seed = scene.seed ^ 0x1A5E_C700u64 ^ (i as u64 + 1) * 0x85EB_CA6B;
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
        super::glyph::draw_glyph(
            painter,
            Glyph::X,
            sp,
            size * breathe,
            size * breathe,
            rot,
            0.58 + 0.16 * h2,
            alpha,
            0.86,
        );
    }

    // Falling leaves: drifting down from the canopy to the ground.
    let leaf_count = (10 + scene.dag.commits.len() / 4 + pads.len()).clamp(10, 30);
    let ground_y = scene.ground.base.y + scene.ground.mound_ry * 0.22 + 3.0;
    for i in 0..leaf_count {
        let seed = scene.seed ^ 0x1EAF_0000u64 ^ (i as u64 + 1) * 0x94D0_49BB;
        let h0 = hash_u(seed, 1);
        let h1 = hash_u(seed, 2);
        let h2 = hash_u(seed, 3);
        let h3 = hash_u(seed, 4);
        let h4 = hash_u(seed, 5);
        let h5 = hash_u(seed, 6);
        let h6 = hash_u(seed, 7);
        let pad = if pads.is_empty() {
            None
        } else {
            pads.get(((h0 * pads.len() as f32) as usize + i * 3) % pads.len())
        };
        let (center, rx, ry) = pad
            .map(|pad| (pad.center, pad.rx, pad.ry))
            .unwrap_or((fallback, 30.0, 20.0));
        let start_x = center.x + (h1 * 2.0 - 1.0) * rx * 0.72;
        let start_y = center.y + (h2 * 2.0 - 1.0) * ry * 0.52;
        let fall_dist = (ground_y - start_y).max(36.0);
        let duration = 5.5 + 5.5 * h3;
        let phase = h4;
        let prog = (t / duration + phase).rem_euclid(1.0);
        let fall = prog.powf(1.12);
        let wind = (h5 - 0.5) * 42.0;
        let sway = (12.0 + 17.0 * h6) * (0.35 + 0.65 * prog);
        let wx = start_x + wind * prog + (prog * 7.5 + h6 * 6.28).sin() * sway;
        let wy = start_y + fall_dist * fall;
        let sp = to_screen(GP::new(wx, wy));
        if !viewport.expand(40.0).contains(sp) {
            continue;
        }
        let fade = smooth01(0.0, 0.10, prog) * (1.0 - smooth01(0.84, 1.0, prog));
        let alpha = ambient_reveal * fade * (0.48 + 0.27 * h5) * (0.78 + 0.22 * decor);
        let size = (zoom * 4.8).clamp(2.8, 6.8) * (0.82 + 0.30 * h0);
        let angle = h6 * std::f32::consts::TAU
            + prog * (1.8 + 2.4 * h2) * std::f32::consts::TAU
            + (t * (2.2 + 1.8 * h3) + h1 * 6.28).sin() * 0.55;
        let flutter = (prog * (2.0 + 3.0 * h1) * std::f32::consts::TAU + h6 * 6.28)
            .cos()
            .abs();
        draw_leaf(
            painter,
            sp,
            size,
            angle,
            flutter,
            alpha * 1.18,
            0.64 + 0.16 * h4,
        );
    }
}

fn draw_bird(painter: &Painter, pos: Pos2, size: f32, flap: f32, alpha: f32, tone: f32) {
    let col = gray_color(tone, alpha);
    let up = flap.clamp(-1.0, 1.0) * 0.5 + 0.5;
    let vertex = Pos2::new(pos.x + size * 0.10, pos.y + size * 0.30);
    let left = Pos2::new(pos.x - size * 0.80, pos.y + size * (0.08 - 0.30 * up));
    let right = Pos2::new(pos.x + size * 1.00, pos.y + size * (0.22 - 0.78 * up));
    let stroke = Stroke::new((size * 0.14).clamp(0.7, 1.25), col);
    painter.line_segment([left, vertex], stroke);
    painter.line_segment([vertex, right], stroke);
}

fn draw_leaf(
    painter: &Painter,
    pos: Pos2,
    len: f32,
    angle: f32,
    flutter: f32,
    alpha: f32,
    tone: f32,
) {
    let col = gray_color(tone, alpha);
    let dir = Vec2::new(angle.cos(), angle.sin());
    let nrm = Vec2::new(-dir.y, dir.x);
    let width = len * 0.34 * (0.24 + 0.76 * flutter.clamp(0.0, 1.0));
    let front = pos + dir * (len * 0.58);
    let back = pos - dir * (len * 0.42);
    let ctrl_a = pos + dir * (len * 0.02) + nrm * width;
    let ctrl_b = pos + dir * (len * 0.12) - nrm * width;
    let mut pts = Vec::with_capacity(14);
    for k in 0..=6 {
        let t = k as f32 / 6.0;
        pts.push(quad_pt(back, ctrl_a, front, t));
    }
    for k in 0..=6 {
        let t = 1.0 - k as f32 / 6.0;
        pts.push(quad_pt(back, ctrl_b, front, t));
    }
    let stroke = Stroke::new((len * 0.17).clamp(0.7, 1.15), col);
    painter.add(Shape::line(pts, stroke));
    let vein = gray_color(tone * 0.88, alpha * 0.55);
    painter.line_segment(
        [back + dir * (len * 0.10), pos + dir * (len * 0.22)],
        Stroke::new((len * 0.10).clamp(0.55, 0.9), vein),
    );
}

fn quad_pt(a: Pos2, b: Pos2, c: Pos2, t: f32) -> Pos2 {
    let u = 1.0 - t;
    Pos2::new(
        u * u * a.x + 2.0 * u * t * b.x + t * t * c.x,
        u * u * a.y + 2.0 * u * t * b.y + t * t * c.y,
    )
}

fn mix_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let f = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(f(a.r(), b.r()), f(a.g(), b.g()), f(a.b(), b.b()))
}
