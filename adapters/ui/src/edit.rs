//! Typing: a one-line field and a many-line area, with a selection and a clipboard.

use trend::text::{TextStyle, columns};
use trend::{Cell, CellEncoder};
use trend_term::Key;

use crate::ui::Ui;
use crate::{KeyPress, Rect};

/// What a text field or text area remembers: its text, where the cursor is, and what is
/// selected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextState {
    /// The text itself.
    pub text: String,
    /// How many characters are before the cursor.
    pub cursor: usize,
    /// The other end of the selection, when there is one: the selection runs between this and
    /// the cursor.
    pub anchor: Option<usize>,
    /// A field's first character shown, or an area's first line shown.
    scroll: usize,
    /// An area's first column shown.
    scroll_x: usize,
    /// The column the cursor is trying to keep while it moves up and down.
    want: Option<usize>,
}

impl TextState {
    /// Holding `text`, with the cursor at its end.
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            cursor: text.chars().count(),
            text,
            ..Self::default()
        }
    }

    /// Empties it.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The selection as character positions, first then last, if anything is selected.
    pub fn selection(&self) -> Option<(usize, usize)> {
        let anchor = self.anchor?;
        (anchor != self.cursor).then(|| (anchor.min(self.cursor), anchor.max(self.cursor)))
    }

    /// The selected text.
    pub fn selected_text(&self) -> String {
        match self.selection() {
            Some((from, to)) => self.text.chars().skip(from).take(to - from).collect(),
            None => String::new(),
        }
    }

    /// Selects all the text and puts the cursor at its end.
    pub fn select_all(&mut self) {
        self.anchor = Some(0);
        self.cursor = self.text.chars().count();
    }
}

/// What the person did with a text field or text area this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextResponse {
    /// The text was edited.
    pub changed: bool,
    /// Enter was pressed in a one-line field.
    pub submitted: bool,
    /// The field has the keyboard.
    pub focused: bool,
}

/// What a key did to the text.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    /// The key is not one for editing.
    NotOurs,
    Nothing,
    Moved,
    Changed,
    Submitted,
}

fn wide(letters: &[char]) -> usize {
    letters.iter().map(|&c| usize::from(columns(c))).sum()
}

fn line_start(letters: &[char], at: usize) -> usize {
    letters[..at]
        .iter()
        .rposition(|&c| c == '\n')
        .map_or(0, |index| index + 1)
}

fn line_end(letters: &[char], at: usize) -> usize {
    letters[at..]
        .iter()
        .position(|&c| c == '\n')
        .map_or(letters.len(), |index| at + index)
}

/// Removes what is selected, leaving the cursor where it was.
fn cut_selection(letters: &mut Vec<char>, state: &mut TextState) -> bool {
    let Some((from, to)) = state.selection() else {
        state.anchor = None;
        return false;
    };
    letters.drain(from..to);
    state.cursor = from;
    state.anchor = None;
    true
}

/// Applies one key press. `lines` allows more than one line; `page` is how many lines Page Up
/// and Page Down move. Text copied or cut is put in `copied`.
fn edit(
    letters: &mut Vec<char>,
    state: &mut TextState,
    press: KeyPress,
    lines: bool,
    page: usize,
    clipboard: &str,
    copied: &mut Option<String>,
) -> Edit {
    if press.modifiers.alt {
        return Edit::NotOurs;
    }
    let control = press.modifiers.control;
    if control && let Key::Char(letter) = press.key {
        return match letter.to_ascii_lowercase() {
            'a' => {
                state.anchor = Some(0);
                state.cursor = letters.len();
                Edit::Moved
            }
            // As in a shell: everything before the cursor on this line goes.
            'u' => {
                let from = line_start(letters, state.cursor);
                if from == state.cursor {
                    return Edit::Nothing;
                }
                letters.drain(from..state.cursor);
                state.cursor = from;
                state.anchor = None;
                Edit::Changed
            }
            'c' | 'x' => {
                let Some((from, to)) = state.selection() else {
                    // With nothing selected, Ctrl+C is left for whoever wants it.
                    return if letter.eq_ignore_ascii_case(&'c') {
                        Edit::NotOurs
                    } else {
                        Edit::Nothing
                    };
                };
                *copied = Some(letters[from..to].iter().collect());
                if letter.eq_ignore_ascii_case(&'x') {
                    cut_selection(letters, state);
                    return Edit::Changed;
                }
                Edit::Nothing
            }
            'v' => {
                if clipboard.is_empty() {
                    return Edit::Nothing;
                }
                cut_selection(letters, state);
                for letter in clipboard.chars() {
                    let letter = if letter == '\n' && !lines {
                        ' '
                    } else {
                        letter
                    };
                    if letter == '\r' || (letter.is_control() && letter != '\n') {
                        continue;
                    }
                    letters.insert(state.cursor, letter);
                    state.cursor += 1;
                }
                Edit::Changed
            }
            _ => Edit::NotOurs,
        };
    }
    // Moving, with Shift to select.
    let from = state.cursor;
    let to = match press.key {
        Key::Left if control => {
            let mut at = from;
            while at > 0 && letters[at - 1].is_whitespace() {
                at -= 1;
            }
            while at > 0 && !letters[at - 1].is_whitespace() {
                at -= 1;
            }
            Some(at)
        }
        Key::Right if control => {
            let mut at = from;
            while at < letters.len() && !letters[at].is_whitespace() {
                at += 1;
            }
            while at < letters.len() && letters[at].is_whitespace() {
                at += 1;
            }
            Some(at)
        }
        Key::Left => Some(from.saturating_sub(1)),
        Key::Right => Some((from + 1).min(letters.len())),
        Key::Home if control => Some(0),
        Key::End if control => Some(letters.len()),
        Key::Home => Some(line_start(letters, from)),
        Key::End => Some(line_end(letters, from)),
        Key::Up | Key::Down | Key::PageUp | Key::PageDown if lines => {
            let start = line_start(letters, from);
            let column = state.want.unwrap_or(from - start);
            let steps = if matches!(press.key, Key::PageUp | Key::PageDown) {
                page.max(1)
            } else {
                1
            };
            let mut start = start;
            for _ in 0..steps {
                if matches!(press.key, Key::Up | Key::PageUp) {
                    if start == 0 {
                        break;
                    }
                    start = line_start(letters, start - 1);
                } else {
                    let end = line_end(letters, start);
                    if end == letters.len() {
                        break;
                    }
                    start = end + 1;
                }
            }
            let end = line_end(letters, start);
            let target = (start + column).min(end);
            // Keep aiming for the same column on the way through shorter lines.
            let keep = Some(column);
            if press.modifiers.shift {
                state.anchor.get_or_insert(from);
            } else {
                state.anchor = None;
            }
            state.cursor = target;
            state.want = keep;
            return Edit::Moved;
        }
        _ => None,
    };
    if let Some(to) = to {
        if press.modifiers.shift {
            state.anchor.get_or_insert(from);
        } else {
            state.anchor = None;
        }
        state.cursor = to;
        state.want = None;
        return Edit::Moved;
    }
    if control {
        return Edit::NotOurs;
    }
    state.want = None;
    match press.key {
        Key::Char(letter) if !letter.is_control() => {
            let letter = press.typed().unwrap_or(letter);
            cut_selection(letters, state);
            letters.insert(state.cursor, letter);
            state.cursor += 1;
            Edit::Changed
        }
        Key::Enter if lines => {
            cut_selection(letters, state);
            letters.insert(state.cursor, '\n');
            state.cursor += 1;
            Edit::Changed
        }
        Key::Enter => Edit::Submitted,
        Key::Backspace | Key::Delete => {
            if cut_selection(letters, state) {
                return Edit::Changed;
            }
            let at = if press.key == Key::Backspace {
                state.cursor.checked_sub(1)
            } else {
                (state.cursor < letters.len()).then_some(state.cursor)
            };
            let Some(at) = at else {
                return Edit::Nothing;
            };
            letters.remove(at);
            state.cursor = at;
            Edit::Changed
        }
        _ => Edit::NotOurs,
    }
}

/// What happened over all of this frame's keys.
#[derive(Default)]
struct Typed {
    changed: bool,
    moved: bool,
    submitted: bool,
}

impl<E: CellEncoder> Ui<'_, E> {
    /// Feeds every key the editor understands to it, in the order typed; the rest stay for
    /// whoever asks next.
    fn type_into(
        &mut self,
        letters: &mut Vec<char>,
        state: &mut TextState,
        lines: bool,
        page: usize,
    ) -> Typed {
        let mut typed = Typed::default();
        if !self.hears_keys() {
            return typed;
        }
        let keys = std::mem::take(&mut self.state.keys);
        let mut copied = None;
        for press in keys {
            let clipboard = self.state.clipboard.clone();
            match edit(letters, state, press, lines, page, &clipboard, &mut copied) {
                Edit::NotOurs => self.state.keys.push(press),
                Edit::Nothing => {}
                Edit::Moved => typed.moved = true,
                Edit::Changed => typed.changed = true,
                Edit::Submitted => typed.submitted = true,
            }
            if let Some(text) = copied.take() {
                self.state.copy(text);
            }
        }
        if typed.changed {
            state.text = letters.iter().collect();
        }
        typed
    }

    /// One line of text to type into. Click it or Tab to it first. Enter sets
    /// [`TextResponse::submitted`]. `hint` shows while it is empty.
    ///
    /// Shift with the arrows (or dragging) selects; Ctrl+A selects everything; Ctrl+C, Ctrl+X
    /// and Ctrl+V copy, cut and paste; Ctrl+Left and Ctrl+Right jump by words.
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
        // One column of padding each side; the last column is kept for the cursor at the end.
        let room = usize::from(rect.width.saturating_sub(2)).max(1);
        let index_at = |letters: &[char], scroll: usize, column: i32| -> usize {
            let target = (column - i32::from(rect.x) - 1).max(0) as usize;
            let (mut at, mut used) = (scroll, 0);
            while at < letters.len() && used + usize::from(columns(letters[at])) <= target {
                used += usize::from(columns(letters[at]));
                at += 1;
            }
            at
        };
        // The mouse first, before any typing that came with it: a press puts the cursor at
        // the letter under it, and dragging from there selects.
        if touch.pressed
            && let Some((column, _)) = self.pressed_at()
        {
            state.cursor = index_at(&letters, state.scroll, i32::from(column));
            state.anchor = None;
        } else if touch.held
            && let (Some((down, _)), Some((column, _))) = (self.held_at(), self.pointer_free())
        {
            let from = index_at(&letters, state.scroll, i32::from(down));
            state.cursor = index_at(&letters, state.scroll, column);
            state.anchor = (from != state.cursor).then_some(from);
        }
        if touch.focused {
            let typed = self.type_into(&mut letters, state, false, 1);
            response.changed = typed.changed;
            response.submitted = typed.submitted;
        }
        state.scroll = state.scroll.min(state.cursor);
        while wide(&letters[state.scroll..state.cursor]) >= room {
            state.scroll += 1;
        }
        // Nothing stays hidden at the start while there is room for it at the end.
        while state.scroll > 0 && wide(&letters[state.scroll - 1..]) < room {
            state.scroll -= 1;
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
        // What fits, with whatever of it is selected picked out.
        let selection = state.selection().filter(|_| touch.focused);
        let mut x = line.x;
        let mut buffer = [0; 4];
        for (index, &letter) in letters.iter().enumerate().skip(state.scroll) {
            let width = columns(letter) as u16;
            if x + width > line.right() {
                break;
            }
            let selected = selection.is_some_and(|(from, to)| index >= from && index < to);
            if selected {
                self.fill(Rect::new(x, line.y, width, 1), theme.accent);
            }
            let color = if selected {
                theme.on_accent
            } else {
                self.ink()
            };
            self.raw_text(
                x,
                line.y,
                letter.encode_utf8(&mut buffer),
                TextStyle::new(color),
            );
            x += width;
        }
        if touch.focused && selection.is_none() {
            let before = wide(&letters[state.scroll..state.cursor]) as u16;
            let under = letters.get(state.cursor).copied().unwrap_or(' ');
            self.raw_text(
                line.x + before,
                line.y,
                under.encode_utf8(&mut buffer),
                TextStyle::new(theme.text).with_attributes(Cell::REVERSE),
            );
        }
        response
    }

    // A text editor, inside a user interface kit, inside a terminal. Every key here has an
    // opinion about where the cursor should end up, and this function (with the key handling
    // it shares with the text field) settles those arguments: where Up lands on a shorter
    // line, where the view scrolls when the cursor walks off the edge, and what a paste does to
    // whatever was selected.
    /// Many lines of text to type into, scrolling both ways. Enter starts a new line; the
    /// arrows, Home, End, Page Up and Page Down move; selecting, copying and pasting work as
    /// in [`Self::text_field`]. Lines are not wrapped: a long one scrolls sideways.
    pub fn text_area(&mut self, rect: Rect, name: &str, state: &mut TextState) -> TextResponse {
        let id = self.id("area", name);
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
        let shown = usize::from(rect.height);
        let starts = |letters: &[char]| -> Vec<usize> {
            std::iter::once(0)
                .chain(
                    letters
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| **c == '\n')
                        .map(|(index, _)| index + 1),
                )
                .collect()
        };
        let mut lines = starts(&letters);
        let bar = lines.len() > shown && rect.width > 3;
        let body = Rect::new(rect.x, rect.y, rect.width - u16::from(bar), rect.height);
        let room = usize::from(body.width.saturating_sub(2)).max(1);
        let index_at = |letters: &[char], lines: &[usize], state: &TextState, x: i32, y: i32| {
            let line = (state.scroll as i64 + i64::from(y) - i64::from(body.y))
                .clamp(0, lines.len() as i64 - 1) as usize;
            let (start, end) = (lines[line], line_end(letters, lines[line]));
            let target = (x - i32::from(body.x) - 1).max(0) as usize + state.scroll_x;
            let (mut at, mut used) = (start, 0);
            while at < end && used + usize::from(columns(letters[at])) <= target {
                used += usize::from(columns(letters[at]));
                at += 1;
            }
            at
        };
        let mut moved = false;
        if touch.pressed
            && let Some((column, row)) = self.pressed_at()
            && body.contains(column, row)
        {
            state.cursor = index_at(&letters, &lines, state, i32::from(column), i32::from(row));
            state.anchor = None;
            state.want = None;
        } else if touch.held
            && let (Some(down), Some((x, y))) = (self.held_at(), self.pointer_free())
            && body.contains(down.0, down.1)
        {
            let from = index_at(
                &letters,
                &lines,
                state,
                i32::from(down.0),
                i32::from(down.1),
            );
            state.cursor = index_at(&letters, &lines, state, x, y);
            state.anchor = (from != state.cursor).then_some(from);
            moved = true;
        }
        if touch.focused {
            let typed = self.type_into(&mut letters, state, true, shown);
            response.changed = typed.changed;
            moved |= typed.changed || typed.moved;
            if typed.changed {
                lines = starts(&letters);
            }
        }
        // The wheel and the bar move the view without moving the cursor.
        let furthest = lines.len().saturating_sub(shown);
        let turned = self.scrolled(rect);
        if turned != 0 {
            state.scroll =
                (state.scroll as i64 + i64::from(turned) * 3).clamp(0, furthest as i64) as usize;
        }
        if bar
            && let Some(dragged) = self.scroll_bar(
                Rect::new(rect.right() - 1, rect.y, 1, rect.height),
                state.scroll,
                shown,
                lines.len(),
            )
        {
            state.scroll = dragged;
        }
        state.scroll = state.scroll.min(furthest);
        // After typing or moving, the cursor is brought into view.
        let line = lines
            .iter()
            .rposition(|&start| start <= state.cursor)
            .unwrap_or(0);
        let column = wide(&letters[lines[line]..state.cursor]);
        if moved {
            if line < state.scroll {
                state.scroll = line;
            } else if line >= state.scroll + shown {
                state.scroll = line + 1 - shown;
            }
            if column < state.scroll_x {
                state.scroll_x = column;
            } else if column >= state.scroll_x + room {
                state.scroll_x = column + 1 - room;
            }
        }

        let theme = self.theme;
        self.fill(
            body,
            if touch.focused {
                theme.hover
            } else {
                theme.panel
            },
        );
        let selection = state.selection().filter(|_| touch.focused);
        let text = Rect::new(body.x + 1, body.y, room as u16, body.height);
        let ink = self.ink();
        self.clipped(text, |ui| {
            let mut buffer = [0; 4];
            for (row, &start) in lines.iter().enumerate().skip(state.scroll).take(shown) {
                let y = text.y + (row - state.scroll) as u16;
                let end = line_end(&letters, start);
                let mut across = 0_usize;
                // One past the end, so the line break itself can show as selected.
                for index in start..=end {
                    let letter = letters.get(index).copied().filter(|_| index < end);
                    let width = letter.map_or(1, |c| usize::from(columns(c)));
                    let selected = selection.is_some_and(|(from, to)| index >= from && index < to);
                    let cursor = touch.focused && selection.is_none() && index == state.cursor;
                    if across + width > state.scroll_x && across < state.scroll_x + room {
                        let x = text.x as i32 + across as i32 - state.scroll_x as i32;
                        if x >= i32::from(text.x) {
                            let x = x as u16;
                            if selected {
                                ui.fill(Rect::new(x, y, width as u16, 1), theme.accent);
                            }
                            let mut style =
                                TextStyle::new(if selected { theme.on_accent } else { ink });
                            if cursor {
                                style = TextStyle::new(theme.text).with_attributes(Cell::REVERSE);
                            }
                            let shown = letter.unwrap_or(' ');
                            if letter.is_some() || cursor {
                                ui.raw_text(x, y, shown.encode_utf8(&mut buffer), style);
                            }
                        }
                    }
                    across += width;
                }
            }
        });
        response
    }
}
