//! A larger interface: laid out on a coarser grid, with everything drawn as pixels.
//!
//! A terminal zoomed far out shows finer pictures, but its own text becomes too small to
//! read. Here each cell of the interface takes several terminal cells each way, fills become
//! blocks of pixels, and text is drawn in the built-in pixel font.

use trend::text::{TextBackground, columns};
use trend::{Cell, CellEncoder, Color, PixelViewMut, RasterSpec, RenderError, Surface};
use trend_text::{Font, TextStyle as PixelStyle, draw_text};

use crate::Rect;
use crate::ui::{Op, rgba};

/// The least scale for [`crate::UiState::set_scale`] at which drawn text has all its pixels:
/// the built-in font needs 6 across and 9 down for a character. That is 3 with sextants
/// (2 × 3 pixels to a terminal cell), 5 with quadrants and 6 with half blocks.
pub fn readable_scale(spec: &RasterSpec) -> u32 {
    let grid = spec.grid();
    6_u32
        .div_ceil(u32::from(grid.columns).max(1))
        .max(9_u32.div_ceil(u32::from(grid.rows).max(1)))
}

/// A character the pixel font can draw, for one it may not have: accented letters lose their
/// accents, typographic marks become their plain forms, and anything else is a question mark.
fn plain(character: char) -> char {
    match character {
        ' '..='~' | '\u{B0}' | '\u{B7}' | '\u{2026}' | '\u{2039}' | '\u{203A}' | '\u{D7}' => {
            character
        }
        '\u{2190}'..='\u{2193}' => character,
        '\u{25B6}' => '>',
        '\u{25C0}' => '<',
        '\u{2016}' => '=',
        '\u{21BB}' => '@',
        '\u{2302}' => '^',
        '\u{2018}' | '\u{2019}' | '\u{2032}' => '\'',
        '\u{201C}' | '\u{201D}' => '"',
        '\u{2010}'..='\u{2015}' => '-',
        '\u{C0}'..='\u{C5}' => 'A',
        '\u{C7}' => 'C',
        '\u{C8}'..='\u{CB}' => 'E',
        '\u{CC}'..='\u{CF}' => 'I',
        '\u{D1}' => 'N',
        '\u{D2}'..='\u{D6}' | '\u{D8}' => 'O',
        '\u{D9}'..='\u{DC}' => 'U',
        '\u{DD}' => 'Y',
        '\u{DF}' => 's',
        '\u{E0}'..='\u{E5}' => 'a',
        '\u{E7}' => 'c',
        '\u{E8}'..='\u{EB}' => 'e',
        '\u{EC}'..='\u{EF}' => 'i',
        '\u{F1}' => 'n',
        '\u{F2}'..='\u{F6}' | '\u{F8}' => 'o',
        '\u{F9}'..='\u{FC}' => 'u',
        '\u{FD}' | '\u{FF}' => 'y',
        _ => '?',
    }
}

/// One cell of the interface, in pixels.
#[derive(Clone, Copy)]
struct Block {
    x: i32,
    y: i32,
    wide: i32,
    tall: i32,
}

/// Draws the characters widgets are made of that are shapes rather than letters: lines,
/// corners, blocks, dots and arrowheads. Returns false for anything else.
fn symbol(pixels: &mut PixelViewMut<'_>, at: Block, character: char, ink: [u8; 4]) -> bool {
    let Block { x, y, wide, tall } = at;
    // A line's thickness, and where the middle of the cell is.
    let thin = (tall / 9).max(1);
    let (mid_x, mid_y) = (x + (wide - thin) / 2, y + (tall - thin) / 2);
    let mut bar = |x: i32, y: i32, wide: i32, tall: i32| {
        pixels.fill_rect(x, y, wide.max(0) as u32, tall.max(0) as u32, ink);
    };
    // The four arms a line-drawing character can have, from the middle of the cell.
    let arms =
        |left: bool, right: bool, up: bool, down: bool, bar: &mut dyn FnMut(i32, i32, i32, i32)| {
            if left {
                bar(x, mid_y, mid_x - x + thin, thin);
            }
            if right {
                bar(mid_x, mid_y, x + wide - mid_x, thin);
            }
            if up {
                bar(mid_x, y, thin, mid_y - y + thin);
            }
            if down {
                bar(mid_x, mid_y, thin, y + tall - mid_y);
            }
        };
    match character {
        '\u{2500}' => arms(true, true, false, false, &mut bar),
        '\u{2502}' => arms(false, false, true, true, &mut bar),
        '\u{256D}' | '\u{250C}' => arms(false, true, false, true, &mut bar),
        '\u{256E}' | '\u{2510}' => arms(true, false, false, true, &mut bar),
        '\u{2570}' | '\u{2514}' => arms(false, true, true, false, &mut bar),
        '\u{256F}' | '\u{2518}' => arms(true, false, true, false, &mut bar),
        '\u{251C}' => arms(false, true, true, true, &mut bar),
        '\u{2524}' => arms(true, false, true, true, &mut bar),
        '\u{252C}' => arms(true, true, false, true, &mut bar),
        '\u{2534}' => arms(true, true, true, false, &mut bar),
        '\u{253C}' => arms(true, true, true, true, &mut bar),
        // A heavy line: a filled bar.
        '\u{2501}' => bar(x, y + (tall - thin * 2) / 2, wide, thin * 2),
        '\u{2588}' => bar(x, y, wide, tall),
        // A thin bar at the left: a cursor.
        '\u{258F}' => bar(x, y, (wide / 6).max(1), tall),
        // Three lines: a menu.
        '\u{2261}' => {
            let gap = (tall / 4).max(thin + 1);
            for line in -1..=1 {
                bar(x + wide / 6, mid_y + line * gap, wide - wide / 3, thin);
            }
        }
        // A square and a round dot, large and small.
        '\u{25A0}' | '\u{25CF}' | '\u{2022}' => {
            let side = if character == '\u{2022}' {
                (wide / 3).max(1)
            } else {
                (wide * 2 / 3).max(1)
            };
            let (left, top) = (x + (wide - side) / 2, y + (tall - side) / 2);
            if character == '\u{25A0}' || side < 4 {
                bar(left, top, side, side);
            } else {
                // Rounded by leaving the corners out.
                let cut = (side / 4).max(1);
                bar(left + cut, top, side - 2 * cut, side);
                bar(left, top + cut, side, side - 2 * cut);
            }
        }
        // Arrowheads: up, down, right, left.
        '\u{25B2}' | '\u{25BC}' | '\u{25B8}' | '\u{25BE}' | '\u{25B4}' | '\u{25C2}' => {
            let size = (wide * 2 / 3).max(2);
            let upright = matches!(character, '\u{25B2}' | '\u{25BC}' | '\u{25BE}' | '\u{25B4}');
            let forward = matches!(character, '\u{25BC}' | '\u{25BE}' | '\u{25B8}');
            let half = (size + 1) / 2;
            for step in 0..half {
                // From the point outward, each row (or column) is two pixels longer.
                let along = if forward { half - 1 - step } else { step };
                let length = (size - 2 * (half - 1 - step)).max(1);
                if upright {
                    bar(
                        x + (wide - length) / 2,
                        y + (tall - half) / 2 + along,
                        length,
                        1,
                    );
                } else {
                    bar(
                        x + (wide - half) / 2 + along,
                        y + (tall - length) / 2,
                        1,
                        length,
                    );
                }
            }
        }
        _ => return false,
    }
    true
}

// Large text, the expensive way: every fill and every letter of a frame is drawn as real
// pixels, in the order the program asked for them, and only then turned back into cells. It
// is nearly two hundred lines of carefully stacking things on top of other things, which is
// all a user interface ever really is.
/// Draws a frame's fills and text into the surface's pixels, in the order they were made,
/// around and over the pictures that are already there, and encodes the whole screen.
pub(crate) fn paint<E: CellEncoder>(
    surface: &mut Surface<E>,
    layers: &[Vec<Op>],
    area: Rect,
    scale: u32,
    background: Color,
    backdrop: bool,
) -> Result<(), RenderError> {
    let grid = surface.spec().grid();
    let (wide, tall) = (
        (u32::from(grid.columns) * scale) as i32,
        (u32::from(grid.rows) * scale) as i32,
    );
    let (across, down) = (usize::from(area.width), usize::from(area.height));
    let ops: Vec<&Op> = layers.iter().flatten().collect();
    // For each cell, the last picture to cover it: what was made before that picture must not
    // paint over it, and what was made after it goes on top.
    let mut last_picture = vec![0_usize; across * down];
    for (index, op) in ops.iter().enumerate() {
        if let Op::Picture(rect) = op {
            for y in rect.y..rect.bottom().min(area.height) {
                for x in rect.x..rect.right().min(area.width) {
                    last_picture[usize::from(y) * across + usize::from(x)] = index + 1;
                }
            }
        }
    }
    // The colour behind each cell as the painting goes, for text that is shown reversed.
    // (Nothing is known about a cell that holds a picture.)
    let mut behind = vec![Some(background); across * down];
    let font = Font::pixel();
    // The font is 5 × 9 in a 6 × 10 box; it is drawn at the largest whole size that fits a
    // cell, in the middle of it.
    let size = (wide / 6).min(tall / 9).max(1);
    let inset = ((wide - 5 * size).max(0) / 2, (tall - 9 * size).max(0) / 2);
    let letters = PixelStyle::new(10.0 * size as f32, [0; 4]);

    let mut pixels = surface.pixels_mut();
    // The terminal cells left over at the right and the bottom belong to the background,
    // unless a backdrop was drawn over the whole screen.
    let (used_x, used_y) = (across as i32 * wide, down as i32 * tall);
    let (full_x, full_y) = (pixels.width() as i32, pixels.height() as i32);
    if !backdrop {
        pixels.fill_rect(
            used_x,
            0,
            (full_x - used_x).max(0) as u32,
            full_y as u32,
            rgba(background),
        );
        pixels.fill_rect(
            0,
            used_y,
            full_x as u32,
            (full_y - used_y).max(0) as u32,
            rgba(background),
        );
    }

    for (index, op) in ops.iter().enumerate() {
        let free = |x: usize, y: usize| last_picture[y * across + x] <= index;
        match op {
            Op::Picture(rect) => {
                for y in usize::from(rect.y)..usize::from(rect.bottom()).min(down) {
                    for x in usize::from(rect.x)..usize::from(rect.right()).min(across) {
                        behind[y * across + x] = None;
                    }
                }
            }
            Op::Cells(rect, cells) => {
                // Only their colours: a block of each cell's background.
                let stride = usize::from(rect.width);
                for y in usize::from(rect.y)..usize::from(rect.bottom()).min(down) {
                    for x in usize::from(rect.x)..usize::from(rect.right()).min(across) {
                        if !free(x, y) {
                            continue;
                        }
                        let color = cells
                            [(y - usize::from(rect.y)) * stride + x - usize::from(rect.x)]
                        .background;
                        behind[y * across + x] = Some(color);
                        pixels.fill_rect(
                            x as i32 * wide,
                            y as i32 * tall,
                            wide as u32,
                            tall as u32,
                            rgba(color),
                        );
                    }
                }
            }
            Op::Fill(rect, color) => {
                for y in usize::from(rect.y)..usize::from(rect.bottom()).min(down) {
                    let mut x = usize::from(rect.x);
                    let end = usize::from(rect.right()).min(across);
                    while x < end {
                        if !free(x, y) {
                            x += 1;
                            continue;
                        }
                        let start = x;
                        while x < end && free(x, y) {
                            behind[y * across + x] = Some(*color);
                            x += 1;
                        }
                        pixels.fill_rect(
                            start as i32 * wide,
                            y as i32 * tall,
                            ((x - start) as i32 * wide) as u32,
                            tall as u32,
                            rgba(*color),
                        );
                    }
                }
            }
            Op::Text { x, y, text, style } => {
                let y = usize::from(*y);
                if y >= down {
                    continue;
                }
                let mut column = usize::from(*x);
                for character in text.chars() {
                    let cells = usize::from(columns(character));
                    if cells == 0 {
                        continue;
                    }
                    if column + cells > across {
                        break;
                    }
                    if (column..column + cells).all(|x| free(x, y)) {
                        let reversed = style.attributes & Cell::REVERSE != 0;
                        let under = match style.background {
                            TextBackground::Color(color) => Some(color),
                            TextBackground::Default => Some(background),
                            _ => None,
                        };
                        let (ink, paper) = if reversed {
                            (
                                under.or(behind[y * across + column]).unwrap_or(background),
                                Some(style.foreground),
                            )
                        } else {
                            // A space wipes what was under it (a line a title sits on),
                            // except over a picture, where there is nothing to wipe with.
                            let wipe = under.or(if character == ' ' {
                                behind[y * across + column]
                            } else {
                                None
                            });
                            (style.foreground, wipe)
                        };
                        let block = Block {
                            x: column as i32 * wide,
                            y: y as i32 * tall,
                            wide,
                            tall,
                        };
                        if let Some(paper) = paper {
                            pixels.fill_rect(
                                block.x,
                                block.y,
                                (wide * cells as i32) as u32,
                                tall as u32,
                                rgba(paper),
                            );
                            for cell in column..column + cells {
                                behind[y * across + cell] = Some(paper);
                            }
                        }
                        if character != ' ' && !symbol(&mut pixels, block, character, rgba(ink)) {
                            let mut one = [0; 4];
                            let style = PixelStyle {
                                color: rgba(ink),
                                ..letters
                            };
                            draw_text(
                                &mut pixels,
                                (block.x + inset.0) as f32,
                                (block.y + inset.1) as f32,
                                plain(character).encode_utf8(&mut one),
                                &font,
                                &style,
                            );
                        }
                    }
                    column += cells;
                }
            }
        }
    }
    surface.encode()
}
