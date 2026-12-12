//! The whole loop in one call: the terminal, the events, the frames.

use std::fmt;
use std::io;

use trend::{CellEncoder, HalfBlock, RenderError};
use trend_term::{Event, FrameClock, Key, Session, SessionOptions};

use crate::{Theme, Ui, UiState};

/// What a frame says about the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    /// Keep going.
    Continue,
    /// Leave the terminal as it was found and return.
    Quit,
}

/// What can stop an [`App`].
#[derive(Debug)]
pub enum AppError {
    /// The terminal could not be read or written.
    Io(io::Error),
    /// A frame could not be drawn.
    Render(RenderError),
}

impl fmt::Display for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "the terminal could not be used: {error}"),
            Self::Render(error) => write!(formatter, "a frame could not be drawn: {error}"),
        }
    }
}

impl std::error::Error for AppError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Render(error) => Some(error),
        }
    }
}

impl From<io::Error> for AppError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<RenderError> for AppError {
    fn from(error: RenderError) -> Self {
        Self::Render(error)
    }
}

/// A whole program in one call: enters the terminal, reads what the person does, calls your
/// closure once a frame to make the widgets, shows the result, and puts the terminal back
/// when you return [`Flow::Quit`].
///
/// ```no_run
/// use trend_ui::prelude::*;
///
/// fn main() -> Result<(), AppError> {
///     let mut count = 0;
///     App::new().title("Counter").run(|ui| {
///         let mut area = ui.area().inset(1);
///         ui.label(area.take_top(1), &format!("Pressed {count} times"));
///         if ui.button(area.take_top(1), "Press me").clicked {
///             count += 1;
///         }
///         if ui.button(area.take_top(1), "Quit").clicked {
///             return Flow::Quit;
///         }
///         Flow::Continue
///     })
/// }
/// ```
///
/// Ctrl+C quits unless a widget used it (a text field copies with it). What is copied in a
/// text field is also sent to the system clipboard, on terminals that accept it. Where the
/// terminal has no Unicode, the theme's characters are swapped for ASCII.
///
/// For a loop of your own (other things to wait on, your own pacing), use [`UiState`] and a
/// `trend_term::Session` directly; the crate's front page shows how.
#[derive(Clone, Debug)]
pub struct App<E = HalfBlock> {
    title: Option<String>,
    theme: Theme,
    frames_per_second: u32,
    mouse: bool,
    encoder: E,
}

impl Default for App<HalfBlock> {
    fn default() -> Self {
        Self::new()
    }
}

impl App<HalfBlock> {
    /// A dark theme, the mouse on, 30 frames a second, and pictures in half blocks (two
    /// pixels to a cell).
    pub fn new() -> Self {
        Self {
            title: None,
            theme: Theme::dark(),
            frames_per_second: 30,
            mouse: true,
            encoder: HalfBlock,
        }
    }
}

impl<E: CellEncoder> App<E> {
    /// The window's title, where the terminal shows one.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// The colours and characters the interface is drawn with.
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    /// How often the closure is called and the screen redrawn (at least once a second).
    pub fn frames_per_second(mut self, frames_per_second: u32) -> Self {
        self.frames_per_second = frames_per_second.max(1);
        self
    }

    /// Whether to ask the terminal for the mouse. Without it the terminal's own text
    /// selection works, and the interface is used with the keyboard alone.
    pub fn mouse(mut self, mouse: bool) -> Self {
        self.mouse = mouse;
        self
    }

    /// What turns pictures' pixels into cells: `trend::Sextant` or `trend::Braille` for more
    /// pixels to a cell, where the terminal's font has them.
    pub fn encoder<F: CellEncoder>(self, encoder: F) -> App<F> {
        App {
            title: self.title,
            theme: self.theme,
            frames_per_second: self.frames_per_second,
            mouse: self.mouse,
            encoder,
        }
    }

    /// Runs until `frame` returns [`Flow::Quit`] or Ctrl+C is pressed.
    pub fn run(self, mut frame: impl FnMut(&mut Ui<'_, E>) -> Flow) -> Result<(), AppError> {
        let mut options = SessionOptions::new().with_mouse(self.mouse);
        if let Some(title) = self.title {
            options = options.with_title(title);
        }
        let mut session = Session::enter(options)?;
        let unicode = session.info().capabilities.unicode;
        let plain = |theme: Theme| if unicode { theme } else { theme.ascii() };
        let mut theme = plain(self.theme);
        let mut surface = session.surface(self.encoder)?;
        let mut state = UiState::new();
        let mut clock = FrameClock::new(self.frames_per_second);
        loop {
            while let Some(event) = session.poll_now()? {
                if let Event::Resize(viewport) = event {
                    surface.resize(viewport)?;
                }
                state.handle(&event);
            }
            let mut ui = state.frame(&mut surface, &theme);
            let mut flow = frame(&mut ui);
            if ui.interrupted() {
                flow = Flow::Quit;
            }
            ui.finish()?;
            session.present(&mut surface)?;
            if let Some(next) = state.take_theme() {
                theme = plain(next);
            }
            if let Some(text) = state.take_copied() {
                session.write_frame(&clipboard_sequence(&text))?;
            }
            if flow == Flow::Quit {
                return Ok(());
            }
            clock.tick();
        }
    }
}

impl<E: CellEncoder> Ui<'_, E> {
    /// Whether Ctrl+C was pressed and nothing used it, whatever is open.
    fn interrupted(&mut self) -> bool {
        let keys = &mut self.state.keys;
        let Some(index) = keys
            .iter()
            .position(|press| press.control() && matches!(press.key, Key::Char('c' | 'C')))
        else {
            return false;
        };
        keys.remove(index);
        true
    }
}

/// The bytes that ask a terminal to put `text` on the system clipboard (OSC 52). Terminals
/// that do not know the request ignore it.
pub fn clipboard_sequence(text: &str) -> Vec<u8> {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = b"\x1b]52;c;".to_vec();
    for chunk in text.as_bytes().chunks(3) {
        let bits = u32::from(chunk[0]) << 16
            | u32::from(chunk.get(1).copied().unwrap_or(0)) << 8
            | u32::from(chunk.get(2).copied().unwrap_or(0));
        for place in 0..4 {
            out.push(if place <= chunk.len() {
                LETTERS[(bits >> (18 - 6 * place) & 63) as usize]
            } else {
                b'='
            });
        }
    }
    out.push(0x07);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_text_is_wrapped_for_the_terminal() {
        let wrapped = |text: &str| String::from_utf8(clipboard_sequence(text)).unwrap();
        assert_eq!(wrapped(""), "\x1b]52;c;\x07");
        assert_eq!(wrapped("f"), "\x1b]52;c;Zg==\x07");
        assert_eq!(wrapped("fo"), "\x1b]52;c;Zm8=\x07");
        assert_eq!(wrapped("foobar"), "\x1b]52;c;Zm9vYmFy\x07");
        assert_eq!(wrapped("héllo"), "\x1b]52;c;aMOpbGxv\x07");
    }
}
