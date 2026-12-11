use std::io::{self, stdout};
use std::time::{Duration, Instant};

use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
    MouseButton, MouseEventKind,
};
use crossterm::execute;
use crossterm::style::ResetColor;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use trend::{TerminalCapabilities, TerminalColorMode};

use crate::input::{
    InputEvent, InputNormalizer, Key, Modifiers, Point, PointerButton, PointerSource,
};

#[derive(Debug)]
pub struct TerminalSession {
    active: bool,
}

impl TerminalSession {
    pub fn enter() -> io::Result<Self> {
        enable_raw_mode()?;
        if let Err(error) = execute!(stdout(), EnterAlternateScreen, EnableMouseCapture, Hide) {
            let _ = disable_raw_mode();
            return Err(error);
        }
        Ok(Self { active: true })
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let _ = execute!(
            stdout(),
            ResetColor,
            Show,
            DisableMouseCapture,
            LeaveAlternateScreen
        );
        let _ = disable_raw_mode();
        self.active = false;
    }
}

#[derive(Debug)]
pub struct TerminalInput {
    normalizer: InputNormalizer,
    started: Instant,
}

impl Default for TerminalInput {
    fn default() -> Self {
        Self {
            normalizer: InputNormalizer::default(),
            started: Instant::now(),
        }
    }
}

impl TerminalInput {
    pub fn read(&mut self) -> io::Result<Vec<InputEvent>> {
        if event::poll(Duration::from_millis(50))? {
            Ok(self.normalize(event::read()?))
        } else {
            Ok(Vec::new())
        }
    }

    fn normalize(&mut self, event: Event) -> Vec<InputEvent> {
        match event {
            Event::Key(event) => {
                let key = normalize_key(event.code);
                let modifiers = normalize_modifiers(event.modifiers);
                let normalized = match event.kind {
                    KeyEventKind::Release => InputEvent::KeyUp { key, modifiers },
                    KeyEventKind::Press | KeyEventKind::Repeat => {
                        InputEvent::KeyDown { key, modifiers }
                    }
                };
                vec![normalized]
            }
            Event::Mouse(event) => {
                let position = Point {
                    x: event.column,
                    y: event.row,
                };
                let at = self.started.elapsed();
                match event.kind {
                    MouseEventKind::Down(button) => vec![self.normalizer.pointer_down(
                        position,
                        normalize_button(button),
                        PointerSource::Unknown,
                        at,
                    )],
                    MouseEventKind::Up(button) => self.normalizer.pointer_up(
                        position,
                        normalize_button(button),
                        PointerSource::Unknown,
                        at,
                    ),
                    MouseEventKind::Moved => vec![self.normalizer.pointer_move(position)],
                    MouseEventKind::Drag(_) => vec![self.normalizer.pointer_move(position)],
                    MouseEventKind::ScrollUp => vec![InputEvent::Scroll {
                        position,
                        lines_x: 0,
                        lines_y: -3,
                    }],
                    MouseEventKind::ScrollDown => vec![InputEvent::Scroll {
                        position,
                        lines_x: 0,
                        lines_y: 3,
                    }],
                    MouseEventKind::ScrollLeft => vec![InputEvent::Scroll {
                        position,
                        lines_x: -3,
                        lines_y: 0,
                    }],
                    MouseEventKind::ScrollRight => vec![InputEvent::Scroll {
                        position,
                        lines_x: 3,
                        lines_y: 0,
                    }],
                }
            }
            Event::Resize(width, height) => vec![InputEvent::Resize { width, height }],
            Event::FocusGained | Event::FocusLost | Event::Paste(_) => Vec::new(),
        }
    }
}

pub fn capabilities() -> TerminalCapabilities {
    let detected = TerminalCapabilities::detect();
    let no_color = std::env::var_os("NO_COLOR").is_some();
    if cfg!(windows)
        && detected == TerminalCapabilities::CONSERVATIVE
        && (std::env::var_os("WT_SESSION").is_some() || std::env::var_os("TERM_PROGRAM").is_some())
    {
        TerminalCapabilities {
            color: TerminalColorMode::TrueColor,
            unicode: true,
        }
    } else if cfg!(windows) && detected == TerminalCapabilities::CONSERVATIVE && !no_color {
        TerminalCapabilities {
            color: TerminalColorMode::Ansi16,
            unicode: true,
        }
    } else {
        detected
    }
}

fn normalize_key(code: KeyCode) -> Key {
    match code {
        KeyCode::Char(character) => Key::Character(character),
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Escape,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Tab | KeyCode::BackTab => Key::Tab,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Delete => Key::Delete,
        KeyCode::F(number) => Key::Function(number),
        _ => Key::Unknown,
    }
}

fn normalize_modifiers(modifiers: KeyModifiers) -> Modifiers {
    Modifiers {
        shift: modifiers.contains(KeyModifiers::SHIFT),
        control: modifiers.contains(KeyModifiers::CONTROL),
        alt: modifiers.contains(KeyModifiers::ALT),
        super_key: modifiers.contains(KeyModifiers::SUPER),
    }
}

fn normalize_button(button: MouseButton) -> PointerButton {
    match button {
        MouseButton::Left => PointerButton::Primary,
        MouseButton::Right => PointerButton::Secondary,
        MouseButton::Middle => PointerButton::Middle,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn key_translation_keeps_ui_independent_of_crossterm() {
        assert_eq!(normalize_key(KeyCode::Enter), Key::Enter);
        assert_eq!(normalize_key(KeyCode::Char('Q')), Key::Character('Q'));
        assert_eq!(normalize_button(MouseButton::Left), PointerButton::Primary);
    }

    #[test]
    fn duration_type_remains_available_for_normalizer_clock() {
        assert_eq!(Duration::from_millis(1).as_millis(), 1);
    }
}
