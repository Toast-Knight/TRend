use std::time::SystemTime;

use crate::filesystem::{DirectoryListing, FileEntry, FileType, IconKind};
use crate::layout::UiScale;
use crate::settings::CardSize;

#[derive(Clone, Copy, Debug)]
pub struct EntryView<'a> {
    pub index: usize,
    pub display_index: usize,
    pub name: &'a str,
    pub kind: FileType,
    pub icon: IconKind,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub hidden: bool,
    pub selected: bool,
    pub hovered: bool,
}

impl<'a> EntryView<'a> {
    fn new(
        entry: &'a FileEntry,
        index: usize,
        display_index: usize,
        selected: Option<usize>,
        hovered: Option<usize>,
    ) -> Self {
        Self {
            index,
            display_index,
            name: &entry.name,
            kind: entry.kind,
            icon: entry.icon_kind,
            size: entry.size,
            modified: entry.modified,
            hidden: entry.hidden,
            selected: selected == Some(index),
            hovered: hovered == Some(index),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GridMetrics {
    pub columns: usize,
    pub card_width: u16,
    pub card_height: u16,
}

impl GridMetrics {
    pub fn for_width(width: u16) -> Self {
        Self::for_width_and_size(width, CardSize::Comfortable)
    }

    pub fn for_width_and_size(width: u16, size: CardSize) -> Self {
        Self::for_layout(width, size, UiScale::ONE)
    }

    /// Smallest card the grid draws while the content pane is at least this wide. Below it a preview
    /// has too few cells to show its detail, so the grid drops a column instead of shrinking cards.
    pub const MIN_CARD: (u16, u16) = (16, 7);

    /// Card size for a content pane `width` cells wide at `scale`.
    ///
    /// Cards keep at least their size (in cells, times the scale) whatever the pane width is; a
    /// narrower pane shows fewer columns rather than smaller cards, and leftover width is shared out
    /// between the columns. Only a pane narrower than one card squeezes the
    /// card to fit, and then never below [`Self::MIN_CARD`] rows.
    pub fn for_layout(width: u16, size: CardSize, scale: UiScale) -> Self {
        let (base_width, base_height) = Self::base_card(size, scale);
        let width = width.max(1);
        let mut card_width = base_width;
        let mut card_height = base_height;
        if card_width > width {
            let squeezed = u32::from(card_height) * u32::from(width) / u32::from(card_width);
            card_height = (squeezed as u16).max(Self::MIN_CARD.1);
            card_width = width;
        }
        let columns = (width / card_width).max(1);
        // Share the leftover width between the columns, so cards fill the pane instead of leaving
        // an empty strip at its right edge.
        let card_width = card_width.max(width / columns);
        Self {
            columns: usize::from(columns),
            card_width,
            card_height,
        }
    }

    /// Card size for a content pane of `width` x `height` cells, honouring the "Cards per row" and
    /// "Rows on screen" settings (0 = Auto).
    ///
    /// A fixed count of cards per row divides the pane width between them; a fixed count of rows
    /// divides the pane height. The other dimension follows the card size's proportions. Requests
    /// are capped so a card is never smaller than [`Self::MIN_CARD`].
    pub fn for_pane(
        width: u16,
        height: u16,
        size: CardSize,
        scale: UiScale,
        cards_per_row: u8,
        rows_on_screen: u8,
    ) -> Self {
        if cards_per_row == 0 && rows_on_screen == 0 {
            return Self::for_layout(width, size, scale);
        }
        let width = width.max(1);
        let height = height.max(1);
        let (base_width, base_height) = Self::base_card(size, scale);
        let max_columns = (width / Self::MIN_CARD.0).max(1);
        let max_rows = (height / Self::MIN_CARD.1).max(1);
        let proportional = |value: u16, numerator: u16, denominator: u16| -> u16 {
            (u32::from(value) * u32::from(numerator) / u32::from(denominator.max(1))) as u16
        };
        let (card_width, card_height) = match (cards_per_row, rows_on_screen) {
            (columns, 0) => {
                let card_width = width / u16::from(columns).min(max_columns);
                // Never taller than the pane: one or two cards to a row on a wide pane would
                // otherwise be cut off at its bottom.
                let card_height = proportional(card_width, base_height, base_width)
                    .min(height)
                    .max(Self::MIN_CARD.1);
                (card_width, card_height)
            }
            (0, rows) => {
                let card_height = height / u16::from(rows).min(max_rows);
                let card_width = proportional(card_height, base_width, base_height)
                    .max(Self::MIN_CARD.0)
                    .min(width);
                (card_width, card_height)
            }
            (columns, rows) => (
                width / u16::from(columns).min(max_columns),
                height / u16::from(rows).min(max_rows),
            ),
        };
        let columns = (width / card_width.max(1)).max(1);
        Self {
            columns: usize::from(columns),
            card_width: card_width.max(width / columns),
            card_height: card_height.max(1),
        }
    }

    /// The card size setting's card at `scale`.
    fn base_card(size: CardSize, scale: UiScale) -> (u16, u16) {
        let (width, height) = match size {
            CardSize::Compact => (20, 9),
            CardSize::Comfortable => (24, 11),
            CardSize::Spacious => (30, 14),
        };
        (scale.cells(width), scale.cells(height))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ListColumns {
    pub name: u16,
    pub kind: u16,
    pub size: u16,
    pub modified: u16,
}

impl ListColumns {
    pub fn for_width(width: u16) -> Self {
        let kind = u16::from(width >= 36) * 12;
        let size = u16::from(width >= 54) * 10;
        let modified = u16::from(width >= 72) * 17;
        Self {
            name: width.saturating_sub(kind + size + modified),
            kind,
            size,
            modified,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FileViewModel<'a> {
    listing: &'a DirectoryListing,
    selected: Option<usize>,
    hovered: Option<usize>,
    query: &'a str,
}

impl<'a> FileViewModel<'a> {
    pub const fn new(
        listing: &'a DirectoryListing,
        selected: Option<usize>,
        hovered: Option<usize>,
    ) -> Self {
        Self {
            listing,
            selected,
            hovered,
            query: "",
        }
    }

    pub const fn with_filter(
        listing: &'a DirectoryListing,
        selected: Option<usize>,
        hovered: Option<usize>,
        query: &'a str,
    ) -> Self {
        Self {
            listing,
            selected,
            hovered,
            query,
        }
    }

    pub fn len(self) -> usize {
        self.listing.entries.len()
    }

    pub fn is_empty(self) -> bool {
        self.listing.entries.is_empty()
    }

    pub fn entries(self) -> impl Iterator<Item = EntryView<'a>> {
        let normalized_query = self.query.to_lowercase();
        self.listing
            .entries
            .iter()
            .enumerate()
            .filter(move |(_, entry)| {
                normalized_query.is_empty() || entry.name.to_lowercase().contains(&normalized_query)
            })
            .enumerate()
            .map(move |(display_index, (index, entry))| {
                EntryView::new(entry, index, display_index, self.selected, self.hovered)
            })
    }
}

pub const fn kind_label(kind: FileType) -> &'static str {
    match kind {
        FileType::Folder => "Folder",
        FileType::File => "File",
        FileType::Image => "Image",
        FileType::Video => "Video",
        FileType::Audio => "Audio",
        FileType::Archive => "Archive",
        FileType::Executable => "Application",
        FileType::Code => "Code",
        FileType::Text => "Text",
        FileType::Pdf => "PDF",
        FileType::Model => "3D model",
        FileType::Symlink => "Link",
        FileType::Unknown => "Unknown",
    }
}

pub fn format_size(size: u64, kind: FileType) -> String {
    if kind == FileType::Folder {
        return "-".into();
    }
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{size} B")
    } else if value >= 10.0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_and_list_metrics_degrade_without_zero_sized_fields() {
        for width in [1, 20, 40, 80, 120] {
            let grid = GridMetrics::for_width(width);
            assert!(grid.columns >= 1 && grid.card_width >= 1 && grid.card_height >= 1);
            let list = ListColumns::for_width(width);
            assert_eq!(list.name + list.kind + list.size + list.modified, width);
            assert!(list.name >= 1);
        }
        let large = GridMetrics::for_width(120);
        assert!(large.card_width >= 24);
        assert!(large.card_height >= 11);
    }

    #[test]
    fn cards_keep_their_size_on_narrow_panes_and_grow_with_the_scale() {
        // A narrower pane drops columns; the card itself stays the same size.
        for width in [24, 40, 60, 80, 100, 120] {
            let grid = GridMetrics::for_width(width);
            assert_eq!(grid.columns, usize::from(width / 24));
            assert_eq!(grid.card_width, width / (width / 24), "width {width}");
            assert!(
                grid.card_width >= 24 && grid.card_height == 11,
                "width {width}"
            );
            assert!(usize::from(grid.card_width) * grid.columns <= usize::from(width));
        }
        // Only a pane narrower than one card squeezes it, and never below the minimum height.
        for width in 1..24 {
            let grid = GridMetrics::for_width(width);
            assert_eq!(grid.card_width, width);
            assert!(grid.card_height >= GridMetrics::MIN_CARD.1);
            assert_eq!(grid.columns, 1);
        }
        for size in [CardSize::Compact, CardSize::Comfortable, CardSize::Spacious] {
            let grid = GridMetrics::for_width_and_size(200, size);
            assert!(grid.card_width >= GridMetrics::MIN_CARD.0);
            assert!(grid.card_height >= GridMetrics::MIN_CARD.1);
        }
        // More cells: twice the scale, twice the cells per card, the same columns.
        let one = GridMetrics::for_layout(192, CardSize::Comfortable, UiScale::ONE);
        let two =
            GridMetrics::for_layout(384, CardSize::Comfortable, UiScale::for_terminal(240, 72));
        assert_eq!((one.card_width, one.card_height), (24, 11));
        assert_eq!((two.card_width, two.card_height), (48, 22));
        assert_eq!(one.columns, two.columns);
    }

    #[test]
    fn cards_per_row_and_rows_on_screen_divide_the_pane_with_minimum_sizes() {
        let comfortable = CardSize::Comfortable;
        let auto = GridMetrics::for_pane(120, 33, comfortable, UiScale::ONE, 0, 0);
        assert_eq!(
            auto,
            GridMetrics::for_layout(120, comfortable, UiScale::ONE)
        );

        // Four per row: the width is shared, the height follows the 24x11 proportion.
        let four = GridMetrics::for_pane(120, 33, comfortable, UiScale::ONE, 4, 0);
        assert_eq!(
            (four.columns, four.card_width, four.card_height),
            (4, 30, 13)
        );
        // Two per row: bigger cards.
        let two = GridMetrics::for_pane(120, 33, comfortable, UiScale::ONE, 2, 0);
        assert_eq!((two.columns, two.card_width), (2, 60));
        assert!(two.card_height > four.card_height);
        // Too many per row is capped at the minimum card width.
        let many = GridMetrics::for_pane(120, 33, comfortable, UiScale::ONE, 12, 0);
        assert_eq!(many.columns, 7);
        assert!(many.card_width >= GridMetrics::MIN_CARD.0);
        assert!(many.card_height >= GridMetrics::MIN_CARD.1);

        // Three rows fill the pane height; the width follows and columns are as many as fit.
        let rows = GridMetrics::for_pane(120, 33, comfortable, UiScale::ONE, 0, 3);
        assert_eq!(rows.card_height, 11);
        assert_eq!(rows.columns, 5);
        // Too many rows is capped at the minimum card height.
        let short = GridMetrics::for_pane(120, 20, comfortable, UiScale::ONE, 0, 8);
        assert!(short.card_height >= GridMetrics::MIN_CARD.1);

        // Both: an exact grid.
        let both = GridMetrics::for_pane(120, 33, comfortable, UiScale::ONE, 3, 2);
        assert_eq!(
            (both.columns, both.card_width, both.card_height),
            (3, 40, 16)
        );

        for width in [1, 10, 40, 80, 200] {
            for height in [1, 5, 20, 60] {
                for (columns, rows) in [(1, 0), (12, 0), (0, 1), (0, 8), (5, 5)] {
                    let grid = GridMetrics::for_pane(
                        width,
                        height,
                        comfortable,
                        UiScale::ONE,
                        columns,
                        rows,
                    );
                    assert!(grid.columns >= 1 && grid.card_width >= 1 && grid.card_height >= 1);
                    assert!(usize::from(grid.card_width) * grid.columns <= usize::from(width));
                }
            }
        }
    }

    #[test]
    fn sizes_are_human_readable_and_folders_have_no_byte_total() {
        assert_eq!(format_size(0, FileType::Folder), "-");
        assert_eq!(format_size(512, FileType::File), "512 B");
        assert_eq!(format_size(1536, FileType::File), "1.5 KB");
        assert_eq!(format_size(12 * 1024 * 1024, FileType::File), "12 MB");
    }
}
