//! Text, boxes and the simple controls.

use trend::text::TextStyle;
use trend::{Cell, CellEncoder, Color};
use trend_term::Key;

use crate::text::{Align, fitted, width_of, wrap};
use crate::ui::{Response, Ui};
use crate::{Rect, Size};

impl<E: CellEncoder> Ui<'_, E> {
    /// One line of ordinary text.
    pub fn label(&mut self, rect: Rect, text: &str) {
        self.text(rect, text, TextStyle::new(self.ink()));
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

    pub(crate) fn frame_in(&mut self, rect: Rect, title: &str, color: Color) -> Rect {
        if rect.width < 2 || rect.height < 2 {
            return Rect::new(rect.x, rect.y, 0, 0);
        }
        let glyphs = self.theme.glyphs;
        self.fill(rect, self.theme.panel);
        let across: String =
            std::iter::repeat_n(glyphs.horizontal, usize::from(rect.width - 2)).collect();
        let style = TextStyle::new(color);
        let (right, bottom) = (rect.right() - 1, rect.bottom() - 1);
        self.raw_text(
            rect.x,
            rect.y,
            &format!("{}{across}{}", glyphs.top_left, glyphs.top_right),
            style,
        );
        self.raw_text(
            rect.x,
            bottom,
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

    /// The colours of something pressable, by how it stands.
    fn pressable(&self, held: bool, focused: bool, hovered: bool) -> (Color, Color) {
        let theme = self.theme;
        if self.disabled {
            (theme.panel, theme.muted)
        } else if held {
            (theme.accent, theme.on_accent)
        } else if focused {
            (theme.focus, theme.background)
        } else if hovered {
            (theme.border, theme.text)
        } else {
            (theme.hover, theme.text)
        }
    }

    /// A button. Clicking it, or Enter or Space while it has the keyboard, sets
    /// [`Response::clicked`].
    pub fn button(&mut self, rect: Rect, label: &str) -> Response {
        let id = self.id("button", label);
        let touch = self.touch(id, rect);
        let key = touch.focused && self.take_press();
        let (background, foreground) = self.pressable(touch.held, touch.focused, touch.hovered);
        self.fill(rect, background);
        let label = fitted(
            label,
            rect.width.saturating_sub(2),
            self.theme.glyphs.ellipsis,
        );
        let at = Rect::new(
            rect.x,
            rect.y + rect.height.saturating_sub(1) / 2,
            rect.width,
            1,
        );
        self.text_aligned(
            at,
            &label,
            TextStyle::new(foreground).with_attributes(Cell::BOLD),
            Align::Center,
        );
        Response {
            clicked: touch.clicked || key,
            ..Response::of(&touch)
        }
    }

    /// A mark and a label, for checkboxes and radio buttons.
    fn marked(&mut self, rect: Rect, open: char, mark: char, close: char, label: &str, on: bool) {
        let touched = self.hovered(rect);
        let color = if self.disabled {
            self.theme.muted
        } else if touched {
            self.theme.accent
        } else {
            self.theme.text
        };
        let shown = if on { mark } else { ' ' };
        self.text(
            rect,
            &format!("{open}{shown}{close} {label}"),
            TextStyle::new(color),
        );
        if on && rect.width > 1 && !self.disabled {
            self.glyph(rect.x + 1, rect.y, mark, self.theme.accent);
        }
    }

    /// A box to tick, with its label. Clicking it or pressing Enter or Space flips `value`.
    pub fn checkbox(&mut self, rect: Rect, label: &str, value: &mut bool) -> Response {
        let id = self.id("checkbox", label);
        let touch = self.touch(id, rect);
        let flipped = touch.clicked || (touch.focused && self.take_press());
        if flipped {
            *value = !*value;
        }
        self.marked(rect, '[', self.theme.glyphs.checked, ']', label, *value);
        if touch.focused {
            self.glyph(rect.x, rect.y, '[', self.theme.focus);
            self.glyph(rect.x + 2, rect.y, ']', self.theme.focus);
        }
        Response {
            clicked: flipped,
            changed: flipped,
            ..Response::of(&touch)
        }
    }

    /// One of several choices of which exactly one is picked: this one is `option`, and
    /// `value` holds which is picked. Clicking it or pressing Enter or Space picks it.
    pub fn radio(&mut self, rect: Rect, label: &str, value: &mut usize, option: usize) -> Response {
        let id = self.id("radio", label);
        let touch = self.touch(id, rect);
        let picked = (touch.clicked || (touch.focused && self.take_press())) && *value != option;
        if picked {
            *value = option;
        }
        self.marked(
            rect,
            '(',
            self.theme.glyphs.knob,
            ')',
            label,
            *value == option,
        );
        if touch.focused {
            self.glyph(rect.x, rect.y, '(', self.theme.focus);
            self.glyph(rect.x + 2, rect.y, ')', self.theme.focus);
        }
        Response {
            clicked: picked,
            changed: picked,
            ..Response::of(&touch)
        }
    }

    /// A switch that is on or off, with its label. Clicking it or pressing Enter or Space
    /// flips `value`.
    pub fn toggle(&mut self, rect: Rect, label: &str, value: &mut bool) -> Response {
        let id = self.id("toggle", label);
        let touch = self.touch(id, rect);
        let flipped = touch.clicked || (touch.focused && self.take_press());
        if flipped {
            *value = !*value;
        }
        let theme = self.theme;
        let track = Rect::new(rect.x, rect.y, 4.min(rect.width), 1.min(rect.height));
        let (background, knob) = if self.disabled {
            (theme.panel, theme.muted)
        } else if *value {
            (theme.accent, theme.on_accent)
        } else {
            (theme.border, theme.text)
        };
        self.fill(track, background);
        let knob_at = if *value {
            track.right().saturating_sub(2)
        } else {
            track.x + 1
        };
        if track.width == 4 {
            self.glyph(knob_at, rect.y, theme.glyphs.knob, knob);
        }
        let color = if touch.focused {
            theme.focus
        } else {
            self.ink()
        };
        self.text(
            Rect::new(rect.x + 5, rect.y, rect.width.saturating_sub(5), 1),
            label,
            TextStyle::new(color),
        );
        Response {
            clicked: flipped,
            changed: flipped,
            ..Response::of(&touch)
        }
    }

    /// A whole number with a button each side to lower and raise it, kept between `least` and
    /// `most`. Left and Right (or Down and Up) change it while it has the keyboard.
    pub fn stepper(
        &mut self,
        rect: Rect,
        name: &str,
        value: &mut i64,
        least: i64,
        most: i64,
    ) -> Response {
        let id = self.id("stepper", name);
        let touch = self.touch(id, rect);
        let before = (*value).clamp(least, most);
        let mut now = before;
        let lower = Rect::new(rect.x, rect.y, 3.min(rect.width), 1.min(rect.height));
        let raise = Rect::new(
            rect.right().saturating_sub(3).max(rect.x),
            rect.y,
            3.min(rect.width),
            1.min(rect.height),
        );
        if touch.pressed
            && let Some((column, row)) = self.pressed_at()
        {
            if lower.contains(column, row) {
                now -= 1;
            } else if raise.contains(column, row) {
                now += 1;
            }
        }
        if touch.focused {
            while let Some(press) = self.take_key(|press| {
                press.plain()
                    && matches!(
                        press.key,
                        Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End
                    )
            }) {
                now = match press.key {
                    Key::Left | Key::Down => now.saturating_sub(1),
                    Key::Right | Key::Up => now.saturating_add(1),
                    Key::Home => least,
                    _ => most,
                };
            }
        }
        now = now.clamp(least, most);
        *value = now;
        let theme = self.theme;
        self.fill(
            rect,
            if touch.focused {
                theme.hover
            } else {
                theme.panel
            },
        );
        let (background, foreground) = self.pressable(false, touch.focused, false);
        for (spot, sign, usable) in [(lower, "-", now > least), (raise, "+", now < most)] {
            self.fill(spot, background);
            let color = if usable { foreground } else { theme.muted };
            self.text_aligned(spot, sign, TextStyle::new(color), Align::Center);
        }
        let middle = Rect::new(
            lower.right(),
            rect.y,
            raise.x.saturating_sub(lower.right()),
            1.min(rect.height),
        );
        self.text_aligned(
            middle,
            &now.to_string(),
            TextStyle::new(self.ink()),
            Align::Center,
        );
        Response {
            clicked: touch.clicked,
            changed: now != before,
            ..Response::of(&touch)
        }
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
            && let Some((column, _)) = self.pointer_free()
        {
            let along = (column - i32::from(rect.x)).clamp(0, i32::from(rect.width) - 1);
            now = along as f32 / f32::from(rect.width - 1);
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
        let knob = if self.disabled {
            self.theme.muted
        } else if touch.focused {
            self.theme.focus
        } else {
            self.theme.accent
        };
        self.bar(rect, now, Some(knob));
        Response {
            clicked: touch.clicked,
            changed: (now - before).abs() > f32::EPSILON,
            ..Response::of(&touch)
        }
    }

    /// A bar filled from the left by `fraction` (0 to 1), to show how far along something is.
    pub fn progress(&mut self, rect: Rect, fraction: f32) {
        self.bar(rect, fraction.clamp(0.0, 1.0), None);
    }

    fn bar(&mut self, rect: Rect, fraction: f32, knob: Option<Color>) {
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
        let y = rect.y + (rect.height - 1) / 2;
        let done: String = std::iter::repeat_n(glyphs.bar, filled.min(cells)).collect();
        let left: String = std::iter::repeat_n(glyphs.bar_empty, cells).collect();
        let lit = if self.disabled {
            self.theme.muted
        } else {
            self.theme.accent
        };
        self.raw_text(rect.x, y, &left, TextStyle::new(self.theme.border));
        self.raw_text(rect.x, y, &done, TextStyle::new(lit));
        if let Some(color) = knob {
            self.glyph(rect.x + filled.min(cells - 1) as u16, y, glyphs.knob, color);
        }
    }

    /// A small turning mark for "busy", one cell wide, followed by a label.
    pub fn spinner(&mut self, rect: Rect, label: &str) {
        const UNICODE: [char; 8] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧'];
        const ASCII: [char; 4] = ['|', '/', '-', '\\'];
        let frames: &[char] = if self.theme.glyphs.horizontal == '-' || self.scale > 1 {
            &ASCII
        } else {
            &UNICODE
        };
        let frame = frames[(self.time() * 10.0) as usize % frames.len()];
        if !rect.is_empty() {
            self.glyph(rect.x, rect.y, frame, self.theme.accent);
        }
        self.label(
            Rect::new(
                rect.x + 2,
                rect.y,
                rect.width.saturating_sub(2),
                rect.height,
            ),
            label,
        );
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
            && let Some((column, row)) = self.pressed_at()
            && let Some(index) = spots.iter().position(|spot| spot.contains(column, row))
        {
            now = index;
        }
        let theme = self.theme;
        for (index, (label, spot)) in labels.iter().zip(&spots).enumerate() {
            if spot.is_empty() {
                continue;
            }
            let (background, foreground) = if self.disabled {
                (theme.panel, theme.muted)
            } else if index == now {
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
            ..Response::of(&touch)
        }
    }

    /// Two areas side by side with a divider you can drag: `left` is how many columns the
    /// first gets. Left and Right move the divider while it has the keyboard. Returns the two
    /// areas.
    pub fn splitter(&mut self, rect: Rect, name: &str, left: &mut u16) -> [Rect; 2] {
        let id = self.id("splitter", name);
        let most = rect.width.saturating_sub(2).max(1);
        *left = (*left).clamp(1, most);
        let divider = Rect::new(rect.x + *left, rect.y, 1.min(rect.width), rect.height);
        let touch = self.touch(id, divider);
        if touch.held
            && let Some((column, _)) = self.pointer_free()
        {
            *left = (column - i32::from(rect.x)).clamp(1, i32::from(most)) as u16;
        }
        if touch.focused {
            while let Some(press) =
                self.take_key(|press| press.plain() && matches!(press.key, Key::Left | Key::Right))
            {
                *left = match press.key {
                    Key::Left => left.saturating_sub(1).max(1),
                    _ => (*left + 1).min(most),
                };
            }
        }
        let color = if touch.focused || touch.held {
            self.theme.focus
        } else if touch.hovered {
            self.theme.accent
        } else {
            self.theme.border
        };
        let divider = Rect::new(rect.x + *left, rect.y, 1.min(rect.width), rect.height);
        for y in divider.y..divider.bottom() {
            self.glyph(divider.x, y, self.theme.glyphs.vertical, color);
        }
        let [first, _, second] = rect.columns([Size::Cells(*left), Size::Cells(1), Size::Fill(1)]);
        [first, second]
    }
}
