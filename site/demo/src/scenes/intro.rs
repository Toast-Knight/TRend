//! The intro over the page as it opens: a boot prompt types out, hatched rings burst from the
//! middle, the checkered skull laughs through torn rows with the name under it, and then the
//! whole screen dissolves in checker blocks to show the page behind. It lasts [`LENGTH`].

use std::f32::consts::PI;

use trend::{Cell, CellFrame, Color};
use trend_ui::Ui;

use super::Scene;
use super::dots::{Dots, Texture, bayer, blank};
use super::hero::{CYAN, PINK, brand};
use super::skull::{Pose, Skull, grey, hash};
use crate::Dyn;

/// Seconds from start to the last block gone.
pub const LENGTH: f32 = 3.2;
/// When the screen starts to dissolve.
const DISSOLVE: f32 = 2.2;

pub struct Intro {
    skull: Skull,
    dots: Dots,
    frame: CellFrame,
}

impl Intro {
    pub fn new() -> Self {
        Self {
            skull: Skull::new(),
            dots: Dots::default(),
            frame: CellFrame::default(),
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

impl Scene for Intro {
    fn see_through(&self) -> bool {
        true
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

        // Rings burst out from the middle.
        if seconds > 0.35 {
            let front = (seconds - 0.35) * 140.0;
            for y in 0..height {
                for x in 0..width {
                    let r = (x as f32 - cx).hypot(y as f32 - cy);
                    if r > front {
                        continue;
                    }
                    let band = ((front - r) / 8.0) as i32;
                    if band % 2 == 1 {
                        continue;
                    }
                    let texture = [Texture::Lines, Texture::Diagonal, Texture::Checker]
                        [(band / 2 % 3) as usize];
                    if texture.ink(x, y) {
                        self.dots.set(x, y, (0.9 - band as f32 * 0.05).max(0.25));
                    }
                }
            }
        }
        // The skull, laughing.
        if seconds > 0.55 {
            let size = ((height as f32 * 0.56) as u16 / 4 * 4).max(8);
            let pose = Pose {
                jaw: 0.08 + 0.3 * (PI * seconds * 5.0).sin().abs(),
                yaw: 0.3 * (seconds * 2.0).sin(),
                pitch: -0.12,
                ..Pose::default()
            };
            let light = self.skull.dots(pose, size, size);
            let size = i32::from(size);
            let (left, top) = (
                (cx - size as f32 / 2.0) as i32,
                (cy - size as f32 / 2.0) as i32,
            );
            let appear = ((seconds - 0.55) / 0.35).min(1.0);
            for y in 0..size {
                for x in 0..size {
                    let lit = (light[(y * size + x) as usize] * 1.25).min(1.0);
                    if lit < 0.03 {
                        continue;
                    }
                    let (px, py) = (left + x, top + y);
                    let on = lit > bayer(px, py) * 0.85 + 0.08 && hash(px, py, 3) < appear;
                    self.dots
                        .set(px, py, if on { 0.3 + 0.7 * lit } else { 0.0 });
                }
            }
        }
        self.dots.draw(&mut self.frame, columns, grey);

        // Rows tear sideways, and some turn pink.
        let slot = (seconds * 14.0) as i32;
        if (0.6..DISSOLVE).contains(&seconds) {
            for row in 0..i32::from(rows) {
                if hash(row, slot, 1) > 0.12 {
                    continue;
                }
                let shift = 1 + (hash(row, slot, 2) * 5.0) as usize;
                let start = row as usize * usize::from(columns);
                let line = &mut self.frame.cells_mut()[start..start + usize::from(columns)];
                line.rotate_right(shift.min(line.len()));
                if hash(row, slot, 3) < 0.4 {
                    for cell in line.iter_mut().filter(|cell| cell.glyph != ' ' as u32) {
                        cell.foreground = PINK;
                    }
                }
            }
        }

        // The boot prompt, typed out at the top left.
        let lines = [
            ("LOAD TREND, 0x0100", grey(0.85)),
            (">> CELLS ........ OK", grey(0.6)),
            (">> 3D ........... OK", grey(0.6)),
            (">> 256 COLOURS .. OK", grey(0.6)),
        ];
        let mut typed = (seconds * 55.0) as usize;
        for (line, (text, color)) in lines.iter().enumerate() {
            let shown: String = text.chars().take(typed).collect();
            typed = typed.saturating_sub(text.chars().count());
            write(&mut self.frame, columns, 3, 2 + line as i32, &shown, *color);
            if shown.ends_with("OK") {
                write(
                    &mut self.frame,
                    columns,
                    3 + shown.len() as i32 - 2,
                    2 + line as i32,
                    "OK",
                    CYAN,
                );
            }
        }
        // The name, under the skull.
        if seconds > 1.1 {
            let name = "T R E N D";
            let maker = "// TOAST KNIGHT";
            let y = ((cy + height as f32 * 0.31) / 4.0) as i32;
            let x = (i32::from(columns) - name.len() as i32) / 2;
            for (offset, letter) in name.chars().enumerate() {
                let along = offset as f32 / (name.len() - 1) as f32;
                write(
                    &mut self.frame,
                    columns,
                    x + offset as i32,
                    y,
                    &letter.to_string(),
                    brand(along, 1.0),
                );
            }
            let x = (i32::from(columns) - maker.len() as i32) / 2;
            write(&mut self.frame, columns, x, y + 1, maker, PINK);
        }

        // At the end the screen dissolves, two by two cells at a time, in dither order.
        if seconds > DISSOLVE {
            let progress = (seconds - DISSOLVE) / (LENGTH - DISSOLVE);
            for (index, cell) in self.frame.cells_mut().iter_mut().enumerate() {
                let (x, y) = (index % usize::from(columns), index / usize::from(columns));
                if bayer(x as i32 / 2, y as i32 / 2) < progress {
                    cell.glyph = ' ' as u32;
                    cell.background = Color::DEFAULT;
                }
            }
        }
        ui.cells(i32::from(area.x), i32::from(area.y), &self.frame);
    }
}
