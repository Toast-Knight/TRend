//! An interface kit for TRend: layout, a theme, and widgets that share the screen with live
//! pictures.
//!
//! Every frame you say what is on the screen, and each widget tells you at once what the person
//! did with it:
//!
//! ```no_run
//! use trend_term::prelude::*;
//! use trend_ui::prelude::*;
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let mut session = Session::enter(SessionOptions::new().with_mouse(true))?;
//!     let mut surface = session.surface(HalfBlock)?;
//!     let (mut state, theme) = (UiState::new(), Theme::dark());
//!     let mut clock = FrameClock::new(30);
//!     let mut count = 0;
//!     loop {
//!         while let Some(event) = session.poll_now()? {
//!             if let Event::Resize(viewport) = event {
//!                 surface.resize(viewport)?;
//!             }
//!             state.handle(&event);
//!         }
//!         let mut ui = state.frame(&mut surface, &theme);
//!         let mut area = ui.area().inset(1);
//!         ui.label(area.take_top(1), &format!("Pressed {count} times"));
//!         if ui.button(area.take_top(1), "Press me").clicked {
//!             count += 1;
//!         }
//!         let quit = ui.button(area.take_top(1), "Quit").clicked || ui.pressed(Key::Esc);
//!         ui.finish()?;
//!         session.present(&mut surface)?;
//!         if quit {
//!             return Ok(());
//!         }
//!         clock.tick();
//!     }
//! }
//! ```
//!
//! - **Layout** is rectangles of cells ([`Rect`]) that you split and cut: [`Rect::rows`],
//!   [`Rect::columns`], [`Rect::take_top`], [`Rect::inset`]. Every widget is given the
//!   rectangle it fills.
//! - **Widgets** are methods on [`Ui`]: [`Ui::label`], [`Ui::paragraph`], [`Ui::panel`],
//!   [`Ui::button`], [`Ui::checkbox`], [`Ui::list`], [`Ui::text_field`], [`Ui::slider`],
//!   [`Ui::progress`], [`Ui::tabs`], [`Ui::text_view`]. What a widget must remember between
//!   frames (a list's selection, a field's text) lives in a small struct you own.
//! - **Pictures** are what sets this apart: [`Ui::picture`] hands you the pixels behind any
//!   rectangle to draw on, and [`Ui::image`] fits a picture into one. They sit in the same
//!   layout as everything else and are encoded by whichever encoder the surface uses.
//! - **Input:** pass every event to [`UiState::handle`]. Tab and Shift+Tab move the keyboard
//!   between widgets, Enter or Space presses what has it, and the mouse works throughout. Keys
//!   no widget used are yours: [`Ui::pressed`], [`Ui::keys`].
//!
//! Widgets do not overlap in this version: there are no pop-ups or dialogs, and a click goes to
//! every widget whose rectangle contains it.

mod layout;
mod theme;

use std::collections::HashMap;

use trend::text::{TextStyle, columns, put_str};
use trend::{
    Cell, CellEncoder, CellRect, Color, PixelFrameView, PixelViewMut, RasterSpec, RenderError,
    Surface,
};
use trend_term::{Event, Key, KeyState, Modifiers, MouseAction, MouseButton};

pub use layout::{Rect, Size};
pub use theme::{Glyphs, Theme};

/// The names a program using the kit needs: `use trend_ui::prelude::*;`.
pub mod prelude {
    pub use crate::{
        Fit, KeyPress, ListResponse, ListState, Rect, Response, Size, TextResponse, TextState,
        Theme, Ui, UiState,
    };
}

/// A key that went down, with what was held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress {
    pub key: Key,
    pub modifiers: Modifiers,
}

impl KeyPress {
    /// Without Control or Alt (Shift is allowed: it is how capitals are typed).
    const fn plain(&self) -> bool {
        !self.modifiers.control && !self.modifiers.alt
    }
}

/// What the interface remembers between frames: what the person did since the last frame, and
/// which widget has the keyboard. Keep one for the life of the program.
#[derive(Debug, Default)]
pub struct UiState {
    keys: Vec<KeyPress>,
    pointer: Option<(u16, u16)>,
    /// Where the left button went down since the last frame.
    pressed: Option<(u16, u16)>,
    /// Where it went down, for as long as it stays down.
    held: Option<(u16, u16)>,
    /// A finished click: where the button went down and where it came up.
    click: Option<((u16, u16), (u16, u16))>,
    wheel: i32,
    focus: Option<u64>,
    /// The widgets that could take the keyboard last frame, in the order they were made.
    order: Vec<u64>,
}

impl UiState {
    pub fn new() -> Self {
        Self::default()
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
                match action {
                    MouseAction::Down(MouseButton::Left) => {
                        self.pressed = Some(at);
                        self.held = Some(at);
                    }
                    MouseAction::Up(MouseButton::Left) => {
                        if let Some(down) = self.held.take() {
                            self.click = Some((down, at));
                        }
                    }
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
        }
        let area = Rect::new(0, 0, surface.cells().width(), surface.cells().height());
        Ui {
            state: self,
            surface,
            theme,
            area,
            ops: vec![Op::Fill(area, theme.background)],
            order: Vec::new(),
            seen: HashMap::new(),
        }
    }
}

/// What the person did with a widget this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Response {
    /// Pressed: clicked with the mouse, or Enter or Space while it had the keyboard.
    pub clicked: bool,
    /// Its value changed.
    pub changed: bool,
    /// The pointer is over it.
    pub hovered: bool,
    /// It has the keyboard.
    pub focused: bool,
}

/// What a list remembers: which item is selected and how far it is scrolled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListState {
    pub selected: usize,
    /// The first item shown.
    pub offset: usize,
}

/// What the person did with a list this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListResponse {
    /// Another item was selected.
    pub changed: bool,
    /// An item was chosen: Enter, or a click on the item that was already selected.
    pub activated: Option<usize>,
    pub hovered: bool,
    pub focused: bool,
}

/// What a text field remembers: its text and where the cursor is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextState {
    pub text: String,
    /// How many characters are before the cursor.
    pub cursor: usize,
    /// The first character shown, when the text is longer than the field.
    scroll: usize,
}

impl TextState {
    /// A field holding `text`, with the cursor at its end.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            cursor: text.chars().count(),
            text,
            scroll: 0,
        }
    }

    /// Empties the field.
    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

/// What the person did with a text field this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextResponse {
    pub changed: bool,
    /// Enter was pressed in it.
    pub submitted: bool,
    pub focused: bool,
}

/// How [`Ui::image`] fits a picture into its rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// All of the picture, with bars beside or above it if the shapes differ.
    #[default]
    Contain,
    /// The whole rectangle covered, the picture cut where it overhangs.
    Cover,
    /// Stretched to the rectangle, whatever that does to its shape.
    Stretch,
}

/// One thing to put on the cells when the frame is finished.
enum Op {
    Fill(Rect, Color),
    Text {
        x: u16,
        y: u16,
        text: String,
        style: TextStyle,
    },
    /// The cells the encoder made for a picture's pixels go here.
    Picture(Rect),
}

/// How a widget stands with the mouse and the keyboard this frame.
struct Touch {
    hovered: bool,
    focused: bool,
    /// The button went down on it since the last frame.
    pressed: bool,
    /// The button is down and went down on it.
    held: bool,
    clicked: bool,
}

/// One frame of an interface, from [`UiState::frame`]. Make widgets, then call
/// [`Self::finish`].
pub struct Ui<'a, E: CellEncoder> {
    state: &'a mut UiState,
    surface: &'a mut Surface<E>,
    theme: &'a Theme,
    area: Rect,
    ops: Vec<Op>,
    order: Vec<u64>,
    /// How many widgets of each kind and name this frame has made, to tell twins apart.
    seen: HashMap<u64, u32>,
}

/// How many terminal columns `text` takes.
pub fn width_of(text: &str) -> usize {
    text.chars().map(|c| usize::from(columns(c))).sum()
}

/// `text` cut to at most `width` columns, ending in `ellipsis` if anything was cut.
fn fitted(text: &str, width: u16, ellipsis: char) -> String {
    let width = usize::from(width);
    if width_of(text) <= width {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for character in text.chars() {
        let wide = usize::from(columns(character));
        if used + wide + 1 > width {
            break;
        }
        out.push(character);
        used += wide;
    }
    if width > 0 {
        out.push(ellipsis);
    }
    out
}

/// Breaks `text` into lines of at most `width` columns, at spaces where it can. Line breaks in
/// the text are kept, and a word longer than a line is split.
pub fn wrap(text: &str, width: u16) -> Vec<String> {
    let width = usize::from(width.max(1));
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let first = lines.len();
        let mut line = String::new();
        let mut used = 0;
        for word in paragraph.split(' ') {
            let mut word_width = width_of(word);
            if used > 0 && used + 1 + word_width > width {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            if used > 0 {
                line.push(' ');
                used += 1;
            }
            // A word that is longer than a whole line goes out a line at a time. (By now the
            // line is empty: a word that did not fit after others has started a new one.)
            let mut rest = word;
            while word_width > width - used {
                let (mut cut, mut taken) = (0, 0);
                for (index, character) in rest.char_indices() {
                    let wide = usize::from(columns(character));
                    if taken + wide > width - used {
                        break;
                    }
                    taken += wide;
                    cut = index + character.len_utf8();
                }
                if cut == 0 {
                    // Not even one character fits (a wide one in a one-column line): it goes
                    // on a line by itself all the same.
                    let Some(first) = rest.chars().next() else {
                        break;
                    };
                    cut = first.len_utf8();
                    taken = usize::from(columns(first));
                }
                line.push_str(&rest[..cut]);
                lines.push(std::mem::take(&mut line));
                rest = &rest[cut..];
                word_width = word_width.saturating_sub(taken);
                used = 0;
            }
            line.push_str(rest);
            used += word_width;
        }
        // An empty paragraph is an empty line; an empty tail after its last line is nothing.
        if !line.is_empty() || lines.len() == first {
            lines.push(line);
        }
    }
    lines
}

fn name_hash(kind: &str, name: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in kind.bytes().chain([0xff]).chain(name.bytes()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

impl<E: CellEncoder> Ui<'_, E> {
    /// The whole screen.
    pub const fn area(&self) -> Rect {
        self.area
    }

    pub const fn theme(&self) -> &Theme {
        self.theme
    }

    /// The pixel grid behind the cells: its size, and the shape of its pixels.
    pub const fn spec(&self) -> &RasterSpec {
        self.surface.spec()
    }

    // ------------------------------------------------------------------ input

    /// Whether `key` was pressed (without Control or Alt) and no widget used it. Asking uses it
    /// up, so two places asking for the same key do not both act on it.
    pub fn pressed(&mut self, key: Key) -> bool {
        self.take_key(|press| press.key == key && press.plain())
            .is_some()
    }

    /// The key presses no widget has used so far this frame, for shortcuts with Control or Alt.
    pub fn keys(&self) -> &[KeyPress] {
        &self.state.keys
    }

    /// Where the pointer was last seen, in cells.
    pub const fn pointer(&self) -> Option<(u16, u16)> {
        self.state.pointer
    }

    /// Whether the pointer is over `rect`.
    pub fn hovered(&self, rect: Rect) -> bool {
        self.state
            .pointer
            .is_some_and(|(column, row)| rect.contains(column, row))
    }

    /// Whether the left button was pressed and let go inside `rect` since the last frame: for
    /// making something of your own clickable, such as a picture.
    pub fn clicked(&self, rect: Rect) -> bool {
        self.state
            .click
            .is_some_and(|(down, up)| rect.contains(down.0, down.1) && rect.contains(up.0, up.1))
    }

    /// How far the wheel turned over `rect` since the last frame (down is positive). Asking
    /// uses the turns up.
    pub fn scrolled(&mut self, rect: Rect) -> i32 {
        if self.state.wheel != 0 && self.hovered(rect) {
            return std::mem::take(&mut self.state.wheel);
        }
        0
    }

    fn take_key(&mut self, wanted: impl Fn(&KeyPress) -> bool) -> Option<KeyPress> {
        let index = self.state.keys.iter().position(wanted)?;
        Some(self.state.keys.remove(index))
    }

    /// The identity of a widget: its kind and name, and how many like it came before.
    fn id(&mut self, kind: &str, name: &str) -> u64 {
        let hash = name_hash(kind, name);
        let count = self.seen.entry(hash).or_insert(0);
        let id = hash ^ u64::from(*count).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        *count += 1;
        id
    }

    /// Registers a widget that can take the keyboard, and says how it stands.
    fn touch(&mut self, id: u64, rect: Rect) -> Touch {
        self.order.push(id);
        let inside = |point: Option<(u16, u16)>| {
            point.is_some_and(|(column, row)| rect.contains(column, row))
        };
        let pressed = inside(self.state.pressed);
        if pressed {
            self.state.focus = Some(id);
        }
        Touch {
            hovered: inside(self.state.pointer),
            focused: self.state.focus == Some(id),
            pressed,
            held: inside(self.state.held),
            clicked: self.clicked(rect),
        }
    }

    // ------------------------------------------------------------------ drawing

    /// Fills `rect` with a colour.
    pub fn fill(&mut self, rect: Rect, color: Color) {
        let rect = rect.intersect(self.area);
        if !rect.is_empty() {
            self.ops.push(Op::Fill(rect, color));
        }
    }

    /// Writes one line of text at the top left of `rect`, cut to its width. The background is
    /// whatever is already there unless the style gives one.
    pub fn text(&mut self, rect: Rect, text: &str, style: TextStyle) {
        let rect = rect.intersect(self.area);
        if rect.is_empty() || text.is_empty() {
            return;
        }
        self.ops.push(Op::Text {
            x: rect.x,
            y: rect.y,
            text: fitted(text, rect.width, self.theme.glyphs.ellipsis),
            style,
        });
    }

    fn glyph(&mut self, x: u16, y: u16, glyph: char, color: Color) {
        let mut buffer = [0; 4];
        self.text(
            Rect::new(x, y, 1, 1),
            glyph.encode_utf8(&mut buffer),
            TextStyle::new(color),
        );
    }

    /// One line of ordinary text.
    pub fn label(&mut self, rect: Rect, text: &str) {
        self.text(rect, text, TextStyle::new(self.theme.text));
    }

    /// One line of less important text.
    pub fn hint(&mut self, rect: Rect, text: &str) {
        self.text(rect, text, TextStyle::new(self.theme.muted));
    }

    /// One line of bold text in the accent colour.
    pub fn heading(&mut self, rect: Rect, text: &str) {
        let style = TextStyle::new(self.theme.accent).with_attributes(Cell::BOLD);
        self.text(rect, text, style);
    }

    /// Text wrapped to the width of `rect`, as many lines as fit. Returns how many lines the
    /// whole text takes, so the next thing can be placed under it.
    pub fn paragraph(&mut self, rect: Rect, text: &str) -> u16 {
        let lines = wrap(text, rect.width);
        for (index, line) in lines.iter().take(usize::from(rect.height)).enumerate() {
            self.label(rect.row(index as u16), line);
        }
        lines.len().min(usize::from(u16::MAX)) as u16
    }

    /// A horizontal line across the top row of `rect`.
    pub fn separator(&mut self, rect: Rect) {
        let line: String =
            std::iter::repeat_n(self.theme.glyphs.horizontal, usize::from(rect.width)).collect();
        self.text(rect, &line, TextStyle::new(self.theme.border));
    }

    /// A bordered box with a title in its top edge. Returns the rectangle inside the border,
    /// for what goes in it.
    pub fn panel(&mut self, rect: Rect, title: &str) -> Rect {
        self.frame_in(rect, title, self.theme.border)
    }

    fn frame_in(&mut self, rect: Rect, title: &str, color: Color) -> Rect {
        if rect.width < 2 || rect.height < 2 {
            return Rect::new(rect.x, rect.y, 0, 0);
        }
        let glyphs = self.theme.glyphs;
        self.fill(rect, self.theme.panel);
        let across: String =
            std::iter::repeat_n(glyphs.horizontal, usize::from(rect.width - 2)).collect();
        let style = TextStyle::new(color);
        let (right, bottom) = (rect.right() - 1, rect.bottom() - 1);
        self.text(
            rect.row(0),
            &format!("{}{across}{}", glyphs.top_left, glyphs.top_right),
            style,
        );
        self.text(
            rect.row(rect.height - 1),
            &format!("{}{across}{}", glyphs.bottom_left, glyphs.bottom_right),
            style,
        );
        for y in rect.y + 1..bottom {
            self.glyph(rect.x, y, glyphs.vertical, color);
            self.glyph(right, y, glyphs.vertical, color);
        }
        if !title.is_empty() && rect.width > 6 {
            let title = format!(" {title} ");
            self.text(
                Rect::new(rect.x + 2, rect.y, rect.width - 4, 1),
                &title,
                TextStyle::new(self.theme.muted),
            );
        }
        rect.inset(1)
    }

    // ------------------------------------------------------------------ widgets

    /// A button. Clicking it, or Enter or Space while it has the keyboard, sets
    /// [`Response::clicked`].
    pub fn button(&mut self, rect: Rect, label: &str) -> Response {
        let id = self.id("button", label);
        let touch = self.touch(id, rect);
        let key = touch.focused
            && self
                .take_key(|press| press.plain() && matches!(press.key, Key::Enter | Key::Char(' ')))
                .is_some();
        let theme = self.theme;
        let (background, foreground) = if touch.held {
            (theme.accent, theme.on_accent)
        } else if touch.focused {
            (theme.focus, theme.background)
        } else if touch.hovered {
            (theme.border, theme.text)
        } else {
            (theme.hover, theme.text)
        };
        self.fill(rect, background);
        let label = fitted(label, rect.width.saturating_sub(2), theme.glyphs.ellipsis);
        let wide = width_of(&label) as u16;
        let at = Rect::new(
            rect.x + rect.width.saturating_sub(wide) / 2,
            rect.y + rect.height.saturating_sub(1) / 2,
            wide,
            1,
        );
        self.text(
            at,
            &label,
            TextStyle::new(foreground).with_attributes(Cell::BOLD),
        );
        Response {
            clicked: touch.clicked || key,
            changed: false,
            hovered: touch.hovered,
            focused: touch.focused,
        }
    }

    /// A box to tick, with its label. Clicking it or pressing Enter or Space flips `value`.
    pub fn checkbox(&mut self, rect: Rect, label: &str, value: &mut bool) -> Response {
        let id = self.id("checkbox", label);
        let touch = self.touch(id, rect);
        let key = touch.focused
            && self
                .take_key(|press| press.plain() && matches!(press.key, Key::Enter | Key::Char(' ')))
                .is_some();
        let flipped = touch.clicked || key;
        if flipped {
            *value = !*value;
        }
        let theme = self.theme;
        let color = if touch.focused {
            theme.focus
        } else if touch.hovered {
            theme.accent
        } else {
            theme.text
        };
        let mark = if *value { theme.glyphs.checked } else { ' ' };
        self.text(rect, &format!("[{mark}] {label}"), TextStyle::new(color));
        if *value && rect.width > 1 {
            self.glyph(rect.x + 1, rect.y, mark, theme.accent);
        }
        Response {
            clicked: flipped,
            changed: flipped,
            hovered: touch.hovered,
            focused: touch.focused,
        }
    }

    /// A list of lines to choose from, one per row, scrolling when there are more than fit.
    ///
    /// A click selects an item, and a click on the selected item chooses it. With the
    /// keyboard, the arrows, Page Up, Page Down, Home and End move the selection and Enter
    /// chooses. `name` tells this list from any other.
    pub fn list<T: AsRef<str>>(
        &mut self,
        rect: Rect,
        name: &str,
        items: &[T],
        state: &mut ListState,
    ) -> ListResponse {
        let id = self.id("list", name);
        let touch = self.touch(id, rect);
        let mut response = ListResponse {
            hovered: touch.hovered,
            focused: touch.focused,
            ..ListResponse::default()
        };
        let (count, shown) = (items.len(), usize::from(rect.height));
        if rect.is_empty() {
            return response;
        }
        let before = state.selected.min(count.saturating_sub(1));
        state.selected = before;
        let furthest = count.saturating_sub(shown);
        let turned = self.scrolled(rect);
        if turned != 0 {
            let moved = state.offset as i64 + i64::from(turned) * 3;
            state.offset = moved.clamp(0, furthest as i64) as usize;
        }
        state.offset = state.offset.min(furthest);
        if touch.pressed
            && let Some((_, row)) = self.state.pressed
        {
            let index = state.offset + usize::from(row - rect.y);
            if index < count {
                if index == state.selected {
                    response.activated = Some(index);
                }
                state.selected = index;
            }
        }
        if touch.focused && count > 0 {
            let page = shown.max(1);
            while let Some(press) = self.take_key(|press| {
                press.plain()
                    && matches!(
                        press.key,
                        Key::Up
                            | Key::Down
                            | Key::PageUp
                            | Key::PageDown
                            | Key::Home
                            | Key::End
                            | Key::Enter
                    )
            }) {
                let last = count - 1;
                state.selected = match press.key {
                    Key::Up => state.selected.saturating_sub(1),
                    Key::Down => (state.selected + 1).min(last),
                    Key::PageUp => state.selected.saturating_sub(page),
                    Key::PageDown => (state.selected + page).min(last),
                    Key::Home => 0,
                    Key::End => last,
                    _ => {
                        response.activated = Some(state.selected);
                        state.selected
                    }
                };
                // Keep what was just selected in view.
                if state.selected < state.offset {
                    state.offset = state.selected;
                } else if state.selected >= state.offset + shown {
                    state.offset = state.selected + 1 - shown;
                }
            }
        }
        response.changed = state.selected != before;

        let theme = self.theme;
        let bar = count > shown && rect.width > 2;
        let across = rect.width - u16::from(bar);
        let under = self
            .state
            .pointer
            .filter(|_| touch.hovered)
            .map(|(_, row)| row);
        for line in 0..rect.height {
            let index = state.offset + usize::from(line);
            let Some(item) = items.get(index) else {
                break;
            };
            let row = Rect::new(rect.x, rect.y + line, across, 1);
            let color = if index == state.selected {
                let (background, foreground) = if touch.focused {
                    (theme.accent, theme.on_accent)
                } else {
                    (theme.border, theme.text)
                };
                self.fill(row, background);
                foreground
            } else {
                if under == Some(row.y) {
                    self.fill(row, theme.hover);
                }
                theme.text
            };
            self.text(row.inset_by(1, 0), item.as_ref(), TextStyle::new(color));
        }
        if bar {
            self.scroll_bar(
                Rect::new(rect.right() - 1, rect.y, 1, rect.height),
                state.offset,
                shown,
                count,
            );
        }
        response
    }

    /// A scroll bar down `rect`: `shown` of `count` lines are in view, starting at `offset`.
    fn scroll_bar(&mut self, rect: Rect, offset: usize, shown: usize, count: usize) {
        let height = usize::from(rect.height);
        if height == 0 || count == 0 {
            return;
        }
        let thumb = (height * shown / count).clamp(1, height);
        let room = height - thumb;
        let furthest = count.saturating_sub(shown).max(1);
        let top = (room * offset.min(furthest) + furthest / 2) / furthest;
        let glyphs = self.theme.glyphs;
        for line in 0..height {
            let (glyph, color) = if line >= top && line < top + thumb {
                (glyphs.thumb, self.theme.muted)
            } else {
                (glyphs.track, self.theme.border)
            };
            self.glyph(rect.x, rect.y + line as u16, glyph, color);
        }
    }

    /// One line of text to type into. Click it or Tab to it first. Enter sets
    /// [`TextResponse::submitted`]. `hint` shows while it is empty.
    pub fn text_field(
        &mut self,
        rect: Rect,
        name: &str,
        state: &mut TextState,
        hint: &str,
    ) -> TextResponse {
        let id = self.id("text", name);
        let touch = self.touch(id, rect);
        let mut response = TextResponse {
            focused: touch.focused,
            ..TextResponse::default()
        };
        if rect.is_empty() {
            return response;
        }
        let mut letters: Vec<char> = state.text.chars().collect();
        state.cursor = state.cursor.min(letters.len());
        state.scroll = state.scroll.min(letters.len());
        if touch.pressed
            && let Some((column, _)) = self.state.pressed
        {
            // Put the cursor at the letter that was clicked, before any typing that came with it.
            let target = usize::from(column.saturating_sub(rect.x + 1));
            let (mut at, mut used) = (state.scroll, 0);
            while at < letters.len() && used + usize::from(columns(letters[at])) <= target {
                used += usize::from(columns(letters[at]));
                at += 1;
            }
            state.cursor = at;
        }

        if touch.focused {
            // Every key the field understands, in the order typed; the rest stay for others.
            let keys = std::mem::take(&mut self.state.keys);
            for press in keys {
                if !press.plain() {
                    self.state.keys.push(press);
                    continue;
                }
                match press.key {
                    Key::Char(letter) if !letter.is_control() => {
                        letters.insert(state.cursor, letter);
                        state.cursor += 1;
                        response.changed = true;
                    }
                    Key::Backspace if state.cursor > 0 => {
                        state.cursor -= 1;
                        letters.remove(state.cursor);
                        response.changed = true;
                    }
                    Key::Delete if state.cursor < letters.len() => {
                        letters.remove(state.cursor);
                        response.changed = true;
                    }
                    Key::Backspace | Key::Delete => {}
                    Key::Left => state.cursor = state.cursor.saturating_sub(1),
                    Key::Right => state.cursor = (state.cursor + 1).min(letters.len()),
                    Key::Home => state.cursor = 0,
                    Key::End => state.cursor = letters.len(),
                    Key::Enter => response.submitted = true,
                    _ => self.state.keys.push(press),
                }
            }
            if response.changed {
                state.text = letters.iter().collect();
            }
        }
        // One column of padding each side; the last column is kept for the cursor at the end.
        let room = usize::from(rect.width.saturating_sub(2)).max(1);
        let wide =
            |letters: &[char]| -> usize { letters.iter().map(|&c| usize::from(columns(c))).sum() };
        state.scroll = state.scroll.min(state.cursor);
        while wide(&letters[state.scroll..state.cursor]) >= room {
            state.scroll += 1;
        }
        let theme = self.theme;
        self.fill(
            rect,
            if touch.focused {
                theme.hover
            } else {
                theme.panel
            },
        );
        let line = Rect::new(rect.x + 1, rect.y + (rect.height - 1) / 2, room as u16, 1);
        if letters.is_empty() && !touch.focused {
            self.text(line, hint, TextStyle::new(theme.muted));
        }
        let mut visible = String::new();
        let mut used = 0;
        for &letter in &letters[state.scroll..] {
            let width = usize::from(columns(letter));
            if used + width > room {
                break;
            }
            visible.push(letter);
            used += width;
        }
        self.ops.push(Op::Text {
            x: line.x,
            y: line.y,
            text: visible,
            style: TextStyle::new(theme.text),
        });
        if touch.focused {
            let before = wide(&letters[state.scroll..state.cursor]) as u16;
            let under = letters.get(state.cursor).copied().unwrap_or(' ');
            let mut buffer = [0; 4];
            self.text(
                Rect::new(line.x + before, line.y, 2, 1),
                under.encode_utf8(&mut buffer),
                TextStyle::new(theme.text).with_attributes(Cell::REVERSE),
            );
        }
        response
    }

    /// A bar to drag: `value` runs from 0 at the left to 1 at the right. Click or drag along
    /// it, or use Left and Right (Home and End for the ends) while it has the keyboard.
    pub fn slider(&mut self, rect: Rect, name: &str, value: &mut f32) -> Response {
        let id = self.id("slider", name);
        let touch = self.touch(id, rect);
        let before = value.clamp(0.0, 1.0);
        let mut now = before;
        if touch.held
            && rect.width > 1
            && let Some((column, _)) = self.state.pointer
        {
            let along = f32::from(column.saturating_sub(rect.x).min(rect.width - 1));
            now = along / f32::from(rect.width - 1);
        }
        if touch.focused {
            while let Some(press) = self.take_key(|press| {
                press.plain() && matches!(press.key, Key::Left | Key::Right | Key::Home | Key::End)
            }) {
                now = match press.key {
                    Key::Left => (now - 0.05).max(0.0),
                    Key::Right => (now + 0.05).min(1.0),
                    Key::Home => 0.0,
                    _ => 1.0,
                };
            }
        }
        *value = now;
        let knob = if touch.focused {
            self.theme.focus
        } else {
            self.theme.accent
        };
        self.bar(rect, now, Some(knob));
        Response {
            clicked: touch.clicked,
            changed: (now - before).abs() > f32::EPSILON,
            hovered: touch.hovered,
            focused: touch.focused,
        }
    }

    /// A bar filled from the left by `fraction` (0 to 1), to show how far along something is.
    pub fn progress(&mut self, rect: Rect, fraction: f32) {
        self.bar(rect, fraction.clamp(0.0, 1.0), None);
    }

    fn bar(&mut self, rect: Rect, fraction: f32, knob: Option<Color>) {
        let rect = rect.intersect(self.area);
        if rect.is_empty() {
            return;
        }
        let glyphs = self.theme.glyphs;
        let cells = usize::from(rect.width);
        let filled = match knob {
            // The knob sits on a cell: at 0 on the first, at 1 on the last.
            Some(_) => (fraction * (cells - 1) as f32).round() as usize,
            None => (fraction * cells as f32).round() as usize,
        };
        let row = rect.row((rect.height - 1) / 2);
        let done: String = std::iter::repeat_n(glyphs.bar, filled.min(cells)).collect();
        let left: String = std::iter::repeat_n(glyphs.bar_empty, cells).collect();
        self.text(row, &left, TextStyle::new(self.theme.border));
        self.text(row, &done, TextStyle::new(self.theme.accent));
        if let Some(color) = knob {
            self.glyph(
                row.x + filled.min(cells - 1) as u16,
                row.y,
                glyphs.knob,
                color,
            );
        }
    }

    /// A row of tabs; `selected` is the one in front. Click one, or use Left and Right while
    /// the row has the keyboard.
    pub fn tabs(&mut self, rect: Rect, labels: &[&str], selected: &mut usize) -> Response {
        let id = self.id("tabs", labels.first().copied().unwrap_or(""));
        let touch = self.touch(id, rect);
        let before = (*selected).min(labels.len().saturating_sub(1));
        let mut now = before;
        if touch.focused && !labels.is_empty() {
            while let Some(press) =
                self.take_key(|press| press.plain() && matches!(press.key, Key::Left | Key::Right))
            {
                now = match press.key {
                    Key::Left => now.saturating_sub(1),
                    _ => (now + 1).min(labels.len() - 1),
                };
            }
        }
        // Lay the tabs out to find which one was pressed, then draw them.
        let mut spots = Vec::with_capacity(labels.len());
        let mut x = rect.x;
        for label in labels {
            let wide = (width_of(label) as u16 + 2).min(rect.right().saturating_sub(x));
            spots.push(Rect::new(x, rect.y, wide, 1.min(rect.height)));
            x = x.saturating_add(wide + 1).min(rect.right());
        }
        if touch.pressed
            && let Some((column, row)) = self.state.pressed
            && let Some(index) = spots.iter().position(|spot| spot.contains(column, row))
        {
            now = index;
        }
        let theme = self.theme;
        for (index, (label, spot)) in labels.iter().zip(&spots).enumerate() {
            if spot.is_empty() {
                continue;
            }
            let (background, foreground) = if index == now {
                if touch.focused {
                    (theme.focus, theme.background)
                } else {
                    (theme.accent, theme.on_accent)
                }
            } else if self.hovered(*spot) {
                (theme.border, theme.text)
            } else {
                (theme.hover, theme.muted)
            };
            self.fill(*spot, background);
            self.text(spot.inset_by(1, 0), label, TextStyle::new(foreground));
        }
        *selected = now;
        Response {
            clicked: touch.clicked,
            changed: now != before,
            hovered: touch.hovered,
            focused: touch.focused,
        }
    }

    /// Wrapped text that scrolls when it is longer than `rect`: with the wheel, or with the
    /// arrows, Page Up, Page Down, Home and End while it has the keyboard. `scroll` is the
    /// first line shown.
    pub fn text_view(
        &mut self,
        rect: Rect,
        name: &str,
        text: &str,
        scroll: &mut usize,
    ) -> Response {
        let id = self.id("view", name);
        let touch = self.touch(id, rect);
        let response = Response {
            hovered: touch.hovered,
            focused: touch.focused,
            ..Response::default()
        };
        if rect.is_empty() {
            return response;
        }
        let shown = usize::from(rect.height);
        let mut lines = wrap(text, rect.width);
        let bar = lines.len() > shown && rect.width > 2;
        if bar {
            lines = wrap(text, rect.width - 2);
        }
        let furthest = lines.len().saturating_sub(shown);
        let before = (*scroll).min(furthest);
        let mut now = before as i64 + i64::from(self.scrolled(rect)) * 3;
        if touch.focused {
            while let Some(press) = self.take_key(|press| {
                press.plain()
                    && matches!(
                        press.key,
                        Key::Up | Key::Down | Key::PageUp | Key::PageDown | Key::Home | Key::End
                    )
            }) {
                now = match press.key {
                    Key::Up => now - 1,
                    Key::Down => now + 1,
                    Key::PageUp => now - shown as i64,
                    Key::PageDown => now + shown as i64,
                    Key::Home => 0,
                    _ => furthest as i64,
                }
                .clamp(0, furthest as i64);
            }
        }
        let now = now.clamp(0, furthest as i64) as usize;
        *scroll = now;
        for (index, line) in lines.iter().skip(now).take(shown).enumerate() {
            self.label(rect.row(index as u16), line);
        }
        if bar {
            self.scroll_bar(
                Rect::new(rect.right() - 1, rect.y, 1, rect.height),
                now,
                shown,
                lines.len(),
            );
        }
        Response {
            changed: now != before,
            ..response
        }
    }

    // ------------------------------------------------------------------ pictures

    /// Hands `draw` the pixels behind `rect` to draw anything on: a chart, a video frame, a 3D
    /// view. The pixels keep what was drawn last frame. Text and widgets made after this can
    /// go on top of it. Returns what `draw` returns, or `None` if `rect` is off the screen.
    ///
    /// How many pixels a cell has depends on the surface's encoder; [`Self::spec`] gives the
    /// shape of a pixel.
    pub fn picture<R>(
        &mut self,
        rect: Rect,
        draw: impl FnOnce(PixelViewMut<'_>) -> R,
    ) -> Option<R> {
        let rect = rect.intersect(self.area);
        if rect.is_empty() {
            return None;
        }
        let pixels = self
            .surface
            .spec()
            .pixel_rect(CellRect::new(rect.x, rect.y, rect.width, rect.height))
            .ok()?;
        let mut all = self.surface.pixels_mut();
        let result = draw(all.sub(pixels).ok()?);
        self.ops.push(Op::Picture(rect));
        Some(result)
    }

    /// Shows `image` in `rect`, scaled smoothly and keeping its shape as `fit` says. What it
    /// does not cover is the theme's background.
    pub fn image(&mut self, rect: Rect, image: PixelFrameView<'_>, fit: Fit) {
        let aspect = self.surface.spec().pixel_aspect();
        let [red, green, blue] = [
            self.theme.background.red,
            self.theme.background.green,
            self.theme.background.blue,
        ];
        self.picture(rect, |mut pixels| {
            pixels.clear([red, green, blue, 255]);
            let (across, down) = (pixels.width() as f32, pixels.height() as f32);
            let (wide, tall) = (image.width() as f32, image.height() as f32);
            if wide < 1.0 || tall < 1.0 {
                return;
            }
            // A pixel here is `shape` times as wide as it is tall; the picture's are square.
            let shape = aspect.width as f32 / aspect.height.max(1) as f32;
            let (fit_across, fit_down) = (across * shape / wide, down / tall);
            let scale = match fit {
                Fit::Contain => fit_across.min(fit_down),
                Fit::Cover => fit_across.max(fit_down),
                Fit::Stretch => 0.0,
            };
            let (width, height) = if fit == Fit::Stretch {
                (across, down)
            } else {
                (wide * scale / shape, tall * scale)
            };
            let (width, height) = (width.round().max(1.0), height.round().max(1.0));
            pixels.draw_image_smooth(
                image,
                ((across - width) / 2.0).round() as i32,
                ((down - height) / 2.0).round() as i32,
                width as u32,
                height as u32,
            );
        });
    }

    // ------------------------------------------------------------------ the end of a frame

    /// Puts the frame on the surface: encodes the pictures, then writes everything else over
    /// the cells in the order it was made. Present the surface afterwards.
    pub fn finish(self) -> Result<(), RenderError> {
        let Self {
            state,
            surface,
            ops,
            order,
            ..
        } = self;
        // The encoder turns each picture's pixels into cells. Those are set aside, so that what
        // was made before a picture (the background, a panel) does not wipe them out and what
        // was made after it lands on top.
        let mut pictures = Vec::new();
        for op in &ops {
            let Op::Picture(rect) = op else {
                continue;
            };
            let pixels = surface.spec().pixel_rect(CellRect::new(
                rect.x,
                rect.y,
                rect.width,
                rect.height,
            ))?;
            surface.encode_region(pixels)?;
            let mut cells = surface.cells_mut();
            let mut saved = Vec::with_capacity(usize::from(rect.width) * usize::from(rect.height));
            for y in rect.y..rect.bottom() {
                saved.extend_from_slice(
                    &cells.row_mut(y)[usize::from(rect.x)..usize::from(rect.right())],
                );
            }
            pictures.push(saved);
        }
        let mut pictures = pictures.into_iter();
        let mut cells = surface.cells_mut();
        for op in ops {
            match op {
                Op::Fill(rect, color) => {
                    let blank = Cell::with_glyph(' ', color, color);
                    for y in rect.y..rect.bottom() {
                        cells.row_mut(y)[usize::from(rect.x)..usize::from(rect.right())]
                            .fill(blank);
                    }
                }
                Op::Text { x, y, text, style } => {
                    put_str(&mut cells, x, y, &text, style);
                }
                Op::Picture(rect) => {
                    let saved = pictures.next().unwrap_or_default();
                    let across = usize::from(rect.width);
                    for (line, y) in (rect.y..rect.bottom()).enumerate() {
                        cells.row_mut(y)[usize::from(rect.x)..usize::from(rect.right())]
                            .copy_from_slice(&saved[line * across..(line + 1) * across]);
                    }
                }
            }
        }
        // What happened has been dealt with; what has the keyboard carries over if it is still
        // there.
        state.keys.clear();
        state.pressed = None;
        state.click = None;
        state.wheel = 0;
        if state.focus.is_some_and(|focus| !order.contains(&focus)) {
            state.focus = None;
        }
        state.order = order;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_wraps_at_spaces_and_splits_long_words() {
        assert_eq!(wrap("the quick brown fox", 9), ["the quick", "brown fox"]);
        assert_eq!(wrap("one\n\ntwo", 10), ["one", "", "two"]);
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("a bcdefgh", 4), ["a", "bcde", "fgh"]);
        assert_eq!(wrap("", 5), [""]);
        // Wide characters count two columns each.
        assert_eq!(wrap("日本語の文", 4), ["日本", "語の", "文"]);
        assert_eq!(wrap("日本", 1), ["日", "本"]);
        assert_eq!(wrap("fits exactly", 12), ["fits exactly"]);
    }

    #[test]
    fn text_is_cut_to_fit_with_a_mark() {
        assert_eq!(fitted("hello", 5, '…'), "hello");
        assert_eq!(fitted("hello world", 6, '…'), "hello…");
        assert_eq!(fitted("hello", 1, '…'), "…");
        assert_eq!(fitted("hello", 0, '…'), "");
        assert_eq!(fitted("日本語", 5, '~'), "日本~");
        assert_eq!(width_of("a日b"), 4);
    }
}
