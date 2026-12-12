//! Things to choose from: lists, tables, trees and grids.

use std::collections::HashSet;

use trend::text::TextStyle;
use trend::{Cell, CellEncoder};
use trend_term::Key;

use crate::text::{Align, fitted, width_of};
use crate::ui::{Touch, Ui};
use crate::{Rect, Size};

/// What a list remembers: which item is selected and how far it is scrolled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListState {
    /// The selected item, counted from 0.
    pub selected: usize,
    /// The first item shown.
    pub offset: usize,
}

/// What the person did with a list (or a grid) this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListResponse {
    /// Another item was selected.
    pub changed: bool,
    /// An item was chosen: Enter, or a double click.
    pub activated: Option<usize>,
    /// The pointer is over the list.
    pub hovered: bool,
    /// The list has the keyboard.
    pub focused: bool,
}

/// One column of a [`Ui::table`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Column<'a> {
    /// The heading.
    pub title: &'a str,
    /// How wide the column is.
    pub size: Size,
    /// Where its text sits: left, centre or right.
    pub align: Align,
}

impl<'a> Column<'a> {
    /// A column of text, set left.
    pub const fn new(title: &'a str, size: Size) -> Self {
        Self {
            title,
            size,
            align: Align::Left,
        }
    }

    /// Set right, as numbers usually are.
    pub const fn right(mut self) -> Self {
        self.align = Align::Right;
        self
    }

    /// Set in the middle.
    pub const fn centered(mut self) -> Self {
        self.align = Align::Center;
        self
    }
}

/// What a table remembers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableState {
    /// The selected row, counted from 0.
    pub selected: usize,
    /// The first row shown.
    pub offset: usize,
    /// The column whose heading was clicked, and whether that is largest first. The table only
    /// records it and shows the arrow: sorting the rows is the program's job.
    pub sort: Option<(usize, bool)>,
}

/// What the person did with a table this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TableResponse {
    /// Another row was selected.
    pub changed: bool,
    /// A row was chosen: Enter, or a double click.
    pub activated: Option<usize>,
    /// A heading was clicked: [`TableState::sort`] has changed.
    pub sorted: bool,
    /// The pointer is over the table.
    pub hovered: bool,
    /// The table has the keyboard.
    pub focused: bool,
}

/// One line of a [`Ui::tree`]. Give the whole tree as a flat list, each node followed by what
/// is under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeNode<'a> {
    /// The text shown for the node.
    pub label: &'a str,
    /// How deep it is: 0 at the top.
    pub depth: u16,
    /// It can be opened and closed (it has, or may have, nodes under it).
    pub branch: bool,
}

impl<'a> TreeNode<'a> {
    /// A node that cannot be opened.
    pub const fn leaf(label: &'a str, depth: u16) -> Self {
        Self {
            label,
            depth,
            branch: false,
        }
    }

    /// A node that can be opened and closed.
    pub const fn branch(label: &'a str, depth: u16) -> Self {
        Self {
            label,
            depth,
            branch: true,
        }
    }
}

/// What a tree remembers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeState {
    /// The selected node, as its place in the list given to [`Ui::tree`].
    pub selected: usize,
    /// The first line shown.
    pub offset: usize,
    /// The branches that are closed, by their places in the list.
    pub closed: HashSet<usize>,
}

/// What the person did with a tree this frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeResponse {
    /// Another node was selected.
    pub changed: bool,
    /// A leaf was chosen: Enter, or a double click.
    pub activated: Option<usize>,
    /// A branch was opened or closed.
    pub toggled: Option<usize>,
    /// The pointer is over the tree.
    pub hovered: bool,
    /// The tree has the keyboard.
    pub focused: bool,
}

/// What a grid remembers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridState {
    /// The selected cell, counted from 0.
    pub selected: usize,
    /// The first row of cells shown.
    pub offset: usize,
}

/// What choosing among rows came to.
struct Picked {
    changed: bool,
    activated: Option<usize>,
    /// The width left for the rows once any scroll bar has its column.
    across: u16,
    /// The row under the pointer.
    under: Option<usize>,
}

impl<E: CellEncoder> Ui<'_, E> {
    /// Selection and scrolling for `count` rows shown one per line in `body`: the wheel, the
    /// scroll bar, a press on a row, a double click, and the keys.
    fn pick(
        &mut self,
        touch: &Touch,
        body: Rect,
        count: usize,
        selected: &mut usize,
        offset: &mut usize,
    ) -> Picked {
        let shown = usize::from(body.height);
        let before = (*selected).min(count.saturating_sub(1));
        *selected = before;
        let furthest = count.saturating_sub(shown);
        let turned = self.scrolled(body);
        if turned != 0 {
            let moved = *offset as i64 + i64::from(turned) * 3;
            *offset = moved.clamp(0, furthest as i64) as usize;
        }
        *offset = (*offset).min(furthest);
        let bar = count > shown && body.width > 2;
        let across = body.width - u16::from(bar);
        let rows = Rect::new(body.x, body.y, across, body.height);
        let row_at = |point: Option<(u16, u16)>, offset: usize| -> Option<usize> {
            let (column, row) = point?;
            rows.contains(column, row)
                .then(|| offset + usize::from(row - rows.y))
                .filter(|&index| index < count)
        };
        let mut activated = None;
        if touch.pressed
            && let Some(index) = row_at(self.pressed_at(), *offset)
        {
            *selected = index;
        }
        if touch.double
            && let Some(index) = row_at(self.click_up(), *offset)
        {
            activated = Some(index);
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
                *selected = match press.key {
                    Key::Up => selected.saturating_sub(1),
                    Key::Down => (*selected + 1).min(last),
                    Key::PageUp => selected.saturating_sub(page),
                    Key::PageDown => (*selected + page).min(last),
                    Key::Home => 0,
                    Key::End => last,
                    _ => {
                        activated = Some(*selected);
                        *selected
                    }
                };
                // Keep what was just selected in view.
                if *selected < *offset {
                    *offset = *selected;
                } else if *selected >= *offset + shown {
                    *offset = *selected + 1 - shown;
                }
            }
        }
        // The bar is drawn last, so that it shows where the keys just scrolled to.
        if bar
            && let Some(dragged) = self.scroll_bar(
                Rect::new(body.right() - 1, body.y, 1, body.height),
                *offset,
                shown,
                count,
            )
        {
            *offset = dragged.min(furthest);
        }
        Picked {
            changed: *selected != before,
            activated,
            across,
            under: row_at(self.pointer().filter(|_| touch.hovered), *offset),
        }
    }

    /// Where the click that just finished came up.
    pub(crate) fn click_up(&self) -> Option<(u16, u16)> {
        self.local(self.state.click.map(|(_, up)| up))
    }

    /// Paints a row's background for how it stands and says what colour its text is.
    fn row_colors(
        &mut self,
        row: Rect,
        selected: bool,
        under: bool,
        focused: bool,
    ) -> trend::Color {
        let theme = self.theme;
        if self.disabled {
            return theme.muted;
        }
        if selected {
            let (background, foreground) = if focused {
                (theme.accent, theme.on_accent)
            } else {
                (theme.border, theme.text)
            };
            self.fill(row, background);
            foreground
        } else {
            if under {
                self.fill(row, theme.hover);
            }
            theme.text
        }
    }

    /// A list of lines to choose from, one per row, scrolling when there are more than fit.
    ///
    /// A click selects an item and a double click chooses it. With the keyboard, the arrows,
    /// Page Up, Page Down, Home and End move the selection and Enter chooses. `name` tells
    /// this list from any other.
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
        if rect.is_empty() {
            return response;
        }
        let picked = self.pick(
            &touch,
            rect,
            items.len(),
            &mut state.selected,
            &mut state.offset,
        );
        response.changed = picked.changed;
        response.activated = picked.activated;
        for line in 0..rect.height {
            let index = state.offset + usize::from(line);
            let Some(item) = items.get(index) else {
                break;
            };
            let row = Rect::new(rect.x, rect.y + line, picked.across, 1);
            let color = self.row_colors(
                row,
                index == state.selected,
                picked.under == Some(index),
                touch.focused,
            );
            self.text(row.inset_by(1, 0), item.as_ref(), TextStyle::new(color));
        }
        response
    }

    /// Rows and columns under a line of headings. `cell(row, column)` gives the text of one
    /// cell, and is only asked about rows that are in view, so a table can have any number.
    ///
    /// Selection works as in a list. Clicking a heading records it in [`TableState::sort`]
    /// (and again to reverse it) and sets [`TableResponse::sorted`]; put the rows in that
    /// order yourself.
    pub fn table(
        &mut self,
        rect: Rect,
        name: &str,
        columns: &[Column<'_>],
        rows: usize,
        state: &mut TableState,
        mut cell: impl FnMut(usize, usize) -> String,
    ) -> TableResponse {
        let id = self.id("table", name);
        let touch = self.touch(id, rect);
        let mut response = TableResponse {
            hovered: touch.hovered,
            focused: touch.focused,
            ..TableResponse::default()
        };
        if rect.height < 2 || rect.width == 0 {
            return response;
        }
        let mut body = rect;
        let heading = body.take_top(1);
        let picked = self.pick(&touch, body, rows, &mut state.selected, &mut state.offset);
        response.changed = picked.changed;
        response.activated = picked.activated;
        let sizes: Vec<Size> = columns.iter().map(|column| column.size).collect();
        let spots = Rect::new(rect.x, rect.y, picked.across, 1).columns_of(&sizes);

        // The headings: clicking one asks for the rows to be sorted by it.
        if touch.pressed
            && let Some((column, row)) = self.pressed_at()
            && heading.contains(column, row)
            && let Some(index) = spots.iter().position(|spot| spot.contains(column, row))
        {
            state.sort = match state.sort {
                Some((by, false)) if by == index => Some((index, true)),
                _ => Some((index, false)),
            };
            response.sorted = true;
        }
        let theme = self.theme;
        self.fill(heading, theme.hover);
        for (index, (column, spot)) in columns.iter().zip(&spots).enumerate() {
            let arrow = match state.sort {
                Some((by, false)) if by == index => format!(" {}", theme.glyphs.ascending),
                Some((by, true)) if by == index => format!(" {}", theme.glyphs.descending),
                _ => String::new(),
            };
            // The arrow keeps its place however little room the title has.
            let inner = spot.inset_by(1, 0);
            let title = fitted(
                column.title,
                inner.width.saturating_sub(width_of(&arrow) as u16),
                theme.glyphs.ellipsis,
            );
            self.text_aligned(
                inner,
                &format!("{title}{arrow}"),
                TextStyle::new(theme.muted).with_attributes(Cell::BOLD),
                column.align,
            );
        }
        for line in 0..body.height {
            let index = state.offset + usize::from(line);
            if index >= rows {
                break;
            }
            let row = Rect::new(body.x, body.y + line, picked.across, 1);
            let color = self.row_colors(
                row,
                index == state.selected,
                picked.under == Some(index),
                touch.focused,
            );
            for (at, (column, spot)) in columns.iter().zip(&spots).enumerate() {
                let spot = Rect::new(spot.x, row.y, spot.width, 1).inset_by(1, 0);
                self.text_aligned(spot, &cell(index, at), TextStyle::new(color), column.align);
            }
        }
        response
    }

    /// A tree of lines that open and close. `nodes` is the whole tree as a flat list, each
    /// node followed by what is under it, with its depth.
    ///
    /// Up and Down move, Right opens a branch (or steps into it), Left closes it (or steps
    /// out to its parent), and Enter or a double click opens or closes a branch and chooses a
    /// leaf. Clicking the mark beside a branch opens or closes it.
    pub fn tree(
        &mut self,
        rect: Rect,
        name: &str,
        nodes: &[TreeNode<'_>],
        state: &mut TreeState,
    ) -> TreeResponse {
        let id = self.id("tree", name);
        let touch = self.touch(id, rect);
        let mut response = TreeResponse {
            hovered: touch.hovered,
            focused: touch.focused,
            ..TreeResponse::default()
        };
        if rect.is_empty() || nodes.is_empty() {
            return response;
        }
        // The lines in view: every node that is not under a closed branch.
        let lines = |closed: &HashSet<usize>| -> Vec<usize> {
            let mut out = Vec::new();
            let mut hidden_below: Option<u16> = None;
            for (index, node) in nodes.iter().enumerate() {
                if let Some(depth) = hidden_below {
                    if node.depth > depth {
                        continue;
                    }
                    hidden_below = None;
                }
                out.push(index);
                if node.branch && closed.contains(&index) {
                    hidden_below = Some(node.depth);
                }
            }
            out
        };
        let before = state.selected.min(nodes.len() - 1);
        let mut visible = lines(&state.closed);
        // If what was selected is now hidden, the nearest line above it is.
        let mut row = visible
            .iter()
            .rposition(|&index| index <= before)
            .unwrap_or(0);
        let mut toggle = None;
        if touch.focused {
            while let Some(press) =
                self.take_key(|press| press.plain() && matches!(press.key, Key::Left | Key::Right))
            {
                let index = visible[row];
                let node = nodes[index];
                let open = node.branch && !state.closed.contains(&index);
                match press.key {
                    Key::Right if node.branch && !open => toggle = Some(index),
                    Key::Right if open => {
                        if visible
                            .get(row + 1)
                            .is_some_and(|&next| nodes[next].depth > node.depth)
                        {
                            row += 1;
                        }
                    }
                    Key::Left if open => toggle = Some(index),
                    Key::Left => {
                        if let Some(parent) = visible[..row]
                            .iter()
                            .rposition(|&above| nodes[above].depth < node.depth)
                        {
                            row = parent;
                        }
                    }
                    _ => {}
                }
                if let Some(index) = toggle.take() {
                    if !state.closed.remove(&index) {
                        state.closed.insert(index);
                    }
                    response.toggled = Some(index);
                    visible = lines(&state.closed);
                    row = visible.iter().position(|&at| at == index).unwrap_or(0);
                }
            }
        }
        let picked = self.pick(&touch, rect, visible.len(), &mut row, &mut state.offset);
        let flip = |state: &mut TreeState, index: usize| {
            if !state.closed.remove(&index) {
                state.closed.insert(index);
            }
        };
        // A press on the mark beside a branch opens or closes it.
        if touch.pressed
            && let Some((column, line)) = self.pressed_at()
            && state.offset + usize::from(line.saturating_sub(rect.y)) == row
        {
            let index = visible[row];
            let mark = rect.x + 1 + nodes[index].depth * 2;
            if nodes[index].branch && column >= mark && column < mark + 2 {
                flip(state, index);
                response.toggled = Some(index);
            }
        }
        if let Some(chosen) = picked.activated {
            let index = visible[chosen];
            if nodes[index].branch {
                if response.toggled != Some(index) {
                    flip(state, index);
                    response.toggled = Some(index);
                }
            } else {
                response.activated = Some(index);
            }
        }
        state.selected = visible[row];
        response.changed = state.selected != before;
        if response.toggled.is_some() {
            visible = lines(&state.closed);
            row = visible
                .iter()
                .position(|&index| index == state.selected)
                .unwrap_or(0);
        }
        state.offset = state
            .offset
            .min(visible.len().saturating_sub(usize::from(rect.height)));

        let glyphs = self.theme.glyphs;
        for line in 0..rect.height {
            let at = state.offset + usize::from(line);
            let Some(&index) = visible.get(at) else {
                break;
            };
            let node = nodes[index];
            let spot = Rect::new(rect.x, rect.y + line, picked.across, 1);
            let color = self.row_colors(spot, at == row, picked.under == Some(at), touch.focused);
            let mark = if !node.branch {
                ' '
            } else if state.closed.contains(&index) {
                glyphs.closed
            } else {
                glyphs.opened
            };
            let indent = 1 + node.depth * 2;
            self.text(
                Rect::new(
                    spot.x + indent.min(spot.width),
                    spot.y,
                    spot.width.saturating_sub(indent),
                    1,
                ),
                &format!("{mark} {}", node.label),
                TextStyle::new(color),
            );
        }
        response
    }

    /// A grid of equal cells, each `cell` columns by rows, to choose from: thumbnails, tiles,
    /// swatches. `draw(ui, index, rect, selected)` draws one cell in the rectangle it is
    /// given, with anything: a picture, text, both.
    ///
    /// The arrows move the selection, Enter or a double click chooses, and the wheel scrolls.
    pub fn grid(
        &mut self,
        rect: Rect,
        name: &str,
        count: usize,
        cell: (u16, u16),
        state: &mut GridState,
        mut draw: impl FnMut(&mut Self, usize, Rect, bool),
    ) -> ListResponse {
        let id = self.id("grid", name);
        let touch = self.touch(id, rect);
        let mut response = ListResponse {
            hovered: touch.hovered,
            focused: touch.focused,
            ..ListResponse::default()
        };
        let cell = (cell.0.max(1), cell.1.max(1));
        if rect.width < cell.0 || rect.height == 0 || count == 0 {
            return response;
        }
        let shown = usize::from((rect.height / cell.1).max(1));
        let mut across = usize::from(rect.width / cell.0);
        let bar = count.div_ceil(across) > shown && rect.width > cell.0;
        if bar {
            across = usize::from(((rect.width - 1) / cell.0).max(1));
        }
        let lines = count.div_ceil(across);
        let furthest = lines.saturating_sub(shown);
        let before = state.selected.min(count - 1);
        state.selected = before;
        let turned = self.scrolled(rect);
        if turned != 0 {
            state.offset =
                (state.offset as i64 + i64::from(turned)).clamp(0, furthest as i64) as usize;
        }
        state.offset = state.offset.min(furthest);
        let at = |point: Option<(u16, u16)>, offset: usize| -> Option<usize> {
            let (column, row) = point?;
            let (x, y) = (
                usize::from(column.checked_sub(rect.x)? / cell.0),
                usize::from(row.checked_sub(rect.y)? / cell.1),
            );
            (x < across && y < shown)
                .then(|| (offset + y) * across + x)
                .filter(|&index| index < count)
        };
        if touch.pressed
            && let Some(index) = at(self.pressed_at(), state.offset)
        {
            state.selected = index;
        }
        if touch.double
            && let Some(index) = at(self.click_up(), state.offset)
        {
            response.activated = Some(index);
        }
        if touch.focused {
            while let Some(press) = self.take_key(|press| {
                press.plain()
                    && matches!(
                        press.key,
                        Key::Up
                            | Key::Down
                            | Key::Left
                            | Key::Right
                            | Key::PageUp
                            | Key::PageDown
                            | Key::Home
                            | Key::End
                            | Key::Enter
                    )
            }) {
                let last = count - 1;
                let now = state.selected;
                state.selected = match press.key {
                    Key::Left => now.saturating_sub(1),
                    Key::Right => (now + 1).min(last),
                    Key::Up if now >= across => now - across,
                    Key::Down if now + across <= last => now + across,
                    // A short last row: from above its missing end, go to its last cell.
                    Key::Down if now / across < last / across => last,
                    Key::PageUp => now.saturating_sub(across * shown),
                    Key::PageDown => (now + across * shown).min(last),
                    Key::Home => 0,
                    Key::End => last,
                    Key::Enter => {
                        response.activated = Some(now);
                        now
                    }
                    _ => now,
                };
                let line = state.selected / across;
                if line < state.offset {
                    state.offset = line;
                } else if line >= state.offset + shown {
                    state.offset = line + 1 - shown;
                }
            }
        }
        response.changed = state.selected != before;
        if bar
            && let Some(dragged) = self.scroll_bar(
                Rect::new(rect.right() - 1, rect.y, 1, rect.height),
                state.offset,
                shown,
                lines,
            )
        {
            state.offset = dragged.min(furthest);
        }
        let under = at(self.pointer().filter(|_| touch.hovered), state.offset);
        let theme = self.theme;
        self.clipped(rect, |ui| {
            for line in 0..shown {
                for column in 0..across {
                    let index = (state.offset + line) * across + column;
                    if index >= count {
                        return;
                    }
                    let spot = Rect::new(
                        rect.x + column as u16 * cell.0,
                        rect.y + line as u16 * cell.1,
                        cell.0,
                        cell.1,
                    );
                    let selected = index == state.selected;
                    if selected {
                        ui.fill(
                            spot,
                            if touch.focused {
                                theme.accent
                            } else {
                                theme.border
                            },
                        );
                    } else if under == Some(index) {
                        ui.fill(spot, theme.hover);
                    }
                    draw(ui, index, spot.inset_by(1, 0), selected);
                }
            }
        });
        response
    }
}
