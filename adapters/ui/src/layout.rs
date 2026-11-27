//! Rectangles of cells and ways to cut them up.

/// A rectangle of terminal cells: `x` and `y` from the top left of the screen, starting at 0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
}

/// How much of a rectangle one part takes when it is split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    /// Exactly this many cells.
    Cells(u16),
    /// This many hundredths of the whole.
    Percent(u16),
    /// A share of what the fixed parts leave over. `Fill(2)` gets twice what `Fill(1)` gets.
    Fill(u16),
}

impl Rect {
    pub const fn new(x: u16, y: u16, width: u16, height: u16) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// The column just past the right edge.
    pub const fn right(&self) -> u16 {
        self.x.saturating_add(self.width)
    }

    /// The row just past the bottom edge.
    pub const fn bottom(&self) -> u16 {
        self.y.saturating_add(self.height)
    }

    pub const fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0
    }

    pub const fn contains(&self, column: u16, row: u16) -> bool {
        column >= self.x && column < self.right() && row >= self.y && row < self.bottom()
    }

    /// The part of this rectangle that is also inside `other`.
    pub fn intersect(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        Self::new(x, y, right.saturating_sub(x), bottom.saturating_sub(y))
    }

    /// Smaller by `by` cells on every side.
    pub fn inset(self, by: u16) -> Self {
        self.inset_by(by, by)
    }

    /// Smaller by `across` cells left and right and `down` cells top and bottom.
    pub fn inset_by(self, across: u16, down: u16) -> Self {
        let width = self.width.saturating_sub(across.saturating_mul(2));
        let height = self.height.saturating_sub(down.saturating_mul(2));
        if width == 0 || height == 0 {
            return Self::new(self.x, self.y, 0, 0);
        }
        Self::new(self.x + across, self.y + down, width, height)
    }

    /// A rectangle of at most `width` by `height` cells in the middle of this one.
    pub fn centered(self, width: u16, height: u16) -> Self {
        let (width, height) = (width.min(self.width), height.min(self.height));
        Self::new(
            self.x + (self.width - width) / 2,
            self.y + (self.height - height) / 2,
            width,
            height,
        )
    }

    /// One row of this rectangle, counted from its top; empty if there is no such row.
    pub fn row(self, index: u16) -> Self {
        if index >= self.height {
            return Self::new(self.x, self.bottom(), self.width, 0);
        }
        Self::new(self.x, self.y + index, self.width, 1)
    }

    /// Cuts `rows` rows off the top and returns them; this rectangle keeps the rest. Handy for
    /// laying things out one under another.
    pub fn take_top(&mut self, rows: u16) -> Self {
        let rows = rows.min(self.height);
        let taken = Self::new(self.x, self.y, self.width, rows);
        self.y += rows;
        self.height -= rows;
        taken
    }

    /// Cuts `rows` rows off the bottom and returns them.
    pub fn take_bottom(&mut self, rows: u16) -> Self {
        let rows = rows.min(self.height);
        self.height -= rows;
        Self::new(self.x, self.y + self.height, self.width, rows)
    }

    /// Cuts `columns` columns off the left and returns them.
    pub fn take_left(&mut self, columns: u16) -> Self {
        let columns = columns.min(self.width);
        let taken = Self::new(self.x, self.y, columns, self.height);
        self.x += columns;
        self.width -= columns;
        taken
    }

    /// Cuts `columns` columns off the right and returns them.
    pub fn take_right(&mut self, columns: u16) -> Self {
        let columns = columns.min(self.width);
        self.width -= columns;
        Self::new(self.x + self.width, self.y, columns, self.height)
    }

    /// Splits into rows, top to bottom.
    ///
    /// ```
    /// use trend_ui::{Rect, Size};
    ///
    /// let [title, body, status] =
    ///     Rect::new(0, 0, 80, 24).rows([Size::Cells(1), Size::Fill(1), Size::Cells(1)]);
    /// assert_eq!((title.height, body.height, status.y), (1, 22, 23));
    /// ```
    pub fn rows<const N: usize>(self, sizes: [Size; N]) -> [Self; N] {
        let lengths = share(self.height, sizes);
        let mut y = self.y;
        lengths.map(|height| {
            let part = Self::new(self.x, y, self.width, height);
            y += height;
            part
        })
    }

    /// Splits into columns, left to right.
    pub fn columns<const N: usize>(self, sizes: [Size; N]) -> [Self; N] {
        let lengths = share(self.width, sizes);
        let mut x = self.x;
        lengths.map(|width| {
            let part = Self::new(x, self.y, width, self.height);
            x += width;
            part
        })
    }
}

/// Divides `total` cells among `sizes`: fixed parts first (cut short if they do not fit), then
/// what is left among the fills by their weights, the last fill taking the remainder.
fn share<const N: usize>(total: u16, sizes: [Size; N]) -> [u16; N] {
    let mut lengths = [0_u16; N];
    let mut left = total;
    for (length, size) in lengths.iter_mut().zip(sizes) {
        let wanted = match size {
            Size::Cells(cells) => cells,
            Size::Percent(percent) => (u32::from(total) * u32::from(percent.min(100)) / 100) as u16,
            Size::Fill(_) => continue,
        };
        *length = wanted.min(left);
        left -= *length;
    }
    let weights: u32 = sizes
        .iter()
        .map(|size| match size {
            Size::Fill(weight) => u32::from(*weight),
            _ => 0,
        })
        .sum();
    if weights == 0 {
        return lengths;
    }
    let to_share = left;
    let last = sizes
        .iter()
        .rposition(|size| matches!(size, Size::Fill(weight) if *weight > 0));
    for (index, (length, size)) in lengths.iter_mut().zip(sizes).enumerate() {
        if let Size::Fill(weight) = size {
            *length = if Some(index) == last {
                left
            } else {
                (u32::from(to_share) * u32::from(weight) / weights) as u16
            };
            left -= *length;
        }
    }
    lengths
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitting_shares_out_every_cell() {
        let area = Rect::new(2, 1, 80, 24);
        let [a, b, c] = area.rows([Size::Cells(3), Size::Fill(1), Size::Cells(1)]);
        assert_eq!((a.y, a.height), (1, 3));
        assert_eq!((b.y, b.height), (4, 20));
        assert_eq!((c.y, c.height), (24, 1));
        assert!(a.width == 80 && a.x == 2);
        let [left, middle, right] = area.columns([Size::Fill(1), Size::Fill(2), Size::Percent(25)]);
        assert_eq!(right.width, 20);
        assert_eq!(left.width + middle.width + right.width, 80);
        assert_eq!((left.width, middle.width), (20, 40));
        assert_eq!(right.right(), area.right());
        // Fixed parts that do not fit are cut short, and nothing runs past the end.
        let [first, second, rest] =
            Rect::new(0, 0, 10, 5).columns([Size::Cells(8), Size::Cells(8), Size::Fill(1)]);
        assert_eq!((first.width, second.width, rest.width), (8, 2, 0));
    }

    #[test]
    fn rectangles_cut_inset_and_test_points() {
        let mut area = Rect::new(0, 0, 20, 10);
        assert_eq!(area.take_top(2), Rect::new(0, 0, 20, 2));
        assert_eq!(area.take_bottom(1), Rect::new(0, 9, 20, 1));
        assert_eq!(area.take_left(5), Rect::new(0, 2, 5, 7));
        assert_eq!(area.take_right(3), Rect::new(17, 2, 3, 7));
        assert_eq!(area, Rect::new(5, 2, 12, 7));
        assert_eq!(area.take_top(99).height, 7);
        assert!(area.is_empty());

        let area = Rect::new(4, 4, 10, 6);
        assert_eq!(area.inset(1), Rect::new(5, 5, 8, 4));
        assert!(area.inset(3).is_empty());
        assert!(area.contains(4, 4) && area.contains(13, 9));
        assert!(!area.contains(14, 9) && !area.contains(3, 4));
        assert_eq!(area.centered(4, 2), Rect::new(7, 6, 4, 2));
        assert_eq!(area.row(1), Rect::new(4, 5, 10, 1));
        assert!(area.row(6).is_empty());
        assert_eq!(area.intersect(Rect::new(0, 0, 8, 8)), Rect::new(4, 4, 4, 4));
        assert!(area.intersect(Rect::new(30, 30, 5, 5)).is_empty());
    }
}
