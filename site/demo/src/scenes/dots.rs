//! Pictures made of dots, two across and four down in each cell, written as braille characters.
//! The page draws these scenes' braille as a solid grid of pixels, so they come out like old
//! dithered video: hatching, diagonal stripes, checkers and ordered dither in black and white.

use trend::{CellFrame, Color};

use super::skull::grey;

/// Where each dot of a braille character sits (across, down), by its bit.
const BITS: [(usize, usize); 8] = [
    (0, 0),
    (0, 1),
    (0, 2),
    (1, 0),
    (1, 1),
    (1, 2),
    (0, 3),
    (1, 3),
];

/// A 4 × 4 ordered-dither threshold, 0 to 1.
pub fn bayer(x: i32, y: i32) -> f32 {
    const MATRIX: [[u8; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    (f32::from(MATRIX[(y & 3) as usize][(x & 3) as usize]) + 0.5) / 16.0
}

/// How a shape is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Texture {
    /// Every dot.
    Solid,
    /// Horizontal lines, every other row of dots.
    Lines,
    /// Diagonal stripes.
    Diagonal,
    /// A checkerboard of two-by-two squares.
    Checker,
}

impl Texture {
    /// Whether the dot at `(x, y)` is ink in this texture.
    pub fn ink(self, x: i32, y: i32) -> bool {
        match self {
            Self::Solid => true,
            Self::Lines => y.rem_euclid(2) == 0,
            Self::Diagonal => (x + y).rem_euclid(4) < 2,
            Self::Checker => ((x >> 1) + (y >> 1)).rem_euclid(2) == 0,
        }
    }
}

/// A picture of dots, each with a brightness (0 is no ink).
#[derive(Default)]
pub struct Dots {
    pub width: usize,
    pub height: usize,
    value: Vec<f32>,
}

impl Dots {
    /// Makes it the size of `columns` by `rows` cells, and clears it if that changed.
    pub fn fit(&mut self, columns: u16, rows: u16) -> bool {
        let (width, height) = (usize::from(columns) * 2, usize::from(rows) * 4);
        if (width, height) == (self.width, self.height) {
            return false;
        }
        self.width = width;
        self.height = height;
        self.value = vec![0.0; width * height];
        true
    }

    pub fn clear(&mut self) {
        self.value.fill(0.0);
    }

    /// Multiplies every dot's brightness by `keep`.
    pub fn fade(&mut self, keep: f32) {
        for value in &mut self.value {
            *value *= keep;
        }
    }

    /// Sets a dot (0 rubs it out).
    pub fn set(&mut self, x: i32, y: i32, value: f32) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        self.value[y as usize * self.width + x as usize] = value;
    }

    /// Copies `other` over this one where `other` has ink.
    pub fn over(&mut self, other: &Dots) {
        for (mine, theirs) in self.value.iter_mut().zip(&other.value) {
            if *theirs > 0.0 {
                *mine = *theirs;
            }
        }
    }

    /// Writes the dots into `frame` (the same size in cells), as braille characters in grey,
    /// or a full block where all eight dots are ink. Cells with no ink are left alone.
    pub fn draw(&self, frame: &mut CellFrame, columns: u16, color: impl Fn(f32) -> Color) {
        let rows = self.height / 4;
        let cells = frame.cells_mut();
        for row in 0..rows {
            for column in 0..usize::from(columns) {
                let mut bits = 0u32;
                let mut sum = 0.0;
                let mut count = 0.0;
                for (bit, (dx, dy)) in BITS.iter().enumerate() {
                    let value = self.value[(row * 4 + dy) * self.width + column * 2 + dx];
                    if value > 0.02 {
                        bits |= 1 << bit;
                        sum += value;
                        count += 1.0;
                    }
                }
                if bits == 0 {
                    continue;
                }
                let Some(cell) = cells.get_mut(row * usize::from(columns) + column) else {
                    continue;
                };
                cell.glyph = if bits == 0xFF {
                    '█' as u32
                } else {
                    0x2800 + bits
                };
                cell.foreground = color(sum / count);
            }
        }
    }
}

/// Clears `frame` to black (or, with `see_through`, to the page behind it).
pub fn blank(frame: &mut CellFrame, see_through: bool) {
    for cell in frame.cells_mut() {
        cell.glyph = ' ' as u32;
        cell.foreground = grey(0.0);
        cell.background = if see_through {
            Color::DEFAULT
        } else {
            Color::rgb(0, 0, 0)
        };
        cell.attributes = 0;
    }
}
