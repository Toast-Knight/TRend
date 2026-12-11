//! A background: skulls thrown across the screen bounce along the bottom and leave whole copies
//! of themselves behind, spaced out along the path, like the cards at the end of an old card
//! game. Each copy covers the ones under it, so they pile up like cards. The copies fade slowly
//! and the moving skull is drawn on top every frame.

use std::f32::consts::PI;

use trend::{CellFrame, Color};
use trend_ui::Ui;

use super::Scene;
use super::hero::{CYAN, PINK};
use super::skull::{Pose, Skull, cell_glyph, grey, hash};
use crate::Dyn;

/// Rows a second a second, pulling skulls down.
const GRAVITY: f32 = 60.0;
/// How much of its speed a skull keeps when it hits the bottom.
const BOUNCE: f32 = 0.78;
/// How many skulls can be in the air at once.
const MOST: usize = 3;
/// How far a skull goes between the copies it leaves, as a share of its width.
const SPACING: f32 = 1.05;
/// Seconds for the copies to fade to almost nothing.
const FADE: f32 = 14.0;

struct Flyer {
    /// The top left corner, in cells.
    x: f32,
    y: f32,
    /// Columns and rows a second.
    across: f32,
    down: f32,
    born: f32,
    /// Radians a second it turns while it flies.
    spin: f32,
    tint: u8,
    /// When it last hit the bottom: it screams.
    hit: f32,
    /// Where it left its last copy.
    copied: Option<(f32, f32)>,
}

pub struct Bounce {
    skull: Skull,
    size: (u16, u16),
    /// The copies left behind: each cell's character, how bright (fading), and its colour (0
    /// white, 1 pink, 2 cyan).
    glyphs: Vec<char>,
    light: Vec<f32>,
    tints: Vec<u8>,
    flyers: Vec<Flyer>,
    thrown: u32,
    next: f32,
    last: f32,
    frame: CellFrame,
}

/// One skull drawn into cells: each cell inside its outline, with the character and brightness
/// it shows (a blank where the skull is dark, which still covers what is under it).
struct Picture {
    wide: u16,
    cells: Vec<Option<(char, f32)>>,
}

impl Bounce {
    pub fn new() -> Self {
        Self {
            skull: Skull::new(),
            size: (0, 0),
            glyphs: Vec::new(),
            light: Vec::new(),
            tints: Vec::new(),
            flyers: Vec::new(),
            thrown: 0,
            next: 0.3,
            last: 0.0,
            frame: CellFrame::default(),
        }
    }

    /// Throws a skull from near the top, to the left or right.
    fn throw(&mut self, columns: u16, wide: u16, seconds: f32) {
        let n = self.thrown as i32;
        self.thrown += 1;
        let direction = if hash(n, 4, 0) < 0.5 { 1.0 } else { -1.0 };
        self.flyers.push(Flyer {
            x: f32::from(columns) * (0.15 + 0.7 * hash(n, 5, 0)) - f32::from(wide) / 2.0,
            y: -2.0,
            across: direction * (14.0 + 14.0 * hash(n, 1, 0)),
            down: -6.0 * hash(n, 2, 0),
            born: seconds,
            spin: direction * (1.2 + 1.6 * hash(n, 3, 0)),
            tint: match self.thrown % 6 {
                2 => 1,
                5 => 2,
                _ => 0,
            },
            hit: -10.0,
            copied: None,
        });
        if self.flyers.len() > MOST {
            self.flyers.remove(0);
        }
    }

    /// The skull in `pose`, `wide` by `tall` cells.
    fn picture(&mut self, pose: Pose, wide: u16, tall: u16, seconds: f32) -> Picture {
        let light = self.skull.light(pose, wide, tall);
        let mut cells = vec![None; usize::from(wide) * usize::from(tall)];
        for row in 0..usize::from(tall) {
            let line = &light[row * usize::from(wide)..(row + 1) * usize::from(wide)];
            // Inside the outline: from the first lit cell of the row to the last.
            let Some(first) = line.iter().position(|&value| value * 1.2 >= 0.1) else {
                continue;
            };
            let last = line
                .iter()
                .rposition(|&value| value * 1.2 >= 0.1)
                .unwrap_or(first);
            for (column, &value) in line.iter().enumerate().take(last + 1).skip(first) {
                let lit = (value * 1.2).min(1.0);
                cells[row * usize::from(wide) + column] = Some(if lit < 0.1 {
                    (' ', 0.0)
                } else {
                    let (glyph, bright) = cell_glyph(lit, column as i32, row as i32, seconds);
                    (glyph, 0.15 + 0.85 * bright)
                });
            }
        }
        Picture { wide, cells }
    }
}

impl Scene for Bounce {
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        let (columns, rows) = (area.width, area.height);
        let step = (seconds - self.last).clamp(0.0, 0.1);
        self.last = seconds;
        if self.size != (columns, rows) {
            self.size = (columns, rows);
            let count = usize::from(columns) * usize::from(rows);
            self.glyphs = vec![' '; count];
            self.light = vec![0.0; count];
            self.tints = vec![0; count];
        }
        let tall = (f32::from(rows) * 0.32).clamp(6.0, 18.0) as u16;
        let wide = tall * 2;
        if self.flyers.is_empty() && seconds >= self.next {
            self.throw(columns, wide, seconds);
        }

        // The copies fade.
        let fade = (-step * 3.0 / FADE).exp();
        for light in &mut self.light {
            *light *= fade;
        }

        // [snippet:bounce]
        // Each skull falls, bounces along the bottom and flies off a side. Every so far it
        // leaves a whole copy of itself, which covers the copies under it.
        let floor = f32::from(rows);
        let mut moving = Vec::new();
        let mut index = 0;
        while index < self.flyers.len() {
            let flyer = &mut self.flyers[index];
            flyer.down += GRAVITY * step;
            flyer.x += flyer.across * step;
            flyer.y += flyer.down * step;
            if flyer.y + f32::from(tall) > floor {
                flyer.y = floor - f32::from(tall);
                flyer.down = -flyer.down.abs() * BOUNCE;
                flyer.hit = seconds;
            }
            if flyer.x > f32::from(columns) + 1.0 || flyer.x + f32::from(wide) < -1.0 {
                self.flyers.remove(index);
                self.next = seconds + 0.8 + 1.5 * hash(self.thrown as i32, 6, 0);
                continue;
            }
            let age = seconds - flyer.born;
            let pose = Pose {
                jaw: if seconds - flyer.hit < 0.35 {
                    0.45
                } else {
                    0.04 + 0.14 * (PI * seconds * 6.0).sin().abs()
                },
                yaw: flyer.spin * age,
                pitch: 0.15 * (age * 3.0).sin(),
                roll: 0.2 * (age * 2.0).sin(),
                ..Pose::default()
            };
            // Distance in cell widths: a row is two widths tall.
            let gone = flyer.copied.map_or(f32::MAX, |(x, y)| {
                ((flyer.x - x).powi(2) + (2.0 * (flyer.y - y)).powi(2)).sqrt()
            });
            let copy = gone >= f32::from(wide) * SPACING;
            if copy {
                flyer.copied = Some((flyer.x, flyer.y));
            }
            let place = (flyer.x.round() as i32, flyer.y.round() as i32, flyer.tint);
            moving.push((pose, place, copy));
            index += 1;
        }
        let mut on_top = Vec::new();
        for (pose, (left, top, tint), copy) in moving {
            let picture = self.picture(pose, wide, tall, seconds);
            if copy {
                for (at, cell) in picture.cells.iter().enumerate() {
                    let Some((glyph, bright)) = *cell else {
                        continue;
                    };
                    let x = left + (at % usize::from(picture.wide)) as i32;
                    let y = top + (at / usize::from(picture.wide)) as i32;
                    if x < 0 || y < 0 || x >= i32::from(columns) || y >= i32::from(rows) {
                        continue;
                    }
                    let cell = (y * i32::from(columns) + x) as usize;
                    self.glyphs[cell] = glyph;
                    self.light[cell] = bright;
                    self.tints[cell] = tint;
                }
            }
            on_top.push((picture, left, top, tint));
        }
        // [/snippet]

        self.frame.resize(columns, rows).ok();
        for (cell, ((glyph, light), tint)) in self
            .frame
            .cells_mut()
            .iter_mut()
            .zip(self.glyphs.iter().zip(&self.light).zip(&self.tints))
        {
            cell.background = Color::rgb(0, 0, 0);
            cell.attributes = 0;
            if *light < 0.04 {
                cell.glyph = ' ' as u32;
                cell.foreground = grey(0.0);
            } else {
                cell.glyph = *glyph as u32;
                cell.foreground = shade(*tint, *light * 0.7);
            }
        }
        // The skulls in the air, at full brightness, over their copies.
        for (picture, left, top, tint) in on_top {
            for (at, cell) in picture.cells.iter().enumerate() {
                let Some((glyph, bright)) = *cell else {
                    continue;
                };
                let x = left + (at % usize::from(picture.wide)) as i32;
                let y = top + (at / usize::from(picture.wide)) as i32;
                if x < 0 || y < 0 || x >= i32::from(columns) || y >= i32::from(rows) {
                    continue;
                }
                let target = &mut self.frame.cells_mut()[(y * i32::from(columns) + x) as usize];
                target.glyph = glyph as u32;
                target.foreground = shade(tint, bright);
            }
        }
        ui.cells(i32::from(area.x), i32::from(area.y), &self.frame);
    }
}

/// A skull's colour at `light` (0 to 1): grey, or dimmed pink or cyan.
fn shade(tint: u8, light: f32) -> Color {
    let dim = |color: Color| {
        let scale = |value: u8| (f32::from(value) * (0.12 + 0.88 * light)) as u8;
        Color::rgb(scale(color.red), scale(color.green), scale(color.blue))
    };
    match tint {
        1 => dim(PINK),
        2 => dim(CYAN),
        _ => grey(0.06 + 0.94 * light),
    }
}
