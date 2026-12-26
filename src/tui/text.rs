// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use ratatui::buffer::Buffer;
use ratatui::style::Style;

pub(crate) fn sanitize_text(input: &str) -> String {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\u{1b}' {
            i += 1;
            if i >= chars.len() {
                break;
            }
            match chars[i] {
                '[' => {
                    i += 1;
                    while i < chars.len() {
                        let c = chars[i];
                        i += 1;
                        if ('@'..='~').contains(&c) {
                            break;
                        }
                    }
                }
                ']' | 'P' | '^' | '_' => {
                    i += 1;
                    while i < chars.len() {
                        if chars[i] == '\u{07}' {
                            i += 1;
                            break;
                        }
                        if chars[i] == '\u{1b}' && i + 1 < chars.len() && chars[i + 1] == '\\' {
                            i += 2;
                            break;
                        }
                        i += 1;
                    }
                }
                _ => {
                    i += 1;
                    if i < chars.len() {
                        i += 1;
                    }
                }
            }
            continue;
        }
        if ch.is_control() || ('\u{7f}'..='\u{9f}').contains(&ch) {
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

pub(crate) fn char_width(ch: char) -> usize {
    let code = ch as u32;
    if ch.is_control()
        || matches!(
            code,
            0x0300..=0x036f
                | 0x0483..=0x0489
                | 0x0591..=0x05bd
                | 0x05bf
                | 0x05c1..=0x05c2
                | 0x0610..=0x061a
                | 0x064b..=0x065f
                | 0x1ab0..=0x1aff
                | 0x1dc0..=0x1dff
                | 0x200b..=0x200f
                | 0x202a..=0x202e
                | 0x2060..=0x206f
                | 0x20d0..=0x20ff
                | 0xfe00..=0xfe0f
                | 0xfe20..=0xfe2f
                | 0xe0100..=0xe01ef
        )
    {
        return 0;
    }
    if matches!(
        code,
        0x1100..=0x115f
            | 0x231a..=0x231b
            | 0x2329..=0x232a
            | 0x23e9..=0x23ec
            | 0x23f0
            | 0x23f3
            | 0x25fd..=0x25fe
            | 0x2614..=0x2615
            | 0x2648..=0x2653
            | 0x267f
            | 0x2693
            | 0x26a1
            | 0x26aa..=0x26ab
            | 0x26bd..=0x26be
            | 0x26c4..=0x26c5
            | 0x26ce
            | 0x26d4
            | 0x26ea
            | 0x26f2..=0x26f3
            | 0x26f5
            | 0x26fa
            | 0x26fd
            | 0x2705
            | 0x270a..=0x270b
            | 0x2728
            | 0x274c
            | 0x274e
            | 0x2753..=0x2755
            | 0x2757
            | 0x2795..=0x2797
            | 0x27b0
            | 0x27bf
            | 0x2b1b..=0x2b1c
            | 0x2b50
            | 0x2b55
            | 0x2e80..=0x303e
            | 0x3040..=0xa4cf
            | 0xac00..=0xd7a3
            | 0xf900..=0xfaff
            | 0xfe10..=0xfe19
            | 0xfe30..=0xfe6f
            | 0xff00..=0xff60
            | 0xffe0..=0xffe6
            | 0x1f000..=0x1faff
            | 0x20000..=0x3fffd
    ) {
        return 2;
    }
    1
}

pub(crate) fn display_width(text: &str) -> i32 {
    text.chars().map(|ch| char_width(ch) as i32).sum()
}

pub(crate) fn truncate_width(text: &str, max_width: i32) -> String {
    if max_width <= 0 {
        return String::new();
    }
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let width = char_width(ch) as i32;
        if width == 0 {
            continue;
        }
        if used + width > max_width - 1 {
            break;
        }
        out.push(ch);
        used += width;
    }
    out.push('…');
    out
}

pub(crate) fn wrap_words_width(text: &str, max_width: i32) -> Vec<String> {
    if max_width <= 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        let mut used = 0;
        for word in paragraph.split_whitespace() {
            let word_width = display_width(word);
            if current.is_empty() {
                if word_width <= max_width {
                    current.push_str(word);
                    used = word_width;
                } else {
                    split_word(word, max_width, &mut lines, &mut current, &mut used);
                }
            } else if used + 1 + word_width <= max_width {
                current.push(' ');
                current.push_str(word);
                used += 1 + word_width;
            } else {
                lines.push(std::mem::take(&mut current));
                used = 0;
                if word_width <= max_width {
                    current.push_str(word);
                    used = word_width;
                } else {
                    split_word(word, max_width, &mut lines, &mut current, &mut used);
                }
            }
        }
        if !current.is_empty() || paragraph.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

fn split_word(
    word: &str,
    max_width: i32,
    lines: &mut Vec<String>,
    current: &mut String,
    used: &mut i32,
) {
    for ch in word.chars() {
        let width = char_width(ch) as i32;
        if width == 0 {
            continue;
        }
        if *used + width > max_width && !current.is_empty() {
            lines.push(std::mem::take(current));
            *used = 0;
        }
        if width <= max_width {
            current.push(ch);
            *used += width;
        }
    }
}

pub(crate) fn slice_columns(text: &str, start: i32, max_width: i32) -> String {
    if max_width <= 0 {
        return String::new();
    }
    let mut col = 0;
    let mut out = String::new();
    let mut used = 0;
    for ch in text.chars() {
        let width = char_width(ch) as i32;
        if width == 0 {
            continue;
        }
        if col + width <= start {
            col += width;
            continue;
        }
        if col < start {
            col += width;
            continue;
        }
        if used + width > max_width {
            break;
        }
        out.push(ch);
        used += width;
        col += width;
    }
    out
}

pub(crate) fn first_line(text: &str) -> &str {
    text.lines()
        .next()
        .unwrap_or("")
        .trim_end_matches('\r')
        .trim()
}

fn clear_wide_at(buf: &mut Buffer, x: i32, y: i32, style: Style) {
    let area = buf.area;
    let left = i32::from(area.left());
    let right = i32::from(area.right());
    let top = i32::from(area.top());
    let bottom = i32::from(area.bottom());
    if y < top || y >= bottom || x >= right {
        return;
    }
    if x > left {
        let px = x - 1;
        if let Some(prev) = buf.cell((px as u16, y as u16)) {
            let width = display_width(prev.symbol());
            if width > 1 {
                for cx in px..px + width {
                    if cx >= right {
                        break;
                    }
                    if let Some(cell) = buf.cell_mut((cx as u16, y as u16)) {
                        cell.set_symbol(" ");
                        cell.set_style(style);
                    }
                }
            }
        }
    }
    if x < left {
        return;
    }
    if let Some(cell) = buf.cell((x as u16, y as u16)) {
        let width = display_width(cell.symbol());
        if width > 1 {
            for cx in x + 1..x + width {
                if cx >= right {
                    break;
                }
                if let Some(next) = buf.cell_mut((cx as u16, y as u16)) {
                    next.set_symbol(" ");
                    next.set_style(style);
                }
            }
        }
    }
}

pub(crate) fn put_char(buf: &mut Buffer, x: i32, y: i32, ch: char, style: Style) {
    let width = char_width(ch) as i32;
    if width <= 0 {
        return;
    }
    write_text(buf, x, y, width, &ch.to_string(), style);
}

pub(crate) fn fill_rect(buf: &mut Buffer, x: i32, y: i32, width: i32, height: i32, style: Style) {
    for row in y..y.saturating_add(height) {
        for col in x..x.saturating_add(width) {
            put_char(buf, col, row, ' ', style);
        }
    }
}

pub(crate) fn write_text(
    buf: &mut Buffer,
    x: i32,
    y: i32,
    max_width: i32,
    text: &str,
    style: Style,
) -> i32 {
    let area = buf.area;
    let left = i32::from(area.left());
    let right = i32::from(area.right());
    let top = i32::from(area.top());
    let bottom = i32::from(area.bottom());
    if y < top || y >= bottom || max_width <= 0 || x >= right {
        return 0;
    }
    let mut cx = x;
    let mut used = 0;
    for ch in text.chars() {
        let width = char_width(ch) as i32;
        if width <= 0 {
            continue;
        }
        if used + width > max_width || cx + width > right {
            break;
        }
        if cx < left {
            cx += width;
            used += width;
            continue;
        }
        for col in cx..cx + width {
            clear_wide_at(buf, col, y, style);
        }
        let symbol = ch.to_string();
        if let Some(cell) = buf.cell_mut((cx as u16, y as u16)) {
            cell.set_symbol(&symbol);
            cell.set_style(style);
        }
        for col in cx + 1..cx + width {
            if let Some(cell) = buf.cell_mut((col as u16, y as u16)) {
                cell.set_symbol(" ");
                cell.set_style(style);
            }
        }
        cx += width;
        used += width;
    }
    used
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_chars_and_ansi_are_stripped() {
        assert_eq!(sanitize_text("\u{1b}[31mred\u{1b}[0m"), "red");
        assert_eq!(sanitize_text("a\u{07}b\tc\nd"), "abcd");
        assert_eq!(
            sanitize_text("\u{1b}]8;;https://example.com\u{1b}\\link\u{1b}]8;;\u{1b}\\"),
            "link"
        );
        assert_eq!(sanitize_text("clean\u{7f}\u{9b}text"), "cleantext");
    }

    #[test]
    fn cjk_and_emoji_keep_row_aligned() {
        let text = "功能🚀ok";
        assert_eq!(display_width(text), 8);
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 10, 2));
        let style = Style::default();
        assert_eq!(write_text(&mut buf, 0, 0, 10, text, style), 8);
        assert_eq!(buf[(0, 0)].symbol(), "功");
        assert_eq!(buf[(1, 0)].symbol(), " ");
        assert_eq!(buf[(2, 0)].symbol(), "能");
        assert_eq!(buf[(3, 0)].symbol(), " ");
        assert_eq!(buf[(4, 0)].symbol(), "🚀");
        assert_eq!(buf[(5, 0)].symbol(), " ");
        assert_eq!(buf[(6, 0)].symbol(), "o");
        assert_eq!(buf[(7, 0)].symbol(), "k");
        assert_eq!(buf[(0, 1)].symbol(), " ");
        assert_eq!(truncate_width(text, 6), "功能…");
        assert_eq!(display_width(&truncate_width(text, 6)), 5);
    }

    #[test]
    fn slices_columns_without_breaking_wide_characters() {
        assert_eq!(slice_columns("abcdef", 0, 3), "abc");
        assert_eq!(slice_columns("abcdef", 2, 3), "cde");
        assert_eq!(slice_columns("功能🚀ok", 2, 4), "能🚀");
        assert_eq!(slice_columns("abc", 10, 3), "");
        assert_eq!(slice_columns("abc", 0, 0), "");
    }

    #[test]
    fn wraps_banners_at_word_boundaries() {
        let lines = wrap_words_width("alpha beta gamma delta", 11);
        assert_eq!(lines, vec!["alpha beta", "gamma delta"]);
        let lines = wrap_words_width("abcdefghij klm", 5);
        assert_eq!(lines, vec!["abcde", "fghij", "klm"]);
        let lines = wrap_words_width("功能🚀 分支", 6);
        assert_eq!(lines, vec!["功能🚀", "分支"]);
    }

    #[test]
    fn overwriting_a_wide_char_clears_both_cells() {
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 4, 1));
        let style = Style::default();
        write_text(&mut buf, 0, 0, 4, "分a", style);
        put_char(&mut buf, 1, 0, 'x', style);
        assert_eq!(buf[(0, 0)].symbol(), " ");
        assert_eq!(buf[(1, 0)].symbol(), "x");
        assert_eq!(buf[(2, 0)].symbol(), "a");
    }
}
