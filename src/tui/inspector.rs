// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use albero_core::git::{ChangedFile, Commit, DiffComparison, FileChangeKind};
use albero_core::history::state::{ErrorRecovery, HistoryState};
use ratatui::buffer::Buffer;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Widget};

use super::color_depth::{ColorDepth, ratatui_color};
use super::diff;
use super::text::{char_width, display_width, fill_rect, first_line, sanitize_text, write_text};
use super::tree::CellRect;
use crate::color::Color32;
use crate::config;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum InspectorFocus {
    #[default]
    Canvas,
    Files,
    Diff,
}

#[derive(Clone, Debug)]
pub(crate) struct InspectorState {
    pub open: bool,
    pub focus: InspectorFocus,
    pub commit_scroll: i32,
    pub diff_scroll: i32,
    pub diff_h_scroll: i32,
    pub files_height: i32,
    pub commit_width: i32,
    pub diff_height: i32,
    pub diff_width: i32,
    pub diff_total_rows: i32,
    pub reveal_file: bool,
}

impl Default for InspectorState {
    fn default() -> Self {
        Self {
            open: false,
            focus: InspectorFocus::Canvas,
            commit_scroll: 0,
            diff_scroll: 0,
            diff_h_scroll: 0,
            files_height: 10,
            commit_width: 40,
            diff_height: 10,
            diff_width: 40,
            diff_total_rows: 0,
            reveal_file: false,
        }
    }
}

impl InspectorState {
    pub(crate) fn open_files(&mut self) {
        self.open = true;
        self.focus = InspectorFocus::Files;
        self.commit_scroll = 0;
        self.diff_scroll = 0;
        self.diff_h_scroll = 0;
        self.reveal_file = true;
    }

    pub(crate) fn close(&mut self) {
        self.open = false;
        self.focus = InspectorFocus::Canvas;
        self.commit_scroll = 0;
        self.diff_scroll = 0;
        self.diff_h_scroll = 0;
        self.reveal_file = false;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hit {
    None,
    File(usize),
    Parent(usize),
    RetryChanges,
}

#[derive(Clone)]
struct Span {
    text: String,
    color: Color32,
    bold: bool,
}

#[derive(Clone)]
pub(crate) struct ViewLine {
    spans: Vec<Span>,
    pub(crate) hit: Hit,
    selected: bool,
}

fn span(text: impl Into<String>, color: Color32, bold: bool) -> Span {
    Span {
        text: text.into(),
        color,
        bold,
    }
}

fn simple_line(text: impl Into<String>, color: Color32, bold: bool) -> ViewLine {
    ViewLine {
        spans: vec![span(text, color, bold)],
        hit: Hit::None,
        selected: false,
    }
}

pub(crate) fn short_id(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

pub(crate) fn format_mode(mode: u32) -> String {
    format!("{mode:o}")
}

pub(crate) fn format_size(size: u64) -> String {
    const KIB: f64 = 1024.0;
    if size < 1024 {
        format!("{size} B")
    } else if (size as f64) < KIB * KIB {
        format!("{:.1} KiB", size as f64 / KIB)
    } else {
        format!("{:.1} MiB", size as f64 / (KIB * KIB))
    }
}

pub(crate) fn format_date(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

pub(crate) fn format_timestamp(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let seconds_of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = seconds_of_day / 3600;
    let minute = (seconds_of_day % 3600) / 60;
    let second = seconds_of_day % 60;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02} UTC")
}

pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

pub(crate) fn identity(name: &str, email: &str) -> String {
    match (name.is_empty(), email.is_empty()) {
        (true, true) => "(unknown)".to_owned(),
        (false, true) => name.to_owned(),
        (true, false) => format!("<{email}>"),
        (false, false) => format!("{name} <{email}>"),
    }
}

fn sanitize_inline(text: &str) -> String {
    sanitize_text(&text.replace('\t', "    "))
}

pub(crate) fn display_path_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == 0x1b {
            index += 1;
            if index < bytes.len() {
                match bytes[index] {
                    b'[' => {
                        index += 1;
                        while index < bytes.len() {
                            let b = bytes[index];
                            index += 1;
                            if (0x40..=0x7e).contains(&b) {
                                break;
                            }
                        }
                    }
                    b']' | b'P' | b'^' | b'_' => {
                        index += 1;
                        while index < bytes.len() {
                            if bytes[index] == 0x07 {
                                index += 1;
                                break;
                            }
                            if bytes[index] == 0x1b
                                && index + 1 < bytes.len()
                                && bytes[index + 1] == b'\\'
                            {
                                index += 2;
                                break;
                            }
                            index += 1;
                        }
                    }
                    _ => index += 1,
                }
            }
            continue;
        }
        match std::str::from_utf8(&bytes[index..]) {
            Ok(valid) => {
                let mut consumed = 0;
                for character in valid.chars() {
                    if character == '\u{1b}' {
                        break;
                    }
                    push_escaped_converted(&mut out, character);
                    consumed += character.len_utf8();
                }
                if consumed == valid.len() {
                    break;
                }
                index += consumed;
            }
            Err(error) => {
                let valid_len = error.valid_up_to();
                if valid_len > 0
                    && let Ok(valid) = std::str::from_utf8(&bytes[index..index + valid_len])
                    && let Some(character) = valid.chars().next()
                {
                    push_escaped_converted(&mut out, character);
                    index += character.len_utf8();
                    continue;
                }
                let bad = bytes[index + valid_len];
                out.push_str(&format!("\\x{bad:02x}"));
                index += valid_len + 1;
            }
        }
    }
    out
}

fn push_escaped_converted(out: &mut String, character: char) {
    match character {
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        c if c.is_control() => {
            out.push_str(&format!("\\u{{{:x}}}", c as u32));
        }
        c => out.push(c),
    }
}

pub(crate) fn changed_file_meta(file: &ChangedFile) -> String {
    if file.old_mode != file.new_mode {
        match (file.old_mode, file.new_mode) {
            (Some(old), Some(new)) => {
                format!("{}→{}", format_mode(old), format_mode(new))
            }
            (None, Some(new)) => format_mode(new),
            (Some(old), None) => format_mode(old),
            (None, None) => String::new(),
        }
    } else if let (Some(old), Some(new)) = (file.old_size, file.new_size) {
        if old == new {
            format_size(new)
        } else {
            format!("{}→{}", format_size(old), format_size(new))
        }
    } else {
        file.new_size
            .or(file.old_size)
            .map(format_size)
            .unwrap_or_default()
    }
}

pub(crate) fn empty_changes_message(comparison: &DiffComparison) -> String {
    match comparison {
        DiffComparison::RootAgainstEmptyTree => {
            "No changed files against the empty tree.".to_owned()
        }
        DiffComparison::Parent { index, .. } => {
            format!("No changed files against parent {}.", index + 1)
        }
    }
}

fn wrap_plain(text: &str, width: i32) -> Vec<String> {
    if width <= 0 {
        return vec![String::new()];
    }
    if display_width(text) <= width {
        return vec![text.to_owned()];
    }
    let mut out = Vec::new();
    let mut current = String::new();
    let mut used = 0i32;
    for character in text.chars() {
        let char_width = char_width(character) as i32;
        if char_width <= 0 {
            continue;
        }
        if used > 0 && used + char_width > width {
            out.push(std::mem::take(&mut current));
            used = 0;
        }
        current.push(character);
        used += char_width;
    }
    if !current.is_empty() || out.is_empty() {
        out.push(current);
    }
    out
}

fn push_wrapped(
    lines: &mut Vec<ViewLine>,
    text: impl Into<String>,
    color: Color32,
    bold: bool,
    width: i32,
) {
    for part in wrap_plain(&text.into(), width) {
        lines.push(simple_line(part, color, bold));
    }
}

fn push_wrapped_hit(
    lines: &mut Vec<ViewLine>,
    text: impl Into<String>,
    color: Color32,
    bold: bool,
    width: i32,
    hit: Hit,
) {
    for part in wrap_plain(&text.into(), width) {
        lines.push(ViewLine {
            spans: vec![span(part, color, bold)],
            hit,
            selected: false,
        });
    }
}

fn push_field(lines: &mut Vec<ViewLine>, label: &str, value: &str, width: i32) {
    let theme = config::theme();
    push_wrapped(lines, label, theme.muted, false, width);
    push_wrapped(lines, value, theme.text, false, width);
}

fn push_file_detail(lines: &mut Vec<ViewLine>, commit: &Commit, width: i32) {
    let theme = config::theme();
    push_wrapped(lines, "Commit details", theme.secondary(), true, width);
    push_field(lines, "Commit", &sanitize_inline(&commit.id), width);
    push_field(
        lines,
        "Author",
        &sanitize_inline(&identity(&commit.author_name, &commit.author_email)),
        width,
    );
    push_wrapped(
        lines,
        format!("Authored: {}", format_timestamp(commit.author_timestamp)),
        theme.muted,
        false,
        width,
    );
    if !commit.committer_name.is_empty() || !commit.committer_email.is_empty() {
        push_field(
            lines,
            "Committer",
            &sanitize_inline(&identity(&commit.committer_name, &commit.committer_email)),
            width,
        );
    }
    push_wrapped(
        lines,
        format!("Committed: {}", format_timestamp(commit.timestamp)),
        theme.muted,
        false,
        width,
    );
    push_wrapped(lines, "Parents", theme.secondary(), true, width);
    if commit.parent_ids.is_empty() {
        push_wrapped(lines, "(none)", theme.muted, false, width);
    } else {
        for parent in &commit.parent_ids {
            push_wrapped(
                lines,
                sanitize_inline(parent),
                theme.secondary(),
                false,
                width,
            );
        }
    }
    push_wrapped(lines, "Message", theme.secondary(), true, width);
    let message = if commit.message.is_empty() {
        "(no commit message)"
    } else {
        commit.message.as_str()
    };
    for line in message.lines() {
        push_wrapped(
            lines,
            sanitize_inline(line.trim_end_matches('\r')),
            theme.text,
            false,
            width,
        );
    }
}

pub(crate) fn build_commit_lines(state: &HistoryState, width: i32) -> Vec<ViewLine> {
    let theme = config::theme();
    let width = width.max(1);
    let mut lines = Vec::new();
    let Some(commit_id) = state.selected_commit_id() else {
        let prompt = if state.commit_count() == 0 {
            "No commit selected."
        } else {
            "Select a commit to inspect."
        };
        push_wrapped(&mut lines, prompt, theme.secondary(), false, width);
        return lines;
    };
    push_wrapped(
        &mut lines,
        format!("commit {}", short_id(commit_id)),
        theme.secondary(),
        true,
        width,
    );
    let commit = state.selected_commit();
    if let Some(commit) = commit {
        let subject = sanitize_inline(first_line(&commit.message));
        let subject = if subject.is_empty() {
            "(no commit message)".to_owned()
        } else {
            subject
        };
        push_wrapped(&mut lines, subject, theme.text, true, width);
        let author = if commit.author_name.is_empty() {
            "(unknown)".to_owned()
        } else {
            sanitize_inline(&commit.author_name)
        };
        push_wrapped(
            &mut lines,
            format!("{author}  {}", format_date(commit.timestamp)),
            theme.secondary(),
            false,
            width,
        );
        if commit.parent_ids.len() > 1 {
            push_wrapped(&mut lines, "Compare parent:", theme.muted, false, width);
            let selected_parent = state.selected_parent_index();
            for (index, parent) in commit.parent_ids.iter().enumerate() {
                let selected = selected_parent == Some(index);
                let color = if selected {
                    theme.selected_text()
                } else {
                    theme.secondary()
                };
                push_wrapped_hit(
                    &mut lines,
                    format!(
                        "{} {} {}",
                        if selected { "›" } else { " " },
                        index + 1,
                        short_id(&sanitize_inline(parent))
                    ),
                    color,
                    selected,
                    width,
                    Hit::Parent(index),
                );
            }
        } else {
            let comparison = if let Some(parent) = commit.parent_ids.first() {
                format!(
                    "Compared against parent {}",
                    short_id(&sanitize_inline(parent))
                )
            } else {
                "Root commit · compared against empty tree".to_owned()
            };
            push_wrapped(&mut lines, comparison, theme.muted, false, width);
        }
    } else {
        push_wrapped(
            &mut lines,
            "Loading commit…",
            theme.secondary(),
            false,
            width,
        );
    }
    push_wrapped(&mut lines, "Changed files", theme.secondary(), true, width);
    if state.is_changes_loading() {
        push_wrapped(
            &mut lines,
            "Loading changed files…",
            theme.secondary(),
            false,
            width,
        );
    } else if let Some(error) = state.changes_error() {
        let text = sanitize_inline(&error.message);
        let retry = error.recovery == ErrorRecovery::Retry;
        let hit = if retry { Hit::RetryChanges } else { Hit::None };
        push_wrapped_hit(
            &mut lines,
            if retry {
                format!("{text}  [r] Retry")
            } else {
                text
            },
            theme.error,
            false,
            width,
            hit,
        );
    } else if let Some(changes) = state.changes() {
        if changes.truncated {
            push_wrapped(
                &mut lines,
                format!(
                    "Showing first {} of {} files.",
                    changes.files.len(),
                    changes.total_files
                ),
                theme.muted,
                false,
                width,
            );
        }
        if changes.files.is_empty() {
            push_wrapped(
                &mut lines,
                empty_changes_message(&changes.comparison),
                theme.muted,
                false,
                width,
            );
        } else {
            let selected_path = state.selected_file_path();
            for (index, file) in changes.files.iter().enumerate() {
                let (status, status_color) = match file.change_kind {
                    FileChangeKind::Added => ("A", theme.addition),
                    FileChangeKind::Deleted => ("D", theme.deletion),
                    FileChangeKind::Modified => ("M", theme.secondary()),
                    FileChangeKind::TypeChanged => ("T", theme.notice()),
                };
                let selected = selected_path == Some(file.path.as_slice());
                let path_color = if selected {
                    theme.selected_text()
                } else {
                    theme.text
                };
                let path = display_path_bytes(&file.path);
                let meta = changed_file_meta(file);
                let mut spans = vec![
                    span(status, status_color, false),
                    span(" ", theme.muted, false),
                    span(path, path_color, selected),
                ];
                if !meta.is_empty() {
                    spans.push(span("  ", theme.muted, false));
                    spans.push(span(meta, theme.muted, false));
                }
                lines.push(ViewLine {
                    spans,
                    hit: Hit::File(index),
                    selected,
                });
            }
        }
    } else {
        push_wrapped(
            &mut lines,
            "No changed files loaded.",
            theme.muted,
            false,
            width,
        );
    }
    if let Some(commit) = commit {
        push_wrapped(&mut lines, "", theme.muted, false, width);
        push_file_detail(&mut lines, commit, width);
    }
    lines
}

pub(crate) fn panel_rect(
    area: CellRect,
    viewport_width: f32,
    selected_screen_x: Option<f32>,
) -> CellRect {
    if area.w < 100 {
        return area;
    }
    let width = ((area.w as f32 * 0.34).round() as i32)
        .clamp(32, 43)
        .min((area.w - 2).max(1));
    let y = (area.y + 1).min(area.bottom());
    let height = (area.h - 2).max(1).min(area.bottom() - y);
    let dock_left = selected_screen_x.is_some_and(|x| x > viewport_width * 0.5);
    let x = if dock_left {
        area.x + 1
    } else {
        area.right() - width - 1
    };
    CellRect::new(x.max(area.x), y, width, height)
}

pub(crate) fn layout_rects(
    area: CellRect,
    viewport_width: f32,
    selected_screen_x: Option<f32>,
    needed_width: i32,
) -> (CellRect, CellRect) {
    let base = panel_rect(area, viewport_width, selected_screen_x);
    let (commit, diff) = split_rects(base);
    if needed_width <= 0 || area.w < 100 || commit.w == 0 {
        return (commit, diff);
    }
    let max_width = (area.w - 2).max(commit.w);
    let target = ((needed_width + 4).max(commit.w)).min(max_width);
    if target <= commit.w {
        return (commit, diff);
    }
    let dock_left = selected_screen_x.is_some_and(|x| x > viewport_width * 0.5);
    let x = if dock_left {
        area.x + 1
    } else {
        area.right() - target - 1
    };
    (commit, CellRect::new(x.max(area.x), diff.y, target, diff.h))
}

pub(crate) fn split_rects(rect: CellRect) -> (CellRect, CellRect) {
    if rect.h <= 1 {
        return (rect, CellRect::new(rect.x, rect.y, rect.w, 0));
    }
    let gap = if rect.h >= 6 { 1 } else { 0 };
    let top_h = ((rect.h * 50) / 100).max(2).min((rect.h - gap - 2).max(1));
    let diff_h = rect.h - top_h - gap;
    let commit = CellRect::new(rect.x, rect.y, rect.w, top_h);
    let diff = CellRect::new(rect.x, rect.y + top_h + gap, rect.w, diff_h);
    (commit, diff)
}

pub(crate) fn inner_rect(rect: CellRect) -> CellRect {
    CellRect::new(
        rect.x + 2,
        rect.y + 1,
        (rect.w - 4).max(0),
        (rect.h - 2).max(0),
    )
}

fn show_h_scroll_indicator(h_scrollable: bool, h_scroll: i32) -> bool {
    h_scrollable && h_scroll > 0
}

fn draw_frame(buf: &mut Buffer, rect: CellRect, title: &'static str, depth: ColorDepth) {
    let area = buf.area;
    if rect.w < 2
        || rect.h < 2
        || rect.x < i32::from(area.left())
        || rect.y < i32::from(area.top())
        || rect.right() > i32::from(area.right())
        || rect.bottom() > i32::from(area.bottom())
    {
        return;
    }
    let theme = config::theme();
    let fill = ratatui_color(theme.background, depth);
    let border = ratatui_color(theme.border, depth);
    let title_color = ratatui_color(theme.secondary(), depth);
    fill_rect(
        buf,
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        Style::default().bg(fill),
    );
    let area_rect =
        ratatui::layout::Rect::new(rect.x as u16, rect.y as u16, rect.w as u16, rect.h as u16);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Plain)
        .border_style(Style::default().fg(border).bg(fill))
        .title(title)
        .title_style(Style::default().fg(title_color).bg(fill));
    Widget::render(block, area_rect, buf);
}

pub(crate) fn hit_at_commit_row(
    state: &HistoryState,
    inspector: &InspectorState,
    commit_rect: CellRect,
    row: i32,
) -> Hit {
    let inner = inner_rect(commit_rect);
    if !inner.contains(inner.x, row) || row < inner.y || row >= inner.bottom() {
        return Hit::None;
    }
    let lines = build_commit_lines(state, inner.w);
    let line_index = (row - inner.y) + inspector.commit_scroll;
    if line_index < 0 {
        return Hit::None;
    }
    lines
        .get(line_index as usize)
        .map(|line| line.hit)
        .unwrap_or(Hit::None)
}

pub(crate) fn draw(
    buf: &mut Buffer,
    commit_rect: CellRect,
    diff_rect: CellRect,
    state: &HistoryState,
    inspector: &mut InspectorState,
    depth: ColorDepth,
) {
    draw_frame(buf, commit_rect, "commit", depth);
    if diff_rect.h >= 2 {
        draw_frame(buf, diff_rect, "diff", depth);
    }
    let theme = config::theme();
    let commit_inner = inner_rect(commit_rect);
    if commit_inner.w > 0 && commit_inner.h > 0 {
        let lines = build_commit_lines(state, commit_inner.w);
        inspector.files_height = commit_inner.h;
        inspector.commit_width = commit_inner.w;
        if inspector.reveal_file {
            if let Some(selected_path) = state.selected_file_path()
                && let Some(changes) = state.changes()
                && let Some(file_index) = changes
                    .files
                    .iter()
                    .position(|file| file.path == selected_path)
                && let Some(line_index) = lines
                    .iter()
                    .position(|line| line.hit == Hit::File(file_index))
            {
                let line_index = line_index as i32;
                if line_index < inspector.commit_scroll {
                    inspector.commit_scroll = line_index;
                } else if line_index >= inspector.commit_scroll + commit_inner.h {
                    inspector.commit_scroll = line_index - commit_inner.h + 1;
                }
            }
            inspector.reveal_file = false;
        }
        let max_scroll = (lines.len() as i32 - commit_inner.h).max(0);
        inspector.commit_scroll = inspector.commit_scroll.clamp(0, max_scroll);
        for (visible, line) in lines
            .iter()
            .skip(inspector.commit_scroll as usize)
            .take(commit_inner.h as usize)
            .enumerate()
        {
            let y = commit_inner.y + visible as i32;
            let row_bg = if line.selected {
                theme.selection_bg()
            } else {
                theme.background
            };
            if line.selected {
                fill_rect(
                    buf,
                    commit_inner.x,
                    y,
                    commit_inner.w,
                    1,
                    Style::default().bg(ratatui_color(row_bg, depth)),
                );
            }
            let mut x = commit_inner.x;
            for part in &line.spans {
                if x >= commit_inner.right() {
                    break;
                }
                let mut style = Style::default()
                    .fg(ratatui_color(part.color, depth))
                    .bg(ratatui_color(row_bg, depth));
                if part.bold {
                    style = style.add_modifier(Modifier::BOLD);
                }
                let used = write_text(buf, x, y, commit_inner.right() - x, &part.text, style);
                x += used;
            }
        }
    }
    let diff_inner = inner_rect(diff_rect);
    if diff_inner.w > 0 && diff_inner.h > 0 {
        let needed = diff::visible_content_width(state, inspector.diff_scroll, diff_inner.h);
        if needed <= diff_inner.w {
            inspector.diff_h_scroll = 0;
        }
        let metrics = diff::draw_content(
            buf,
            diff_inner,
            state,
            &mut inspector.diff_scroll,
            &mut inspector.diff_h_scroll,
            depth,
        );
        inspector.diff_height = metrics.view_height;
        inspector.diff_width = diff_inner.w;
        inspector.diff_total_rows = metrics.total_rows;
        if show_h_scroll_indicator(metrics.h_scrollable, inspector.diff_h_scroll)
            && diff_rect.w >= 6
            && diff_rect.h >= 2
        {
            let style = Style::default()
                .bg(ratatui_color(theme.background, depth))
                .fg(ratatui_color(theme.secondary(), depth));
            write_text(buf, diff_rect.right() - 2, diff_rect.y, 1, "↔", style);
        }
    } else {
        inspector.diff_height = 0;
        inspector.diff_width = 0;
        inspector.diff_total_rows = 0;
    }
}

#[cfg(test)]
mod tests {
    use albero_core::git::{ChangedFile, DiffComparison, FileChangeKind};
    use albero_core::history::state::HistoryState;

    use super::*;

    #[test]
    fn byte_paths_and_hunk_headers_render_deterministically() {
        assert_eq!(
            display_path_bytes(b"dir with space/caf\xc3\xa9.txt"),
            "dir with space/caf\u{e9}.txt"
        );
        assert_eq!(display_path_bytes(b"bad\xffname\n"), "bad\\xffname\\n");
        assert_eq!(
            display_path_bytes(b"\x1b[31mred\x1b[0m\tname"),
            "red\\tname"
        );
    }

    #[test]
    fn dates_sizes_and_identities_format_like_main() {
        assert_eq!(format_date(0), "1970-01-01");
        assert_eq!(format_timestamp(0), "1970-01-01 00:00:00 UTC");
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(format_size(1024), "1.0 KiB");
        assert_eq!(format_size(1024 * 1024), "1.0 MiB");
        assert_eq!(identity("", ""), "(unknown)");
        assert_eq!(identity("A", "a@e"), "A <a@e>");
        assert_eq!(format_mode(0o100644), "100644");
    }

    #[test]
    fn changed_file_metadata_and_empty_messages_match_main() {
        let file = ChangedFile {
            path: b"a".to_vec(),
            change_kind: FileChangeKind::Modified,
            old_mode: Some(0o100644),
            new_mode: Some(0o100755),
            old_oid: None,
            new_oid: None,
            old_size: Some(1),
            new_size: Some(2),
        };
        assert_eq!(changed_file_meta(&file), "100644→100755");
        assert_eq!(
            empty_changes_message(&DiffComparison::RootAgainstEmptyTree),
            "No changed files against the empty tree."
        );
        assert_eq!(
            empty_changes_message(&DiffComparison::Parent {
                index: 1,
                parent_id: "p".to_owned()
            }),
            "No changed files against parent 2."
        );
    }

    #[test]
    fn docks_on_wide_screens_and_fills_small_screens() {
        let area = CellRect::new(0, 0, 120, 40);
        let left = panel_rect(area, 120.0 * 8.8, Some(120.0 * 8.8));
        assert_eq!(left.x, 1);
        assert!(left.w >= 32 && left.w <= 43);
        let right = panel_rect(area, 120.0 * 8.8, Some(0.0));
        assert_eq!(right.right(), 119);
        let small = CellRect::new(0, 0, 80, 24);
        assert_eq!(panel_rect(small, 80.0 * 8.8, Some(0.0)), small);
    }

    #[test]
    fn narrow_diff_panel_uses_full_terminal_width() {
        let area = CellRect::new(0, 0, 80, 24);
        let panel = panel_rect(area, 80.0 * 8.8, Some(480.0));
        assert_eq!(panel, area);
        let (commit, diff) = split_rects(panel);
        assert_eq!(commit.w, 80);
        assert_eq!(diff.w, 80);
        assert_eq!(diff.x, 0);
        let (commit, diff) = layout_rects(area, 80.0 * 8.8, Some(480.0), 300);
        assert_eq!(commit.w, 80);
        assert_eq!(diff.w, 80);
        assert_eq!(diff.x, 0);
    }

    #[test]
    fn horizontal_scroll_indicator_only_shows_while_scrolled() {
        assert!(!show_h_scroll_indicator(true, 0));
        assert!(!show_h_scroll_indicator(false, 4));
        assert!(show_h_scroll_indicator(true, 4));
    }

    #[test]
    fn commit_window_width_is_constant_regardless_of_diff_content_width() {
        let area = CellRect::new(0, 0, 120, 40);
        let base = panel_rect(area, 120.0 * 8.8, None);
        let base_commit = split_rects(base).0;
        for needed in [0, 40, 70, 500] {
            let (commit, diff) = layout_rects(area, 120.0 * 8.8, None, needed);
            assert_eq!(commit, base_commit);
            assert_eq!(diff.y, split_rects(base).1.y);
            assert_eq!(diff.h, split_rects(base).1.h);
            assert!(diff.w >= commit.w);
        }
        let (_, diff) = layout_rects(area, 120.0 * 8.8, None, 70);
        assert_eq!(diff.w, 74);
        assert!(diff.w > base_commit.w);
        assert_eq!(diff.right(), area.right() - 1);
        let (_, clamped) = layout_rects(area, 120.0 * 8.8, None, 500);
        assert_eq!(clamped.w, area.w - 2);
        assert!(clamped.x > area.x);
        assert!(clamped.right() < area.right());
        let left_dock = Some(120.0 * 8.8);
        let (commit, diff) = layout_rects(area, 120.0 * 8.8, left_dock, 70);
        assert_eq!(
            commit,
            split_rects(panel_rect(area, 120.0 * 8.8, left_dock)).0
        );
        assert_eq!(diff.x, area.x + 1);
        assert_eq!(diff.w, 74);
    }

    #[test]
    fn small_areas_do_not_panic() {
        let state = HistoryState::new();
        for (w, h) in [(80u16, 24u16), (20, 5), (1, 1), (0, 0)] {
            let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, w, h));
            let area = CellRect::from_buffer(&buf);
            let (commit, diff) = layout_rects(area, f32::from(w) * 8.8, None, 0);
            let mut inspector = InspectorState {
                open: true,
                ..InspectorState::default()
            };
            draw(
                &mut buf,
                commit,
                diff,
                &state,
                &mut inspector,
                ColorDepth::Rgb,
            );
        }
    }
}
