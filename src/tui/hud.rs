// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use albero_core::git::Head;
use albero_core::history::state::{ErrorRecovery, LoadingState, ViewError};
use ratatui::buffer::Buffer;
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, BorderType, Borders, Widget};

use super::color_depth::{ColorDepth, ratatui_color};
use super::text::{
    display_width, fill_rect, sanitize_text, truncate_width, wrap_width, write_text,
};
use super::tree::CellRect;
use crate::color::Color32;
use crate::config;

#[derive(Clone)]
pub(crate) struct HudInput {
    pub repo_name: Option<String>,
    pub head: Option<Head>,
    pub loading: LoadingState,
    pub error: Option<ViewError>,
    pub notice: Option<String>,
    pub focus_warning: Option<String>,
    pub config_warning: Option<String>,
    pub commit_count: usize,
    pub zoom: f32,
    pub tree_only: bool,
}

impl Default for HudInput {
    fn default() -> Self {
        Self {
            repo_name: None,
            head: None,
            loading: LoadingState::Idle,
            error: None,
            notice: None,
            focus_warning: None,
            config_warning: None,
            commit_count: 0,
            zoom: 1.0,
            tree_only: false,
        }
    }
}

#[derive(Clone, Copy)]
struct PanelColors {
    fill: Color32,
    border: Color32,
    title: Color32,
    text: Color32,
}

#[derive(Clone)]
struct HudLine {
    text: String,
    color: Color32,
    bold: bool,
}

#[derive(Clone)]
struct TextOverlay {
    x: i32,
    y: i32,
    text: String,
    color: Color32,
}

struct PanelLayout {
    rect: CellRect,
    title: &'static str,
    colors: PanelColors,
    lines: Vec<HudLine>,
}

#[derive(Default)]
pub(crate) struct HudLayout {
    pub(crate) reserved: Vec<CellRect>,
    top: Option<TextOverlay>,
    zoom: Option<TextOverlay>,
    f1: Option<TextOverlay>,
    banners: Vec<PanelLayout>,
    panel: Option<PanelLayout>,
    hint: Option<PanelLayout>,
}

fn error_colors(theme: &config::Theme) -> PanelColors {
    if theme.is_monochrome() {
        PanelColors {
            fill: theme.text,
            border: theme.background,
            title: theme.background,
            text: theme.background,
        }
    } else {
        PanelColors {
            fill: theme.error_bg(),
            border: theme.error,
            title: theme.error,
            text: theme.error,
        }
    }
}

fn notice_colors(theme: &config::Theme) -> PanelColors {
    PanelColors {
        fill: theme.notice_bg(),
        border: theme.border,
        title: theme.notice(),
        text: theme.notice(),
    }
}

fn normal_colors(theme: &config::Theme) -> PanelColors {
    PanelColors {
        fill: theme.background,
        border: theme.border,
        title: theme.secondary(),
        text: theme.text,
    }
}

fn short_id(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

pub(crate) fn corner_label(repo_name: &str, head: &Head) -> String {
    let repo = sanitize_text(repo_name);
    match head {
        Head::Branch { name, commit } => {
            format!("{repo}:{}@{}", sanitize_text(name), short_id(commit))
        }
        Head::Detached { commit } => format!("{repo}:@{}", short_id(commit)),
        Head::Unborn { branch } => format!("{repo}:{}", sanitize_text(branch)),
    }
}

pub(crate) fn corner_label_fit(repo_name: &str, head: &Head, max_width: i32) -> String {
    truncate_width(&corner_label(repo_name, head), max_width)
}

#[allow(clippy::too_many_arguments)]
fn push_banner(
    out: &mut HudLayout,
    y: &mut i32,
    limit: i32,
    area: CellRect,
    margin: i32,
    title: &'static str,
    text: String,
    colors: PanelColors,
) {
    if area.w < 8 || *y + 3 > limit {
        return;
    }
    let max_w = (area.w - margin * 2).clamp(4, 78);
    let inner = (max_w - 4).max(1);
    let lines = wrap_width(&text, inner);
    let visible = ((limit - *y - 2).max(1) as usize).min(lines.len().max(1));
    let shown = &lines[..visible.min(lines.len())];
    let content_w = shown
        .iter()
        .map(|line| display_width(line))
        .max()
        .unwrap_or(0);
    let width = (content_w + 4).clamp(4, max_w);
    let x = area.x + margin;
    let rect = CellRect::new(x, *y, width, visible as i32 + 2);
    if out.reserved.iter().any(|r| r.intersects(rect)) {
        return;
    }
    out.banners.push(PanelLayout {
        rect,
        title,
        colors,
        lines: shown
            .iter()
            .map(|line| HudLine {
                text: line.clone(),
                color: colors.text,
                bold: false,
            })
            .collect(),
    });
    out.reserved.push(rect);
    *y += rect.h + 1;
}

pub(crate) fn layout(area: CellRect, input: &HudInput) -> HudLayout {
    let theme = config::theme();
    let mut out = HudLayout::default();
    if input.tree_only || area.w <= 1 || area.h <= 1 {
        return out;
    }
    let margin = if area.w >= 3 { 1 } else { 0 };
    let has_repo = input.repo_name.is_some();
    let normal = has_repo && input.head.is_some() && input.commit_count > 0;
    if normal {
        let max_top_w = (area.w - margin * 2).max(1);
        let text = corner_label_fit(
            input.repo_name.as_deref().unwrap_or(""),
            input.head.as_ref().expect("normal state has a head"),
            max_top_w,
        );
        out.top = Some(TextOverlay {
            x: area.x + margin,
            y: area.y,
            text,
            color: theme.text,
        });
        out.reserved.push(CellRect::new(area.x, area.y, area.w, 1));

        let bottom_y = area.bottom() - 1;
        let zoom_text = format!("[{:.0}%]", input.zoom.max(0.0) * 100.0);
        let zoom_w = display_width(&zoom_text);
        if zoom_w <= area.w - margin * 2 {
            out.zoom = Some(TextOverlay {
                x: area.x + margin,
                y: bottom_y,
                text: zoom_text,
                color: theme.muted,
            });
        }
        let f1_text = "[F1]";
        let f1_w = display_width(f1_text);
        let f1_x = area.right() - margin - f1_w;
        if f1_w <= area.w - margin * 2
            && out
                .zoom
                .as_ref()
                .is_none_or(|zoom| f1_x > zoom.x + display_width(&zoom.text))
        {
            out.f1 = Some(TextOverlay {
                x: f1_x,
                y: bottom_y,
                text: f1_text.to_owned(),
                color: theme.muted,
            });
        }
        out.reserved
            .push(CellRect::new(area.x, bottom_y, area.w, 1));
    }

    let mut y = (area.y + 1).min(area.bottom());
    let banner_limit = if normal {
        area.bottom() - 1
    } else {
        area.bottom()
    };
    let error_colors = error_colors(theme);
    let notice_colors = notice_colors(theme);
    let mut banners = Vec::new();
    if let Some(warning) = &input.config_warning {
        banners.push(("config", sanitize_text(warning), error_colors));
    }
    if let Some(error) = &input.error {
        let mut text = sanitize_text(&error.message);
        if error.recovery == ErrorRecovery::Retry {
            text.push_str("  [r] Retry");
        }
        banners.push(("error", text, error_colors));
    }
    if let Some(warning) = &input.focus_warning {
        banners.push(("hint", sanitize_text(warning), notice_colors));
    }
    if let Some(notice) = &input.notice {
        banners.push(("hint", sanitize_text(notice), notice_colors));
    }
    for (title, text, colors) in banners {
        push_banner(
            &mut out,
            &mut y,
            banner_limit,
            area,
            margin,
            title,
            text,
            colors,
        );
    }

    if !normal && area.w >= 8 {
        let colors = normal_colors(theme);
        let mut lines: Vec<HudLine> = Vec::new();
        let title = if !has_repo {
            lines.push(HudLine {
                text: "albero~$".to_owned(),
                color: theme.muted,
                bold: false,
            });
            lines.push(HudLine {
                text: "Hello World".to_owned(),
                color: theme.text,
                bold: true,
            });
            lines.push(HudLine {
                text: "Open Albero inside a Git repository.".to_owned(),
                color: theme.secondary(),
                bold: false,
            });
            lines.push(HudLine {
                text: "cd into a repository directory and run albero.".to_owned(),
                color: theme.muted,
                bold: false,
            });
            if input.loading == LoadingState::Initial {
                lines.push(HudLine {
                    text: "Opening repository…".to_owned(),
                    color: theme.secondary(),
                    bold: false,
                });
            }
            "albero"
        } else {
            if input.loading == LoadingState::Initial {
                lines.push(HudLine {
                    text: "Loading history…".to_owned(),
                    color: theme.secondary(),
                    bold: false,
                });
            } else if input.error.is_some() {
                lines.push(HudLine {
                    text: "History is unavailable.".to_owned(),
                    color: theme.secondary(),
                    bold: false,
                });
            } else {
                lines.push(HudLine {
                    text: "No commits yet".to_owned(),
                    color: theme.text,
                    bold: true,
                });
                lines.push(HudLine {
                    text: "This repository has no commits to show.".to_owned(),
                    color: theme.muted,
                    bold: false,
                });
            }
            "history"
        };
        let panel_limit = if normal {
            area.bottom() - 1
        } else {
            area.bottom()
        };
        let available = panel_limit - y;
        if available >= 3 && area.w >= 8 {
            let max_w = (area.w - margin * 2).clamp(6, 56);
            let inner = (max_w - 4).max(1);
            let wrapped: Vec<HudLine> = lines
                .into_iter()
                .flat_map(|line| {
                    wrap_width(&line.text, inner)
                        .into_iter()
                        .map(move |text| HudLine {
                            text,
                            color: line.color,
                            bold: line.bold,
                        })
                })
                .collect();
            let height = (wrapped.len() as i32 + 2).min(available);
            if height >= 3 {
                let shown = (height - 2) as usize;
                let width = (wrapped[..shown.min(wrapped.len())]
                    .iter()
                    .map(|line| display_width(&line.text))
                    .max()
                    .unwrap_or(0)
                    + 4)
                .clamp(6, max_w)
                .min(area.w - margin * 2);
                let x = area.x + margin + ((area.w - margin * 2 - width) / 2).max(0);
                let panel_y = y + ((available - height) / 2).max(0);
                let rect = CellRect::new(x, panel_y, width, height);
                if width >= 6 && !out.reserved.iter().any(|r| r.intersects(rect)) {
                    out.panel = Some(PanelLayout {
                        rect,
                        title,
                        colors,
                        lines: wrapped[..shown.min(wrapped.len())].to_vec(),
                    });
                    out.reserved.push(rect);
                }
            }
        }
    }

    if normal && area.w >= 50 && area.h >= 10 {
        let text = "arrows/hjkl pan  +/- zoom  n/p commit  Enter inspect  Tab focus  R reset  F1 tree  q quit";
        let max_w = (area.w - margin * 2).clamp(6, 78);
        let inner = (max_w - 4).max(1);
        let lines = wrap_width(text, inner);
        let content_w = lines
            .iter()
            .map(|line| display_width(line))
            .max()
            .unwrap_or(0);
        let width = (content_w + 4).clamp(8, max_w);
        let height = lines.len() as i32 + 2;
        let bottom_limit = area.bottom() - 1;
        let top_limit = area.y + 1;
        if height <= bottom_limit - top_limit {
            let x = area.x + ((area.w - width) / 2).max(0);
            let rect = CellRect::new(x, bottom_limit - height, width, height);
            if !out.reserved.iter().any(|r| r.intersects(rect)) {
                out.hint = Some(PanelLayout {
                    rect,
                    title: "hint",
                    colors: PanelColors {
                        fill: theme.background,
                        border: theme.border,
                        title: theme.secondary(),
                        text: theme.muted,
                    },
                    lines: lines
                        .into_iter()
                        .map(|text| HudLine {
                            text,
                            color: theme.muted,
                            bold: false,
                        })
                        .collect(),
                });
                out.reserved.push(rect);
            }
        }
    }
    out
}

fn draw_panel(buf: &mut Buffer, panel: &PanelLayout, depth: ColorDepth) {
    let rect = panel.rect;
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
    let fill = ratatui_color(panel.colors.fill, depth);
    let border = ratatui_color(panel.colors.border, depth);
    let title = ratatui_color(panel.colors.title, depth);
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
        .title(panel.title)
        .title_style(Style::default().fg(title).bg(fill));
    Widget::render(block, area_rect, buf);
    let inner_w = rect.w - 4;
    let inner_h = rect.h - 2;
    if inner_w <= 0 || inner_h <= 0 {
        return;
    }
    for (index, line) in panel.lines.iter().take(inner_h as usize).enumerate() {
        let mut style = Style::default()
            .fg(ratatui_color(line.color, depth))
            .bg(fill);
        if line.bold {
            style = style.add_modifier(Modifier::BOLD);
        }
        write_text(
            buf,
            rect.x + 2,
            rect.y + 1 + index as i32,
            inner_w,
            &line.text,
            style,
        );
    }
}

fn draw_overlay(buf: &mut Buffer, overlay: &TextOverlay, depth: ColorDepth) {
    let width = display_width(&overlay.text);
    if width <= 0 {
        return;
    }
    let bg = ratatui_color(config::theme().background, depth);
    fill_rect(buf, overlay.x, overlay.y, width, 1, Style::default().bg(bg));
    let style = Style::default()
        .fg(ratatui_color(overlay.color, depth))
        .bg(bg);
    write_text(buf, overlay.x, overlay.y, width, &overlay.text, style);
}

pub(crate) fn draw(buf: &mut Buffer, layout: &HudLayout, depth: ColorDepth) {
    for banner in &layout.banners {
        draw_panel(buf, banner, depth);
    }
    if let Some(panel) = &layout.panel {
        draw_panel(buf, panel, depth);
    }
    if let Some(hint) = &layout.hint {
        draw_panel(buf, hint, depth);
    }
    if let Some(top) = &layout.top {
        draw_overlay(buf, top, depth);
    }
    if let Some(zoom) = &layout.zoom {
        draw_overlay(buf, zoom, depth);
    }
    if let Some(f1) = &layout.f1 {
        draw_overlay(buf, f1, depth);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer_text(buf: &Buffer) -> Vec<String> {
        let area = buf.area;
        let mut rows = Vec::new();
        for y in area.top()..area.bottom() {
            let mut row = String::new();
            for x in area.left()..area.right() {
                row.push_str(buf[(x, y)].symbol());
            }
            rows.push(row);
        }
        rows
    }

    fn normal_input(head: Head) -> HudInput {
        HudInput {
            repo_name: Some("albero".to_owned()),
            head: Some(head),
            commit_count: 3,
            zoom: 0.38,
            ..HudInput::default()
        }
    }

    fn render(input: &HudInput, width: u16, height: u16) -> (HudLayout, Buffer) {
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, width, height));
        let area = CellRect::from_buffer(&buf);
        let layout = layout(area, input);
        draw(&mut buf, &layout, ColorDepth::Rgb);
        (layout, buf)
    }

    #[test]
    fn hud_text_normal_and_detached_head() {
        let normal = normal_input(Head::Branch {
            name: "develop/M5".to_owned(),
            commit: "de84237abcdef".to_owned(),
        });
        let (_, buf) = render(&normal, 80, 24);
        let text = buffer_text(&buf);
        assert!(
            text.iter()
                .any(|row| row.contains("albero:develop/M5@de84237")),
            "{text:?}"
        );
        assert!(text.iter().any(|row| row.contains("[38%]")));
        assert!(text.iter().any(|row| row.contains("[F1]")));

        let detached = normal_input(Head::Detached {
            commit: "abcdef123456".to_owned(),
        });
        let (_, buf) = render(&detached, 80, 24);
        let text = buffer_text(&buf);
        assert!(
            text.iter().any(|row| row.contains("albero:@abcdef1")),
            "{text:?}"
        );
        assert_eq!(
            corner_label(
                "albero",
                &Head::Branch {
                    name: "develop/M5".to_owned(),
                    commit: "de84237abcdef".to_owned(),
                }
            ),
            "albero:develop/M5@de84237"
        );
        assert_eq!(
            corner_label(
                "albero",
                &Head::Detached {
                    commit: "abcdef123456".to_owned(),
                }
            ),
            "albero:@abcdef1"
        );
        assert_eq!(
            corner_label(
                "albero",
                &Head::Unborn {
                    branch: "main".to_owned(),
                }
            ),
            "albero:main"
        );
    }

    #[test]
    fn long_names_are_truncated() {
        let head = Head::Branch {
            name: "a-very-long-branch-name-that-does-not-fit-anywhere".to_owned(),
            commit: "abcdef0123456789".to_owned(),
        };
        let label = corner_label_fit("a-very-long-repository-name-for-albero", &head, 24);
        assert!(display_width(&label) <= 24);
        assert!(label.ends_with('…'));
        let input = HudInput {
            repo_name: Some("a-very-long-repository-name-for-albero".to_owned()),
            head: Some(head),
            commit_count: 3,
            zoom: 1.0,
            ..HudInput::default()
        };
        let (layout, buf) = render(&input, 20, 5);
        assert!(
            layout
                .top
                .as_ref()
                .is_some_and(|top| display_width(&top.text) <= 18)
        );
        let text = buffer_text(&buf);
        assert!(text[0].contains('…'));
    }

    #[test]
    fn tree_only_hides_hud() {
        let mut input = normal_input(Head::Branch {
            name: "main".to_owned(),
            commit: "abcdef0123456789".to_owned(),
        });
        input.tree_only = true;
        let (layout, buf) = render(&input, 80, 24);
        assert!(layout.reserved.is_empty());
        let text = buffer_text(&buf);
        assert!(text.iter().all(|row| row.trim().is_empty()), "{text:?}");
    }

    #[test]
    fn tiny_areas_do_not_panic_and_reserved_rects_do_not_overlap() {
        let mut input = normal_input(Head::Branch {
            name: "long-branch-name".to_owned(),
            commit: "abcdef0123456789".to_owned(),
        });
        input.focus_warning = Some("focus branch 'missing' not found; using HEAD".to_owned());
        input.config_warning = Some("config test.toml: line 1: bad key".to_owned());
        input.notice = Some("notice text".to_owned());
        input.error = Some(ViewError {
            message: "repository error message".to_owned(),
            kind: albero_core::history::state::ErrorKind::Failed,
            recovery: ErrorRecovery::Retry,
        });
        for (w, h) in [(1u16, 1u16), (20, 5), (80, 24)] {
            let (layout, buf) = render(&input, w, h);
            if w == 80 {
                let text = buffer_text(&buf);
                assert!(text.iter().any(|row| row.contains("focus branch")));
                assert!(text.iter().any(|row| row.contains("[r] Retry")));
            }
            let area = CellRect::new(0, 0, i32::from(w), i32::from(h));
            for (i, rect) in layout.reserved.iter().enumerate() {
                assert!(
                    rect.x >= area.x
                        && rect.y >= area.y
                        && rect.right() <= area.right()
                        && rect.bottom() <= area.bottom(),
                    "{w}x{h}: rect out of bounds: {rect:?}"
                );
                for other in layout.reserved.iter().skip(i + 1) {
                    assert!(
                        !rect.intersects(*other),
                        "{w}x{h}: overlapping HUD rects: {rect:?} {other:?}"
                    );
                }
            }
            let empty = HudInput {
                loading: LoadingState::Initial,
                ..HudInput::default()
            };
            render(&empty, w, h);
            let history = HudInput {
                repo_name: Some("albero".to_owned()),
                head: Some(Head::Unborn {
                    branch: "main".to_owned(),
                }),
                ..HudInput::default()
            };
            render(&history, w, h);
        }
    }
}
