//! Things longer than the room they have.

use trend::CellEncoder;
use trend_term::Key;

use crate::Rect;
use crate::text::wrap;
use crate::ui::{Response, Ui};

impl<E: CellEncoder> Ui<'_, E> {
    /// Wrapped text that scrolls when it is longer than `rect`: with the wheel, by dragging
    /// its scroll bar, or with the arrows, Page Up, Page Down, Home and End while it has the
    /// keyboard. `scroll` is the first line shown.
    pub fn text_view(
        &mut self,
        rect: Rect,
        name: &str,
        text: &str,
        scroll: &mut usize,
    ) -> Response {
        let id = self.id("view", name);
        let touch = self.touch(id, rect);
        let response = Response::of(&touch);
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
        let mut now = now.clamp(0, furthest as i64) as usize;
        if bar
            && let Some(dragged) = self.scroll_bar(
                Rect::new(rect.right() - 1, rect.y, 1, rect.height),
                now,
                shown,
                lines.len(),
            )
        {
            now = dragged.min(furthest);
        }
        *scroll = now;
        for (index, line) in lines.iter().skip(now).take(shown).enumerate() {
            self.label(rect.row(index as u16), line);
        }
        Response {
            changed: now != before,
            ..response
        }
    }

    /// A window onto something taller than it is. `body` is given the rectangle to lay its
    /// contents out in, `content` rows tall however short `rect` is, and whatever it makes
    /// there is moved and cut to fit: widgets, text, pictures. The wheel and the scroll bar
    /// move it; `scroll` is how many rows are hidden above.
    pub fn scroll_area<R>(
        &mut self,
        rect: Rect,
        content: u16,
        scroll: &mut u16,
        body: impl FnOnce(&mut Self, Rect) -> R,
    ) -> R {
        let furthest = content.saturating_sub(rect.height);
        *scroll = (*scroll).min(furthest);
        let bar = furthest > 0 && rect.width > 2;
        let inner = Rect::new(rect.x, rect.y, rect.width - u16::from(bar), rect.height);
        if bar
            && let Some(dragged) = self.scroll_bar(
                Rect::new(rect.right() - 1, rect.y, 1, rect.height),
                usize::from(*scroll),
                usize::from(rect.height),
                usize::from(content),
            )
        {
            *scroll = (dragged as u16).min(furthest);
        }
        let by = *scroll;
        self.reveal = None;
        let result = self.clipped(inner, |ui| {
            ui.shifted((0, -i32::from(by)), |ui| {
                body(ui, Rect::new(inner.x, inner.y, inner.width, content))
            })
        });
        // What is inside had first call on the wheel; whatever it left moves the area, from
        // the next frame.
        let turned = self.scrolled(rect);
        if turned != 0 {
            *scroll = (i32::from(by) + turned * 3).clamp(0, i32::from(furthest)) as u16;
        }
        // Tab landed on something in here: bring it into view.
        if let Some(want) = self.reveal.take() {
            let (top, bottom) = (
                want.y.saturating_sub(inner.y),
                want.bottom().saturating_sub(inner.y),
            );
            if top < *scroll {
                *scroll = top;
            } else if bottom > *scroll + inner.height {
                *scroll = bottom - inner.height;
            }
            *scroll = (*scroll).min(furthest);
        }
        result
    }
}
