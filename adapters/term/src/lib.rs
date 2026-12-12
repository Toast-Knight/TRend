//! A terminal session for TRend programs: everything that needs to own the terminal.
//!
//! TRend's core turns pixels into cells and cells into bytes; it never touches the terminal
//! itself. This optional crate does the rest, the same few hundred lines every program otherwise
//! writes for itself:
//!
//! - **Enter and restore:** raw mode, the alternate screen, a hidden cursor, mouse reporting and a
//!   window title, all put back when the [`Session`] is dropped, and also if the program panics.
//! - **Size:** the terminal's size in cells, [`Event::Resize`] when it changes (also on terminals
//!   that never announce a resize), and the shape of a cell where the terminal reports its pixel
//!   size.
//! - **Input:** keys and mouse as plain events, and [`Session::is_down`] for held keys (exact where
//!   the terminal reports key releases, estimated from auto-repeat elsewhere), which games need.
//! - **Output:** [`Session::write_frame`] writes and flushes a frame's bytes and says how long the
//!   terminal took, so a program can skip frames when the terminal is behind.
//!
//! - **Shortcuts:** [`Session::surface`] makes a [`trend::Surface`] that fits this terminal,
//!   [`Session::present`] shows it, and [`FrameClock`] keeps a steady frame rate.
//!
//! ```no_run
//! # #[cfg(feature = "terminal")]
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! use trend_term::prelude::*;
//!
//! let mut session = Session::enter(SessionOptions::new())?;
//! let mut surface = session.surface(HalfBlock)?;
//! let mut clock = FrameClock::new(60);
//! let mut x = 0.0;
//! 'frames: loop {
//!     while let Some(event) = session.poll_now()? {
//!         match event {
//!             Event::Resize(viewport) => surface.resize(viewport)?,
//!             Event::Key { key: Key::Esc, .. } => break 'frames,
//!             _ => {}
//!         }
//!     }
//!     // Twenty pixels a second, whatever the frame rate.
//!     x += 20.0 * clock.tick().as_secs_f32();
//!     surface.draw(|mut pixels, _spec| {
//!         pixels.clear([16, 18, 24, 255]);
//!         pixels.fill_circle(x as i32, 20, 6, [240, 200, 40, 255]);
//!     })?;
//!     session.present(&mut surface)?;
//! }
//! # Ok(())
//! # }
//! # #[cfg(not(feature = "terminal"))]
//! # fn main() {}
//! ```
//!
//! `Session` and `FrameClock` need the `terminal` feature, which is on by default. Without it
//! the crate is only the plain event and option types, for a host that is not a terminal, such
//! as a web page that passes its own key and mouse events in.
//!
//! It is not a TUI framework: no widgets, layout or focus, only the terminal itself. The backend
//! is `crossterm`; none of its types appear in this API.

#![forbid(unsafe_code)]

use std::time::Duration;

use trend::{CellAspect, OutputOptions, TerminalCapabilities, Viewport};

#[cfg(feature = "terminal")]
mod session;
#[cfg(feature = "terminal")]
pub use session::{FrameClock, Session};

/// The names a terminal program needs, the core's included, to import in one line:
/// `use trend_term::prelude::*;`.
pub mod prelude {
    pub use crate::{Event, Key, KeyState, Modifiers, MouseAction, MouseButton, SessionOptions};
    #[cfg(feature = "terminal")]
    pub use crate::{FrameClock, Session};
    pub use trend::prelude::*;
}

/// What [`Session::enter`] sets up. Everything set up is undone when the session ends.
///
/// Start from [`SessionOptions::new`] (or `default()`, which is the same) and change what differs
/// with the `with_` methods; more options may be added later.
///
/// ```
/// use trend_term::SessionOptions;
///
/// let options = SessionOptions::new().with_mouse(true).with_title("My program");
/// assert!(options.mouse && options.alternate_screen);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SessionOptions {
    /// Draw on the alternate screen, so the user's scrollback comes back afterwards.
    pub alternate_screen: bool,
    /// Hide the text cursor while the session runs.
    pub hide_cursor: bool,
    /// Report mouse buttons, movement while a button is held, and the wheel.
    pub mouse: bool,
    /// Ask for key releases and repeats where the terminal can report them (the kitty keyboard
    /// protocol; the Windows console always reports them). Makes [`Session::is_down`] exact.
    ///
    /// Finding out means asking the terminal and waiting for its answer. Terminals answer at
    /// once; one that answers nothing at all delays [`Session::enter`] by up to two seconds, so
    /// turn this off in programs that only read key presses.
    pub key_releases: bool,
    /// The window title, which streaming and capture tools list.
    pub title: Option<String>,
}

impl Default for SessionOptions {
    /// The alternate screen with a hidden cursor and key releases; no mouse, no title.
    fn default() -> Self {
        Self {
            alternate_screen: true,
            hide_cursor: true,
            mouse: false,
            key_releases: true,
            title: None,
        }
    }
}

impl SessionOptions {
    /// The alternate screen with a hidden cursor and key releases; no mouse, no title.
    pub fn new() -> Self {
        Self::default()
    }

    /// Draw on the alternate screen (on by default).
    #[must_use]
    pub fn with_alternate_screen(mut self, enabled: bool) -> Self {
        self.alternate_screen = enabled;
        self
    }

    /// Hide the cursor (on by default).
    #[must_use]
    pub fn with_hidden_cursor(mut self, enabled: bool) -> Self {
        self.hide_cursor = enabled;
        self
    }

    /// Report the mouse (off by default).
    #[must_use]
    pub fn with_mouse(mut self, enabled: bool) -> Self {
        self.mouse = enabled;
        self
    }

    /// Ask for key releases, for exact held keys (on by default).
    #[must_use]
    pub fn with_key_releases(mut self, enabled: bool) -> Self {
        self.key_releases = enabled;
        self
    }

    /// Set the window title.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
}

/// A key, without modifiers. Letters arrive lower-case with [`Modifiers::shift`] set.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
#[non_exhaustive]
pub enum Key {
    /// A character key.
    Char(char),
    /// Enter, or Return.
    Enter,
    /// Escape.
    Esc,
    /// Tab.
    Tab,
    /// Backspace.
    Backspace,
    /// Left arrow.
    Left,
    /// Right arrow.
    Right,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// Home.
    Home,
    /// End.
    End,
    /// Page Up.
    PageUp,
    /// Page Down.
    PageDown,
    /// Insert.
    Insert,
    /// Delete.
    Delete,
    /// F1 to F24.
    Function(u8),
}

/// The modifier keys held during a key or mouse event.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Modifiers {
    /// Shift was held.
    pub shift: bool,
    /// Control was held.
    pub control: bool,
    /// Alt was held.
    pub alt: bool,
}

/// Whether a key event is the first press, an auto-repeat, or the release.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum KeyState {
    /// The key went down.
    Press,
    /// The key is being held and the keyboard repeated it.
    Repeat,
    /// The key came up.
    Release,
}

/// A mouse button.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum MouseButton {
    /// The left button.
    Left,
    /// The right button.
    Right,
    /// The middle button, or a click of the wheel.
    Middle,
}

/// What the mouse did.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum MouseAction {
    /// A button went down.
    Down(MouseButton),
    /// A button came up.
    Up(MouseButton),
    /// Moved with the button held.
    Drag(MouseButton),
    /// Moved with no button held.
    Moved,
    /// The wheel scrolled up.
    ScrollUp,
    /// The wheel scrolled down.
    ScrollDown,
}

/// Something the terminal reported. More kinds may be added, so end a `match` with `_ => {}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// A key was pressed, repeated or released.
    Key {
        /// Which key.
        key: Key,
        /// The modifier keys held with it.
        modifiers: Modifiers,
        /// Whether this is the press, a repeat or the release.
        state: KeyState,
    },
    /// `column` and `row` are terminal cells from the top left, starting at 0: what
    /// `Surface::cell_at_terminal` takes (after adding 1 for its 1-based coordinates).
    Mouse {
        /// What the mouse did.
        action: MouseAction,
        /// The column of the cell under the pointer, counted from 0.
        column: u16,
        /// The row of the cell under the pointer, counted from 0.
        row: u16,
        /// The modifier keys held at the time.
        modifiers: Modifiers,
    },
    /// The terminal's new size in cells.
    Resize(Viewport),
    /// The terminal's window gained focus.
    FocusGained,
    /// The terminal's window lost focus.
    FocusLost,
}

/// What is known about the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TerminalInfo {
    /// Size in cells.
    pub viewport: Viewport,
    /// Its colour depth and whether it draws Unicode.
    pub capabilities: TerminalCapabilities,
    /// The size of one cell in pixels, where the terminal reports it.
    pub cell_pixels: Option<(u16, u16)>,
    /// Whether key releases are reported, so held keys are exact.
    pub key_releases: bool,
}

impl TerminalInfo {
    /// The shape of a cell: measured where the terminal reports pixel sizes, otherwise TRend's
    /// default of twice as tall as wide.
    pub fn cell_aspect(&self) -> CellAspect {
        match self.cell_pixels {
            Some((width, height)) if width > 0 && height > 0 => CellAspect { width, height },
            _ => CellAspect::default(),
        }
    }

    /// Output options that suit an interactive session: one colour sequence per cell and whole
    /// frames shown at once (terminals that don't know synchronized updates ignore the request).
    pub fn recommended_output_options(&self) -> OutputOptions {
        OutputOptions::new()
            .with_combined_colors(true)
            .with_synchronized_updates(true)
    }
}

/// How a frame's write went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct FrameTiming {
    /// How many bytes the frame took.
    pub bytes: usize,
    /// Time to write and flush: how long the terminal took to accept the frame.
    pub write: Duration,
}
