// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use albero_core::tree_layout::{LABEL_DEFAULT, LABEL_TAG, TreeLayout, TreePoint};
use ratatui::buffer::Buffer;

use super::super::camera::CanvasCamera;
use super::{
    CELL_H, CELL_W, CellRect, blend_background, colored_style, line_char, mix_color, put_colored,
    screen_to_cell, tint_color,
};
use crate::config;
use crate::geom2d::Rect;
use crate::tui::color_depth::ColorDepth;
use crate::tui::text::{display_width, sanitize_text, truncate_width, write_text};

fn place_label(
    anchor: (i32, i32),
    width: i32,
    preferred_side: f32,
    reserved: &[CellRect],
    area: CellRect,
) -> Option<CellRect> {
    let height = 1;
    if width <= 0 || area.w <= 2 || area.h <= 1 {
        return None;
    }
    let safe_left = area.x + 1;
    let safe_right = area.right() - 1;
    let safe_top = (area.y + 2).min(area.bottom());
    let safe_bottom = (area.bottom() - 1).max(safe_top);
    let max_x = (safe_right - width).max(safe_left);
    let max_y = (safe_bottom - height).max(safe_top);
    let preferred = if preferred_side >= 0.0 { 1 } else { -1 };
    let sides = [preferred, -preferred];
    for gap in [2i32, 3, 4, 5] {
        for side in sides {
            for dy in [0i32, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5, -6, 6] {
                let raw_x = if side > 0 {
                    anchor.0 + gap
                } else {
                    anchor.0 - gap - width
                };
                let x = raw_x.clamp(safe_left, max_x);
                let y = (anchor.1 + dy).clamp(safe_top, max_y);
                let rect = CellRect::new(x, y, width, height);
                if rect.contains(anchor.0, anchor.1) {
                    continue;
                }
                if reserved.iter().any(|r| r.intersects(rect)) {
                    continue;
                }
                return Some(rect);
            }
        }
    }
    None
}

fn label_name(raw: &str, max_width: i32) -> String {
    truncate_width(&sanitize_text(raw), max_width)
}

fn draw_leader(
    buf: &mut Buffer,
    a: (i32, i32),
    b: (i32, i32),
    box_rect: CellRect,
    color: crate::color::Color32,
    depth: ColorDepth,
) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let steps = dx.abs().max(dy.abs());
    if steps <= 0 {
        return;
    }
    let ch = line_char(dx as f32 * CELL_W, dy as f32 * CELL_H);
    for i in 1..steps {
        let t = i as f32 / steps as f32;
        let x = (a.0 as f32 + dx as f32 * t).round() as i32;
        let y = (a.1 as f32 + dy as f32 * t).round() as i32;
        if box_rect.contains(x, y) {
            continue;
        }
        put_colored(buf, x, y, ch, color, depth);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint_labels(
    buf: &mut Buffer,
    layout: &TreeLayout,
    camera: &CanvasCamera,
    viewport: Rect,
    close: f32,
    selected_id: Option<&str>,
    depth: ColorDepth,
    reserved: &mut Vec<CellRect>,
) {
    if layout.labels.is_empty() {
        return;
    }
    let area = CellRect::from_buffer(buf);
    if area.w <= 2 || area.h <= 1 {
        return;
    }
    let theme = config::theme();
    let max_name = (area.w - 6).clamp(1, 30);
    for lbl in &layout.labels {
        let anchor_screen = camera.world_to_screen(
            TreePoint {
                x: lbl.position.x,
                y: lbl.position.y,
            },
            viewport,
        );
        if !viewport.expanded(90.0).contains(anchor_screen) {
            continue;
        }
        let anchor = screen_to_cell(buf, viewport, anchor_screen);
        if !area.expanded(2, 2).contains(anchor.0, anchor.1) {
            continue;
        }
        let name = label_name(&lbl.name, max_name);
        if name.is_empty() {
            continue;
        }
        let box_w = display_width(&name) + 2;
        let Some(bg) = place_label(anchor, box_w, lbl.side, reserved, area) else {
            continue;
        };
        let is_default = lbl.priority == LABEL_DEFAULT;
        let is_tag = lbl.priority == LABEL_TAG;
        let hot = selected_id == Some(lbl.commit_id.as_str());
        let base = if hot {
            theme.selected_text()
        } else if is_default {
            mix_color(theme.text, theme.accent_soft(), 0.18 + 0.16 * close)
        } else if is_tag {
            mix_color(theme.muted, theme.accent_soft(), 0.25 + 0.15 * close)
        } else {
            mix_color(theme.muted, theme.text, 0.48 + 0.32 * close)
        };
        let colored = tint_color(base, lbl.branch_index);
        let color = blend_background(colored, if is_default { 0.98 } else { 0.90 });
        let leader_base = if is_default {
            mix_color(theme.accent_soft(), colored, 0.35)
        } else {
            mix_color(theme.muted, colored, 0.55)
        };
        let leader = blend_background(leader_base, 0.72);
        let target = (
            anchor.0.clamp(bg.x, bg.right() - 1),
            anchor.1.clamp(bg.y, bg.bottom() - 1),
        );
        draw_leader(buf, anchor, target, bg, leader, depth);
        let bg_style = super::background_style(depth);
        crate::tui::text::fill_rect(buf, bg.x, bg.y, bg.w, bg.h, bg_style);
        write_text(
            buf,
            bg.x + 1,
            bg.y,
            bg.w - 2,
            &name,
            colored_style(color, depth),
        );
        reserved.push(bg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_never_overlap() {
        let area = CellRect::new(0, 0, 120, 40);
        let mut reserved = Vec::new();
        let first = place_label((20, 10), 10, 1.0, &reserved, area).unwrap();
        reserved.push(first);
        let second = place_label((20, 10), 10, 1.0, &reserved, area).unwrap();
        reserved.push(second);
        let third = place_label((20, 10), 10, -1.0, &reserved, area).unwrap();
        assert!(!first.intersects(second));
        assert!(!first.intersects(third));
        assert!(!second.intersects(third));
    }

    #[test]
    fn cjk_and_emoji_branch_labels_keep_row_aligned() {
        let name = label_name("\u{1b}[32m功能🚀 ветка\u{1b}[0m", 12);
        assert!(!name.contains('\u{1b}'));
        assert!(display_width(&name) <= 12);
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 20, 2));
        let used = write_text(&mut buf, 0, 0, 12, &name, ratatui::style::Style::default());
        assert_eq!(used, display_width(&name));
        assert_eq!(display_width("功能🚀"), 6);
        for x in 0..20 {
            assert_eq!(buf[(x, 1)].symbol(), " ");
        }
    }
}
