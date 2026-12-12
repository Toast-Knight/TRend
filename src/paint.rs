//! Cells back into pixels: a picture of what a terminal would show.
//!
//! [`paint_cells`] fills each cell's background and paints the characters that are shapes:
//! blanks, half blocks, quadrants, sextants, Braille dots, eighth blocks and shades. Those are
//! the characters TRend's encoders write, so a rendered picture paints back exactly, block for
//! block. Every other character is a letter, which needs a font. The core has none, so letters
//! are handed to a function you give; `trend-text` has a version of this call that draws them.
//!
//! Use it to save a frame as an image, to show cells on a canvas, or to test output without a
//! terminal.

use crate::cell::{Cell, CellView, Color};
use crate::framebuffer::PixelViewMut;
use crate::text;

/// The lit parts of a character that is made of blocks: the cell is cut into `columns` by
/// `rows` equal parts, and bit `row * columns + column` of `mask` is set where the part is in
/// the foreground colour.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BlockShape {
    /// Parts across the cell.
    pub columns: u8,
    /// Parts down the cell.
    pub rows: u8,
    /// Which parts are lit, row by row from the top left.
    pub mask: u16,
}

impl BlockShape {
    const fn new(columns: u8, rows: u8, mask: u16) -> Self {
        Self {
            columns,
            rows,
            mask,
        }
    }

    /// Whether the part at `column`, `row` is lit.
    pub const fn lit(&self, column: u8, row: u8) -> bool {
        self.mask >> (row * self.columns + column) & 1 == 1
    }
}

/// The quadrant characters in the order of their masks: bit 0 is the top left quarter, bit 1
/// the top right, bit 2 the bottom left, bit 3 the bottom right.
const QUADRANTS: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];

/// Which Braille dot (bit of the code point) sits at each place of the 2 × 4 cell, row by row.
const BRAILLE_DOTS: [u32; 8] = [0, 3, 1, 4, 2, 5, 6, 7];

/// The shape of a block character, or `None` for anything that is not one: a blank, a full
/// block, the halves, the quadrants, the sextants, a Braille pattern, or a block of so many
/// eighths (`▁` to `▇`, `▏` to `▉`, `▔`, `▕`).
///
/// This is the encoders' character tables read the other way.
pub fn block_shape(glyph: char) -> Option<BlockShape> {
    if let Some(mask) = QUADRANTS.iter().position(|&quadrant| quadrant == glyph) {
        return Some(BlockShape::new(2, 2, mask as u16));
    }
    let code = u32::from(glyph);
    match code {
        // Braille: the blank pattern has no dots, unlike a space, which is the same picture.
        0x2800..=0x28FF => {
            let dots = code - 0x2800;
            let mask = BRAILLE_DOTS
                .iter()
                .enumerate()
                .fold(0, |mask, (place, dot)| mask | (dots >> dot & 1) << place);
            Some(BlockShape::new(2, 4, mask as u16))
        }
        // Sextants: every mask in order, but for the three that are older characters
        // (blank, the two half columns and the full block are in the quadrants above).
        0x1FB00..=0x1FB3B => {
            let mut mask = code - 0x1FB00 + 1;
            if mask >= 0b010101 {
                mask += 1;
            }
            if mask >= 0b101010 {
                mask += 1;
            }
            Some(BlockShape::new(2, 3, mask as u16))
        }
        // Lower one eighth to seven eighths.
        0x2581..=0x2587 => {
            let lit = code - 0x2580;
            Some(BlockShape::new(1, 8, (0xFF_u16 << (8 - lit)) & 0xFF))
        }
        // Left seven eighths down to one eighth.
        0x2589..=0x258F => {
            let lit = 0x2590 - code;
            Some(BlockShape::new(8, 1, (1 << lit) - 1))
        }
        // Upper one eighth, right one eighth.
        0x2594 => Some(BlockShape::new(1, 8, 1)),
        0x2595 => Some(BlockShape::new(8, 1, 1 << 7)),
        _ => None,
    }
}

/// How much of a shade character is foreground, in quarters: 1 for `░`, 2 for `▒`, 3 for `▓`.
pub const fn shade_quarters(glyph: char) -> Option<u8> {
    match glyph {
        '░' => Some(1),
        '▒' => Some(2),
        '▓' => Some(3),
        _ => None,
    }
}

/// How cells are painted: how big a cell is, and the two colours a terminal would use where
/// a cell asks for its defaults.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CellPaint {
    /// Width of one cell in pixels.
    pub cell_width: u32,
    /// Height of one cell in pixels.
    pub cell_height: u32,
    /// What [`Color::DEFAULT`] means for a foreground.
    pub foreground: Color,
    /// What [`Color::DEFAULT`] means for a background.
    pub background: Color,
}

impl CellPaint {
    /// Cells of this size in pixels, light grey on black where a cell asks for the terminal's
    /// own colours.
    pub const fn new(cell_width: u32, cell_height: u32) -> Self {
        Self {
            cell_width,
            cell_height,
            foreground: Color::rgb(229, 229, 229),
            background: Color::rgb(0, 0, 0),
        }
    }

    /// Sets what the terminal's default foreground and background are painted as.
    pub const fn with_colors(mut self, foreground: Color, background: Color) -> Self {
        self.foreground = foreground;
        self.background = background;
        self
    }

    /// The size in pixels of `columns` by `rows` cells.
    pub const fn size(&self, columns: u16, rows: u16) -> (u32, u32) {
        (
            self.cell_width * columns as u32,
            self.cell_height * rows as u32,
        )
    }
}

/// A character [`paint_cells`] does not draw itself: where it goes, how big its box is, and
/// what it looks like. Its background is already painted.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Letter {
    /// The character.
    pub glyph: char,
    /// The left edge of its box, in pixels.
    pub x: i32,
    /// The top edge of its box, in pixels.
    pub y: i32,
    /// The width of its box: one cell, or two for a wide character.
    pub width: u32,
    /// The height of its box: one cell.
    pub height: u32,
    /// The colour to draw it in.
    pub color: [u8; 4],
    /// The cell's attribute bits, such as [`Cell::BOLD`]. Underline, strikethrough, dim and
    /// reverse are already taken care of.
    pub attributes: u8,
}

fn opaque(color: Color) -> [u8; 4] {
    [color.red, color.green, color.blue, 255]
}

fn blend(from: [u8; 4], to: [u8; 4], quarters: u32) -> [u8; 4] {
    let channel = |from: u8, to: u8| {
        ((u32::from(from) * (4 - quarters) + u32::from(to) * quarters + 2) / 4) as u8
    };
    [
        channel(from[0], to[0]),
        channel(from[1], to[1]),
        channel(from[2], to[2]),
        255,
    ]
}

/// Paints `cells` into `target`, with the top left cell at the target's top left. What does
/// not fit is cut off; [`CellPaint::size`] gives the size that fits it all.
///
/// Block characters are painted here, edge to edge. Every other visible character is passed
/// to `letter`, with the target to draw into; a function that does nothing leaves letters out.
///
/// Reverse, dim, underline and strikethrough are honoured. Braille dots are painted as dots,
/// each two thirds of its part of the cell.
pub fn paint_cells(
    cells: CellView<'_>,
    paint: &CellPaint,
    target: &mut PixelViewMut<'_>,
    mut letter: impl FnMut(&mut PixelViewMut<'_>, Letter),
) {
    let (cell_width, cell_height) = (paint.cell_width, paint.cell_height);
    if cell_width == 0 || cell_height == 0 {
        return;
    }
    for row in 0..cells.height() {
        let top = i64::from(row) * i64::from(cell_height);
        if top >= i64::from(target.height()) {
            break;
        }
        for (column, &cell) in cells.row(row).iter().enumerate() {
            let left = column as i64 * i64::from(cell_width);
            if left >= i64::from(target.width()) {
                break;
            }
            if cell.glyph == Cell::WIDE_TAIL {
                // Painted by the wide character before it.
                continue;
            }
            let (left, top) = (left as i32, top as i32);
            let glyph = char::from_u32(cell.glyph).unwrap_or(' ');
            let wide = text::columns(glyph) == 2
                && cells
                    .row(row)
                    .get(column + 1)
                    .is_some_and(|next| next.glyph == Cell::WIDE_TAIL);
            let width = if wide { cell_width * 2 } else { cell_width };

            let pick = |color: Color, default: Color| {
                opaque(if color.kind == 0 { default } else { color })
            };
            let mut foreground = pick(cell.foreground, paint.foreground);
            let mut background = pick(cell.background, paint.background);
            if cell.attributes & Cell::REVERSE != 0 {
                (foreground, background) = (background, foreground);
            }
            if cell.attributes & Cell::DIM != 0 {
                foreground = blend(background, foreground, 2);
            }

            target.fill_rect(left, top, width, cell_height, background);
            if let Some(shape) = block_shape(glyph) {
                paint_shape(
                    target,
                    shape,
                    left,
                    top,
                    cell_width,
                    cell_height,
                    foreground,
                );
            } else if let Some(quarters) = shade_quarters(glyph) {
                let shade = blend(background, foreground, u32::from(quarters));
                target.fill_rect(left, top, cell_width, cell_height, shade);
            } else if !glyph.is_whitespace() && !glyph.is_control() {
                letter(
                    target,
                    Letter {
                        glyph,
                        x: left,
                        y: top,
                        width,
                        height: cell_height,
                        color: foreground,
                        attributes: cell.attributes,
                    },
                );
            }

            let line = (cell_height / 14).max(1);
            if cell.attributes & Cell::UNDERLINE != 0 {
                let y = top + (cell_height - line.min(cell_height)) as i32;
                target.fill_rect(left, y, width, line, foreground);
            }
            if cell.attributes & Cell::STRIKETHROUGH != 0 {
                let y = top + (cell_height / 2) as i32;
                target.fill_rect(left, y, width, line, foreground);
            }
        }
    }
}

fn paint_shape(
    target: &mut PixelViewMut<'_>,
    shape: BlockShape,
    left: i32,
    top: i32,
    cell_width: u32,
    cell_height: u32,
    color: [u8; 4],
) {
    let (columns, rows) = (u32::from(shape.columns), u32::from(shape.rows));
    // Parts share edges exactly, so neighbours meet with no gap and no overlap.
    let edge_x = |part: u32| (part * cell_width / columns) as i32;
    let edge_y = |part: u32| (part * cell_height / rows) as i32;
    let dots = shape.rows == 4;
    for row in 0..shape.rows {
        for column in 0..shape.columns {
            if !shape.lit(column, row) {
                continue;
            }
            let (x0, x1) = (edge_x(u32::from(column)), edge_x(u32::from(column) + 1));
            let (y0, y1) = (edge_y(u32::from(row)), edge_y(u32::from(row) + 1));
            let (width, height) = ((x1 - x0) as u32, (y1 - y0) as u32);
            if dots {
                // A dot, not a block: two thirds of the smaller side, in the middle.
                let size = (width.min(height) * 2 / 3).max(1);
                let (dx, dy) = (
                    (width.saturating_sub(size)) / 2,
                    (height.saturating_sub(size)) / 2,
                );
                target.fill_rect(
                    left + x0 + dx as i32,
                    top + y0 + dy as i32,
                    size,
                    size,
                    color,
                );
            } else {
                target.fill_rect(left + x0, top + y0, width, height, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use core::time::Duration;

    use super::*;
    use crate::cell::CellFrame;
    use crate::encode::{Braille, CellEncoder, HalfBlock, Quadrant, Sextant};
    use crate::framebuffer::{PixelFormat, PixelFrameView};
    use crate::pixel_buffer::PixelBuffer;

    fn painted(frame: &CellFrame, paint: CellPaint) -> PixelBuffer {
        let (width, height) = paint.size(frame.width(), frame.height());
        let mut buffer = PixelBuffer::new(width, height).unwrap();
        paint_cells(frame.view(), &paint, &mut buffer.view_mut(), |_, _| {});
        buffer
    }

    #[test]
    fn shapes_are_the_encoders_tables_read_backwards() {
        for mask in 0..16_u16 {
            let shape = block_shape(QUADRANTS[mask as usize]).unwrap();
            assert_eq!((shape.columns, shape.rows, shape.mask), (2, 2, mask));
        }
        for mask in 0..64_u32 {
            let shape = block_shape(crate::encode::sextant_glyph(mask)).unwrap();
            match mask {
                // Four of the sixty-four are older characters, and come back as quadrants.
                0 => assert_eq!(shape, BlockShape::new(2, 2, 0)),
                0b010101 => assert_eq!(shape, BlockShape::new(2, 2, 0b0101)),
                0b101010 => assert_eq!(shape, BlockShape::new(2, 2, 0b1010)),
                0b111111 => assert_eq!(shape, BlockShape::new(2, 2, 0b1111)),
                _ => assert_eq!(shape, BlockShape::new(2, 3, mask as u16), "{mask:06b}"),
            }
        }
        for mask in 1..256_u32 {
            let shape = block_shape(crate::encode::braille_glyph(mask)).unwrap();
            assert_eq!(
                (shape.columns, shape.rows, u32::from(shape.mask)),
                (2, 4, mask)
            );
        }
        assert_eq!(block_shape('⠀').unwrap().mask, 0);
        assert_eq!(
            block_shape('▁').unwrap(),
            BlockShape::new(1, 8, 0b1000_0000)
        );
        assert_eq!(
            block_shape('▇').unwrap(),
            BlockShape::new(1, 8, 0b1111_1110)
        );
        assert_eq!(
            block_shape('▏').unwrap(),
            BlockShape::new(8, 1, 0b0000_0001)
        );
        assert_eq!(
            block_shape('▉').unwrap(),
            BlockShape::new(8, 1, 0b0111_1111)
        );
        assert_eq!(block_shape('A'), None);
        assert_eq!(shade_quarters('▒'), Some(2));
    }

    /// A picture encoded and painted back at one pixel a part is the picture again, wherever a
    /// cell holds at most two colours.
    #[test]
    fn a_two_colour_picture_survives_the_round_trip_through_every_block_encoder() {
        fn round_trip<E: CellEncoder>(encoder: E) {
            let grid = encoder.grid();
            let (columns, rows) = (6_u16, 4_u16);
            let (width, height) = (
                u32::from(columns) * u32::from(grid.columns),
                u32::from(rows) * u32::from(grid.rows),
            );
            // Two colours in vertical stripes two parts wide, offset by a part each row.
            let ink = [[250, 40, 10, 255_u8], [10, 60, 240, 255]];
            let mut pixels = Vec::new();
            for y in 0..height {
                for x in 0..width {
                    pixels.extend_from_slice(&ink[((x + y) / 2 % 2) as usize]);
                }
            }
            let view = PixelFrameView::new(
                &pixels,
                width,
                height,
                width as usize * 4,
                PixelFormat::Rgba8,
                Duration::ZERO,
            )
            .unwrap();
            let mut frame = CellFrame::default();
            frame.resize(columns, rows).unwrap();
            encoder.encode(view, frame.view_mut()).unwrap();
            let paint = CellPaint::new(u32::from(grid.columns), u32::from(grid.rows));
            let back = painted(&frame, paint);
            if grid.rows == 4 {
                // Braille paints dots, which at one pixel a part are the parts themselves.
                assert_eq!(back.width(), width);
            }
            assert_eq!(back.pixels(), &pixels[..], "{}x{}", grid.columns, grid.rows);
        }
        round_trip(HalfBlock);
        round_trip(Quadrant);
        round_trip(Sextant);
        round_trip(Braille);
    }

    #[test]
    fn defaults_reverse_shades_and_lines_are_painted_and_letters_are_handed_over() {
        let mut frame = CellFrame::default();
        frame.resize(5, 1).unwrap();
        let red = Color::rgb(200, 0, 0);
        let cells = frame.cells_mut();
        cells[0] = Cell::with_glyph('█', Color::DEFAULT, Color::DEFAULT);
        cells[1] = Cell::with_glyph('▒', red, Color::rgb(0, 0, 0));
        cells[2] = Cell::with_glyph('█', red, Color::rgb(0, 0, 200));
        cells[2].attributes = Cell::REVERSE;
        cells[3] = Cell::with_glyph('A', red, Color::DEFAULT);
        cells[3].attributes = Cell::UNDERLINE;
        cells[4] = Cell::with_glyph(' ', red, Color::DEFAULT);
        let paint = CellPaint::new(4, 8).with_colors(Color::rgb(1, 2, 3), Color::rgb(9, 8, 7));
        let mut buffer = PixelBuffer::new(20, 8).unwrap();
        let mut letters = Vec::new();
        paint_cells(frame.view(), &paint, &mut buffer.view_mut(), |_, letter| {
            letters.push(letter);
        });
        let at = |x: u32, y: u32| buffer.view().rgba(x, y).unwrap();
        assert_eq!(at(0, 0), [1, 2, 3, 255], "default foreground");
        assert_eq!(at(5, 3), [100, 0, 0, 255], "half way from black to red");
        assert_eq!(
            at(9, 3),
            [0, 0, 200, 255],
            "reversed: the block is in the background colour"
        );
        assert_eq!(
            at(13, 0),
            [9, 8, 7, 255],
            "a letter's box is its background"
        );
        assert_eq!(at(13, 7), [200, 0, 0, 255], "underline");
        assert_eq!(at(17, 7), [9, 8, 7, 255], "a blank is only its background");
        assert_eq!(letters.len(), 1);
        assert_eq!(
            (
                letters[0].glyph,
                letters[0].x,
                letters[0].width,
                letters[0].height
            ),
            ('A', 12, 4, 8)
        );
    }

    #[test]
    fn a_target_too_small_is_filled_as_far_as_it_goes() {
        let mut frame = CellFrame::default();
        frame.resize(4, 4).unwrap();
        frame
            .cells_mut()
            .fill(Cell::with_glyph('█', Color::rgb(7, 7, 7), Color::DEFAULT));
        let mut buffer = PixelBuffer::new(5, 3).unwrap();
        let paint = CellPaint::new(2, 2);
        paint_cells(frame.view(), &paint, &mut buffer.view_mut(), |_, _| {});
        assert!(
            buffer
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [7, 7, 7, 255])
        );
    }
}
