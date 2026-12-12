//! Things that sit on top of the rest: drop-downs, menus, dialogs and tips.

use trend::text::TextStyle;
use trend::{Cell, CellEncoder};
use trend_term::Key;

use crate::Rect;
use crate::text::{Align, width_of, wrap};
use crate::ui::{Response, Tier, Ui};

/// One menu of a [`Ui::menu_bar`]: its title and its lines. A line of `"-"` is a divider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Menu<'a> {
    /// The word shown in the bar.
    pub title: &'a str,
    /// The menu's lines, from the top.
    pub items: &'a [&'a str],
}

/// The most lines a drop-down shows before it scrolls.
const DROP_LINES: usize = 8;

/// A name for the motion of a floating thing of `kind` at `spot`: the same thing in the same
/// place is the same motion, and a menu opened somewhere else starts again.
fn motion_id(kind: &str, spot: Rect) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in kind
        .bytes()
        .chain(spot.x.to_le_bytes())
        .chain(spot.y.to_le_bytes())
    {
        hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

impl<E: CellEncoder> Ui<'_, E> {
    /// Where `rect` is on the screen, whatever scrolling it is inside (not cut to anything).
    fn on_screen(&self, rect: Rect) -> Rect {
        let x = (i32::from(rect.x) + self.shift.0).clamp(0, i32::from(self.area.right())) as u16;
        let y = (i32::from(rect.y) + self.shift.1).clamp(0, i32::from(self.area.bottom())) as u16;
        Rect::new(x, y, rect.width, rect.height)
    }

    /// A place for something `size` big hanging from `anchor` (both on the screen): under it
    /// if there is room, else above it, and never off the edge.
    fn hang(&self, anchor: Rect, size: (u16, u16)) -> Rect {
        let area = self.area;
        let (width, height) = (size.0.min(area.width), size.1.min(area.height));
        let x = anchor.x.min(area.right() - width);
        let y = if anchor.bottom() + height <= area.bottom() {
            anchor.bottom()
        } else if anchor.y >= area.y + height {
            anchor.y - height
        } else {
            area.bottom() - height
        };
        Rect::new(x, y, width, height)
    }

    /// A box that floats over everything, hanging from `anchor`: under it if there is room,
    /// else above. `body` gets the rectangle inside its border. What is under it stops
    /// hearing the mouse there.
    pub fn popup<R>(
        &mut self,
        anchor: Rect,
        size: (u16, u16),
        body: impl FnOnce(&mut Self, Rect) -> R,
    ) -> R {
        let spot = self.hang(self.on_screen(anchor), size);
        let motion = self.theme.motion.popup;
        self.overlay_at(Tier::Float, spot, false, |ui, _| {
            ui.arriving(motion_id("popup", spot), motion, spot, |ui| {
                let inside = ui.frame_in(spot, "", ui.theme.border);
                body(ui, inside)
            })
        })
    }

    /// Draws lines to choose from in a floating box at `spot` (on the screen), `lit` picked
    /// out, starting from line `first`. Says which line the pointer is over, and which was
    /// clicked. A line of `"-"` is a divider and cannot be chosen.
    fn floating_lines(
        &mut self,
        spot: Rect,
        items: &[&str],
        lit: usize,
        first: usize,
    ) -> (Option<usize>, Option<usize>) {
        let motion = self.theme.motion.menu;
        self.overlay_at(Tier::Float, spot, false, |ui, _| {
            ui.arriving(motion_id("menu", spot), motion, spot, |ui| {
                let theme = ui.theme;
                let inside = ui.frame_in(spot, "", theme.border);
                let (mut over, mut chosen) = (None, None);
                for line in 0..inside.height {
                    let index = first + usize::from(line);
                    let Some(item) = items.get(index) else {
                        break;
                    };
                    let row = inside.row(line);
                    if *item == "-" {
                        ui.separator(row);
                        continue;
                    }
                    if ui.hovered(row) {
                        over = Some(index);
                    }
                    if ui.clicked(row) {
                        chosen = Some(index);
                    }
                    let color = if index == lit {
                        ui.fill(row, theme.accent);
                        theme.on_accent
                    } else {
                        theme.text
                    };
                    ui.text(row.inset_by(1, 0), item, TextStyle::new(color));
                }
                (over, chosen)
            })
        })
    }

    /// Moves a lit line up or down past dividers, and says whether Enter or Esc was pressed.
    fn menu_keys(&mut self, items: &[&str], lit: &mut usize) -> (bool, bool) {
        let (mut entered, mut escaped) = (false, false);
        while let Some(press) = self.take_key(|press| {
            press.plain() && matches!(press.key, Key::Up | Key::Down | Key::Enter | Key::Esc)
        }) {
            let step = |from: usize, down: bool| -> usize {
                let count = items.len();
                let mut at = from;
                for _ in 0..count {
                    at = if down {
                        (at + 1) % count
                    } else {
                        (at + count - 1) % count
                    };
                    if items[at] != "-" {
                        return at;
                    }
                }
                from
            };
            match press.key {
                Key::Up if !items.is_empty() => *lit = step(*lit, false),
                Key::Down if !items.is_empty() => *lit = step(*lit, true),
                Key::Enter => entered = true,
                Key::Esc => escaped = true,
                _ => {}
            }
        }
        (entered, escaped)
    }

    /// Whether the button went down this frame somewhere outside all of `spots` (on the
    /// screen): what closes a menu.
    fn pressed_outside(&self, spots: &[Rect]) -> bool {
        self.state
            .pressed
            .is_some_and(|(column, row)| !spots.iter().any(|spot| spot.contains(column, row)))
    }

    /// A drop-down: shows the chosen one of `options`, and opens a list to choose another when
    /// clicked or when Enter or Space is pressed. In the list, Up and Down move, Enter
    /// chooses and Esc closes.
    pub fn select(
        &mut self,
        rect: Rect,
        name: &str,
        options: &[&str],
        selected: &mut usize,
    ) -> Response {
        let id = self.id("select", name);
        let touch = self.touch(id, rect);
        let before = (*selected).min(options.len().saturating_sub(1));
        *selected = before;
        let mut open = self.state.open == Some(id) && !options.is_empty();
        if open && !touch.focused {
            // The keyboard went elsewhere: the list goes with it.
            self.state.open = None;
            open = false;
        }
        if open {
            self.open_seen = true;
            let mut lit = self.state.open_index.min(options.len() - 1);
            let (entered, escaped) = self.menu_keys(options, &mut lit);
            let lines = options.len().min(DROP_LINES);
            let first = lit.saturating_sub(lines - 1).min(options.len() - lines);
            let anchor = self.on_screen(rect);
            let spot = self.hang(anchor, (rect.width.max(8), lines as u16 + 2));
            let (over, chosen) = self.floating_lines(spot, options, lit, first);
            if let Some(over) = over.filter(|_| self.state.moved) {
                lit = over;
            }
            self.state.open_index = lit;
            if let Some(picked) = chosen.or(entered.then_some(lit)) {
                *selected = picked;
                self.state.open = None;
            } else if escaped || touch.clicked || self.pressed_outside(&[spot, anchor]) {
                self.state.open = None;
            }
        } else if !options.is_empty() && (touch.clicked || (touch.focused && self.take_press())) {
            self.state.open = Some(id);
            self.state.open_index = *selected;
            self.open_seen = true;
        }
        let theme = self.theme;
        let color = if self.disabled {
            theme.muted
        } else if touch.focused {
            theme.focus
        } else {
            theme.text
        };
        self.fill(
            rect,
            if touch.hovered && !self.disabled {
                theme.border
            } else {
                theme.hover
            },
        );
        let line = Rect::new(
            rect.x,
            rect.y + rect.height.saturating_sub(1) / 2,
            rect.width,
            1,
        );
        self.text(
            Rect::new(line.x + 1, line.y, line.width.saturating_sub(4), 1),
            options.get(*selected).copied().unwrap_or(""),
            TextStyle::new(color),
        );
        if rect.width > 2 {
            self.glyph(line.right() - 2, line.y, theme.glyphs.opened, color);
        }
        Response {
            clicked: touch.clicked,
            changed: *selected != before,
            ..Response::of(&touch)
        }
    }

    /// A row of menu titles across `rect` that drop their lines when clicked. Returns the menu
    /// and line chosen, when one is. With the keyboard: Enter or Down opens the first menu
    /// once the bar has the keyboard, Left and Right change menus, Up and Down move, Enter
    /// chooses, Esc closes.
    pub fn menu_bar(&mut self, rect: Rect, menus: &[Menu<'_>]) -> Option<(usize, usize)> {
        let id = self.id("menubar", menus.first().map_or("", |menu| menu.title));
        let touch = self.touch(id, rect);
        let theme = self.theme;
        self.fill(rect, theme.panel);
        if menus.is_empty() {
            return None;
        }
        let mut spots = Vec::with_capacity(menus.len());
        let mut x = rect.x;
        for menu in menus {
            let wide = (width_of(menu.title) as u16 + 2).min(rect.right().saturating_sub(x));
            spots.push(Rect::new(x, rect.y, wide, 1.min(rect.height)));
            x = x.saturating_add(wide).min(rect.right());
        }
        let mut open =
            (self.state.open == Some(id)).then(|| self.state.open_index.min(menus.len() - 1));
        let title_at = |point: Option<(u16, u16)>| -> Option<usize> {
            let (column, row) = point?;
            spots.iter().position(|spot| spot.contains(column, row))
        };
        if touch.pressed
            && let Some(index) = title_at(self.pressed_at())
        {
            // A press on a title opens its menu, or closes it if it is the open one.
            open = (open != Some(index)).then_some(index);
            self.state.open_item = 0;
        } else if open.is_some()
            && let Some(index) = title_at(self.pointer())
            && open != Some(index)
        {
            // With a menu open, the others open as the pointer passes their titles.
            open = Some(index);
            self.state.open_item = 0;
        }
        if open.is_none()
            && touch.focused
            && self
                .take_key(|press| {
                    press.plain() && matches!(press.key, Key::Enter | Key::Down | Key::Char(' '))
                })
                .is_some()
        {
            open = Some(0);
            self.state.open_item = 0;
        }
        let mut chosen = None;
        if let Some(mut index) = open {
            while let Some(press) =
                self.take_key(|press| press.plain() && matches!(press.key, Key::Left | Key::Right))
            {
                index = match press.key {
                    Key::Left => (index + menus.len() - 1) % menus.len(),
                    _ => (index + 1) % menus.len(),
                };
                self.state.open_item = 0;
            }
            open = Some(index);
            let items = menus[index].items;
            let mut lit = self.state.open_item.min(items.len().saturating_sub(1));
            let (entered, escaped) = self.menu_keys(items, &mut lit);
            let wide = items.iter().map(|item| width_of(item)).max().unwrap_or(0) as u16 + 4;
            let anchor = self.on_screen(spots[index]);
            let spot = self.hang(anchor, (wide.max(12), items.len() as u16 + 2));
            let (over, clicked) = self.floating_lines(spot, items, lit, 0);
            if let Some(over) = over.filter(|_| self.state.moved) {
                lit = over;
            }
            self.state.open_item = lit;
            let picked =
                clicked.or((entered && !items.is_empty() && items[lit] != "-").then_some(lit));
            if let Some(item) = picked {
                chosen = Some((index, item));
                open = None;
            } else if escaped || self.pressed_outside(&[spot, self.on_screen(rect)]) {
                open = None;
            }
        }
        match open {
            Some(index) => {
                self.state.open = Some(id);
                self.state.open_index = index;
                self.open_seen = true;
            }
            None if self.state.open == Some(id) => self.state.open = None,
            None => {}
        }
        for (index, (menu, spot)) in menus.iter().zip(&spots).enumerate() {
            let (background, foreground) = if open == Some(index) {
                (theme.accent, theme.on_accent)
            } else if touch.focused && open.is_none() && index == 0 {
                (theme.focus, theme.background)
            } else if self.hovered(*spot) {
                (theme.border, theme.text)
            } else {
                (theme.panel, theme.text)
            };
            self.fill(*spot, background);
            self.text(spot.inset_by(1, 0), menu.title, TextStyle::new(foreground));
        }
        chosen
    }

    /// A menu that opens where the right button is pressed inside `rect`. Returns the line
    /// chosen, when one is. A line of `"-"` is a divider.
    pub fn context_menu(&mut self, rect: Rect, name: &str, items: &[&str]) -> Option<usize> {
        let id = self.id("context", name);
        if items.is_empty() || !self.hears_keys() {
            return None;
        }
        if self.right_clicked(rect)
            && let Some(at) = self.state.right_pressed
        {
            self.state.open = Some(id);
            self.state.open_at = at;
            self.state.open_item = items.iter().position(|item| *item != "-").unwrap_or(0);
        }
        if self.state.open != Some(id) {
            return None;
        }
        self.open_seen = true;
        let mut lit = self.state.open_item.min(items.len() - 1);
        let (entered, escaped) = self.menu_keys(items, &mut lit);
        let wide = items.iter().map(|item| width_of(item)).max().unwrap_or(0) as u16 + 4;
        let (x, y) = self.state.open_at;
        let spot = self.hang(
            Rect::new(x, y, 1, 0),
            (wide.max(12), items.len() as u16 + 2),
        );
        let (over, clicked) = self.floating_lines(spot, items, lit, 0);
        if let Some(over) = over.filter(|_| self.state.moved) {
            lit = over;
        }
        self.state.open_item = lit;
        let picked = clicked.or((entered && items[lit] != "-").then_some(lit));
        if picked.is_some() || escaped || self.pressed_outside(&[spot]) {
            self.state.open = None;
        }
        picked
    }

    /// A box in the middle of the screen that everything else waits for: until it is gone,
    /// nothing under it hears the mouse or the keys. `body` gets the rectangle inside its
    /// border, and the first widget made there takes the keyboard. Make it for as long as it
    /// should stay; stop making it to close it.
    pub fn modal<R>(
        &mut self,
        title: &str,
        size: (u16, u16),
        body: impl FnOnce(&mut Self, Rect) -> R,
    ) -> R {
        let spot = self.area.centered(size.0, size.1);
        let motion = self.theme.motion.dialog;
        self.overlay_at(Tier::Dialog, self.area, true, |ui, fresh| {
            if fresh {
                ui.focus_next();
            }
            ui.arriving(motion_id("modal", spot), motion, spot, |ui| {
                let inside = ui.frame_in(spot, title, ui.theme.focus);
                body(ui, inside)
            })
        })
    }

    /// A question in a box with buttons under it. Returns the button pressed, when one is; Esc
    /// answers with the last button, so put "Cancel" there. Make it every frame until it
    /// answers.
    pub fn dialog(&mut self, title: &str, message: &str, buttons: &[&str]) -> Option<usize> {
        let area = self.area;
        let across: u16 = buttons.iter().map(|label| width_of(label) as u16 + 5).sum();
        let longest = message.split('\n').map(width_of).max().unwrap_or(0) as u16;
        let wide = (longest.max(across) + 6)
            .clamp(24.min(area.width), area.width.saturating_sub(4).max(1));
        let lines = wrap(message, wide.saturating_sub(4));
        let tall = (lines.len() as u16 + 5).min(area.height);
        self.modal(title, (wide, tall), |ui, inside| {
            let mut inside = inside.inset_by(1, 0);
            let mut row = inside.take_bottom(1);
            inside.take_bottom(1);
            inside.take_top(1);
            for (index, line) in lines.iter().take(usize::from(inside.height)).enumerate() {
                ui.label(inside.row(index as u16), line);
            }
            // The buttons are placed from the right, then made in order, so that the first
            // is the one with the keyboard and Tab goes left to right.
            let mut spots = Vec::with_capacity(buttons.len());
            for label in buttons.iter().rev() {
                spots.push(row.take_right(width_of(label) as u16 + 4));
                row.take_right(1);
            }
            let mut answer = None;
            for (index, (label, spot)) in buttons.iter().zip(spots.iter().rev()).enumerate() {
                if ui.button(*spot, label).clicked {
                    answer = Some(index);
                }
            }
            if answer.is_none() && !buttons.is_empty() && ui.pressed(Key::Esc) {
                answer = Some(buttons.len() - 1);
            }
            answer
        })
    }

    /// A short note that appears beside the pointer while it is over `rect`.
    pub fn tooltip(&mut self, rect: Rect, text: &str) {
        if !self.hovered(rect) || text.is_empty() {
            return;
        }
        let Some((column, row)) = self.state.pointer else {
            return;
        };
        let spot = self.hang(
            Rect::new(column.saturating_add(1), row, 1, 1),
            (width_of(text) as u16 + 2, 1),
        );
        let theme = self.theme;
        // It covers nothing: what is under it still hears the mouse.
        self.overlay_at(Tier::Float, Rect::new(0, 0, 0, 0), false, |ui, _| {
            // Named for what it is a tip to, so that it does not start again each time the
            // pointer moves a cell.
            ui.arriving(motion_id("tip", rect), theme.motion.tooltip, spot, |ui| {
                ui.fill(spot, theme.text);
                ui.text_aligned(
                    spot,
                    text,
                    TextStyle::new(theme.background).with_attributes(Cell::BOLD),
                    Align::Center,
                );
            });
        });
    }
}
