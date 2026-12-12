//! The intro over the page as it opens, in greys: a boot prompt types out, dim hatched rings
//! open from the middle, and the skull, drawn in characters like the one at the top of the page,
//! laughs in the middle of the screen. Then everything but the skull dissolves away, a block at
//! a time, while the skull shrinks and glides to where the skull at the top of the page sits, so
//! one becomes the other. It lasts about 3.8 seconds; the page takes it away then.

use std::f32::consts::{PI, TAU};

use trend::{Cell, CellFrame, Color};
use trend_ui::{Ease, Ui};

use super::Scene;
use super::dots::{Dots, Texture, bayer, blank};
use super::hero::brand;
use super::skull::{Pose, Skull, cell_glyph, grey, hash};
use crate::Dyn;

/// When the skull sets off for its place, and the rest starts to dissolve.
const SETTLE: f32 = 2.3;
/// How long the skull takes to get there.
const GLIDE: f32 = 1.3;

/// What the page tells the intro: where the top skull sits.
pub const TARGET: u32 = 1;

pub struct Intro {
    skull: Skull,
    dots: Dots,
    frame: CellFrame,
    /// Where the skull at the top of the page sits, in cells of this screen: left, top, and
    /// height in rows.
    target: Option<(i32, i32, u16)>,
}

impl Intro {
    pub fn new() -> Self {
        Self {
            skull: Skull::new(),
            dots: Dots::default(),
            frame: CellFrame::default(),
            target: None,
        }
    }
}

fn write(frame: &mut CellFrame, columns: u16, x: i32, y: i32, text: &str, color: Color) {
    let rows = (frame.cells().len() / usize::from(columns.max(1))) as i32;
    for (offset, character) in text.chars().enumerate() {
        let column = x + offset as i32;
        if y < 0 || y >= rows || column < 0 || column >= i32::from(columns) {
            continue;
        }
        let cell = &mut frame.cells_mut()[y as usize * usize::from(columns) + column as usize];
        cell.glyph = character as u32;
        cell.foreground = color;
        cell.attributes = Cell::BOLD;
    }
}

/// The pose the top skull starts in, so the hand-over does not jump.
fn resting() -> Pose {
    let talk = (0.35 * (TAU * 0.2).sin() + 0.25 * (TAU * 0.6).sin() + 0.1).max(0.0);
    Pose {
        jaw: 0.02 + 0.2 * talk,
        ..Pose::default()
    }
}

impl Scene for Intro {
    fn see_through(&self) -> bool {
        true
    }

    fn signal(&mut self, code: u32, values: [i32; 4]) {
        if code == TARGET {
            self.target = Some((values[0], values[1], values[2].clamp(1, 255) as u16));
        }
    }

    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        let (columns, rows) = (area.width, area.height);
        self.dots.fit(columns, rows);
        self.dots.clear();
        self.frame.resize(columns, rows).ok();
        blank(&mut self.frame, false);
        let (width, height) = (self.dots.width as i32, self.dots.height as i32);
        let (cx, cy) = (width as f32 / 2.0, height as f32 * 0.46);

        // Dim hatched rings open out from the middle.
        if seconds > 0.3 {
            let front = (seconds - 0.3) * 90.0;
            for y in 0..height {
                for x in 0..width {
                    let r = (x as f32 - cx).hypot(y as f32 - cy);
                    if r > front {
                        continue;
                    }
                    let band = ((front - r) / 9.0) as i32;
                    if band % 2 == 1 {
                        continue;
                    }
                    let texture = [Texture::Lines, Texture::Diagonal, Texture::Checker]
                        [(band / 2 % 3) as usize];
                    if texture.ink(x, y) {
                        self.dots.set(x, y, (0.42 - band as f32 * 0.02).max(0.16));
                    }
                }
            }
        }
        self.dots.draw(&mut self.frame, columns, grey);

        // Now and then a few rows tear sideways.
        let slot = (seconds * 12.0) as i32;
        if (0.8..SETTLE).contains(&seconds) {
            for row in 0..i32::from(rows) {
                if hash(row, slot, 1) > 0.06 {
                    continue;
                }
                let shift = 1 + (hash(row, slot, 2) * 4.0) as usize;
                let start = row as usize * usize::from(columns);
                let line = &mut self.frame.cells_mut()[start..start + usize::from(columns)];
                line.rotate_right(shift.min(line.len()));
            }
        }

        // The boot prompt, in greys, at the top left.
        let lines = [
            "LOAD TREND, 0x0100",
            ">> CELLS ........ OK",
            ">> 3D ........... OK",
            ">> 256 COLOURS .. OK",
        ];
        let mut typed = (seconds * 55.0) as usize;
        for (line, text) in lines.iter().enumerate() {
            let shown: String = text.chars().take(typed).collect();
            typed = typed.saturating_sub(text.chars().count());
            let shade = if line == 0 { 0.7 } else { 0.45 };
            write(
                &mut self.frame,
                columns,
                3,
                2 + line as i32,
                &shown,
                grey(shade),
            );
        }

        // Where the skull is: big in the middle, then gliding to its place at the top of the
        // page, shrinking as it goes.
        let big = ((f32::from(rows) * 0.62) as u16).max(4);
        let start = (
            (f32::from(columns) / 2.0 - f32::from(big)) as i32,
            (cy / 4.0 - f32::from(big) / 2.0) as i32,
            big,
        );
        let glide = Ease::InOut.at(((seconds - SETTLE) / GLIDE).clamp(0.0, 1.0));
        let (left, top, tall) = match self.target {
            Some((x, y, tall)) => (
                (start.0 as f32 + (x - start.0) as f32 * glide).round() as i32,
                (start.1 as f32 + (y - start.1) as f32 * glide).round() as i32,
                (f32::from(start.2) + (f32::from(tall) - f32::from(start.2)) * glide).round()
                    as u16,
            ),
            None => start,
        };

        // The name, under the skull, until it sets off.
        if (1.1..SETTLE + 0.3).contains(&seconds) {
            let name = "T R E N D";
            let y = start.1 + i32::from(start.2) + 1;
            let x = (i32::from(columns) - name.len() as i32) / 2;
            for (offset, letter) in name.chars().enumerate() {
                let along = offset as f32 / (name.len() - 1) as f32;
                let color = brand(along, 0.85);
                write(
                    &mut self.frame,
                    columns,
                    x + offset as i32,
                    y,
                    &letter.to_string(),
                    color,
                );
            }
            let maker = "// TOAST KNIGHT";
            let x = (i32::from(columns) - maker.len() as i32) / 2;
            write(&mut self.frame, columns, x, y + 1, maker, grey(0.45));
        }

        // Once the skull sets off, everything else dissolves, two by two cells at a time.
        if seconds > SETTLE {
            let progress = ((seconds - SETTLE) / (GLIDE * 0.9)).min(1.0);
            for (index, cell) in self.frame.cells_mut().iter_mut().enumerate() {
                let (x, y) = (index % usize::from(columns), index / usize::from(columns));
                if bayer(x as i32 / 2, y as i32 / 2) < progress {
                    cell.glyph = ' ' as u32;
                    cell.background = Color::DEFAULT;
                }
            }
        }

        // The skull, drawn as the top of the page draws it. It laughs, then settles into the
        // pose the top one starts in as it goes.
        if seconds > 0.5 {
            let laugh = Pose {
                jaw: 0.08 + 0.26 * (PI * seconds * 4.0).sin().abs(),
                yaw: 0.3 * (seconds * 1.6).sin(),
                pitch: -0.1,
                ..Pose::default()
            };
            let rest = resting();
            let mix = |a: f32, b: f32| a + (b - a) * glide;
            let pose = Pose {
                jaw: mix(laugh.jaw, rest.jaw),
                yaw: mix(laugh.yaw, rest.yaw),
                pitch: mix(laugh.pitch, rest.pitch),
                ..Pose::default()
            };
            let wide = tall * 2;
            let light = self.skull.light(pose, wide, tall);
            let appear = ((seconds - 0.5) / 0.5).min(1.0);
            for row in 0..i32::from(tall) {
                let begin = (row * i32::from(wide)) as usize;
                let line = &light[begin..begin + usize::from(wide)];
                // Inside its outline it covers what is behind it, dark parts and all.
                let inside = |value: &f32| value * 1.2 >= 0.1;
                let Some(first) = line.iter().position(inside) else {
                    continue;
                };
                let last = line.iter().rposition(inside).unwrap_or(first);
                for column in first as i32..=last as i32 {
                    if hash(column, row, 3) > appear {
                        continue;
                    }
                    let (x, y) = (left + column, top + row);
                    if x < 0 || y < 0 || x >= i32::from(columns) || y >= i32::from(rows) {
                        continue;
                    }
                    let lit = (line[column as usize] * 1.2).min(1.0);
                    let cell =
                        &mut self.frame.cells_mut()[y as usize * usize::from(columns) + x as usize];
                    cell.attributes = 0;
                    if lit < 0.1 {
                        cell.glyph = ' ' as u32;
                        continue;
                    }
                    let (glyph, bright) = cell_glyph(lit, column, row, seconds);
                    cell.glyph = glyph as u32;
                    cell.foreground = grey(0.12 + 0.88 * bright);
                }
            }
        }
        ui.cells(i32::from(area.x), i32::from(area.y), &self.frame);
    }
}
