// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

mod app;
mod camera;
mod color_depth;
mod diff;
mod hud;
mod input;
mod inspector;
mod minimap;
mod text;
mod tree;

use std::convert::Infallible;
use std::io;
use std::time::{Duration, Instant};

use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{
    self, DisableFocusChange, DisableMouseCapture, EnableFocusChange, EnableMouseCapture, Event,
};
use ratatui::crossterm::execute;
use ratatui::style::{Color, Style};
use ratatui::widgets::Block;
use ratatui::{DefaultTerminal, Frame, Terminal};

use crate::Zoom;
use crate::color::Color32;
use crate::config;
use crate::geom2d::{Pos2, Rect, Vec2};

use app::App;
use color_depth::ColorDepth;
use input::{Action, MouseState};
use tree::{CELL_H, CELL_W, CellRect};

const DUMP_TIMEOUT: Duration = Duration::from_secs(20);
const DUMP_TIME: f32 = 1.5;
const LOAD_POLL: Duration = Duration::from_millis(50);

fn enable_terminal_events() -> io::Result<()> {
    let mut out = io::stdout();
    execute!(out, EnableMouseCapture, EnableFocusChange)
}

fn disable_terminal_events() {
    let mut out = io::stdout();
    let _ = execute!(out, DisableMouseCapture, DisableFocusChange);
}

pub(crate) fn run(zoom: Option<Zoom>, focus: Option<String>) -> io::Result<()> {
    // ratatui::try_init installs a panic hook that restores the terminal before unwinding.
    let mut terminal = ratatui::try_init().map_err(|err| {
        io::Error::new(
            err.kind(),
            format!("albero needs an interactive terminal: {err}"),
        )
    })?;
    if let Err(err) = enable_terminal_events() {
        disable_terminal_events();
        ratatui::restore();
        return Err(err);
    }
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        disable_terminal_events();
        previous(info);
    }));
    let result = run_loop(&mut terminal, zoom, focus);
    disable_terminal_events();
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
    let depth = color_depth::current();
    let mut terminal = Terminal::new(TestBackend::new(cols, rows)).map_err(infallible)?;
    terminal
        .draw(|frame| {
            app.prepare_view(viewport_for(frame.area()));
            app.finish_reveal();
            draw(frame, &mut app, depth, DUMP_TIME);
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

struct EventProcessor {
    mouse: MouseState,
    focused: bool,
}

struct BatchOutcome {
    quit: bool,
    changed: bool,
}

impl EventProcessor {
    fn new() -> Self {
        Self {
            mouse: MouseState::default(),
            focused: true,
        }
    }

    fn handle_events(&mut self, events: &[Event], app: &mut App, viewport: Rect) -> BatchOutcome {
        let mut outcome = BatchOutcome {
            quit: false,
            changed: false,
        };
        for event in events {
            match event {
                Event::Key(key) if self.focused => {
                    if let Some(action) = input::key_action(*key) {
                        if action == Action::Quit {
                            outcome.quit = true;
                        } else if app.handle_action(action, viewport) {
                            outcome.changed = true;
                        }
                    }
                }
                Event::Mouse(mouse) if self.focused => {
                    if let Some(action) = input::mouse_action(*mouse, &mut self.mouse)
                        && app.handle_action(action, viewport)
                    {
                        outcome.changed = true;
                    }
                }
                Event::Resize(_, _) => outcome.changed = true,
                Event::FocusGained => {
                    self.focused = true;
                    outcome.changed = true;
                }
                Event::FocusLost => {
                    self.focused = false;
                    self.mouse.cancel();
                }
                _ => {}
            }
        }
        outcome
    }
}

fn run_loop(
    terminal: &mut DefaultTerminal,
    zoom: Option<Zoom>,
    focus: Option<String>,
) -> io::Result<()> {
    let mut app = App::new(zoom, focus);
    let depth = color_depth::current();
    let mut processor = EventProcessor::new();
    let mut dirty = true;
    let start = Instant::now();
    let mut last_draw = start - Duration::from_secs(1);
    let mut last_activity = start;
    let mut next_idle_frame = start;
    let mut config_revision = config::revision();
    let mut config_warning = config::warning();
    loop {
        let mut activity = false;
        if app.poll() {
            dirty = true;
            activity = true;
        }
        if app.sync_requests() {
            dirty = true;
            activity = true;
        }
        let revision = config::revision();
        let warning = config::warning();
        if revision != config_revision || warning != config_warning {
            config_revision = revision;
            config_warning = warning;
            dirty = true;
            activity = true;
        }
        let cfg = config::config();
        let frame_interval =
            Duration::from_secs_f64(1.0 / f64::from(cfg.scene.interaction_fps.max(1)));
        let idle_wait = Duration::from_secs_f64(1.0 / f64::from(cfg.scene.idle_fps.max(1)));
        let now = Instant::now();
        let idle_animating = cfg.scene.motion
            && (cfg.scene.idle_animation == config::IdleAnimation::Always
                || now.duration_since(last_activity) < Duration::from_secs(2));
        let animating = processor.focused && idle_animating && app.has_tree();
        if animating && now >= next_idle_frame {
            dirty = true;
            next_idle_frame = now + idle_wait;
        }
        let due_wait = (last_draw + frame_interval).saturating_duration_since(now);
        let animation_wait = next_idle_frame.saturating_duration_since(now);
        let timeout = if dirty && processor.focused {
            if app.is_loading() {
                due_wait.min(LOAD_POLL)
            } else {
                due_wait
            }
        } else if animating {
            animation_wait
        } else if app.is_loading() {
            LOAD_POLL
        } else if processor.focused {
            idle_wait
        } else {
            Duration::from_millis(100)
        };

        let mut events = Vec::new();
        if event::poll(timeout)? {
            loop {
                events.push(event::read()?);
                if !event::poll(Duration::ZERO)? {
                    break;
                }
            }
        }
        let had_events = !events.is_empty();
        let size = terminal.size()?;
        let viewport = viewport_for(ratatui::layout::Rect::new(0, 0, size.width, size.height));
        let outcome = processor.handle_events(&events, &mut app, viewport);
        if outcome.quit {
            return Ok(());
        }
        if outcome.changed {
            dirty = true;
        }
        if app.sync_requests() {
            dirty = true;
        }
        let now = Instant::now();
        if had_events || outcome.changed || activity {
            last_activity = now;
            next_idle_frame = now + idle_wait;
        }
        if dirty && processor.focused && now >= last_draw + frame_interval {
            let time = now.duration_since(start).as_secs_f32();
            terminal.draw(|frame| {
                app.prepare_view(viewport_for(frame.area()));
                draw(frame, &mut app, depth, time);
            })?;
            last_draw = now;
            dirty = false;
        }
    }
}

fn draw(frame: &mut Frame, app: &mut App, depth: ColorDepth, time: f32) {
    let area = frame.area();
    let viewport = viewport_for(area);
    let theme = config::theme();
    let style = Style::default()
        .bg(ratatui_color(theme.background, depth))
        .fg(ratatui_color(theme.text, depth));
    frame.render_widget(Block::default().style(style), area);
    let hud_input = app.hud_input();
    let buf = frame.buffer_mut();
    let cell_area = CellRect::from_buffer(buf);
    let layout = hud::layout(cell_area, &hud_input);
    let inspector_rects = app.inspector_reserved(cell_area, viewport);
    let mut reserved = layout.reserved.clone();
    if let Some((commit, diff)) = inspector_rects {
        reserved.push(commit);
        reserved.push(diff);
    }
    let minimap_rect = app.minimap_rect(cell_area, &layout.reserved, inspector_rects);
    if let Some(rect) = minimap_rect {
        reserved.push(rect);
    }
    app.paint_tree(buf, viewport, depth, &reserved, time);
    if let Some(rect) = minimap_rect {
        app.paint_minimap(buf, viewport, rect, depth);
    }
    hud::draw(buf, &layout, depth);
    app.paint_inspector(buf, cell_area, viewport, depth);
}

fn viewport_for(area: ratatui::layout::Rect) -> Rect {
    Rect::from_min_size(
        Pos2::new(f32::from(area.x) * CELL_W, f32::from(area.y) * CELL_H),
        Vec2::new(
            f32::from(area.width) * CELL_W,
            f32::from(area.height) * CELL_H,
        ),
    )
}

fn ratatui_color(color: Color32, depth: ColorDepth) -> Color {
    color_depth::ratatui_color(color, depth)
}

fn infallible(err: Infallible) -> io::Error {
    match err {}
}

#[cfg(test)]
mod tests {
    use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};

    use super::*;

    fn viewport() -> Rect {
        Rect::from_min_size(Pos2::ZERO, Vec2::new(120.0 * CELL_W, 40.0 * CELL_H))
    }

    #[test]
    fn hundred_mouse_moves_cause_no_redraw() {
        let mut app = App::new_test();
        let mut processor = EventProcessor::new();
        let events: Vec<Event> = (0..100u16)
            .map(|i| {
                Event::Mouse(MouseEvent {
                    kind: MouseEventKind::Moved,
                    column: i % 120,
                    row: i % 40,
                    modifiers: KeyModifiers::NONE,
                })
            })
            .collect();
        let outcome = processor.handle_events(&events, &mut app, viewport());
        assert!(!outcome.changed);
        assert!(!outcome.quit);
    }

    #[test]
    fn wheel_burst_applies_fully_and_draws_once() {
        let mut app = App::new_test();
        let mut processor = EventProcessor::new();
        let events: Vec<Event> = (0..5)
            .map(|_| {
                Event::Mouse(MouseEvent {
                    kind: MouseEventKind::ScrollUp,
                    column: 60,
                    row: 20,
                    modifiers: KeyModifiers::NONE,
                })
            })
            .collect();
        let outcome = processor.handle_events(&events, &mut app, viewport());
        assert!(outcome.changed);
        let expected = input::WHEEL_ZOOM_FACTOR.powi(5);
        assert!(
            (app.camera_zoom() - expected).abs() < 1e-4,
            "zoom {} expected {expected}",
            app.camera_zoom()
        );
        let draws = usize::from(outcome.changed);
        assert_eq!(draws, 1);
    }

    #[test]
    fn unfocused_events_do_not_change_or_draw() {
        let mut app = App::new_test();
        let mut processor = EventProcessor::new();
        let lost = processor.handle_events(&[Event::FocusLost], &mut app, viewport());
        assert!(!lost.changed);
        let scroll = Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 60,
            row: 20,
            modifiers: KeyModifiers::NONE,
        });
        let outcome = processor.handle_events(&[scroll], &mut app, viewport());
        assert!(!outcome.changed);
        assert_eq!(app.camera_zoom(), 1.0);
    }
}
