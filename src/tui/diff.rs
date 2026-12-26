// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use albero_core::git::{
    DiffContent, DiffLimit, DiffLine, DiffLineKind, FileChangeKind, FileDiff, TextDiff,
};
use albero_core::history::state::HistoryState;
use ratatui::buffer::Buffer;
use ratatui::style::{Modifier, Style};

use super::color_depth::{ColorDepth, ratatui_color};
use super::inspector::{display_path_bytes, format_mode, format_size};
use super::text::{display_width, slice_columns, truncate_width, write_text};
use super::tree::CellRect;
use crate::color::Color32;
use crate::config;

#[cfg(test)]
pub(crate) static FORMATTED_LINES: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

pub(crate) struct DiffMetrics {
    pub view_height: i32,
    pub total_rows: i32,
    pub h_scrollable: bool,
}

pub(crate) fn format_hunk_header(
    old_start: u32,
    old_lines: u32,
    new_start: u32,
    new_lines: u32,
) -> String {
    fn range(start: u32, count: u32) -> String {
        if count == 1 {
            format!("{start}")
        } else {
            format!("{start},{count}")
        }
    }
    format!(
        "@@ -{} +{} @@",
        range(old_start, old_lines),
        range(new_start, new_lines)
    )
}

pub(crate) fn sanitize_diff_content(content: &str) -> String {
    let mut out = String::with_capacity(content.len());
    let mut col = 0usize;
    let mut chars = content.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\u{1b}' => match chars.next() {
                Some('[') => {
                    for next in chars.by_ref() {
                        if ('@'..='~').contains(&next) {
                            break;
                        }
                    }
                }
                Some(']' | 'P' | '^' | '_') => {
                    while let Some(next) = chars.next() {
                        if next == '\u{07}' {
                            break;
                        }
                        if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                            chars.next();
                            break;
                        }
                    }
                }
                Some(_) | None => {}
            },
            '\t' => {
                let spaces = 4 - (col % 4);
                for _ in 0..spaces {
                    out.push(' ');
                }
                col += spaces;
            }
            '\r' | '\u{feff}' => {}
            c if c.is_control() => {
                out.push(' ');
                col += 1;
            }
            c => {
                out.push(c);
                col += super::text::char_width(c);
            }
        }
    }
    out
}

fn format_diff_parts(line: &DiffLine, digits: usize) -> (String, String) {
    #[cfg(test)]
    FORMATTED_LINES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let number = match line.kind {
        DiffLineKind::Deletion => line.old_line.or(line.new_line),
        _ => line.new_line.or(line.old_line),
    };
    let number_col = number
        .map(|number| format!("{number:>digits$}"))
        .unwrap_or_else(|| " ".repeat(digits));
    let prefix = match line.kind {
        DiffLineKind::Context => ' ',
        DiffLineKind::Addition => '+',
        DiffLineKind::Deletion => '-',
    };
    (
        format!("{number_col} {prefix}"),
        sanitize_diff_content(&line.content),
    )
}

pub(crate) fn format_diff_line(line: &DiffLine, digits: usize) -> String {
    let (gutter, code) = format_diff_parts(line, digits);
    format!("{gutter}{code}")
}

pub(crate) fn diff_line_color(kind: DiffLineKind) -> Color32 {
    let theme = config::theme();
    match kind {
        DiffLineKind::Context => theme.secondary(),
        DiffLineKind::Addition => theme.addition,
        DiffLineKind::Deletion => theme.deletion,
    }
}

pub(crate) fn oversized_message(limit: DiffLimit) -> String {
    match limit {
        DiffLimit::BlobBytes { limit } => {
            format!(
                "Diff unavailable: file exceeds the {} limit.",
                format_size(limit as u64)
            )
        }
        DiffLimit::Lines { limit } => {
            format!("Diff unavailable: file exceeds the {limit} line limit.")
        }
        DiffLimit::EditDistance { limit } => {
            format!("Diff unavailable: too many changes beyond the {limit} edit limit.")
        }
        DiffLimit::OutputLines { limit } => {
            format!("Diff unavailable: output exceeds the {limit} line limit.")
        }
        DiffLimit::OutputBytes { limit } => {
            format!(
                "Diff unavailable: output exceeds the {} limit.",
                format_size(limit as u64)
            )
        }
    }
}

pub(crate) fn diff_meta(diff: &FileDiff) -> String {
    let mut parts = Vec::new();
    if diff.old_mode != diff.new_mode {
        match (diff.old_mode, diff.new_mode) {
            (Some(old), Some(new)) => {
                parts.push(format!("mode {}→{}", format_mode(old), format_mode(new)));
            }
            (None, Some(new)) => parts.push(format!("mode {}", format_mode(new))),
            (Some(old), None) => parts.push(format!("mode {}", format_mode(old))),
            (None, None) => {}
        }
    }
    match (diff.old_size, diff.new_size) {
        (Some(old), Some(new)) if old != new => {
            parts.push(format!("size {}→{}", format_size(old), format_size(new)));
        }
        (Some(size), None) => parts.push(format!("size {}", format_size(size))),
        (None, Some(size)) => parts.push(format!("size {}", format_size(size))),
        (Some(size), Some(_)) => parts.push(format!("size {}", format_size(size))),
        (None, None) => {}
    }
    parts.join(" · ")
}

#[derive(Clone, Copy)]
pub(crate) struct HunkView<'a> {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: &'a [DiffLine],
}

fn line_end(start: u32, count: u32) -> u32 {
    if count == 0 {
        start
    } else {
        start.saturating_add(count - 1)
    }
}

fn gutter_digits_views<'a>(hunks: impl IntoIterator<Item = HunkView<'a>>) -> usize {
    let mut digits = 2usize;
    for hunk in hunks {
        let max_number =
            line_end(hunk.old_start, hunk.old_lines).max(line_end(hunk.new_start, hunk.new_lines));
        digits = digits.max(max_number.to_string().len());
    }
    digits
}

fn hunk_rows(hunk: HunkView<'_>) -> i32 {
    // Only the last two lines of a hunk can carry the missing-final-newline
    // marker in a real diff; counting them keeps metadata work independent of
    // the total number of lines.
    let markers = hunk
        .lines
        .iter()
        .rev()
        .take(2)
        .filter(|line| !line.has_newline)
        .count() as i32;
    1 + hunk.lines.len() as i32 + markers
}

pub(crate) fn total_text_rows(text: &TextDiff) -> i32 {
    text.hunks
        .iter()
        .map(|hunk| {
            hunk_rows(HunkView {
                old_start: hunk.old_start,
                old_lines: hunk.old_lines,
                new_start: hunk.new_start,
                new_lines: hunk.new_lines,
                lines: &hunk.lines,
            })
        })
        .sum()
}

pub(crate) fn total_rows(diff: &FileDiff) -> i32 {
    match &diff.content {
        DiffContent::Text(text) => total_text_rows(text),
        _ => 0,
    }
}

fn gutter_digits_text(text: &TextDiff) -> usize {
    gutter_digits_views(text.hunks.iter().map(|hunk| HunkView {
        old_start: hunk.old_start,
        old_lines: hunk.old_lines,
        new_start: hunk.new_start,
        new_lines: hunk.new_lines,
        lines: &hunk.lines,
    }))
}

pub(crate) fn visible_content_width(state: &HistoryState, scroll: i32, view_height: i32) -> i32 {
    if view_height <= 0 || state.selected_file_path().is_none() {
        return 0;
    }
    let Some(diff) = state.diff() else {
        return 0;
    };
    let DiffContent::Text(text) = &diff.content else {
        return 0;
    };
    if text.hunks.is_empty() {
        return 0;
    }
    let total = total_text_rows(text);
    let scroll = scroll.clamp(0, (total - view_height).max(0));
    let end = scroll + view_height;
    let digits = gutter_digits_text(text);
    let gutter_width = digits as i32 + 2;
    let mut row = 0i32;
    let mut max_width = 0i32;
    for hunk in &text.hunks {
        if row >= end {
            break;
        }
        let header_row = row;
        row += 1;
        if header_row >= scroll && header_row < end {
            let header = format_hunk_header(
                hunk.old_start,
                hunk.old_lines,
                hunk.new_start,
                hunk.new_lines,
            );
            max_width = max_width.max(display_width(&header));
        }
        let line_count = hunk.lines.len() as i32;
        let lines_start = row;
        let start = if scroll <= lines_start {
            0
        } else if scroll >= lines_start + line_count - 2 {
            (line_count - 4).max(0)
        } else {
            (scroll - lines_start).min(line_count.saturating_sub(1))
        };
        row += start;
        for line in hunk.lines.iter().skip(start as usize) {
            if row >= end {
                return max_width;
            }
            if row >= scroll {
                let code = sanitize_diff_content(&line.content);
                max_width = max_width.max(gutter_width + display_width(&code));
            }
            row += 1;
            if !line.has_newline {
                if row >= end {
                    return max_width;
                }
                if row >= scroll {
                    max_width = max_width.max(display_width("\\ No newline at end of file"));
                }
                row += 1;
            }
        }
    }
    max_width
}
fn write_line(
    buf: &mut Buffer,
    x: i32,
    y: i32,
    width: i32,
    text: &str,
    color: Color32,
    depth: ColorDepth,
) {
    let style = Style::default()
        .bg(ratatui_color(config::theme().background, depth))
        .fg(ratatui_color(color, depth));
    write_text(buf, x, y, width, text, style);
}

fn draw_hunks<'a>(
    buf: &mut Buffer,
    rect: CellRect,
    hunks: impl IntoIterator<Item = HunkView<'a>> + Clone,
    scroll: &mut i32,
    h_scroll: &mut i32,
    depth: ColorDepth,
) -> (i32, i32, bool) {
    let view_height = rect.h.max(0);
    let total: i32 = hunks.clone().into_iter().map(hunk_rows).sum();
    let max_scroll = (total - view_height).max(0);
    *scroll = (*scroll).clamp(0, max_scroll);
    *h_scroll = (*h_scroll).max(0);
    let mut h_scrollable = *h_scroll > 0;
    if rect.w <= 0 || view_height <= 0 {
        return (view_height, total, h_scrollable);
    }
    let digits = gutter_digits_views(hunks.clone());
    let theme = config::theme();
    let mut row = 0i32;
    let mut drawn = 0i32;
    for hunk in hunks {
        let header_row = row;
        row += 1;
        if header_row >= *scroll && drawn < view_height {
            let header = format_hunk_header(
                hunk.old_start,
                hunk.old_lines,
                hunk.new_start,
                hunk.new_lines,
            );
            let shown = slice_columns(&header, 0, rect.w);
            write_line(
                buf,
                rect.x,
                rect.y + drawn,
                rect.w,
                &shown,
                theme.notice(),
                depth,
            );
            drawn += 1;
        }
        let line_count = hunk.lines.len() as i32;
        let lines_start = row;
        let start = if *scroll <= lines_start {
            0
        } else if *scroll >= lines_start + line_count - 2 {
            (line_count - 4).max(0)
        } else {
            (*scroll - lines_start).min(line_count.saturating_sub(1))
        };
        row += start;
        for line in hunk.lines.iter().skip(start as usize) {
            if drawn >= view_height {
                return (view_height, total, h_scrollable);
            }
            if row >= *scroll {
                let full = format_diff_line(line, digits);
                let split = (digits + 2).min(full.len());
                let (gutter, code) = full.split_at(split);
                let color = diff_line_color(line.kind);
                let gutter_w = display_width(gutter).min(rect.w);
                let code_w = (rect.w - gutter_w).max(0);
                if display_width(code) > code_w {
                    h_scrollable = true;
                }
                if *h_scroll == 0 {
                    let shown = slice_columns(&full, 0, rect.w);
                    write_line(buf, rect.x, rect.y + drawn, rect.w, &shown, color, depth);
                } else {
                    let shown_gutter = slice_columns(gutter, 0, rect.w);
                    write_line(
                        buf,
                        rect.x,
                        rect.y + drawn,
                        rect.w,
                        &shown_gutter,
                        color,
                        depth,
                    );
                    if code_w > 0 {
                        let shown_code = slice_columns(code, *h_scroll, code_w);
                        write_line(
                            buf,
                            rect.x + gutter_w,
                            rect.y + drawn,
                            code_w,
                            &shown_code,
                            color,
                            depth,
                        );
                    }
                }
                drawn += 1;
            }
            row += 1;
            if !line.has_newline {
                if drawn >= view_height {
                    return (view_height, total, h_scrollable);
                }
                if row >= *scroll {
                    let full = "\\ No newline at end of file";
                    let shown = slice_columns(full, 0, rect.w);
                    write_line(
                        buf,
                        rect.x,
                        rect.y + drawn,
                        rect.w,
                        &shown,
                        theme.muted,
                        depth,
                    );
                    drawn += 1;
                }
                row += 1;
            }
        }
    }
    (view_height, total, h_scrollable)
}

pub(crate) fn draw_text_diff(
    buf: &mut Buffer,
    rect: CellRect,
    text: &TextDiff,
    scroll: &mut i32,
    h_scroll: &mut i32,
    depth: ColorDepth,
) -> (i32, i32, bool) {
    let hunks = text.hunks.iter().map(|hunk| HunkView {
        old_start: hunk.old_start,
        old_lines: hunk.old_lines,
        new_start: hunk.new_start,
        new_lines: hunk.new_lines,
        lines: &hunk.lines,
    });
    draw_hunks(buf, rect, hunks, scroll, h_scroll, depth)
}

pub(crate) fn draw_content(
    buf: &mut Buffer,
    rect: CellRect,
    state: &HistoryState,
    scroll: &mut i32,
    h_scroll: &mut i32,
    depth: ColorDepth,
) -> DiffMetrics {
    let theme = config::theme();
    if rect.w <= 0 || rect.h <= 0 {
        return DiffMetrics {
            view_height: 0,
            total_rows: 0,
            h_scrollable: false,
        };
    }
    if state.selected_file_path().is_none() {
        write_line(
            buf,
            rect.x,
            rect.y,
            rect.w,
            "Select a changed file to inspect its diff.",
            theme.muted,
            depth,
        );
        return DiffMetrics {
            view_height: rect.h,
            total_rows: 0,
            h_scrollable: false,
        };
    }
    if state.is_diff_loading() {
        write_line(
            buf,
            rect.x,
            rect.y,
            rect.w,
            "Loading diff…",
            theme.secondary(),
            depth,
        );
        return DiffMetrics {
            view_height: rect.h,
            total_rows: 0,
            h_scrollable: false,
        };
    }
    if let Some(error) = state.diff_error() {
        let message = super::text::sanitize_text(&error.message);
        let text = if error.recovery == albero_core::history::state::ErrorRecovery::Retry {
            format!("{message}  [r] Retry")
        } else {
            message
        };
        write_line(
            buf,
            rect.x,
            rect.y,
            rect.w,
            &truncate_width(&text, rect.w),
            theme.error,
            depth,
        );
        return DiffMetrics {
            view_height: rect.h,
            total_rows: 0,
            h_scrollable: false,
        };
    }
    let Some(diff) = state.diff() else {
        write_line(
            buf,
            rect.x,
            rect.y,
            rect.w,
            "Loading diff…",
            theme.secondary(),
            depth,
        );
        return DiffMetrics {
            view_height: rect.h,
            total_rows: 0,
            h_scrollable: false,
        };
    };
    let (kind_label, kind_color) = match diff.change_kind {
        FileChangeKind::Added => ("added", theme.addition),
        FileChangeKind::Deleted => ("deleted", theme.deletion),
        FileChangeKind::Modified => ("modified", theme.secondary()),
        FileChangeKind::TypeChanged => ("type changed", theme.notice()),
    };
    let path = truncate_width(&display_path_bytes(&diff.path), rect.w);
    let bg = ratatui_color(theme.background, depth);
    let path_style = Style::default()
        .bg(bg)
        .fg(ratatui_color(theme.text, depth))
        .add_modifier(Modifier::BOLD);
    write_text(buf, rect.x, rect.y, rect.w, &path, path_style);
    if rect.h >= 2 {
        let kind_style = Style::default().bg(bg).fg(ratatui_color(kind_color, depth));
        let used = write_text(buf, rect.x, rect.y + 1, rect.w, kind_label, kind_style);
        let meta = diff_meta(diff);
        if !meta.is_empty() && used < rect.w {
            let meta = format!(" {meta}");
            let meta = truncate_width(&super::text::sanitize_text(&meta), rect.w - used);
            let meta_style = Style::default()
                .bg(bg)
                .fg(ratatui_color(theme.muted, depth));
            write_text(
                buf,
                rect.x + used,
                rect.y + 1,
                rect.w - used,
                &meta,
                meta_style,
            );
        }
    }
    let body = CellRect::new(rect.x, rect.y + 2, rect.w, rect.h - 2);
    if body.h <= 0 {
        return DiffMetrics {
            view_height: 0,
            total_rows: total_rows(diff),
            h_scrollable: false,
        };
    }
    match &diff.content {
        DiffContent::Text(text) => {
            if text.hunks.is_empty() {
                write_line(
                    buf,
                    body.x,
                    body.y,
                    body.w,
                    "No textual changes.",
                    theme.muted,
                    depth,
                );
                return DiffMetrics {
                    view_height: body.h,
                    total_rows: 0,
                    h_scrollable: false,
                };
            }
            let (view_height, total, h_scrollable) =
                draw_text_diff(buf, body, text, scroll, h_scroll, depth);
            DiffMetrics {
                view_height,
                total_rows: total,
                h_scrollable,
            }
        }
        DiffContent::Binary => {
            write_line(
                buf,
                body.x,
                body.y,
                body.w,
                "Binary file — text diff is not available.",
                theme.secondary(),
                depth,
            );
            DiffMetrics {
                view_height: body.h,
                total_rows: 0,
                h_scrollable: false,
            }
        }
        DiffContent::UnsupportedText => {
            write_line(
                buf,
                body.x,
                body.y,
                body.w,
                "Unsupported text encoding — no faithful text diff available.",
                theme.secondary(),
                depth,
            );
            DiffMetrics {
                view_height: body.h,
                total_rows: 0,
                h_scrollable: false,
            }
        }
        DiffContent::Submodule => {
            write_line(
                buf,
                body.x,
                body.y,
                body.w,
                "Submodule commit change.",
                theme.secondary(),
                depth,
            );
            DiffMetrics {
                view_height: body.h,
                total_rows: 0,
                h_scrollable: false,
            }
        }
        DiffContent::Oversized(limit) => {
            let message = oversized_message(*limit);
            let message = truncate_width(&super::text::sanitize_text(&message), body.w);
            write_line(
                buf,
                body.x,
                body.y,
                body.w,
                &message,
                theme.secondary(),
                depth,
            );
            DiffMetrics {
                view_height: body.h,
                total_rows: 0,
                h_scrollable: false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_paths_hunk_headers_and_limits_render_deterministically() {
        assert_eq!(format_hunk_header(1, 1, 1, 1), "@@ -1 +1 @@");
        assert_eq!(format_hunk_header(325, 0, 325, 3), "@@ -325,0 +325,3 @@");
        assert_eq!(format_hunk_header(15, 6, 15, 6), "@@ -15,6 +15,6 @@");
        assert_eq!(
            oversized_message(DiffLimit::OutputBytes { limit: 1024 * 1024 }),
            "Diff unavailable: output exceeds the 1.0 MiB limit."
        );
    }

    #[test]
    fn hundred_thousand_line_diff_draws_one_frame_without_formatting_all_lines() {
        let lines: Vec<DiffLine> = (0..100_000u32)
            .map(|index| DiffLine {
                kind: DiffLineKind::Context,
                old_line: Some(index + 1),
                new_line: Some(index + 1),
                content: format!("line {index}"),
                has_newline: true,
            })
            .collect();
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 80, 24));
        let rect = CellRect::new(0, 0, 80, 20);
        let mut scroll = 0;
        let mut h_scroll = 0;
        let before = FORMATTED_LINES.load(std::sync::atomic::Ordering::Relaxed);
        let (height, total, _) = draw_hunks(
            &mut buf,
            rect,
            std::iter::once(HunkView {
                old_start: 1,
                old_lines: 100_000,
                new_start: 1,
                new_lines: 100_000,
                lines: &lines,
            }),
            &mut scroll,
            &mut h_scroll,
            ColorDepth::Rgb,
        );
        let formatted = FORMATTED_LINES.load(std::sync::atomic::Ordering::Relaxed) - before;
        assert_eq!(height, 20);
        assert_eq!(total, 100_001);
        assert!(formatted < 100, "formatted {formatted} lines");
        let mut row = String::new();
        for x in 0..80 {
            row.push_str(buf[(x, 1)].symbol());
        }
        assert!(row.contains("line 0"), "{row}");
        // Scrolling near the end jumps straight to the visible lines.
        let mut scroll = 100_000;
        let before = FORMATTED_LINES.load(std::sync::atomic::Ordering::Relaxed);
        draw_hunks(
            &mut buf,
            rect,
            std::iter::once(HunkView {
                old_start: 1,
                old_lines: 100_000,
                new_start: 1,
                new_lines: 100_000,
                lines: &lines,
            }),
            &mut scroll,
            &mut h_scroll,
            ColorDepth::Rgb,
        );
        let formatted = FORMATTED_LINES.load(std::sync::atomic::Ordering::Relaxed) - before;
        assert!(
            formatted < 100,
            "formatted {formatted} lines while scrolled"
        );
        let mut row = String::new();
        for x in 0..80 {
            row.push_str(buf[(x, 19)].symbol());
        }
        assert!(row.contains("line 99999"), "{row}");
    }

    #[test]
    fn diff_lines_use_gutter_numbers_and_change_prefixes() {
        let addition = DiffLine {
            kind: DiffLineKind::Addition,
            old_line: None,
            new_line: Some(12),
            content: "added".to_owned(),
            has_newline: true,
        };
        let deletion = DiffLine {
            kind: DiffLineKind::Deletion,
            old_line: Some(3),
            new_line: None,
            content: "removed".to_owned(),
            has_newline: true,
        };
        let context = DiffLine {
            kind: DiffLineKind::Context,
            old_line: Some(4),
            new_line: Some(13),
            content: "same".to_owned(),
            has_newline: true,
        };
        assert_eq!(format_diff_line(&addition, 2), "12 +added");
        assert_eq!(format_diff_line(&deletion, 2), " 3 -removed");
        assert_eq!(format_diff_line(&context, 2), "13  same");
    }

    #[test]
    fn horizontal_scroll_keeps_gutter_fixed_and_reveals_long_lines() {
        let lines = vec![DiffLine {
            kind: DiffLineKind::Addition,
            old_line: None,
            new_line: Some(1),
            content: "0123456789abcdefghij".to_owned(),
            has_newline: true,
        }];
        let hunk = HunkView {
            old_start: 1,
            old_lines: 0,
            new_start: 1,
            new_lines: 1,
            lines: &lines,
        };
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 14, 3));
        let rect = CellRect::new(0, 0, 14, 3);
        let mut scroll = 0;
        let mut h_scroll = 0;
        let (_, _, scrollable) = draw_hunks(
            &mut buf,
            rect,
            std::iter::once(hunk),
            &mut scroll,
            &mut h_scroll,
            ColorDepth::Rgb,
        );
        assert!(scrollable);
        let row =
            |buf: &Buffer, y: u16| -> String { (0..14).map(|x| buf[(x, y)].symbol()).collect() };
        let first = row(&buf, 1);
        assert!(first.starts_with(" 1 +"), "{first}");
        assert!(first.contains("0123"), "{first}");
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 14, 3));
        h_scroll = 8;
        let (_, _, scrollable) = draw_hunks(
            &mut buf,
            rect,
            std::iter::once(hunk),
            &mut scroll,
            &mut h_scroll,
            ColorDepth::Rgb,
        );
        assert!(scrollable);
        let second = row(&buf, 1);
        assert!(second.starts_with(" 1 +"), "{second}");
        assert!(second.contains("89ab"), "{second}");
        assert_ne!(first, second);
    }

    #[test]
    fn escape_sequences_and_tabs_in_diff_lines_are_stripped() {
        let line = DiffLine {
            kind: DiffLineKind::Addition,
            old_line: None,
            new_line: Some(3),
            content: "\u{1b}[31mred\u{1b}[0m\tvalue\u{07}".to_owned(),
            has_newline: true,
        };
        let formatted = format_diff_line(&line, 2);
        assert!(!formatted.contains('\u{1b}'));
        assert!(!formatted.contains('\t'));
        assert!(formatted.contains("red"));
        assert!(formatted.contains("value"));
        assert_eq!(sanitize_diff_content("\u{1b}]8;;url\u{1b}\\link"), "link");
    }
}
