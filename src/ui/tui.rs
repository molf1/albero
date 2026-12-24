// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use eframe::egui::{
    self, Align2, Color32, FontId, InnerResponse, Margin, Painter, Pos2, Rect, Sense, Stroke, Ui,
};

pub(crate) const PANEL_MARGIN_X: f32 = 10.0;
pub(crate) const PANEL_MARGIN_TOP: f32 = 14.0;
pub(crate) const PANEL_MARGIN_BOTTOM: f32 = 12.0;
pub(crate) const PANEL_EXTRA_W: f32 = PANEL_MARGIN_X * 2.0;
pub(crate) const PANEL_EXTRA_H: f32 = PANEL_MARGIN_TOP + PANEL_MARGIN_BOTTOM;

pub(crate) fn panel<R>(
    ui: &mut Ui,
    title: Option<&str>,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let theme = crate::config::theme();
    panel_colors(
        ui,
        title,
        theme.background,
        theme.border,
        theme.secondary(),
        add_contents,
    )
}

pub(crate) fn panel_colors<R>(
    ui: &mut Ui,
    title: Option<&str>,
    fill: Color32,
    border: Color32,
    title_color: Color32,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let response = egui::Frame::default()
        .fill(fill)
        .inner_margin(Margin {
            left: PANEL_MARGIN_X as i8,
            right: PANEL_MARGIN_X as i8,
            top: PANEL_MARGIN_TOP as i8,
            bottom: PANEL_MARGIN_BOTTOM as i8,
        })
        .show(ui, add_contents);
    paint_frame(
        ui.painter(),
        response.response.rect,
        title,
        None,
        border,
        title_color,
    );
    response
}

pub(crate) fn paint_frame(
    painter: &Painter,
    rect: Rect,
    title: Option<&str>,
    fill: Option<Color32>,
    border: Color32,
    title_color: Color32,
) {
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    if let Some(fill) = fill {
        painter.rect_filled(rect, 0.0, fill);
    }
    let font = FontId::monospace(11.0);
    let metrics = painter.layout_no_wrap("\u{2500}".to_owned(), font.clone(), border);
    let cw = metrics.size().x.max(4.0);
    let row_h = metrics.size().y.max(8.0);
    let x0 = rect.left() + cw * 0.5;
    let x1 = rect.right() - cw * 0.5;
    let y0 = rect.top() + row_h * 0.5;
    let y1 = rect.bottom() - row_h * 0.5;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let stroke = Stroke::new(1.0, border);
    painter.line_segment([Pos2::new(x0, y0), Pos2::new(x0, y1)], stroke);
    painter.line_segment([Pos2::new(x1, y0), Pos2::new(x1, y1)], stroke);
    painter.line_segment([Pos2::new(x0, y1), Pos2::new(x1, y1)], stroke);

    let title = title.filter(|text| !text.is_empty());
    if let Some(text) = title {
        let galley = painter.layout_no_wrap(text.to_owned(), FontId::monospace(10.5), title_color);
        let text_x = rect.left() + cw + 2.0;
        let text_end = (text_x + galley.size().x).min(x1 - 2.0);
        painter.line_segment(
            [Pos2::new(x0, y0), Pos2::new((text_x - 2.0).max(x0), y0)],
            stroke,
        );
        if text_end + 2.0 < x1 {
            painter.line_segment([Pos2::new(text_end + 2.0, y0), Pos2::new(x1, y0)], stroke);
        }
        painter.galley(
            Pos2::new(text_x, y0 - galley.size().y * 0.5),
            galley,
            title_color,
        );
    } else {
        painter.line_segment([Pos2::new(x0, y0), Pos2::new(x1, y0)], stroke);
    }

    for (glyph, pos) in [
        ("\u{250c}", Pos2::new(x0, y0)),
        ("\u{2510}", Pos2::new(x1, y0)),
        ("\u{2514}", Pos2::new(x0, y1)),
        ("\u{2518}", Pos2::new(x1, y1)),
    ] {
        painter.text(pos, Align2::CENTER_CENTER, glyph, font.clone(), border);
    }
}

pub(crate) fn action(ui: &mut Ui, label: &str, color: Color32, hot_color: Color32) -> bool {
    let text = format!("[{label}]");
    let font = FontId::monospace(10.5);
    let galley = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), color);
    let size = galley.size();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let shown = if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        hot_color
    } else {
        color
    };
    let galley = ui.painter().layout_no_wrap(text, font, shown);
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        shown,
    );
    response.clicked()
}
