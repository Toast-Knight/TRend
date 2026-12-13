//! Text as terminal cells: labels, HUDs, and status lines drawn over encoded
//! output.
//!
//! Text is written into a [`CellViewMut`] after encoding, so it stays sharp
//! at any encoder resolution and costs one cell per character. A sub-view
//! confines it to a panel; [`CellViewMut::fill`] clears a panel first.
//!
//! ```
//! # use trend::*;
//! # use trend::text::{put_str, TextStyle, TextBackground};
//! let mut cells = CellFrame::default();
//! cells.resize(20, 2).unwrap();
//! let style = TextStyle::new(Color::rgb(255, 255, 0))
//!     .with_background(TextBackground::Keep)
//!     .with_attributes(Cell::BOLD);
//! let written = put_str(&mut cells.view_mut(), 1, 0, "score 42", style);
//! assert_eq!(written, 8);
//! ```

use crate::cell::{Cell, CellViewMut, Color};

/// The background behind each character.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum TextBackground {
    /// Keep the background color the cell already has, so text over an
    /// encoded image keeps the image's color behind it.
    #[default]
    Keep,
    /// The terminal's default background.
    Default,
    /// A specific color.
    Color(Color),
}

/// How [`put_str`] draws characters.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TextStyle {
    /// The colour of the characters.
    pub foreground: Color,
    /// What is drawn behind the characters.
    pub background: TextBackground,
    /// A combination of [`Cell::BOLD`], [`Cell::UNDERLINE`], and the other
    /// attribute bits.
    pub attributes: u8,
}

impl TextStyle {
    /// Text in `foreground`, keeping the background, with no attributes.
    pub const fn new(foreground: Color) -> Self {
        Self {
            foreground,
            background: TextBackground::Keep,
            attributes: 0,
        }
    }

    /// Sets what is drawn behind the characters.
    pub const fn with_background(mut self, background: TextBackground) -> Self {
        self.background = background;
        self
    }

    /// Sets the attribute bits, such as [`Cell::BOLD`].
    pub const fn with_attributes(mut self, attributes: u8) -> Self {
        self.attributes = attributes;
        self
    }
}

/// Writes `text` into `cells` starting at `(column, row)` and returns how
/// many cells were written. Text is clipped at the view's right edge and is
/// never wrapped.
///
/// Most characters take one cell. Characters the terminal draws two columns
/// wide (CJK, most emoji) take two: the character's cell and a
/// [`Cell::wide_tail`] after it; one that would be cut in half by the right
/// edge becomes a space. Characters that take no column of their own
/// (combining marks, joiners, variation selectors) are left out, and control
/// characters (including tabs and newlines) are written as `?`. See
/// [`columns`] for how widths are decided.
pub fn put_str(
    cells: &mut CellViewMut<'_>,
    column: u16,
    row: u16,
    text: &str,
    style: TextStyle,
) -> u16 {
    if row >= cells.height() {
        return 0;
    }
    let line = cells.row_mut(row);
    let start = usize::from(column);
    if start >= line.len() {
        return 0;
    }
    let mut at = start;
    for character in text.chars() {
        if at >= line.len() {
            break;
        }
        let (glyph, wide) = match columns(character) {
            _ if character.is_control() => ('?', false),
            0 => continue,
            2 if at + 1 < line.len() => (character, true),
            2 => (' ', false),
            _ => (character, false),
        };
        let styled = |cell: &Cell, glyph: Option<char>| {
            let background = match style.background {
                TextBackground::Keep => cell.background,
                TextBackground::Default => Color::DEFAULT,
                TextBackground::Color(color) => color,
            };
            let mut next = match glyph {
                Some(glyph) => Cell::with_glyph(glyph, style.foreground, background),
                None => Cell::wide_tail(style.foreground, background),
            };
            next.attributes = style.attributes & 0x7F;
            next
        };
        line[at] = styled(&line[at], Some(glyph));
        at += 1;
        if wide {
            // Both halves share the first cell's background.
            let mut tail = styled(&line[at], None);
            tail.background = line[at - 1].background;
            line[at] = tail;
            at += 1;
        }
    }
    (at - start) as u16
}

/// How many terminal columns `character` takes: 2 for characters terminals
/// draw wide (CJK, Hangul, fullwidth forms, most emoji), 0 for control
/// characters and for those that attach to the character before them
/// (combining marks, joiners, variation selectors), and 1 for the rest.
///
/// Terminals' own tables differ at the edges, mostly over newer emoji. The
/// presenter moves the cursor explicitly after every wide character, so a
/// terminal that disagrees shows a gap or an overlap at that character and
/// nothing after it shifts.
pub fn columns(character: char) -> u8 {
    let code = u32::from(character);
    if character.is_control() {
        return 0;
    }
    // Latin, Greek, Cyrillic; box drawing, blocks and shapes; the sextants.
    if code < 0x300 || (0x2500..=0x25FF).contains(&code) || (0x1FB00..=0x1FBFF).contains(&code) {
        return 1;
    }
    // A short, hand-picked summary of Unicode's opinion on how wide things are. The real tables
    // run to thousands of ranges; these cover what terminals actually meet. If an emoji you love
    // comes out the wrong width, it is on a page of the standard we did not get to.
    const ZERO: [(u32, u32); 17] = [
        (0x0300, 0x036F),   // combining diacritical marks
        (0x0483, 0x0489),   // Cyrillic combining marks
        (0x0591, 0x05C7),   // Hebrew points
        (0x0610, 0x061A),   // Arabic marks
        (0x064B, 0x065F),   // Arabic harakat
        (0x1AB0, 0x1AFF),   // combining marks extended
        (0x1DC0, 0x1DFF),   // combining marks supplement
        (0x200B, 0x200F),   // zero-width space, joiners, marks
        (0x2028, 0x202E),   // separators and embedding controls
        (0x2060, 0x2064),   // word joiner and invisible operators
        (0x20D0, 0x20FF),   // combining marks for symbols
        (0xFE00, 0xFE0F),   // variation selectors
        (0xFE20, 0xFE2F),   // combining half marks
        (0xFEFF, 0xFEFF),   // byte order mark
        (0xFFF9, 0xFFFB),   // interlinear annotation controls
        (0xE0000, 0xE007F), // tags
        (0xE0100, 0xE01EF), // variation selectors supplement
    ];
    const WIDE: [(u32, u32); 25] = [
        (0x1100, 0x115F),   // Hangul Jamo leading consonants
        (0x231A, 0x231B),   // watch, hourglass
        (0x23E9, 0x23F3),   // media emoji
        (0x2614, 0x2615),   // umbrella with rain, hot beverage
        (0x2648, 0x2653),   // zodiac
        (0x26A1, 0x26A1),   // high voltage
        (0x26BD, 0x26BE),   // balls
        (0x2705, 0x2705),   // check mark button
        (0x270A, 0x270B),   // raised fist, raised hand
        (0x2728, 0x2728),   // sparkles
        (0x274C, 0x274C),   // cross mark
        (0x2753, 0x2757),   // question and exclamation marks
        (0x2B1B, 0x2B1C),   // large squares
        (0x2B50, 0x2B55),   // star, circle
        (0x2E80, 0x303E),   // CJK radicals, punctuation
        (0x3041, 0x33FF),   // kana, CJK compatibility
        (0x3400, 0x4DBF),   // CJK extension A
        (0x4E00, 0xA4CF),   // CJK ideographs, Yi
        (0xAC00, 0xD7A3),   // Hangul syllables
        (0xF900, 0xFAFF),   // CJK compatibility ideographs
        (0xFE30, 0xFE6F),   // CJK compatibility forms, small forms
        (0xFF00, 0xFF60),   // fullwidth forms
        (0xFFE0, 0xFFE6),   // fullwidth signs
        (0x1F000, 0x1FAFF), // emoji, pictographs, playing cards
        (0x20000, 0x3FFFD), // CJK extensions B and later
    ];
    let within = |ranges: &[(u32, u32)]| {
        ranges
            .iter()
            .any(|&(first, last)| (first..=last).contains(&code))
    };
    if within(&ZERO) {
        0
    } else if within(&WIDE) {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn common_narrow_text_passes_through() {
        for character in "Hello, wörld! 42 °C ±½ Ωμ →←↑↓ █▀▄░ ─│┌┐ ✓".chars()
        {
            assert!(columns(character) == 1, "{character:?}");
        }
    }

    #[test]
    fn wide_zero_width_and_control_characters_are_rejected() {
        for character in [
            '\t',
            '\n',
            '\u{7}',
            '\u{85}',
            '漢',
            'か',
            '한',
            'Ａ',
            '\u{301}',
            '\u{200D}',
            '\u{FE0F}',
            '🙂',
            '🚀',
            '\u{20000}',
        ] {
            assert!(columns(character) != 1, "{character:?}");
        }
    }

    #[test]
    fn widths_tell_wide_from_attached_from_ordinary() {
        for (character, wide) in [('漢', 2), ('か', 2), ('한', 2), ('Ａ', 2), ('🚀', 2)] {
            assert_eq!(columns(character), wide, "{character:?}");
        }
        for character in ['\u{301}', '\u{200D}', '\u{FE0F}', '\n'] {
            assert_eq!(columns(character), 0, "{character:?}");
        }
        for character in ['a', 'é', 'Ж', '→', '█', '\u{1FB00}', '✓'] {
            assert_eq!(columns(character), 1, "{character:?}");
        }
    }

    #[test]
    fn wide_characters_take_two_cells_and_marks_take_none() {
        use crate::cell::CellFrame;
        let mut cells = CellFrame::default();
        cells.resize(8, 1).unwrap();
        let style = TextStyle::new(Color::rgb(1, 2, 3))
            .with_background(TextBackground::Color(Color::rgb(9, 9, 9)));
        // "a", a wide character, "e" with a combining accent, a tab.
        let written = put_str(&mut cells.view_mut(), 1, 0, "a漢e\u{301}\t", style);
        assert_eq!(written, 5);
        let glyphs: Vec<u32> = cells.cells().iter().map(|cell| cell.glyph).collect();
        assert_eq!(
            glyphs,
            [
                0x20,
                'a' as u32,
                '漢' as u32,
                Cell::WIDE_TAIL,
                'e' as u32,
                '?' as u32,
                0x20,
                0x20
            ]
        );
        assert_eq!(
            cells.cells()[3],
            Cell::wide_tail(Color::rgb(1, 2, 3), Color::rgb(9, 9, 9))
        );
        // A wide character that the right edge would cut in half is a space.
        let written = put_str(&mut cells.view_mut(), 6, 0, "x漢", style);
        assert_eq!(written, 2);
        assert_eq!(cells.cells()[7].glyph, 0x20);
    }
}
