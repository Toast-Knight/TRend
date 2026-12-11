//! Skulls thrown across the screen, bouncing along the bottom. The screen is never wiped: each
//! frame is stamped over the last, so every skull leaves a smear behind it, like the cards at the
//! end of an old card game. The smear fades slowly, so the screen never fills up for good.

use std::f32::consts::PI;

use trend::text::TextStyle;
use trend::{CellFrame, Color};
use trend_term::MouseAction;
use trend_ui::Ui;

use super::Scene;
use super::hero::{CYAN, PINK};
use super::skull::{Pose, RAMP, Skull, cell_glyph, grey, hash};
use crate::Dyn;

/// Rows a second a second, pulling skulls down.
const GRAVITY: f32 = 70.0;
/// How much of its speed a skull keeps when it hits the bottom.
const BOUNCE: f32 = 0.8;
/// How many skulls can be in the air at once.
const MOST: usize = 4;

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
}

pub struct Smear {
    skull: Skull,
    size: (u16, u16),
    /// What each cell shows: its character, how bright (fading), and its colour (0 white, 1
    /// pink, 2 cyan).
    glyphs: Vec<char>,
    light: Vec<f32>,
    tints: Vec<u8>,
    /// Whether each cell was stamped this frame: the rest is drawn dimmer, as the smear.
    fresh: Vec<bool>,
    flyers: Vec<Flyer>,
    thrown: u32,
    next: f32,
    last: f32,
    frame: CellFrame,
}

impl Smear {
    pub fn new() -> Self {
        Self {
            skull: Skull::new(),
            size: (0, 0),
            glyphs: Vec::new(),
            light: Vec::new(),
            tints: Vec::new(),
            fresh: Vec::new(),
            flyers: Vec::new(),
            thrown: 0,
            next: 0.4,
            last: 0.0,
            frame: CellFrame::default(),
        }
    }

    /// Throws a skull from `(x, y)` (cells), toward `direction` (1 right, -1 left).
    fn throw(&mut self, x: f32, y: f32, direction: f32, seconds: f32) {
        let n = self.thrown as i32;
        self.thrown += 1;
        self.flyers.push(Flyer {
            x,
            y,
            across: direction * (16.0 + 16.0 * hash(n, 1, 0)),
            down: -4.0 - 10.0 * hash(n, 2, 0),
            born: seconds,
            spin: direction * (1.5 + 2.0 * hash(n, 3, 0)),
            tint: match self.thrown % 7 {
                3 => 1,
                6 => 2,
                _ => 0,
            },
            hit: -10.0,
        });
        if self.flyers.len() > MOST {
            self.flyers.remove(0);
        }
    }
}

impl Scene for Smear {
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
            self.fresh = vec![false; count];
        }
        self.fresh.fill(false);
        let tall = (f32::from(rows) * 0.42).clamp(5.0, 14.0) as u16;
        let wide = tall * 2;

        // A click throws one from the pointer, away from the nearer side.
        for input in ui.mouse(area, "smear") {
            if matches!(input.action, MouseAction::Down(_)) {
                let direction = if input.x < f32::from(columns) / 2.0 {
                    1.0
                } else {
                    -1.0
                };
                let (x, y) = (
                    input.x - f32::from(wide) / 2.0,
                    input.y - f32::from(tall) / 2.0,
                );
                self.throw(x, y, direction, seconds);
            }
        }
        // And one is thrown now and then by itself, from near the top.
        if self.flyers.is_empty() && seconds >= self.next {
            let n = self.thrown as i32;
            let direction = if hash(n, 4, 0) < 0.5 { 1.0 } else { -1.0 };
            let x = f32::from(columns) * (0.2 + 0.6 * hash(n, 5, 0)) - f32::from(wide) / 2.0;
            self.throw(x, 0.0, direction, seconds);
        }

        // The old smear fades.
        let fade = (-step / 9.0).exp();
        for light in &mut self.light {
            *light *= fade;
        }

        // [snippet:smear]
        // Each skull falls, bounces along the bottom and flies off a side, stamped where it
        // is every frame over what was there.
        let floor = f32::from(rows);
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
                self.next = seconds + 0.6;
                continue;
            }
            let age = seconds - flyer.born;
            let screaming = seconds - flyer.hit < 0.35;
            let pose = Pose {
                jaw: if screaming {
                    0.45
                } else {
                    0.04 + 0.14 * (PI * seconds * 6.0).sin().abs()
                },
                yaw: flyer.spin * age,
                pitch: 0.15 * (age * 3.0).sin(),
                roll: 0.2 * (age * 2.0).sin(),
                ..Pose::default()
            };
            let (left, top, tint) = (flyer.x.round() as i32, flyer.y.round() as i32, flyer.tint);
            let light = self.skull.light(pose, wide, tall);
            let lit = |column: i32, row: i32| {
                if column < 0 || row < 0 || column >= i32::from(wide) || row >= i32::from(tall) {
                    0.0
                } else {
                    light[(row * i32::from(wide) + column) as usize] * 1.2
                }
            };
            for row in 0..i32::from(tall) {
                for column in 0..i32::from(wide) {
                    let here = lit(column, row);
                    if here < 0.1 {
                        continue;
                    }
                    let (x, y) = (left + column, top + row);
                    if x < 0 || y < 0 || x >= i32::from(columns) || y >= i32::from(rows) {
                        continue;
                    }
                    // The outline is a thin line, so the smear shows every stamp's edge.
                    let edge = [(0, 1), (0, -1), (1, 0), (-1, 0)]
                        .iter()
                        .any(|(dx, dy)| lit(column + dx, row + dy) < 0.1);
                    let (glyph, bright) = if edge {
                        let pick = 0.1 + 0.25 * hash(x, y, (seconds * 10.0) as i32);
                        (RAMP[((RAMP.len() - 1) as f32 * pick) as usize] as char, 0.9)
                    } else {
                        let (glyph, bright) = cell_glyph(here.min(1.0), column, row, seconds);
                        (glyph, 0.2 + 0.8 * bright)
                    };
                    let cell = (y * i32::from(columns) + x) as usize;
                    self.glyphs[cell] = glyph;
                    self.light[cell] = bright;
                    self.tints[cell] = tint;
                    self.fresh[cell] = true;
                }
            }
            index += 1;
        }
        // [/snippet]

        self.frame.resize(columns, rows).ok();
        for (cell, (((glyph, light), tint), fresh)) in self.frame.cells_mut().iter_mut().zip(
            self.glyphs
                .iter()
                .zip(&self.light)
                .zip(&self.tints)
                .zip(&self.fresh),
        ) {
            let light = &if *fresh { *light } else { *light * 0.5 };
            cell.background = Color::rgb(0, 0, 0);
            cell.attributes = 0;
            if *light < 0.05 {
                cell.glyph = ' ' as u32;
                cell.foreground = grey(0.0);
                continue;
            }
            cell.glyph = *glyph as u32;
            cell.foreground = match tint {
                1 => dim(PINK, *light),
                2 => dim(CYAN, *light),
                _ => grey(0.08 + 0.92 * light),
            };
        }
        ui.cells(i32::from(area.x), i32::from(area.y), &self.frame);
        ui.text_at(
            i32::from(area.x) + 1,
            i32::from(area.y),
            "> CLICK TO THROW ANOTHER",
            TextStyle::new(grey(0.4)),
        );
    }
}

fn dim(color: Color, light: f32) -> Color {
    let scale = |value: u8| (f32::from(value) * (0.15 + 0.85 * light)) as u8;
    Color::rgb(scale(color.red), scale(color.green), scale(color.blue))
}
