//! One frame: what widgets draw with, how they hear about the mouse and keys, and how it all
//! reaches the surface.

use std::collections::HashMap;

use trend::text::{TextStyle, put_str};
use trend::{Cell, CellEncoder, CellRect, Color, RasterSpec, RenderError, Surface};
use trend_term::{Key, Modifiers, MouseAction};

use crate::text::{Align, clipped, fitted, width_of};
use crate::{KeyPress, Rect, Theme, UiState};

/// One thing to put on the cells when the frame is finished.
pub(crate) enum Op {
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
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Touch {
    pub hovered: bool,
    pub focused: bool,
    /// The button went down on it since the last frame.
    pub pressed: bool,
    /// The button is down and went down on it.
    pub held: bool,
    pub clicked: bool,
    /// That click was a double click.
    pub double: bool,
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

impl Response {
    pub(crate) const fn of(touch: &Touch) -> Self {
        Self {
            clicked: false,
            changed: false,
            hovered: touch.hovered,
            focused: touch.focused,
        }
    }
}

/// Something the mouse did over an area of the program's own, from [`Ui::mouse`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouseInput {
    pub action: MouseAction,
    /// Where, in cells from the area's top left. Fractions say where inside a cell; during a
    /// drag that has left the area these lie outside it.
    pub x: f32,
    pub y: f32,
    pub modifiers: Modifiers,
    /// Whether the pointer was over the area (false only during a drag that has left it).
    pub inside: bool,
}

/// One frame of an interface, from [`UiState::frame`]. Make widgets, then call
/// [`Self::finish`].
pub struct Ui<'a, E: CellEncoder> {
    pub(crate) state: &'a mut UiState,
    pub(crate) surface: &'a mut Surface<E>,
    pub(crate) theme: Theme,
    /// How many terminal cells each cell of the interface takes.
    pub(crate) scale: u32,
    pub(crate) area: Rect,
    /// What to paint, one list per layer, the lowest first.
    layers: Vec<Vec<Op>>,
    pub(crate) layer: usize,
    /// The part of the screen widgets may draw on and be touched in right now.
    pub(crate) clip: Rect,
    /// Added to every rectangle on its way to the screen: how far a scrolled area has moved.
    pub(crate) shift: (i32, i32),
    order: Vec<u64>,
    /// How many widgets of each kind and name this frame has made, to tell twins apart.
    seen: HashMap<u64, u32>,
    covers: Vec<(usize, Rect)>,
    modal: usize,
    pub(crate) disabled: bool,
    focus_next: bool,
    /// A widget Tab just landed on, for the scrolled area it is in to bring into view.
    pub(crate) reveal: Option<Rect>,
    /// The widget that owns the open drop-down or menu was made this frame.
    pub(crate) open_seen: bool,
    /// A backdrop was drawn: the cells left over by a scaled interface are its, too.
    pub(crate) backdrop: bool,
    /// How solid what is being made is: 1 as a rule, less while something fades in or out.
    pub(crate) fade: f32,
}

fn name_hash(kind: &str, name: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in kind.bytes().chain([0xff]).chain(name.bytes()) {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

pub(crate) const fn rgba(color: Color) -> [u8; 4] {
    [color.red, color.green, color.blue, 255]
}

impl<'a, E: CellEncoder> Ui<'a, E> {
    pub(crate) fn begin(
        state: &'a mut UiState,
        surface: &'a mut Surface<E>,
        theme: &Theme,
    ) -> Self {
        let scale = state.scale.max(1);
        let area = Rect::new(
            0,
            0,
            (u32::from(surface.cells().width()) / scale) as u16,
            (u32::from(surface.cells().height()) / scale) as u16,
        );
        let theme = *theme;
        Self {
            state,
            surface,
            theme,
            scale,
            area,
            layers: vec![vec![Op::Fill(area, theme.background)]],
            layer: 0,
            clip: area,
            shift: (0, 0),
            order: Vec::new(),
            seen: HashMap::new(),
            covers: Vec::new(),
            modal: 0,
            disabled: false,
            focus_next: false,
            reveal: None,
            open_seen: false,
            backdrop: false,
            fade: 1.0,
        }
    }
}

impl<E: CellEncoder> Ui<'_, E> {
    /// The whole screen.
    pub const fn area(&self) -> Rect {
        self.area
    }

    pub const fn theme(&self) -> &Theme {
        &self.theme
    }

    /// Runs `body` with another theme: for a part of the screen that is coloured differently,
    /// such as a toolbar.
    pub fn with_theme<R>(&mut self, theme: &Theme, body: impl FnOnce(&mut Self) -> R) -> R {
        let before = std::mem::replace(&mut self.theme, *theme);
        let result = body(self);
        self.theme = before;
        result
    }

    /// How many terminal cells each cell of the interface takes; see [`UiState::set_scale`].
    pub const fn scale(&self) -> u32 {
        self.scale
    }

    /// Asks for another scale from the next frame on.
    pub fn set_scale(&mut self, scale: u32) {
        self.state.ask_for_scale(scale);
    }

    /// How many pixels one cell of the interface has, across and down: what a picture gets
    /// for each cell of its rectangle.
    pub fn cell_pixels(&self) -> (u32, u32) {
        let grid = self.surface.spec().grid();
        (
            u32::from(grid.columns) * self.scale,
            u32::from(grid.rows) * self.scale,
        )
    }

    /// Asks for another theme from the next frame on: [`crate::App`] switches to it, and a
    /// loop of your own finds it in [`UiState::take_theme`].
    pub fn set_theme(&mut self, theme: Theme) {
        self.state.ask_for_theme(theme);
    }

    /// The pixel grid behind the cells: its size, and the shape of its pixels.
    pub const fn spec(&self) -> &RasterSpec {
        self.surface.spec()
    }

    /// Seconds since the interface's state was made: something to animate by.
    pub fn time(&self) -> f32 {
        self.state.now()
    }

    /// Shows a short message at the bottom of the screen for a few seconds.
    pub fn toast(&mut self, message: impl Into<String>) {
        self.state.toast(message);
    }

    // ------------------------------------------------------------------ input

    /// Whether widgets made now may take keys: not while they are switched off, and not while
    /// a dialog is open above them.
    pub(crate) const fn hears_keys(&self) -> bool {
        !self.disabled && self.layer >= self.state.modal
    }

    /// Whether `point` on the screen belongs to widgets made now: inside the clip, and not
    /// under something that was laid over them last frame.
    fn reaches(&self, point: (u16, u16)) -> bool {
        self.hears_keys()
            && self.clip.contains(point.0, point.1)
            && !self
                .state
                .covers
                .iter()
                .any(|(layer, rect)| *layer > self.layer && rect.contains(point.0, point.1))
    }

    /// A point on the screen in the coordinates widgets are being given (which differ inside
    /// a scrolled area), whether or not it is inside anything.
    fn local_free(&self, point: (u16, u16)) -> (i32, i32) {
        (
            i32::from(point.0) - self.shift.0,
            i32::from(point.1) - self.shift.1,
        )
    }

    pub(crate) fn local(&self, point: Option<(u16, u16)>) -> Option<(u16, u16)> {
        let point = point.filter(|&point| self.reaches(point))?;
        let (x, y) = self.local_free(point);
        Some((u16::try_from(x).ok()?, u16::try_from(y).ok()?))
    }

    /// Where the pointer was last seen, in cells, if it is over something widgets made now can
    /// be touched in.
    pub fn pointer(&self) -> Option<(u16, u16)> {
        self.local(self.state.pointer)
    }

    /// Where the pointer is even if it has left the area: for dragging.
    pub(crate) fn pointer_free(&self) -> Option<(i32, i32)> {
        self.state.pointer.map(|point| self.local_free(point))
    }

    /// Where the left button went down since the last frame.
    pub(crate) fn pressed_at(&self) -> Option<(u16, u16)> {
        self.local(self.state.pressed)
    }

    /// Where the left button went down, while it is still down.
    pub(crate) fn held_at(&self) -> Option<(u16, u16)> {
        self.local(self.state.held)
    }

    /// Whether `key` was pressed (without Control or Alt) and no widget used it. Asking uses it
    /// up, so two places asking for the same key do not both act on it.
    pub fn pressed(&mut self, key: Key) -> bool {
        self.take_key(|press| press.key == key && press.plain())
            .is_some()
    }

    /// Whether `key` was pressed with Control held (and no widget used it). Asking uses it up.
    pub fn shortcut(&mut self, key: Key) -> bool {
        let wanted = match key {
            Key::Char(letter) => Key::Char(letter.to_ascii_lowercase()),
            other => other,
        };
        self.take_key(|press| {
            let got = match press.key {
                Key::Char(letter) => Key::Char(letter.to_ascii_lowercase()),
                other => other,
            };
            got == wanted && press.control()
        })
        .is_some()
    }

    /// The key presses no widget has used so far this frame.
    pub fn keys(&self) -> &[KeyPress] {
        if self.hears_keys() {
            &self.state.keys
        } else {
            &[]
        }
    }

    /// Whether the pointer is over `rect`.
    pub fn hovered(&self, rect: Rect) -> bool {
        self.pointer()
            .is_some_and(|(column, row)| rect.contains(column, row))
    }

    /// Whether the left button was pressed and let go inside `rect` since the last frame: for
    /// making something of your own clickable, such as a picture.
    pub fn clicked(&self, rect: Rect) -> bool {
        let Some((down, up)) = self.state.click else {
            return false;
        };
        let inside = |point| {
            self.local(Some(point))
                .is_some_and(|(column, row)| rect.contains(column, row))
        };
        inside(down) && inside(up)
    }

    /// Whether `rect` was double-clicked since the last frame.
    pub fn double_clicked(&self, rect: Rect) -> bool {
        self.state.double && self.clicked(rect)
    }

    /// Whether the right button went down inside `rect` since the last frame.
    pub fn right_clicked(&self, rect: Rect) -> bool {
        self.local(self.state.right_pressed)
            .is_some_and(|(column, row)| rect.contains(column, row))
    }

    /// How far the wheel turned over `rect` since the last frame (down is positive). Asking
    /// uses the turns up.
    pub fn scrolled(&mut self, rect: Rect) -> i32 {
        if self.state.wheel != 0 && self.hovered(rect) {
            return std::mem::take(&mut self.state.wheel);
        }
        0
    }

    /// Whether the left button went down inside `rect` since the last frame: for something
    /// that should act at once, on the press, rather than on the release as
    /// [`Self::clicked`] does.
    pub fn pressed_in(&self, rect: Rect) -> bool {
        self.pressed_at()
            .is_some_and(|(column, row)| rect.contains(column, row))
    }

    /// Whether the middle button went down inside `rect` since the last frame.
    pub fn middle_clicked(&self, rect: Rect) -> bool {
        self.local(self.state.middle_pressed)
            .is_some_and(|(column, row)| rect.contains(column, row))
    }

    /// Everything the mouse did over `rect` since the last frame, in order, for a part of the
    /// screen that handles the mouse itself: a page, a map, a 3D view. Places are measured
    /// from the top left of `rect` in cells, with fractions.
    ///
    /// Once a button goes down in `rect` it hears the mouse until the button comes up,
    /// wherever the pointer goes, so a drag can leave it. What lies over `rect` (a menu, a
    /// dialog) takes its own. `name` tells this area from any other.
    pub fn mouse(&mut self, rect: Rect, name: &str) -> Vec<MouseInput> {
        let id = self.id("mouse", name);
        let mut out = Vec::new();
        if !self.hears_keys() {
            return out;
        }
        for index in 0..self.state.mouse.len() {
            let raw = self.state.mouse[index];
            let inside = self
                .local(Some(raw.cell))
                .is_some_and(|(column, row)| rect.contains(column, row));
            let captured = self.state.captured == Some(id);
            if !(inside || captured) {
                continue;
            }
            match raw.action {
                MouseAction::Down(_) => {
                    self.state.captured = Some(id);
                    self.state.active = Some(id);
                }
                MouseAction::Up(_) if captured => self.state.captured = None,
                MouseAction::ScrollUp | MouseAction::ScrollDown => self.state.wheel = 0,
                _ => {}
            }
            out.push(MouseInput {
                action: raw.action,
                x: raw.fine.0 - self.shift.0 as f32 - f32::from(rect.x),
                y: raw.fine.1 - self.shift.1 as f32 - f32::from(rect.y),
                modifiers: raw.modifiers,
                inside,
            });
        }
        out
    }

    /// Takes the first unused key press that `wanted` says yes to, so nothing else acts on
    /// it: for shortcuts with Alt or Shift, or anything [`Self::pressed`] and
    /// [`Self::shortcut`] do not cover.
    pub fn take_key(&mut self, wanted: impl Fn(&KeyPress) -> bool) -> Option<KeyPress> {
        if !self.hears_keys() {
            return None;
        }
        let index = self.state.keys.iter().position(wanted)?;
        Some(self.state.keys.remove(index))
    }

    /// Enter or Space, for a widget that has the keyboard.
    pub(crate) fn take_press(&mut self) -> bool {
        self.take_key(|press| press.plain() && matches!(press.key, Key::Enter | Key::Char(' ')))
            .is_some()
    }

    /// The identity of a widget: its kind and name, and how many like it came before.
    pub(crate) fn id(&mut self, kind: &str, name: &str) -> u64 {
        let hash = name_hash(kind, name);
        let count = self.seen.entry(hash).or_insert(0);
        let id = hash ^ u64::from(*count).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        *count += 1;
        id
    }

    /// Registers a widget that can take the keyboard, and says how it stands.
    pub(crate) fn touch(&mut self, id: u64, rect: Rect) -> Touch {
        if !self.hears_keys() {
            return Touch::default();
        }
        self.order.push(id);
        if self.focus_next {
            self.focus_next = false;
            self.state.focus = Some(id);
        }
        let inside = |point: Option<(u16, u16)>| {
            point.is_some_and(|(column, row)| rect.contains(column, row))
        };
        let pressed = inside(self.pressed_at());
        if pressed {
            self.state.focus = Some(id);
            self.state.active = Some(id);
        }
        let focused = self.state.focus == Some(id);
        if focused && self.state.tabbed {
            self.reveal = Some(rect);
        }
        let clicked = self.clicked(rect);
        Touch {
            hovered: inside(self.pointer()),
            focused,
            pressed,
            held: self.state.active == Some(id) && self.state.held.is_some(),
            clicked,
            double: clicked && self.state.double,
        }
    }

    /// Takes the keyboard away from whichever widget has it.
    pub fn clear_focus(&mut self) {
        self.state.focus = None;
    }

    /// Whether any widget has the keyboard.
    pub const fn has_focus(&self) -> bool {
        self.state.focus.is_some()
    }

    /// Gives the keyboard to the next widget made.
    pub fn focus_next(&mut self) {
        self.focus_next = true;
    }

    /// Makes the widgets in `body` look switched off and ignore the mouse and keys, when
    /// `disabled` is true.
    pub fn disabled<R>(&mut self, disabled: bool, body: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.disabled;
        self.disabled = before || disabled;
        let result = body(self);
        self.disabled = before;
        result
    }

    /// The colour for ordinary text: muted where widgets are switched off.
    pub(crate) const fn ink(&self) -> Color {
        if self.disabled {
            self.theme.muted
        } else {
            self.theme.text
        }
    }

    // ------------------------------------------------------------------ drawing

    /// Where `rect` falls on the screen: moved by any scrolling, and cut to what may be drawn
    /// on. Empty if none of it shows.
    pub fn visible(&self, rect: Rect) -> Rect {
        let left = (i32::from(rect.x) + self.shift.0).max(i32::from(self.clip.x));
        let top = (i32::from(rect.y) + self.shift.1).max(i32::from(self.clip.y));
        let right = (i32::from(rect.x) + i32::from(rect.width) + self.shift.0)
            .min(i32::from(self.clip.right()));
        let bottom = (i32::from(rect.y) + i32::from(rect.height) + self.shift.1)
            .min(i32::from(self.clip.bottom()));
        if right <= left || bottom <= top {
            return Rect::new(self.clip.x, self.clip.y, 0, 0);
        }
        Rect::new(
            left as u16,
            top as u16,
            (right - left) as u16,
            (bottom - top) as u16,
        )
    }

    /// The colour already painted where `rect` starts: the last fill to cover it (a panel, a
    /// row's highlight), or the theme's background. What a picture should clear itself to, to
    /// sit on whatever it was put on.
    pub fn behind(&self, rect: Rect) -> Color {
        let shown = self.visible(rect);
        if shown.is_empty() {
            self.theme.background
        } else {
            self.under(shown.x, shown.y)
        }
    }

    /// The colour already on the screen at a cell: the last fill to cover it, or the theme's
    /// background.
    pub(crate) fn under(&self, x: u16, y: u16) -> Color {
        for layer in self.layers[..=self.layer].iter().rev() {
            for op in layer.iter().rev() {
                if let Op::Fill(area, color) = op
                    && area.contains(x, y)
                {
                    return *color;
                }
            }
        }
        self.theme.background
    }

    pub(crate) fn push(&mut self, op: Op) {
        let op = if self.fade < 1.0 {
            self.fade_op(op)
        } else {
            op
        };
        self.layers[self.layer].push(op);
    }

    /// Fills `rect` with a colour.
    pub fn fill(&mut self, rect: Rect, color: Color) {
        let rect = self.visible(rect);
        if !rect.is_empty() {
            self.push(Op::Fill(rect, color));
        }
    }

    /// Writes one line of text at the top left of `rect`, cut to its width. The background is
    /// whatever is already there unless the style gives one.
    pub fn text(&mut self, rect: Rect, text: &str, style: TextStyle) {
        if rect.is_empty() || text.is_empty() {
            return;
        }
        let text = fitted(text, rect.width, self.theme.glyphs.ellipsis);
        self.raw_text(rect.x, rect.y, &text, style);
    }

    /// Text placed left, centre or right in the top row of `rect`.
    pub fn text_aligned(&mut self, rect: Rect, text: &str, style: TextStyle, align: Align) {
        if rect.is_empty() || text.is_empty() {
            return;
        }
        let text = fitted(text, rect.width, self.theme.glyphs.ellipsis);
        let spare = rect.width.saturating_sub(width_of(&text) as u16);
        let x = rect.x
            + match align {
                Align::Left => 0,
                Align::Center => spare / 2,
                Align::Right => spare,
            };
        self.raw_text(x, rect.y, &text, style);
    }

    /// Text at a cell, moved and cut like everything else but not shortened to any rectangle.
    pub(crate) fn raw_text(&mut self, x: u16, y: u16, text: &str, style: TextStyle) {
        self.text_at(i32::from(x), i32::from(y), text, style);
    }

    /// Writes one line of text starting at a cell, which may be off the screen to the left or
    /// above: only what falls inside the screen (and any clipping) shows, and nothing is
    /// shortened with an ellipsis. For text that has its own layout, such as a page's.
    pub fn text_at(&mut self, x: i32, y: i32, text: &str, style: TextStyle) {
        let row = y + self.shift.1;
        if row < i32::from(self.clip.y) || row >= i32::from(self.clip.bottom()) {
            return;
        }
        if let Some((x, text)) = clipped(
            text,
            x + self.shift.0,
            i32::from(self.clip.x),
            i32::from(self.clip.right()),
        ) {
            self.push(Op::Text {
                x,
                y: row as u16,
                text,
                style,
            });
        }
    }

    pub(crate) fn glyph(&mut self, x: u16, y: u16, glyph: char, color: Color) {
        let mut buffer = [0; 4];
        self.raw_text(x, y, glyph.encode_utf8(&mut buffer), TextStyle::new(color));
    }

    /// Runs `body` with drawing and the mouse kept inside `rect`.
    pub fn clipped<R>(&mut self, rect: Rect, body: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.clip;
        self.clip = self.visible(rect);
        let result = body(self);
        self.clip = before;
        result
    }

    /// Runs `body` with everything in it moved by `by` cells: how scrolled areas work.
    pub(crate) fn shifted<R>(&mut self, by: (i32, i32), body: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.shift;
        self.shift = (before.0 + by.0, before.1 + by.1);
        let result = body(self);
        self.shift = before;
        result
    }

    /// Runs `body` on a layer above everything made so far, free of any clipping or scrolling.
    /// `cover` is the part of the screen it takes: from the next frame on, what is under that
    /// stops hearing the mouse there. A `modal` layer stops everything under it hearing
    /// anything at all, wherever the pointer is.
    pub fn overlay<R>(&mut self, cover: Rect, modal: bool, body: impl FnOnce(&mut Self) -> R) -> R {
        let before = (self.layer, self.clip, self.shift, self.disabled);
        self.layer += 1;
        if self.layers.len() <= self.layer {
            self.layers.push(Vec::new());
        }
        self.clip = self.area;
        self.shift = (0, 0);
        self.disabled = false;
        self.covers.push((self.layer, cover.intersect(self.area)));
        if modal {
            self.modal = self.modal.max(self.layer);
        }
        let result = body(self);
        (self.layer, self.clip, self.shift, self.disabled) = before;
        result
    }

    /// A scroll bar down `rect`: `shown` of `count` lines are in view, starting at `offset`.
    /// Dragging along it gives back the line to start at.
    pub(crate) fn scroll_bar(
        &mut self,
        rect: Rect,
        offset: usize,
        shown: usize,
        count: usize,
    ) -> Option<usize> {
        let height = usize::from(rect.height);
        if height == 0 || count == 0 {
            return None;
        }
        let thumb = (height * shown / count).clamp(1, height);
        let room = height - thumb;
        let furthest = count.saturating_sub(shown).max(1);
        let mut dragged = None;
        if self
            .held_at()
            .is_some_and(|(column, row)| rect.contains(column, row))
            && let Some((_, y)) = self.pointer_free()
            && room > 0
        {
            let along = (y - i32::from(rect.y) - (thumb / 2) as i32).clamp(0, room as i32) as usize;
            dragged = Some((along * furthest + room / 2) / room);
        }
        let offset = dragged.unwrap_or(offset).min(furthest);
        let top = (room * offset + furthest / 2) / furthest;
        let glyphs = self.theme.glyphs;
        for line in 0..height {
            let (glyph, color) = if line >= top && line < top + thumb {
                (glyphs.thumb, self.theme.muted)
            } else {
                (glyphs.track, self.theme.border)
            };
            self.glyph(rect.x, rect.y + line as u16, glyph, color);
        }
        dragged
    }

    // ------------------------------------------------------------------ the end of a frame

    /// Puts the frame on the surface: encodes the pictures, then writes everything else over
    /// the cells in the order it was made, layer by layer. Present the surface afterwards.
    pub fn finish(mut self) -> Result<(), RenderError> {
        self.toasts();
        let Self {
            state,
            surface,
            layers,
            order,
            covers,
            modal,
            open_seen,
            backdrop,
            scale,
            area,
            theme,
            ..
        } = self;
        if scale > 1 {
            crate::scaled::paint(surface, &layers, area, scale, theme.background, backdrop)?;
            if !open_seen {
                state.open = None;
            }
            state.end_frame(order, covers, modal);
            return Ok(());
        }
        // The encoder turns each picture's pixels into cells. Those are set aside, so that what
        // was made before a picture (the background, a panel) does not wipe them out and what
        // was made after it lands on top.
        let mut pictures = Vec::new();
        for op in layers.iter().flatten() {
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
        for op in layers.into_iter().flatten() {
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
        if !open_seen {
            // Whatever owned the open drop-down or menu is gone.
            state.open = None;
        }
        state.end_frame(order, covers, modal);
        Ok(())
    }

    /// Draws the messages from [`UiState::toast`] over everything, at the bottom.
    fn toasts(&mut self) {
        if self.state.toasts.is_empty() {
            return;
        }
        // Each message with how long it has been up.
        let now = self.state.now();
        let messages: Vec<(String, f32)> = self
            .state
            .toasts
            .iter()
            .map(|(message, since)| (message.clone(), (now - since).max(0.0)))
            .collect();
        let area = self.area;
        let theme = self.theme;
        let motion = theme.motion.toast;
        let stays = crate::state::TOAST.as_secs_f32();
        self.layers.push(Vec::new());
        self.layer = self.layers.len() - 1;
        self.clip = area;
        self.shift = (0, 0);
        for (line, (message, age)) in messages.iter().rev().enumerate() {
            let wide = (width_of(message) as u16 + 4).min(area.width);
            let Some(y) = area
                .bottom()
                .checked_sub(2 + line as u16 * 2)
                .filter(|&y| y > 0)
            else {
                break;
            };
            let spot = Rect::new(area.x + (area.width - wide) / 2, y, wide, 1);
            // It arrives by its motion and leaves by it too, in the last of its time.
            let length = f32::from(motion.millis.max(1)) / 1000.0;
            let leaving = stays - age < length;
            let along = if motion.is_none() {
                1.0
            } else if leaving {
                ((stays - age) / length).clamp(0.0, 1.0)
            } else {
                (age / length).clamp(0.0, 1.0)
            };
            if along < 1.0 {
                self.state.animating = true;
            }
            self.drawn(along, !leaving, motion, spot, |ui| {
                ui.fill(spot, theme.text);
                ui.text_aligned(
                    spot.inset_by(1, 0),
                    message,
                    TextStyle::new(theme.background).with_attributes(Cell::BOLD),
                    Align::Center,
                );
            });
        }
    }
}
