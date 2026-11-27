//! What the tests share: a surface with no terminal behind it, events to feed it, and ways to
//! read the cells back.
#![allow(dead_code)]

use trend::{Cell, TerminalCapabilities, TerminalColorMode, Viewport};
pub use trend::{HalfBlock, Surface};
use trend_term::{Event, Key, KeyState, Modifiers, MouseAction, MouseButton};
use trend_ui::UiState;

pub fn surface(width: u16, height: u16) -> Surface<HalfBlock> {
    let capabilities = TerminalCapabilities {
        color: TerminalColorMode::TrueColor,
        unicode: true,
    };
    Surface::new(HalfBlock, Viewport { width, height }, capabilities).unwrap()
}

pub fn key(key: Key) -> Event {
    Event::Key {
        key,
        modifiers: Modifiers::default(),
        state: KeyState::Press,
    }
}

pub fn shift(key: Key) -> Event {
    Event::Key {
        key,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
        state: KeyState::Press,
    }
}

pub fn mouse(action: MouseAction, column: u16, row: u16) -> Event {
    Event::Mouse {
        action,
        column,
        row,
        modifiers: Modifiers::default(),
    }
}

pub fn click(state: &mut UiState, column: u16, row: u16) {
    state.handle(&mouse(MouseAction::Down(MouseButton::Left), column, row));
    state.handle(&mouse(MouseAction::Up(MouseButton::Left), column, row));
}

pub fn typed(state: &mut UiState, text: &str) {
    for letter in text.chars() {
        // As a terminal reports them: a capital is its small letter with Shift.
        if letter.is_ascii_uppercase() {
            state.handle(&shift(Key::Char(letter.to_ascii_lowercase())));
        } else {
            state.handle(&key(Key::Char(letter)));
        }
    }
}

/// The characters of one row of cells.
pub fn row(surface: &Surface<HalfBlock>, y: u16) -> String {
    surface
        .cells()
        .view()
        .row(y)
        .iter()
        .filter(|cell| cell.glyph != Cell::WIDE_TAIL)
        .map(|cell| char::from_u32(cell.glyph).unwrap_or('?'))
        .collect()
}

pub fn cell(surface: &Surface<HalfBlock>, x: u16, y: u16) -> Cell {
    surface.cells().view().row(y)[usize::from(x)]
}

pub fn control(key: Key) -> Event {
    Event::Key {
        key,
        modifiers: Modifiers {
            control: true,
            ..Modifiers::default()
        },
        state: KeyState::Press,
    }
}

pub fn press(state: &mut UiState, column: u16, row: u16) {
    state.handle(&mouse(MouseAction::Down(MouseButton::Left), column, row));
}

pub fn release(state: &mut UiState, column: u16, row: u16) {
    state.handle(&mouse(MouseAction::Up(MouseButton::Left), column, row));
}

pub fn hover(state: &mut UiState, column: u16, row: u16) {
    state.handle(&mouse(MouseAction::Moved, column, row));
}

pub fn right_click(state: &mut UiState, column: u16, row: u16) {
    state.handle(&mouse(MouseAction::Down(MouseButton::Right), column, row));
}

/// The whole screen as lines of text, for a failing test to show.
pub fn screen(surface: &Surface<HalfBlock>) -> String {
    (0..surface.cells().height())
        .map(|y| row(surface, y))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Where `text` first appears on the screen, as (column, row).
pub fn find(surface: &Surface<HalfBlock>, text: &str) -> Option<(u16, u16)> {
    (0..surface.cells().height()).find_map(|y| {
        let line = row(surface, y);
        line.find(text)
            .map(|at| (line[..at].chars().count() as u16, y))
    })
}
