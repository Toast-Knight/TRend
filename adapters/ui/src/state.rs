//! What the interface remembers between frames.

use std::time::{Duration, Instant};

use trend::{CellEncoder, Surface};
use trend_term::{Event, Key, KeyState, Modifiers, MouseAction, MouseButton};

use crate::{Rect, Theme, Ui};

/// A key that went down, with what was held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl KeyPress {
    /// The character this press types, if it types one. The terminal reports letters in
    /// lower case with Shift noted beside them; this gives the capital back.
    pub const fn typed(&self) -> Option<char> {
        match self.key {
            Key::Char(letter) if !self.modifiers.control && !self.modifiers.alt => {
                Some(if self.modifiers.shift {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                })
            }
            _ => None,
        }
    }

    /// Without Control or Alt (Shift is allowed: it is how capitals are typed).
    pub(crate) const fn plain(&self) -> bool {
        !self.modifiers.control && !self.modifiers.alt
    }

    /// With Control, and without Alt.
    pub(crate) const fn control(&self) -> bool {
        self.modifiers.control && !self.modifiers.alt
    }
}

/// Two clicks this close together, on the same cell, are a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(450);

/// How long a toast stays up.
const TOAST: Duration = Duration::from_millis(2600);

/// What the interface remembers between frames: what the person did since the last frame,
/// which widget has the keyboard, and what is open. Keep one for the life of the program.
#[derive(Debug)]
pub struct UiState {
    pub(crate) keys: Vec<KeyPress>,
    pub(crate) pointer: Option<(u16, u16)>,
    /// The mouse did something since the last frame. A pointer that is only resting on a menu
    /// does not take the lit line back from the keyboard.
    pub(crate) moved: bool,
    /// Where the left button went down since the last frame.
    pub(crate) pressed: Option<(u16, u16)>,
    /// Where it went down, for as long as it stays down.
    pub(crate) held: Option<(u16, u16)>,
    /// The widget the button went down on, which keeps the drag even if it moves from under
    /// the pointer (a divider being dragged does).
    pub(crate) active: Option<u64>,
    /// Tab moved the keyboard this frame: whatever it landed on is scrolled into view.
    pub(crate) tabbed: bool,
    /// A finished click: where the button went down and where it came up.
    pub(crate) click: Option<((u16, u16), (u16, u16))>,
    /// That click was the second of two in quick succession on the same cell.
    pub(crate) double: bool,
    /// Where the right button went down since the last frame.
    pub(crate) right_pressed: Option<(u16, u16)>,
    last_click: Option<(Instant, (u16, u16))>,
    pub(crate) wheel: i32,
    pub(crate) focus: Option<u64>,
    /// The widgets that could take the keyboard last frame, in the order they were made.
    pub(crate) order: Vec<u64>,
    /// What lay over the ordinary widgets last frame: each overlay's layer and rectangle.
    pub(crate) covers: Vec<(usize, Rect)>,
    /// The layer of last frame's topmost dialog (0 when there was none): nothing under it
    /// takes input.
    pub(crate) modal: usize,
    /// The drop-down, menu or pop-up that is open, and which of its lines is lit.
    pub(crate) open: Option<u64>,
    pub(crate) open_index: usize,
    /// For a menu bar: which line of the open menu is lit. For a menu at the pointer: unused.
    pub(crate) open_item: usize,
    /// Where a menu opened at the pointer has its corner.
    pub(crate) open_at: (u16, u16),
    pub(crate) clipboard: String,
    copied: Option<String>,
    theme: Option<Theme>,
    pub(crate) toasts: Vec<(String, Instant)>,
    pub(crate) started: Instant,
}

impl Default for UiState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiState {
    pub fn new() -> Self {
        Self {
            keys: Vec::new(),
            pointer: None,
            moved: false,
            pressed: None,
            held: None,
            active: None,
            tabbed: false,
            click: None,
            double: false,
            right_pressed: None,
            last_click: None,
            wheel: 0,
            focus: None,
            order: Vec::new(),
            covers: Vec::new(),
            modal: 0,
            open: None,
            open_index: 0,
            open_item: 0,
            open_at: (0, 0),
            clipboard: String::new(),
            copied: None,
            theme: None,
            toasts: Vec::new(),
            started: Instant::now(),
        }
    }

    /// Takes note of something the terminal reported. Call it for every event.
    pub fn handle(&mut self, event: &Event) {
        match *event {
            Event::Key {
                key,
                modifiers,
                state,
            } if state != KeyState::Release => self.keys.push(KeyPress { key, modifiers }),
            Event::Mouse {
                action,
                column,
                row,
                ..
            } => {
                let at = (column, row);
                self.pointer = Some(at);
                self.moved = true;
                match action {
                    MouseAction::Down(MouseButton::Left) => {
                        self.pressed = Some(at);
                        self.held = Some(at);
                        self.active = None;
                    }
                    MouseAction::Up(MouseButton::Left) => {
                        if let Some(down) = self.held.take() {
                            self.click = Some((down, at));
                            let now = Instant::now();
                            self.double = self.last_click.is_some_and(|(when, place)| {
                                place == at && now.duration_since(when) < DOUBLE_CLICK
                            });
                            // A third click starts over, so three quick clicks are not two
                            // double clicks.
                            self.last_click = (!self.double).then_some((now, at));
                        }
                    }
                    MouseAction::Down(MouseButton::Right) => self.right_pressed = Some(at),
                    MouseAction::ScrollUp => self.wheel -= 1,
                    MouseAction::ScrollDown => self.wheel += 1,
                    _ => {}
                }
            }
            Event::FocusLost => self.held = None,
            _ => {}
        }
    }

    /// Whether any widget has the keyboard.
    pub const fn has_focus(&self) -> bool {
        self.focus.is_some()
    }

    /// Takes the keyboard away from whichever widget has it.
    pub fn clear_focus(&mut self) {
        self.focus = None;
    }

    /// Whether a drop-down, menu or dialog is open.
    pub const fn has_overlay(&self) -> bool {
        self.open.is_some() || self.modal > 0
    }

    /// Shows a short message at the bottom of the screen for a few seconds.
    pub fn toast(&mut self, message: impl Into<String>) {
        self.toasts.push((message.into(), Instant::now()));
        // The newest few are enough; a flood would cover the screen.
        let extra = self.toasts.len().saturating_sub(3);
        self.toasts.drain(..extra);
    }

    /// What was last copied or cut in a text field or text area.
    pub fn clipboard(&self) -> &str {
        &self.clipboard
    }

    /// Puts text where Ctrl+V in a text field will find it, such as text from the system
    /// clipboard.
    pub fn set_clipboard(&mut self, text: impl Into<String>) {
        self.clipboard = text.into();
    }

    /// Text that was copied or cut since this was last asked, for handing on to the system
    /// clipboard. [`crate::App`] does that by itself.
    pub fn take_copied(&mut self) -> Option<String> {
        self.copied.take()
    }

    /// A theme asked for with [`Ui::set_theme`] since this was last asked. [`crate::App`]
    /// switches to it by itself; a loop of your own passes it to [`Self::frame`] from then on.
    pub fn take_theme(&mut self) -> Option<Theme> {
        self.theme.take()
    }

    pub(crate) fn ask_for_theme(&mut self, theme: Theme) {
        self.theme = Some(theme);
    }

    pub(crate) fn copy(&mut self, text: String) {
        self.copied = Some(text.clone());
        self.clipboard = text;
    }

    /// Starts a frame on `surface`. Make the widgets, then call [`Ui::finish`].
    pub fn frame<'a, E: CellEncoder>(
        &'a mut self,
        surface: &'a mut Surface<E>,
        theme: &'a Theme,
    ) -> Ui<'a, E> {
        // Tab moves the keyboard along last frame's widgets, before any of this frame's ask
        // whether they have it.
        while let Some(index) = self
            .keys
            .iter()
            .position(|press| press.key == Key::Tab && press.plain())
        {
            let back = self.keys.remove(index).modifiers.shift;
            let count = self.order.len();
            if count == 0 {
                continue;
            }
            let at = self
                .focus
                .and_then(|focus| self.order.iter().position(|&id| id == focus));
            let next = match (at, back) {
                (Some(at), false) => (at + 1) % count,
                (Some(at), true) => (at + count - 1) % count,
                (None, false) => 0,
                (None, true) => count - 1,
            };
            self.focus = Some(self.order[next]);
            self.tabbed = true;
        }
        let now = Instant::now();
        self.toasts
            .retain(|(_, since)| now.duration_since(*since) < TOAST);
        Ui::begin(self, surface, theme)
    }

    /// Clears what happened this frame and keeps what carries over.
    pub(crate) fn end_frame(&mut self, order: Vec<u64>, covers: Vec<(usize, Rect)>, modal: usize) {
        self.keys.clear();
        self.moved = false;
        self.tabbed = false;
        self.pressed = None;
        self.right_pressed = None;
        self.click = None;
        self.double = false;
        self.wheel = 0;
        if self.focus.is_some_and(|focus| !order.contains(&focus)) {
            self.focus = None;
        }
        self.order = order;
        self.covers = covers;
        self.modal = modal;
    }
}
