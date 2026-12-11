//! The top of the page: a skull in characters that watches the pointer, TRend's name made of
//! glyphs, and a boot prompt, over faint binary rain.

use std::f32::consts::{PI, TAU};

use trend::text::TextStyle;
use trend::{Cell, CellFrame, Color, PixelBuffer};
use trend_term::MouseAction;
use trend_text::{Font, draw_text};
use trend_ui::Ui;

use super::Scene;
use super::skull::{Pose, RAMP, Skull};
use crate::Dyn;

/// The two colours that stand out against the greys: both in the 256-colour palette.
pub const CYAN: Color = Color::rgb(95, 215, 255);
pub const PINK: Color = Color::rgb(255, 0, 95);

pub struct Hero {
    pointer: Option<(f32, f32)>,
    /// Where the skull is looking (yaw, pitch), eased toward the pointer.
    look: (f32, f32),
    /// When the visitor last clicked: the skull laughs.
    laugh: Option<f32>,
    last: f32,
    skull: Skull,
    cells: CellFrame,
    /// The name's ink in each cell, for a space of the given size.
    title: Option<((u16, u16), Vec<f32>)>,
}

impl Hero {
    pub fn new() -> Self {
        Self {
            pointer: None,
            look: (0.0, 0.0),
            laugh: None,
            last: 0.0,
            skull: Skull::new(),
            cells: CellFrame::default(),
            title: None,
        }
    }
}

/// A number from 0 to 1 that looks random but is always the same for the same three numbers.
fn hash(a: i32, b: i32, c: i32) -> f32 {
    let mut x = (a as u32).wrapping_mul(0x9E37_79B1)
        ^ (b as u32).wrapping_mul(0x85EB_CA77)
        ^ (c as u32).wrapping_mul(0xC2B2_AE3D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// A grey, 0 black to 1 white.
fn grey(level: f32) -> Color {
    let value = (level.clamp(0.0, 1.0) * 238.0 + 8.0) as u8;
    Color::rgb(value, value, value)
}

fn put(frame: &mut CellFrame, columns: u16, x: i32, y: i32, glyph: char, color: Color) {
    let rows = (frame.cells().len() / usize::from(columns.max(1))) as i32;
    if x < 0 || y < 0 || x >= i32::from(columns) || y >= rows {
        return;
    }
    let cell = &mut frame.cells_mut()[y as usize * usize::from(columns) + x as usize];
    cell.glyph = glyph as u32;
    cell.foreground = color;
}

impl Scene for Hero {
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        let (columns, rows) = (area.width, area.height);
        let step = (seconds - self.last).clamp(0.0, 0.1);
        self.last = seconds;
        for input in ui.mouse(area, "hero") {
            self.pointer = Some((input.x, input.y));
            if matches!(input.action, MouseAction::Down(_)) {
                self.laugh = Some(seconds);
            }
        }
        let laughing = self.laugh.map(|at| seconds - at).filter(|age| *age < 1.8);

        // Where things go: the skull on the left of a wide screen, or alone on a narrow one.
        let wide = columns >= 100;
        // The skull's space is square in pixels (a cell is twice as tall as wide), so the whole
        // head fits whatever the shape of the screen.
        let room_rows = if wide { rows } else { rows.saturating_sub(3) };
        let room_columns = if wide { columns * 46 / 100 } else { columns };
        let skull_rows = room_rows.min(room_columns / 2).max(1);
        let skull_columns = skull_rows * 2;
        let skull_y = (room_rows - skull_rows) / 2;
        let skull_x = if wide {
            columns / 12
        } else {
            (columns.saturating_sub(skull_columns)) / 2
        };

        // The pose: idling and talking to itself, turning toward the pointer, laughing at a
        // click.
        let talk = {
            let u = seconds / 4.0;
            let wave = |k: f32, p: f32| (TAU * (k * u + p)).sin();
            (0.55 * wave(13.0, 0.0) + 0.35 * wave(7.0, 0.2) + 0.25 * wave(19.0, 0.6) + 0.1).max(0.0)
        };
        let mut target = (
            0.22 * (TAU * seconds / 11.0).sin() + 0.05 * (TAU * seconds / 3.7).sin(),
            0.05 * (TAU * seconds / 7.0).sin(),
        );
        if let Some((x, y)) = self.pointer {
            let centre = f32::from(skull_x) + f32::from(skull_columns) / 2.0;
            target = (
                ((x - centre) / f32::from(columns.max(1)) * 1.6).clamp(-0.75, 0.75),
                ((y - f32::from(rows) * 0.45) / f32::from(rows.max(1)) * 0.7).clamp(-0.3, 0.35),
            );
        }
        let ease = 1.0 - (-step * 4.0).exp();
        self.look.0 += (target.0 - self.look.0) * ease;
        self.look.1 += (target.1 - self.look.1) * ease;
        let mut pose = Pose {
            jaw: 0.02 + 0.2 * talk,
            pitch: self.look.1,
            yaw: self.look.0,
            roll: 0.04 * (TAU * seconds / 9.0).sin() - 0.08 * self.look.0,
            ..Pose::default()
        };
        if let Some(age) = laughing {
            let swell = (age / 0.3).min(1.0) * (1.0 - ((age - 1.3) / 0.5).clamp(0.0, 1.0));
            let ha = (PI * age * 5.0).sin().abs().powf(0.6);
            pose.jaw = 0.06 + 0.34 * ha * swell;
            pose.pitch -= 0.25 * swell;
            pose.y += 1.4 * ha * swell;
        }

        // How wild the glitches are: a little always, a lot just after a click.
        let glitch = 1.0 + laughing.map_or(0.0, |age| 2.2 * (1.0 - age / 1.8));
        let slot = (seconds * 8.0) as i32;

        // Faint binary rain behind everything.
        self.cells.resize(columns, rows).ok();
        for column in 0..i32::from(columns) {
            let speed = 3.0 + 7.0 * hash(column, 1, 0);
            let head = (seconds * speed + hash(column, 2, 0) * 90.0) % (f32::from(rows) * 2.5);
            for row in 0..i32::from(rows) {
                let trail = head - row as f32;
                let tick = (seconds * (1.0 + 3.0 * hash(column, row, 3))) as i32;
                let bit = if hash(column, row, tick) < 0.5 {
                    '0'
                } else {
                    '1'
                };
                let cell = &mut self.cells.cells_mut()
                    [row as usize * usize::from(columns) + column as usize];
                cell.background = Color::rgb(0, 0, 0);
                cell.attributes = 0;
                cell.foreground = grey(0.035);
                cell.glyph = ' ' as u32;
                if (0.0..10.0).contains(&trail) && hash(column, 5, 0) < 0.5 {
                    cell.glyph = bit as u32;
                    cell.foreground = grey(0.06 + 0.2 * (1.0 - trail / 10.0).powi(2));
                } else if hash(column, row, 7) < 0.3 {
                    cell.glyph = bit as u32;
                }
            }
        }

        // The skull is rendered in 3D, a few pixels a cell. Each cell's light picks a
        // character, denser for brighter, re-rolled now and then so the skull crawls.
        let light = self.skull.light(pose, skull_columns, skull_rows);
        let glyphs = RAMP.len() as f32;
        for row in 0..i32::from(skull_rows) {
            // Now and then a row tears sideways.
            let torn = hash(row, slot, 6) > 1.0 - 0.035 * glitch;
            let tear = if torn {
                1 + (3.0 * hash(row, slot, 7)) as i32
            } else {
                0
            };
            for column in tear..i32::from(skull_columns) {
                let cell = (row * i32::from(skull_columns) + column - tear) as usize;
                let lit = (light[cell] * 1.2).min(1.0);
                if lit < 0.1 {
                    continue;
                }
                let tick = (seconds * (4.0 + 10.0 * hash(column, row, 1))
                    + hash(column, row, 2) * 7.0) as i32;
                let roll = hash(column, row, tick);
                let index = ((lit.powf(0.8) * 0.9 + (roll - 0.5) * 0.28) * glyphs)
                    .clamp(0.0, glyphs - 1.0) as usize;
                let mut glyph = RAMP[index] as char;
                let mut bright =
                    (lit.powf(1.6) * 1.3 * (0.5 + 0.6 * hash(column, row, tick + 9))).min(1.0);
                // Columns light up in streaks of bars.
                let x = column + i32::from(skull_x);
                let start = (hash(x, slot, 4) * 40.0) as i32;
                let length = 3 + (hash(x, slot, 5) * 10.0) as i32;
                if hash(x, slot, 3) > 1.0 - 0.08 * glitch
                    && (start..=start + length).contains(&row)
                    && lit > 0.08
                {
                    glyph = if hash(x, row, slot) < 0.5 {
                        '│'
                    } else {
                        '┃'
                    };
                    bright = (lit * 2.5 + 0.45).min(1.0);
                }
                // The first second: the skull decodes out of noise.
                let reveal = ((seconds - 0.2 - hash(column, row, 11) * 1.1) / 0.25).clamp(0.0, 1.0);
                if reveal < 1.0 {
                    glyph = RAMP[(roll * glyphs) as usize % RAMP.len()] as char;
                    bright *= 0.35 + 0.4 * reveal;
                }
                let color = if torn && laughing.is_some() && hash(column, row, slot) < 0.6 {
                    PINK
                } else {
                    grey(0.12 + 0.88 * bright)
                };
                put(
                    &mut self.cells,
                    columns,
                    x,
                    row + i32::from(skull_y),
                    glyph,
                    color,
                );
            }
        }

        // The name, made of glyphs, beside the skull on a wide screen.
        let text_x = i32::from(skull_x + skull_columns) + 5;
        let text_columns = (i32::from(columns) - text_x - 3).max(0) as u16;
        let title_rows = (f32::from(rows) * 0.34) as u16;
        let title_y = (f32::from(rows) * 0.16) as i32;
        if wide && text_columns > 20 {
            let split = i32::from(hash(slot, 0, 12) > 0.9 || laughing.is_some());
            let ink = self.title_ink(text_columns, title_rows).to_vec();
            let at = |row: i32, column: i32| {
                if column < 0 || column >= i32::from(text_columns) {
                    0.0
                } else {
                    ink[(row * i32::from(text_columns) + column) as usize]
                }
            };
            for row in 0..i32::from(title_rows) {
                for column in 0..i32::from(text_columns) {
                    let (x, y) = (text_x + column, title_y + row);
                    let main = at(row, column);
                    let tick = (seconds * 3.0 + hash(column, row, 13) * 5.0) as i32;
                    if main > 0.12 {
                        // Solid inside, shaded at the edges; a few cells flicker.
                        let flicker = hash(column, row, tick) < 0.06;
                        let glyph = if seconds - 0.6 - hash(column, row, 14) * 0.9 < 0.0 {
                            RAMP[(hash(column, row, tick) * glyphs) as usize % RAMP.len()] as char
                        } else if main > 0.6 && !flicker {
                            '█'
                        } else if main > 0.35 {
                            '▓'
                        } else {
                            '▒'
                        };
                        put(
                            &mut self.cells,
                            columns,
                            x,
                            y,
                            glyph,
                            grey(0.6 + 0.4 * main),
                        );
                    } else if split > 0 && at(row, column + split) > 0.3 {
                        put(&mut self.cells, columns, x, y, '▓', PINK);
                    } else if split > 0 && at(row, column - split) > 0.3 {
                        put(&mut self.cells, columns, x, y, '▓', CYAN);
                    }
                }
            }
        }
        ui.cells(i32::from(area.x), i32::from(area.y), &self.cells);

        // A boot prompt, typed out.
        let typed = ((seconds - 1.4) * 30.0).max(0.0) as usize;
        let second: &str = if wide {
            "PIXELS, 3D AND INTERFACES IN ANY TERMINAL."
        } else {
            "PIXELS, 3D, INTERFACES."
        };
        let lines: [[(&str, Color); 2]; 3] = [
            [("LOAD TREND, ", grey(0.8)), ("0x0100", CYAN)],
            [(">> ", CYAN), (second, grey(0.9))],
            [(">> ", CYAN), ("IN RUST.", grey(0.9))],
        ];
        let (prompt_x, prompt_y) = if wide {
            (text_x + 1, title_y + i32::from(title_rows) + 3)
        } else {
            (2, i32::from(rows.saturating_sub(3)))
        };
        let mut shown = 0;
        let mut cursor = None;
        for (line, parts) in lines.iter().enumerate() {
            let mut x = prompt_x + i32::from(area.x);
            let y = prompt_y + line as i32 * if wide { 2 } else { 1 } + i32::from(area.y);
            for &(text, color) in parts {
                let count = text.chars().count();
                let visible = typed.saturating_sub(shown).min(count);
                if visible > 0 {
                    let part: String = text.chars().take(visible).collect();
                    ui.text_at(
                        x,
                        y,
                        &part,
                        TextStyle::new(color).with_attributes(Cell::BOLD),
                    );
                }
                shown += count;
                x += visible as i32;
                if visible < count {
                    cursor = cursor.or(Some((x, y)));
                }
            }
            if line == lines.len() - 1 {
                cursor = cursor.or(Some((x, y)));
            }
        }
        if let Some((x, y)) = cursor
            && (seconds * 2.0) as i32 % 2 == 0
        {
            ui.text_at(x, y, "_", TextStyle::new(CYAN).with_attributes(Cell::BOLD));
        }
        if wide {
            let y = i32::from(area.y + rows.saturating_sub(2));
            let x = text_x + 1 + i32::from(area.x);
            ui.text_at(x, y, ">", TextStyle::new(PINK).with_attributes(Cell::BOLD));
            ui.text_at(
                x + 2,
                y,
                "MOVE THE POINTER. CLICK.",
                TextStyle::new(grey(0.45)),
            );
        }
    }
}

impl Hero {
    /// How much of each cell the name covers, 0 to 1, in a space `columns` by `rows`: drawn
    /// once in the built-in pixel font, four by eight pixels a cell.
    fn title_ink(&mut self, columns: u16, rows: u16) -> &[f32] {
        let size = (columns, rows);
        if self.title.as_ref().map(|(for_size, _)| *for_size) != Some(size) {
            let (width, height) = (u32::from(columns) * 4, u32::from(rows) * 8);
            let mut ink = vec![0.0; usize::from(columns) * usize::from(rows)];
            if let Ok(mut buffer) = PixelBuffer::new(width.max(1), height.max(1)) {
                let font = Font::pixel();
                let mut text_size = height as f32;
                while text_size > 7.0
                    && font
                        .measure("TRend", &trend_text::TextStyle::new(text_size, [0; 4]))
                        .width
                        > width as f32
                {
                    text_size -= 1.0;
                }
                let style = trend_text::TextStyle::new(text_size, [255, 255, 255, 255]);
                draw_text(&mut buffer.view_mut(), 0.0, 0.0, "TRend", &font, &style);
                let bytes = buffer.pixels();
                for row in 0..u32::from(rows) {
                    for column in 0..u32::from(columns) {
                        let mut sum = 0u32;
                        for y in row * 8..row * 8 + 8 {
                            for x in column * 4..column * 4 + 4 {
                                sum += u32::from(bytes[((y * width + x) * 4) as usize]);
                            }
                        }
                        ink[(row * u32::from(columns) + column) as usize] =
                            sum as f32 / (32.0 * 255.0);
                    }
                }
            }
            self.title = Some((size, ink));
        }
        self.title.as_ref().map_or(&[], |(_, ink)| ink.as_slice())
    }
}
