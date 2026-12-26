// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod app;
// remove in T5
#[allow(dead_code)]
mod camera;
mod tree;

use std::convert::Infallible;
use std::io;
use std::time::Duration;

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, Paragraph};
use ratatui::{DefaultTerminal, Frame, Terminal};

use crate::Zoom;
use crate::color::Color32;
use crate::config;
use crate::geom2d::{Pos2, Rect, Vec2};

use app::App;

const CELL_WIDTH: f32 = 8.8;
const CELL_HEIGHT: f32 = 17.6;
const DUMP_TIMEOUT: Duration = Duration::from_secs(20);
const LOAD_POLL: Duration = Duration::from_millis(50);

pub(crate) fn run(zoom: Option<Zoom>, focus: Option<String>) -> io::Result<()> {
    // ratatui::try_init installs a panic hook that restores the terminal before unwinding.
    let mut terminal = ratatui::try_init()?;
    let result = run_loop(&mut terminal, zoom, focus);
    ratatui::restore();
    result
}

pub(crate) fn dump(
    cols: u16,
    rows: u16,
    zoom: Option<Zoom>,
    focus: Option<String>,
) -> io::Result<String> {
    let mut app = App::new(zoom, focus);
    app.wait_settled(DUMP_TIMEOUT).map_err(io::Error::other)?;
    let mut terminal = Terminal::new(TestBackend::new(cols, rows)).map_err(infallible)?;
    terminal
        .draw(|frame| {
            app.prepare_view(viewport_for(frame.area()));
            draw(frame, &app);
        })
        .map_err(infallible)?;
    let buffer = terminal.backend().buffer();
    let mut out = String::new();
    for y in 0..rows {
        let mut line = String::new();
        for x in 0..cols {
            if let Some(cell) = buffer.cell((x, y)) {
                line.push_str(cell.symbol());
            }
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    Ok(out)
}

fn run_loop(
    terminal: &mut DefaultTerminal,
    zoom: Option<Zoom>,
    focus: Option<String>,
) -> io::Result<()> {
    let mut app = App::new(zoom, focus);
    loop {
        app.poll();
        terminal.draw(|frame| {
            app.prepare_view(viewport_for(frame.area()));
            draw(frame, &app);
        })?;
        let timeout = if app.is_loading() {
            LOAD_POLL
        } else {
            Duration::from_secs(1)
        };
        if event::poll(timeout)? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    if is_quit(key.code, key.modifiers) {
                        return Ok(());
                    }
                }
                Event::Resize(_, _) => {}
                _ => {}
            }
        }
    }
}

fn draw(frame: &mut Frame, app: &App) {
    let theme = config::theme();
    let background = ratatui_color(theme.background);
    let style = Style::default()
        .bg(background)
        .fg(ratatui_color(theme.text));
    frame.render_widget(Block::default().style(style), frame.area());
    frame.render_widget(
        Paragraph::new(Line::from(app.title())).style(style),
        frame.area(),
    );
}

fn viewport_for(area: ratatui::layout::Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(
            f32::from(area.x) * CELL_WIDTH,
            f32::from(area.y) * CELL_HEIGHT,
        ),
        Vec2::new(
            f32::from(area.width) * CELL_WIDTH,
            f32::from(area.height) * CELL_HEIGHT,
        ),
    )
}

fn ratatui_color(color: Color32) -> Color {
    Color::Rgb(color.r(), color.g(), color.b())
}

fn infallible(err: Infallible) -> io::Error {
    match err {}
}

fn is_quit(code: KeyCode, modifiers: KeyModifiers) -> bool {
    matches!(code, KeyCode::Char('q'))
        || matches!(code, KeyCode::Char('c' | 'C')) && modifiers.contains(KeyModifiers::CONTROL)
}
