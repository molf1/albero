use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2};

use crate::git::{GraphEdgeKind, GraphNodeKind};

use super::canvas::CanvasCamera;
use super::decor::Decor;
use super::tree_layout::{Limb, NODE_RADIUS, TreeBranch, TreeBranchRoute, TreeLayout, TreePoint};

const BRANCH_FIRST: Color32 = Color32::from_rgb(132, 138, 134);
const BRANCH_ADDITIONAL: Color32 = Color32::from_rgb(86, 92, 88);
const BRANCH_BACKWARD: Color32 = Color32::from_rgb(108, 114, 110);
const BRANCH_CONTINUATION: Color32 = Color32::from_rgb(70, 76, 72);
const NODE_FILL: Color32 = Color32::from_rgb(9, 11, 9);
const NODE_NORMAL: Color32 = Color32::from_rgb(156, 164, 158);
const NODE_SELECTED: Color32 = Color32::from_rgb(246, 249, 246);
const NODE_HEAD: Color32 = Color32::from_rgb(206, 214, 208);
const BOUNDARY_COLOR: Color32 = Color32::from_rgb(118, 126, 120);
const LABEL_COLOR: Color32 = Color32::from_rgb(124, 132, 126);
const LABEL_SELECTED: Color32 = Color32::from_rgb(238, 244, 239);
const HEAD_COLOR: Color32 = Color32::from_rgb(206, 214, 208);

pub(crate) fn paint_scene(
    ui: &egui::Ui,
    layout: &TreeLayout,
    camera: &CanvasCamera,
    viewport: Rect,
    selected_commit_id: Option<&str>,
    head_commit_id: Option<&str>,
    hovered_commit_id: Option<&str>,
    reveal: f32,
    motion_time: f32,
    time: f32,
    decor: Option<&Decor>,
    branch_scratch: &mut Vec<usize>,
) {
    let painter = ui.painter().with_clip_rect(viewport);
    let reveal = reveal.clamp(0.0, 1.0);
    if reveal <= 0.001 {
        return;
    }
    if let Some(decor) = decor {
        decor.paint_ground(&painter, camera, viewport, time);
    }
    let to_screen = |point: TreePoint| camera.world_to_screen(point, viewport);
    let visible = camera
        .visible_world_bounds(viewport)
        .expand(32.0 / camera.zoom.max(0.001));

    for limb in &layout.limbs {
        paint_limb(
            &painter,
            limb,
            camera,
            viewport,
            reveal,
            selected_commit_id,
            decor,
            &to_screen,
        );
    }
    layout.branches_in_bounds(&visible, branch_scratch);
    for &index in branch_scratch.iter() {
        let branch = &layout.branches[index];
        paint_branch(
            &painter,
            branch,
            camera,
            viewport,
            reveal,
            selected_commit_id,
            &to_screen,
        );
    }
    let twig_node_range = layout.nodes_in_y_range(visible.min_y, visible.max_y);
    for node in &layout.nodes[twig_node_range.clone()] {
        let anchor = to_screen(node.twig_anchor);
        let tip = to_screen(node.position);
        if anchor.distance(tip) < 0.8 {
            continue;
        }
        let limb = layout.limbs.get(node.branch_index);
        let depth = limb.map(|limb| limb.depth).unwrap_or(0);
        let base_width = decor
            .map(|decor| decor.twig_screen_width(depth, camera.zoom))
            .unwrap_or(1.2);
        let highlighted = selected_commit_id == Some(node.commit_id.as_str())
            || head_commit_id == Some(node.commit_id.as_str());
        let width = if highlighted {
            base_width * 1.18
        } else {
            base_width
        };
        let tone = match depth {
            0 => 118u8,
            1 => 102,
            _ => 88,
        };
        let color = if highlighted {
            mix(Color32::from_rgb(tone, tone, tone), NODE_SELECTED, 0.28)
        } else {
            Color32::from_rgb(tone, tone, tone)
        };
        let phase = node.commit_id.bytes().fold(0u32, |acc, byte| {
            acc.wrapping_mul(31).wrapping_add(byte as u32)
        }) as f32
            * 0.019;
        let sway =
            ((time * 1.15 + phase).sin() * 0.65 + (time * 0.47 + phase * 1.7).sin() * 0.35) * 0.032;
        paint_curved_twig(
            &painter,
            anchor,
            tip,
            width,
            fade(color, reveal * 0.94),
            sway,
        );
    }
    if let Some(decor) = decor {
        decor.paint_foliage(&painter, camera, viewport, time);
    }

    let node_range = layout.nodes_in_y_range(visible.min_y, visible.max_y);
    for indicator in &layout.indicators {
        if indicator.point.x < visible.min_x - 16.0
            || indicator.point.x > visible.max_x + 16.0
            || indicator.point.y < visible.min_y - 16.0
            || indicator.point.y > visible.max_y + 16.0
        {
            continue;
        }
        let center = to_screen(indicator.point);
        let radius = (4.0 * camera.zoom).clamp(2.2, 4.5);
        painter.circle_filled(center, radius, fade(NODE_FILL, reveal));
        painter.circle_stroke(
            center,
            radius,
            Stroke::new(1.0, fade(BOUNDARY_COLOR, reveal * 0.85)),
        );
    }

    for node in &layout.nodes[node_range] {
        let screen = to_screen(node.position);
        if !viewport.expand(72.0).contains(screen) {
            continue;
        }
        let is_selected = selected_commit_id == Some(node.commit_id.as_str());
        let is_head = head_commit_id == Some(node.commit_id.as_str());
        let is_hovered = hovered_commit_id == Some(node.commit_id.as_str());
        let select_t = ui.ctx().animate_bool_with_time(
            ui.scope_id().with(("tree-select", node.commit_id.as_str())),
            is_selected,
            motion_time,
        );
        let base_radius = (NODE_RADIUS * camera.zoom * 0.62).clamp(1.8, 6.5);
        let color = mix(
            match node.kind {
                GraphNodeKind::Normal => NODE_NORMAL,
                GraphNodeKind::Merge | GraphNodeKind::Root => NODE_HEAD,
            },
            NODE_SELECTED,
            select_t,
        );

        let pulse = (time * 3.1).sin();
        if select_t > 0.01 {
            let halo_radius = base_radius + 4.2 + pulse * 0.7 * select_t;
            painter.circle_stroke(
                screen,
                halo_radius,
                Stroke::new(
                    1.35,
                    fade(NODE_SELECTED, reveal * select_t * (0.78 + 0.14 * pulse)),
                ),
            );
        }
        if is_hovered && !is_selected {
            let hover_wave = (time * 4.6).sin() * 0.45;
            painter.circle_stroke(
                screen,
                base_radius + 3.0 + hover_wave,
                Stroke::new(1.0, fade(NODE_NORMAL, reveal * 0.55)),
            );
        }
        if is_head {
            painter.circle_stroke(
                screen,
                base_radius + 6.2,
                Stroke::new(1.0, fade(HEAD_COLOR, reveal * 0.85)),
            );
            if camera.zoom >= 0.5 {
                let indicator = Pos2::new(screen.x - base_radius - 12.0, screen.y);
                painter.text(
                    indicator,
                    Align2::RIGHT_CENTER,
                    "HEAD",
                    FontId::monospace(9.5),
                    fade(HEAD_COLOR, reveal * 0.9),
                );
            }
        }

        if node.kind == GraphNodeKind::Root {
            paint_root_flare(&painter, screen, base_radius, reveal);
        }
        paint_node(
            &painter,
            screen,
            base_radius,
            node.kind,
            color,
            select_t,
            reveal,
        );

        let zoomed_labels = camera.zoom >= 1.25;
        if zoomed_labels || is_selected || is_head || is_hovered {
            let short = short_id(&node.commit_id);
            let subject = elide_chars(&node.subject, 44);
            let text = if zoomed_labels || is_selected {
                format!("{short}  {subject}")
            } else if is_head {
                format!("{short}  HEAD")
            } else {
                short.to_owned()
            };
            let color = if is_selected {
                fade(LABEL_SELECTED, reveal)
            } else if is_head {
                fade(HEAD_COLOR, reveal * 0.92)
            } else if is_hovered {
                fade(LABEL_SELECTED, reveal * 0.82)
            } else {
                fade(LABEL_COLOR, reveal * 0.9)
            };
            let position = Pos2::new(screen.x + base_radius + 10.0, screen.y);
            painter.text(
                position,
                Align2::LEFT_CENTER,
                text,
                FontId::monospace(10.5),
                color,
            );
        }
    }
    for (index, limb) in layout.limbs.iter().enumerate() {
        if index == 0 {
            continue;
        }
        let Some(name) = &limb.name else {
            continue;
        };
        let Some(&tip) = limb.path.last() else {
            continue;
        };
        let screen = to_screen(tip);
        if !viewport.expand(90.0).contains(screen) {
            continue;
        }
        let side = if limb.side < 0.0 { -1.0 } else { 1.0 };
        let label_color = Color32::from_rgb(158, 170, 162);
        let galley = painter.layout_no_wrap(
            name.clone(),
            FontId::monospace(9.5),
            fade(label_color, reveal),
        );
        let size = galley.size();
        let pos = if side < 0.0 {
            Pos2::new(screen.x - 10.0 - size.x, screen.y - 18.0)
        } else {
            Pos2::new(screen.x + 10.0, screen.y - 18.0)
        };
        let rect = Rect::from_min_size(pos, size).expand(2.5);
        painter.rect_filled(
            rect,
            3.0,
            fade(Color32::from_rgb(13, 17, 14), reveal * 0.86),
        );
        painter.galley(pos, galley, fade(label_color, reveal));
    }
}

fn paint_curved_twig(
    painter: &Painter,
    anchor: Pos2,
    tip: Pos2,
    width: f32,
    color: Color32,
    sway: f32,
) {
    let delta = tip - anchor;
    let length = delta.length();
    if length < 0.8 || !length.is_finite() {
        return;
    }
    let lift = (delta.x.abs() * 0.20).min(length * 0.34);
    let wave = sway * length;
    let control1 = Pos2::new(
        anchor.x + delta.x * 0.34 + wave * 0.35,
        anchor.y + delta.y * 0.34 - lift - wave,
    );
    let control2 = Pos2::new(
        anchor.x + delta.x * 0.68 + wave * 0.65,
        anchor.y + delta.y * 0.68 - lift * 0.72 - wave * 0.8,
    );
    let segments = 7usize;
    let mut previous = anchor;
    for step in 1..=segments {
        let t = step as f32 / segments as f32;
        let u = 1.0 - t;
        let point = Pos2::new(
            u * u * u * anchor.x
                + 3.0 * u * u * t * control1.x
                + 3.0 * u * t * t * control2.x
                + t * t * t * tip.x,
            u * u * u * anchor.y
                + 3.0 * u * u * t * control1.y
                + 3.0 * u * t * t * control2.y
                + t * t * t * tip.y,
        );
        let segment_width = width * (1.0 - 0.32 * t);
        painter.line_segment(
            [previous, point],
            Stroke::new(segment_width.max(0.6), color),
        );
        previous = point;
    }
    painter.circle_filled(anchor, (width * 0.48).max(0.6), color);
    painter.circle_filled(tip, (width * 0.42).max(0.5), color);
}

fn paint_limb(
    painter: &Painter,
    limb: &Limb,
    camera: &CanvasCamera,
    viewport: Rect,
    reveal: f32,
    selected_commit_id: Option<&str>,
    decor: Option<&Decor>,
    to_screen: &impl Fn(TreePoint) -> Pos2,
) {
    if limb.path.len() < 2 {
        return;
    }
    let points: Vec<Pos2> = limb.path.iter().map(|&point| to_screen(point)).collect();
    let bounds = Rect::from_min_max(
        Pos2::new(
            points.iter().map(|p| p.x).fold(f32::INFINITY, f32::min),
            points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min),
        ),
        Pos2::new(
            points.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max),
            points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max),
        ),
    )
    .expand(24.0);
    if !viewport.intersects(bounds) {
        return;
    }
    let base_color = match limb.depth {
        0 => BRANCH_FIRST,
        1 => mix(BRANCH_FIRST, BRANCH_ADDITIONAL, 0.35),
        _ => BRANCH_ADDITIONAL,
    };
    let selected_here =
        selected_commit_id.is_some_and(|commit_id| limb.name.as_deref() == Some(commit_id));
    let color = if selected_here {
        mix(base_color, NODE_SELECTED, 0.2)
    } else {
        base_color
    };
    let start_width = decor
        .map(|decor| decor.branch_screen_width(limb.depth, limb.girth_start, camera.zoom))
        .unwrap_or((limb.girth_start * camera.zoom).clamp(0.8, 8.0));
    let end_width = decor
        .map(|decor| decor.branch_screen_width(limb.depth, limb.girth_end, camera.zoom))
        .unwrap_or((limb.girth_end * camera.zoom).clamp(0.6, 6.0));
    let segments = points.len() - 1;
    for index in 0..segments {
        let t0 = index as f32 / segments as f32;
        let t1 = (index + 1) as f32 / segments as f32;
        let tm = (t0 + t1) * 0.5;
        let width = start_width + (end_width - start_width) * tm;
        painter.line_segment(
            [points[index], points[index + 1]],
            Stroke::new(width.max(0.7), fade(color, reveal)),
        );
        if width > 1.6 {
            let radius = width * 0.5;
            painter.circle_filled(points[index], radius, fade(color, reveal));
            if index + 1 == segments {
                painter.circle_filled(points[index + 1], radius, fade(color, reveal));
            }
        }
    }
    let mut normals: Vec<Vec2> = Vec::with_capacity(points.len());
    for index in 0..points.len() {
        let prev = points[index.saturating_sub(1)];
        let next = points[(index + 1).min(points.len() - 1)];
        let tangent = next - prev;
        let length = tangent.length().max(0.001);
        normals.push(Vec2::new(-tangent.y / length, tangent.x / length));
    }
    let width_at = |index: usize| {
        let t = index as f32 / (points.len() - 1).max(1) as f32;
        start_width + (end_width - start_width) * t
    };
    let highlight_color = fade(mix(color, NODE_SELECTED, 0.18), reveal * 0.22);
    let mut previous: Option<Pos2> = None;
    for index in 0..points.len() {
        let width = width_at(index);
        let point = points[index] + normals[index] * (-0.16 * width);
        if let Some(prev) = previous {
            if width > 1.6 {
                painter.line_segment(
                    [prev, point],
                    Stroke::new((width * 0.30).max(0.55), highlight_color),
                );
            }
        }
        previous = Some(point);
    }
    let groove_count = if limb.depth == 0 {
        4
    } else if limb.depth == 1 && start_width > 2.0 {
        2
    } else {
        0
    };
    let groove_fracs = [-0.34f32, -0.12, 0.10, 0.32];
    let groove_color = Color32::from_rgba_unmultiplied(11, 15, 12, 165);
    for groove in 0..groove_count {
        let frac = if limb.depth == 0 {
            groove_fracs[groove % 4]
        } else if groove == 0 {
            -0.26
        } else {
            0.24
        };
        let mut prev: Option<Pos2> = None;
        for index in 0..points.len() {
            let width = width_at(index);
            if width < 2.1 {
                prev = None;
                continue;
            }
            let wave = (index as f32 * 0.37 + groove as f32 * 1.3 + limb.fork_level).sin() * 0.10;
            let point = points[index] + normals[index] * ((frac + wave) * width);
            let salt = index * 5 + groove * 3 + limb.depth * 7;
            let visible = salt % 13 > 1;
            if let (Some(prev), true) = (prev, visible) {
                painter.line_segment(
                    [prev, point],
                    Stroke::new((width * 0.15).clamp(0.55, 1.7), fade(groove_color, reveal)),
                );
            }
            prev = Some(point);
        }
    }
    if limb.depth == 0 && points.len() > 10 {
        for (knot, t) in [0.34f32, 0.66].iter().enumerate() {
            let index = ((*t * (points.len() - 1) as f32) as usize).min(points.len() - 1);
            let width = width_at(index);
            if width > 3.0 {
                let center = points[index]
                    + normals[index] * ((if knot == 0 { -0.12 } else { 0.15 }) * width);
                let radius = (width * 0.20).max(1.2);
                let knot_color = Color32::from_rgba_unmultiplied(11, 15, 12, 170);
                painter.circle_stroke(
                    center,
                    radius,
                    Stroke::new((width * 0.11).clamp(0.6, 1.4), fade(knot_color, reveal)),
                );
                painter.circle_stroke(
                    center,
                    radius * 0.55,
                    Stroke::new((width * 0.10).clamp(0.55, 1.2), fade(knot_color, reveal)),
                );
                painter.circle_filled(center, (radius * 0.24).max(0.6), fade(knot_color, reveal));
            }
        }
    }
}

fn paint_branch(
    painter: &Painter,
    branch: &TreeBranch,
    camera: &CanvasCamera,
    viewport: Rect,
    reveal: f32,
    selected_commit_id: Option<&str>,
    to_screen: &impl Fn(TreePoint) -> Pos2,
) {
    if !branch.is_connector
        && branch.kind == GraphEdgeKind::FirstParent
        && branch.route == TreeBranchRoute::Direct
    {
        return;
    }
    let base_color = match branch.route {
        TreeBranchRoute::Continuation => BRANCH_CONTINUATION,
        TreeBranchRoute::Backward => BRANCH_BACKWARD,
        TreeBranchRoute::Direct => match branch.kind {
            GraphEdgeKind::FirstParent => BRANCH_FIRST,
            GraphEdgeKind::AdditionalParent => BRANCH_ADDITIONAL,
        },
    };
    let highlighted = selected_commit_id == Some(branch.source_commit_id.as_str())
        || selected_commit_id == Some(branch.target_parent_id.as_str());
    let base_color = if branch.is_connector {
        mix(base_color, BRANCH_CONTINUATION, 0.68)
    } else {
        base_color
    };
    let color = if highlighted {
        mix(base_color, NODE_SELECTED, 0.35)
    } else {
        base_color
    };
    let width = if branch.is_connector { 0.95 } else { 1.35 };
    let width = if highlighted { width * 1.25 } else { width };
    let width = (width * (0.82 + camera.zoom * 0.18)).clamp(0.7, 2.4);
    let start_width = width;
    let end_width = width;
    let depth_fade = match branch.depth {
        0 => 1.0,
        1 => 0.94,
        _ => 0.86,
    };
    let alpha = match branch.route {
        TreeBranchRoute::Continuation => 0.72,
        TreeBranchRoute::Backward => 0.85,
        TreeBranchRoute::Direct => 1.0,
    } * depth_fade
        * if branch.is_connector { 0.55 } else { 0.85 };
    let points = [
        to_screen(branch.start),
        to_screen(branch.control1),
        to_screen(branch.control2),
        to_screen(branch.end),
    ];
    let bounds = Rect::from_min_max(
        Pos2::new(
            points
                .iter()
                .map(|point| point.x)
                .fold(f32::INFINITY, f32::min),
            points
                .iter()
                .map(|point| point.y)
                .fold(f32::INFINITY, f32::min),
        ),
        Pos2::new(
            points
                .iter()
                .map(|point| point.x)
                .fold(f32::NEG_INFINITY, f32::max),
            points
                .iter()
                .map(|point| point.y)
                .fold(f32::NEG_INFINITY, f32::max),
        ),
    )
    .expand(4.0);
    if !viewport.intersects(bounds) {
        return;
    }
    let color = fade(color, reveal * alpha);
    if branch.route == TreeBranchRoute::Backward {
        let width = start_width.max(end_width);
        paint_dashed_cubic(painter, points, Stroke::new(width, color));
    } else {
        paint_tapered_cubic(painter, points, start_width, end_width, color, camera.zoom);
    }
}

fn paint_tapered_cubic(
    painter: &Painter,
    points: [Pos2; 4],
    start_width: f32,
    end_width: f32,
    color: Color32,
    zoom: f32,
) {
    let segments = if zoom < 0.3 { 10 } else { 16 };
    let mut previous = points[0];
    for step in 1..=segments {
        let t = step as f32 / segments as f32;
        let next = cubic_point(points, t);
        let progress = (step as f32 - 0.5) / segments as f32;
        let width = start_width + (end_width - start_width) * progress;
        painter.line_segment([previous, next], Stroke::new(width, color));
        previous = next;
    }
}

fn paint_root_flare(painter: &Painter, center: Pos2, radius: f32, reveal: f32) {
    let length = (radius * 5.2).clamp(13.0, 34.0);
    let color = fade(BRANCH_FIRST, reveal * 0.42);
    let stroke = Stroke::new((0.82 + radius * 0.06).clamp(0.8, 1.3), color);
    for (side, drop) in [
        (-1.0, 0.65),
        (-0.45, 0.95),
        (0.0, 1.05),
        (0.45, 0.95),
        (1.0, 0.65),
    ] {
        let start = Pos2::new(center.x + side * radius * 0.22, center.y + radius * 0.35);
        let control = Pos2::new(
            center.x + side * length * 0.28,
            center.y + length * drop * 0.88,
        );
        let end = Pos2::new(center.x + side * length * 0.95, center.y + length * drop);
        let mut previous = start;
        for step in 1..=6 {
            let t = step as f32 / 6.0;
            let u = 1.0 - t;
            let next = Pos2::new(
                u * u * start.x + 2.0 * u * t * control.x + t * t * end.x,
                u * u * start.y + 2.0 * u * t * control.y + t * t * end.y,
            );
            painter.line_segment([previous, next], stroke);
            previous = next;
        }
    }
}

fn paint_node(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    kind: GraphNodeKind,
    color: Color32,
    selected_t: f32,
    reveal: f32,
) {
    match kind {
        GraphNodeKind::Normal => {
            painter.circle_filled(center, radius, fade(color, reveal));
        }
        GraphNodeKind::Root => {
            painter.circle_filled(center, radius, fade(NODE_FILL, reveal));
            painter.circle_stroke(
                center,
                radius * 0.92,
                Stroke::new(1.35, fade(color, reveal)),
            );
            painter.circle_filled(center, radius * 0.3, fade(color, reveal));
        }
        GraphNodeKind::Merge => {
            let outer = radius * 1.22 + selected_t * 0.8;
            let diamond = vec![
                Pos2::new(center.x, center.y - outer),
                Pos2::new(center.x + outer, center.y),
                Pos2::new(center.x, center.y + outer),
                Pos2::new(center.x - outer, center.y),
            ];
            let fill = mix(NODE_FILL, NODE_SELECTED, selected_t * 0.18);
            painter.add(Shape::convex_polygon(
                diamond,
                fade(fill, reveal),
                Stroke::new(1.35 + selected_t * 0.35, fade(color, reveal)),
            ));
            if selected_t > 0.25 {
                painter.circle_filled(
                    center,
                    radius * 0.24,
                    fade(NODE_SELECTED, reveal * selected_t),
                );
            }
        }
    }
}

fn paint_dashed_cubic(painter: &Painter, points: [Pos2; 4], stroke: Stroke) {
    const SEGMENTS: usize = 28;
    const DASH: f32 = 5.5;
    const GAP: f32 = 3.5;
    let mut previous = points[0];
    let mut remaining = DASH;
    let mut drawing = true;
    for step in 1..=SEGMENTS {
        let t = step as f32 / SEGMENTS as f32;
        let next = cubic_point(points, t);
        let mut segment_start = previous;
        let mut segment = next - previous;
        let mut length = segment.length();
        while length > f32::EPSILON {
            if length <= remaining {
                if drawing && length > 0.05 {
                    painter.line_segment([segment_start, next], stroke);
                }
                remaining -= length;
                if remaining <= f32::EPSILON {
                    remaining = if drawing { GAP } else { DASH };
                    drawing = !drawing;
                }
                break;
            }
            let step_fraction = remaining / length;
            let split = segment_start + segment * step_fraction;
            if drawing && remaining > 0.05 {
                painter.line_segment([segment_start, split], stroke);
            }
            segment_start = split;
            segment = next - segment_start;
            length = segment.length();
            remaining = if drawing { GAP } else { DASH };
            drawing = !drawing;
        }
        previous = next;
    }
}

fn cubic_point(points: [Pos2; 4], t: f32) -> Pos2 {
    let u = 1.0 - t;
    let uu = u * u;
    let tt = t * t;
    let weights = [uu * u, 3.0 * uu * t, 3.0 * u * tt, tt * t];
    let mut x = 0.0;
    let mut y = 0.0;
    for (point, weight) in points.iter().zip(weights) {
        x += point.x * weight;
        y += point.y * weight;
    }
    Pos2::new(x, y)
}

fn fade(color: Color32, factor: f32) -> Color32 {
    let alpha = (color.a() as f32 * factor.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn mix(from: Color32, to: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let channel = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
    Color32::from_rgb(
        channel(from.r(), to.r()),
        channel(from.g(), to.g()),
        channel(from.b(), to.b()),
    )
}

fn short_id(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

fn elide_chars(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_bounded_and_colors_fade_monotonically() {
        let long = "a".repeat(120);
        let elided = elide_chars(&long, 12);
        assert_eq!(elided.chars().count(), 12);
        assert!(elided.ends_with('…'));
        assert_eq!(short_id("0123456789"), "0123456");
        assert_eq!(fade(LABEL_COLOR, 0.0).a(), 0);
        assert_eq!(fade(LABEL_COLOR, 1.0).a(), 255);
        assert_eq!(mix(NODE_FILL, NODE_SELECTED, 0.0), NODE_FILL);
        assert_eq!(mix(NODE_FILL, NODE_SELECTED, 1.0), NODE_SELECTED);
    }
}
