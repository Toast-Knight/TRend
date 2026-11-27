//! Smaller parts that programs keep building for themselves: a bar to seek along, a value to
//! step through, a path to climb, the keys at the foot of the screen, a round mark, and text
//! in any font.

use trend::text::TextStyle;
use trend::{Cell, CellEncoder, Color};
use trend_term::Key;
use trend_text::{Font, TextStyle as PixelStyle, draw_text};

use crate::Rect;
use crate::text::{Align, fitted, width_of};
use crate::ui::{Response, Ui, rgba};

/// One stretch of a [`Ui::seek_bar`]: where it starts and ends, as parts of the bar's length
/// from 0 to 1, and its colour.
pub type Stretch = (f32, f32, Color);

impl<E: CellEncoder> Ui<'_, E> {
    /// A thin bar to seek along, drawn in pixels: for how far a video or a song has played.
    /// `position` is 0 to 1. `stretches` are drawn under it, for what has been loaded or
    /// parts to skip. Press or drag to move; Left, Right, Home and End move it while it has
    /// the keyboard. [`Response::changed`] says it moved, and [`Response::clicked`] that the
    /// button was let go, which is when to act on a drag that would be costly to follow.
    pub fn seek_bar(
        &mut self,
        rect: Rect,
        name: &str,
        position: &mut f32,
        stretches: &[Stretch],
    ) -> Response {
        let id = self.id("seek", name);
        let touch = self.touch(id, rect);
        let before = if position.is_finite() {
            position.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut now = before;
        if touch.held
            && let Some((column, _)) = self.pointer_free()
        {
            let along = (column - i32::from(rect.x)).clamp(0, i32::from(rect.width.max(1)) - 1);
            now = (along as f32 + 0.5) / f32::from(rect.width.max(1));
        }
        if touch.focused {
            while let Some(press) = self.take_key(|press| {
                press.plain() && matches!(press.key, Key::Left | Key::Right | Key::Home | Key::End)
            }) {
                now = match press.key {
                    Key::Left => (now - 0.02).max(0.0),
                    Key::Right => (now + 0.02).min(1.0),
                    Key::Home => 0.0,
                    _ => 1.0,
                };
            }
        }
        *position = now;
        let theme = self.theme;
        let lively = (touch.hovered || touch.held || touch.focused) && !self.disabled;
        let (behind, track) = (rgba(self.behind(rect)), rgba(theme.border));
        let played = rgba(if self.disabled {
            theme.muted
        } else if touch.focused {
            theme.focus
        } else {
            theme.accent
        });
        self.canvas(rect, |mut pixels, whole| {
            pixels.clear(behind);
            let (wide, tall) = (whole.width as i32, whole.height as i32);
            if wide < 1 || tall < 1 {
                return;
            }
            // A third of a row thick, thicker under the pointer, in the middle of the rows.
            let rows = (tall / i32::from(rect.height.max(1))).max(1);
            let thick = if lively {
                (rows / 2).max(1)
            } else {
                (rows / 3).max(1)
            };
            let top = whole.y + (tall - thick) / 2;
            let mut stretch = |from: f32, to: f32, color: [u8; 4]| {
                let start = (from.clamp(0.0, 1.0) * wide as f32).round() as i32;
                let end = (to.clamp(0.0, 1.0) * wide as f32).round() as i32;
                if end > start {
                    pixels.fill_rect(
                        whole.x + start,
                        top,
                        (end - start) as u32,
                        thick as u32,
                        color,
                    );
                }
            };
            stretch(0.0, 1.0, track);
            for (from, to, color) in stretches {
                stretch(*from, *to, rgba(*color));
            }
            stretch(0.0, now, played);
            if lively {
                // A knob as tall as a row and as wide as it looks square.
                let knob = (rows * 2 / 3).max(2);
                let across =
                    (knob * whole.width as i32 / (i32::from(rect.width.max(1)) * rows)).max(2);
                let centre = whole.x + (now * wide as f32).round() as i32;
                pixels.fill_ellipse(
                    centre.clamp(whole.x + across / 2, whole.x + wide - across / 2 - 1),
                    whole.y + tall / 2,
                    (across / 2).max(1) as u32,
                    (knob / 2).max(1) as u32,
                    played,
                );
            }
        });
        Response {
            clicked: touch.clicked,
            changed: (now - before).abs() > f32::EPSILON,
            ..Response::of(&touch)
        }
    }

    /// A value to step through, between two arrows: for a setting with a handful of choices.
    /// A press on an arrow, or Left and Right while it has the keyboard, steps; a press on
    /// the value, or Enter or Space, goes on to the next. It goes round at the ends.
    pub fn cycler(
        &mut self,
        rect: Rect,
        name: &str,
        options: &[&str],
        selected: &mut usize,
    ) -> Response {
        let id = self.id("cycler", name);
        let touch = self.touch(id, rect);
        let count = options.len().max(1);
        let before = (*selected).min(count - 1);
        let mut now = before;
        let (back, forth) = (
            Rect::new(rect.x, rect.y, 3.min(rect.width), 1.min(rect.height)),
            Rect::new(
                rect.right().saturating_sub(3).max(rect.x),
                rect.y,
                3.min(rect.width),
                1.min(rect.height),
            ),
        );
        if touch.pressed
            && let Some((column, row)) = self.pressed_at()
        {
            now = if back.contains(column, row) {
                (now + count - 1) % count
            } else {
                (now + 1) % count
            };
        }
        if touch.focused {
            while let Some(press) = self.take_key(|press| {
                press.plain()
                    && matches!(
                        press.key,
                        Key::Left | Key::Right | Key::Enter | Key::Char(' ')
                    )
            }) {
                now = match press.key {
                    Key::Left => (now + count - 1) % count,
                    _ => (now + 1) % count,
                };
            }
        }
        *selected = now;
        let theme = self.theme;
        let ink = if touch.focused && !self.disabled {
            theme.focus
        } else {
            self.ink()
        };
        self.fill(
            rect,
            if touch.hovered && !self.disabled {
                theme.border
            } else {
                theme.hover
            },
        );
        let arrows = TextStyle::new(if self.disabled {
            theme.muted
        } else {
            theme.accent
        })
        .with_attributes(Cell::BOLD);
        let mut one = [0; 4];
        self.text_aligned(
            back,
            theme.glyphs.previous.encode_utf8(&mut one),
            arrows,
            Align::Center,
        );
        self.text_aligned(
            forth,
            theme.glyphs.next.encode_utf8(&mut one),
            arrows,
            Align::Center,
        );
        self.text_aligned(
            Rect::new(rect.x + 3, rect.y, rect.width.saturating_sub(6), 1),
            options.get(now).copied().unwrap_or(""),
            TextStyle::new(ink),
            Align::Center,
        );
        Response {
            clicked: touch.clicked,
            changed: now != before,
            ..Response::of(&touch)
        }
    }

    /// One row of a menu that something outside the kit moves through: a name at the left,
    /// its value (if it has one) at the right, and the whole row picked out while `chosen`.
    ///
    /// For menus worked by a game controller, or by keys the program handles itself: the
    /// program keeps which row is chosen, and this draws it. It never takes the keyboard.
    /// [`Response::clicked`] says the mouse pressed and let go on it.
    pub fn option_row(&mut self, rect: Rect, label: &str, value: &str, chosen: bool) -> Response {
        let lively = !self.disabled && self.hears_keys();
        let hovered = lively && self.hovered(rect);
        let clicked = lively && self.clicked(rect);
        let theme = self.theme;
        let (ground, ink) = if chosen && !self.disabled {
            (theme.accent, theme.on_accent)
        } else if hovered {
            (theme.hover, theme.text)
        } else {
            (self.behind(rect), self.ink())
        };
        if chosen || hovered {
            self.fill(rect, ground);
        }
        let style = TextStyle::new(ink).with_attributes(if chosen { Cell::BOLD } else { 0 });
        // Two columns of padding each side; the value keeps its room, up to half the row.
        let inner = Rect::new(
            rect.x + 2.min(rect.width),
            rect.y + (rect.height.max(1) - 1) / 2,
            rect.width.saturating_sub(4),
            1.min(rect.height),
        );
        let wide = (width_of(value) as u16).min(inner.width / 2);
        if wide > 0 {
            self.text_aligned(
                Rect::new(inner.right() - wide, inner.y, wide, inner.height),
                value,
                style,
                Align::Right,
            );
        }
        self.text(
            Rect::new(
                inner.x,
                inner.y,
                inner.width.saturating_sub(wide + u16::from(wide > 0)),
                inner.height,
            ),
            label,
            style,
        );
        Response {
            clicked,
            changed: false,
            hovered,
            focused: false,
        }
    }

    /// The parts of a path in a row, each to be pressed: a folder and the folders it is in.
    /// Returns the part pressed. When they do not all fit, the first ones are left out.
    pub fn breadcrumbs(&mut self, rect: Rect, parts: &[&str]) -> Option<usize> {
        if rect.is_empty() || parts.is_empty() {
            return None;
        }
        let theme = self.theme;
        let room = usize::from(rect.width);
        // From the last part backwards, as many as fit, each with its divider.
        let mut first = parts.len() - 1;
        let mut used = width_of(parts[first]).min(room);
        while first > 0 {
            let more = width_of(parts[first - 1]) + 3;
            // Two columns are kept for the mark that says some are left out.
            if used + more + if first > 1 { 2 } else { 0 } > room {
                break;
            }
            used += more;
            first -= 1;
        }
        let mut x = rect.x;
        let mut pressed = None;
        let mut one = [0; 4];
        let divider = theme.glyphs.next.encode_utf8(&mut one).to_owned();
        if first > 0 {
            self.glyph(x, rect.y, theme.glyphs.ellipsis, theme.muted);
            x += 2;
        }
        for (index, part) in parts.iter().enumerate().skip(first) {
            let last = index + 1 == parts.len();
            let wide = (width_of(part) as u16).min(rect.right().saturating_sub(x));
            let spot = Rect::new(x, rect.y, wide, 1);
            let hovered = self.hovered(spot) && !self.disabled;
            let style = if last {
                TextStyle::new(self.ink()).with_attributes(Cell::BOLD)
            } else if hovered {
                TextStyle::new(theme.accent).with_attributes(Cell::UNDERLINE)
            } else {
                TextStyle::new(theme.muted)
            };
            self.text(spot, part, style);
            if self.pressed_in(spot) {
                pressed = Some(index);
            }
            x += wide;
            if !last && x + 3 <= rect.right() {
                self.raw_text(x + 1, rect.y, &divider, TextStyle::new(theme.border));
                x += 3;
            }
        }
        pressed
    }

    /// The keys a screen answers to, in a row: each key with what it does. Returns the one
    /// pressed with the mouse, so the row works as buttons too. Those that do not fit are
    /// left out, from the end.
    pub fn key_hints(&mut self, rect: Rect, hints: &[(&str, &str)]) -> Option<usize> {
        let theme = self.theme;
        let mut x = rect.x;
        let mut pressed = None;
        for (index, (key, does)) in hints.iter().enumerate() {
            let wide = (width_of(key) + 1 + width_of(does)) as u16;
            if x + wide > rect.right() {
                break;
            }
            let spot = Rect::new(x, rect.y, wide, 1.min(rect.height));
            let hovered = self.hovered(spot) && !self.disabled;
            let keys = width_of(key) as u16;
            self.text(
                Rect::new(x, rect.y, keys, 1),
                key,
                TextStyle::new(if hovered { theme.accent } else { self.ink() })
                    .with_attributes(Cell::BOLD),
            );
            self.text(
                Rect::new(x + keys + 1, rect.y, wide - keys - 1, 1),
                does,
                TextStyle::new(theme.muted),
            );
            if self.pressed_in(spot) {
                pressed = Some(index);
            }
            x += wide + 2;
        }
        pressed
    }

    /// A round mark filling `rect`, drawn in pixels: an avatar, a status light. Write a letter
    /// over it with [`Self::text_aligned`] for an avatar with an initial.
    pub fn disc(&mut self, rect: Rect, color: Color) {
        let behind = rgba(self.behind(rect));
        self.canvas(rect, |mut pixels, whole| {
            pixels.clear(behind);
            // An ellipse reaches its radius to each side of its middle pixel.
            let (across, down) = (
                whole.width.saturating_sub(1) / 2,
                whole.height.saturating_sub(1) / 2,
            );
            pixels.fill_ellipse(
                whole.x + across as i32,
                whole.y + down as i32,
                across,
                down,
                rgba(color),
            );
        });
    }

    /// One line of text drawn in pixels in `font`, as large as fits `rect`: a title in a
    /// typeface of the program's own. With the built-in pixel font this is
    /// [`Self::big_text`]. Where the smallest size that can be read does not fit, it is
    /// written as ordinary bold text.
    pub fn text_in_font(
        &mut self,
        rect: Rect,
        text: &str,
        font: &Font,
        color: Color,
        align: Align,
    ) {
        if rect.is_empty() || text.is_empty() {
            return;
        }
        let grid = self.cell_pixels();
        let room = (
            f32::from(rect.width) * grid.0 as f32,
            f32::from(rect.height) * grid.1 as f32,
        );
        let size = font.fit(text, room.0, room.1);
        let fits = font.measure(text, &PixelStyle::new(size, [0; 4]));
        // An outline font below seven pixels is a smudge.
        let too_small = !font.is_pixel() && size < 7.0;
        if fits.width > room.0 || fits.height > room.1 || too_small {
            let line = Rect::new(rect.x, rect.y + (rect.height - 1) / 2, rect.width, 1);
            let style = TextStyle::new(color).with_attributes(Cell::BOLD);
            let text = fitted(text, rect.width, self.theme.glyphs.ellipsis);
            return self.text_aligned(line, &text, style, align);
        }
        let background = rgba(self.behind(rect));
        self.canvas(rect, |mut pixels, whole| {
            pixels.clear(background);
            let style = PixelStyle::new(size, rgba(color));
            let spare = (whole.width as f32 - fits.width).max(0.0);
            let x = match align {
                Align::Left => 0.0,
                Align::Center => (spare / 2.0).floor(),
                Align::Right => spare,
            };
            let y = ((whole.height as f32 - fits.height) / 2.0).max(0.0).floor();
            draw_text(
                &mut pixels,
                whole.x as f32 + x,
                whole.y as f32 + y,
                text,
                font,
                &style,
            );
        });
    }
}
