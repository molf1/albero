// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 MOLF1 <https://github.com/molf1/albero>

use ratatui::crossterm::event::{
    KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
};

pub(crate) const WHEEL_ZOOM_FACTOR: f32 = 1.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Action {
    Quit,
    Pan(Direction),
    ZoomIn,
    ZoomOut,
    ResetView,
    Home,
    End,
    PageUp,
    PageDown,
    NextCommit,
    PrevCommit,
    SelectParent(usize),
    Deselect,
    ToggleTreeOnly,
    Inspector,
    FocusPanel,
    PanCells { dx: i32, dy: i32 },
    ZoomAt { col: u16, row: u16, factor: f32 },
    Click { col: u16, row: u16 },
}

pub(crate) fn key_action(key: KeyEvent) -> Option<Action> {
    if !matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) {
        return None;
    }
    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return matches!(key.code, KeyCode::Char('c' | 'C')).then_some(Action::Quit);
    }
    if key.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }
    match key.code {
        KeyCode::Char('q' | 'Q') => Some(Action::Quit),
        KeyCode::Left | KeyCode::Char('h') => Some(Action::Pan(Direction::Left)),
        KeyCode::Right | KeyCode::Char('l') => Some(Action::Pan(Direction::Right)),
        KeyCode::Up | KeyCode::Char('k') => Some(Action::Pan(Direction::Up)),
        KeyCode::Down | KeyCode::Char('j') => Some(Action::Pan(Direction::Down)),
        KeyCode::Char('+') => Some(Action::ZoomIn),
        KeyCode::Char('-') => Some(Action::ZoomOut),
        KeyCode::Home => Some(Action::Home),
        KeyCode::End => Some(Action::End),
        KeyCode::PageUp => Some(Action::PageUp),
        KeyCode::PageDown => Some(Action::PageDown),
        KeyCode::Char('r' | 'R') => Some(Action::ResetView),
        KeyCode::Char(c @ '1'..='9') => Some(Action::SelectParent(c as usize - '1' as usize)),
        KeyCode::Char('n' | 'N') => Some(Action::NextCommit),
        KeyCode::Char('p' | 'P') => Some(Action::PrevCommit),
        KeyCode::Esc => Some(Action::Deselect),
        KeyCode::F(1) | KeyCode::Char('t' | 'T') => Some(Action::ToggleTreeOnly),
        KeyCode::Enter => Some(Action::Inspector),
        KeyCode::Tab => Some(Action::FocusPanel),
        _ => None,
    }
}

#[derive(Default)]
pub(crate) struct MouseState {
    press: Option<(u16, u16)>,
    last: Option<(u16, u16)>,
    dragged: bool,
}

impl MouseState {
    pub(crate) fn cancel(&mut self) {
        self.press = None;
        self.last = None;
        self.dragged = false;
    }

    pub(crate) fn action(&mut self, event: MouseEvent) -> Option<Action> {
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.press = Some((event.column, event.row));
                self.last = Some((event.column, event.row));
                self.dragged = false;
                None
            }
            MouseEventKind::Drag(MouseButton::Left) => {
                let last = self.last.unwrap_or((event.column, event.row));
                let dx = i32::from(event.column) - i32::from(last.0);
                let dy = i32::from(event.row) - i32::from(last.1);
                self.last = Some((event.column, event.row));
                if self.press.is_some() {
                    self.dragged = true;
                }
                (dx != 0 || dy != 0).then_some(Action::PanCells { dx, dy })
            }
            MouseEventKind::Up(MouseButton::Left) => {
                let press = self.press.take();
                let dragged = self.dragged;
                self.last = None;
                self.dragged = false;
                if dragged {
                    None
                } else {
                    press.map(|(col, row)| Action::Click { col, row })
                }
            }
            MouseEventKind::ScrollUp => Some(Action::ZoomAt {
                col: event.column,
                row: event.row,
                factor: WHEEL_ZOOM_FACTOR,
            }),
            MouseEventKind::ScrollDown => Some(Action::ZoomAt {
                col: event.column,
                row: event.row,
                factor: 1.0 / WHEEL_ZOOM_FACTOR,
            }),
            MouseEventKind::Moved
            | MouseEventKind::Up(_)
            | MouseEventKind::Drag(_)
            | MouseEventKind::Down(_)
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight => None,
        }
    }
}

pub(crate) fn mouse_action(event: MouseEvent, state: &mut MouseState) -> Option<Action> {
    state.action(event)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn maps_every_documented_key() {
        assert_eq!(key_action(key(KeyCode::Char('q'))), Some(Action::Quit));
        assert_eq!(
            key_action(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Some(Action::Quit)
        );
        assert_eq!(key_action(key(KeyCode::F(1))), Some(Action::ToggleTreeOnly));
        assert_eq!(
            key_action(key(KeyCode::Char('t'))),
            Some(Action::ToggleTreeOnly)
        );
        assert_eq!(key_action(key(KeyCode::Char('R'))), Some(Action::ResetView));
        assert_eq!(key_action(key(KeyCode::Char('r'))), Some(Action::ResetView));
        assert_eq!(key_action(key(KeyCode::Home)), Some(Action::Home));
        assert_eq!(key_action(key(KeyCode::End)), Some(Action::End));
        assert_eq!(key_action(key(KeyCode::PageUp)), Some(Action::PageUp));
        assert_eq!(key_action(key(KeyCode::PageDown)), Some(Action::PageDown));
        assert_eq!(
            key_action(key(KeyCode::Char('2'))),
            Some(Action::SelectParent(1))
        );
        assert_eq!(
            key_action(key(KeyCode::Left)),
            Some(Action::Pan(Direction::Left))
        );
        assert_eq!(
            key_action(key(KeyCode::Char('h'))),
            Some(Action::Pan(Direction::Left))
        );
        assert_eq!(
            key_action(key(KeyCode::Right)),
            Some(Action::Pan(Direction::Right))
        );
        assert_eq!(
            key_action(key(KeyCode::Char('l'))),
            Some(Action::Pan(Direction::Right))
        );
        assert_eq!(
            key_action(key(KeyCode::Up)),
            Some(Action::Pan(Direction::Up))
        );
        assert_eq!(
            key_action(key(KeyCode::Char('k'))),
            Some(Action::Pan(Direction::Up))
        );
        assert_eq!(
            key_action(key(KeyCode::Down)),
            Some(Action::Pan(Direction::Down))
        );
        assert_eq!(
            key_action(key(KeyCode::Char('j'))),
            Some(Action::Pan(Direction::Down))
        );
        assert_eq!(key_action(key(KeyCode::Char('+'))), Some(Action::ZoomIn));
        assert_eq!(key_action(key(KeyCode::Char('-'))), Some(Action::ZoomOut));
        assert_eq!(
            key_action(key(KeyCode::Char('n'))),
            Some(Action::NextCommit)
        );
        assert_eq!(
            key_action(key(KeyCode::Char('p'))),
            Some(Action::PrevCommit)
        );
        assert_eq!(key_action(key(KeyCode::Esc)), Some(Action::Deselect));
        assert_eq!(key_action(key(KeyCode::Enter)), Some(Action::Inspector));
        assert_eq!(key_action(key(KeyCode::Tab)), Some(Action::FocusPanel));
        assert_eq!(key_action(key(KeyCode::Char('x'))), None);
    }

    #[test]
    fn mouse_moves_produce_no_actions() {
        let mut state = MouseState::default();
        for i in 0..100u16 {
            let event = MouseEvent {
                kind: MouseEventKind::Moved,
                column: i % 120,
                row: i % 40,
                modifiers: KeyModifiers::NONE,
            };
            assert_eq!(mouse_action(event, &mut state), None);
        }
        assert!(!state.dragged);
        assert!(state.press.is_none());
    }

    #[test]
    fn drag_is_not_a_click() {
        let mut state = MouseState::default();
        let event = |kind, column, row| MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        };
        assert_eq!(
            mouse_action(
                event(MouseEventKind::Down(MouseButton::Left), 5, 5),
                &mut state
            ),
            None
        );
        assert_eq!(
            mouse_action(
                event(MouseEventKind::Drag(MouseButton::Left), 6, 5),
                &mut state
            ),
            Some(Action::PanCells { dx: 1, dy: 0 })
        );
        assert_eq!(
            mouse_action(
                event(MouseEventKind::Drag(MouseButton::Left), 7, 5),
                &mut state
            ),
            Some(Action::PanCells { dx: 1, dy: 0 })
        );
        assert_eq!(
            mouse_action(
                event(MouseEventKind::Up(MouseButton::Left), 7, 5),
                &mut state
            ),
            None
        );

        assert_eq!(
            mouse_action(
                event(MouseEventKind::Down(MouseButton::Left), 9, 4),
                &mut state
            ),
            None
        );
        assert_eq!(
            mouse_action(
                event(MouseEventKind::Up(MouseButton::Left), 9, 4),
                &mut state
            ),
            Some(Action::Click { col: 9, row: 4 })
        );
    }
}
