//! Now and then a skull drops down the screen and bounces along the bottom, leaving copies of
//! itself spaced out along its path, like the cards at the end of an old card game. The copies
//! stay a moment, then dissolve a character at a time, the oldest copy first and the newest
//! last. Between skulls the screen is empty, and see-through.

use std::f32::consts::PI;

use trend::{CellFrame, Color};
use trend_ui::Ui;

use super::Scene;
use super::dots::blank;
use super::hero::PINK;
use super::skull::{Pose, Skull, cell_glyph, grey, hash};
use crate::Dyn;

/// Rows a second a second, pulling the skull down.
const GRAVITY: f32 = 55.0;
/// How much of its speed it keeps at each bounce.
const BOUNCE: f32 = 0.72;
/// How far it goes between copies, in skull widths.
const SPACING: f32 = 1.2;
/// How long a copy stays whole, how long after the one before it a copy may start to go, and
/// how long it takes to dissolve, in seconds.
const HOLD: f32 = 1.6;
const STAGGER: f32 = 0.45;
const DISSOLVE: f32 = 1.6;

struct Flyer {
    /// The top left corner, in cells, and cells a second.
    x: f32,
    y: f32,
    across: f32,
    down: f32,
    born: f32,
    spin: f32,
    hit: f32,
    copied: Option<(f32, f32)>,
    tint: bool,
}

/// A copy left behind: its cells (where, what, how bright; a blank covers what is under it),
/// and when it starts to dissolve.
struct Copy {
    cells: Vec<(i32, i32, char, f32)>,
    fades: f32,
    tint: bool,
    seed: i32,
}

pub struct Drop {
    skull: Skull,
    frame: CellFrame,
    flyer: Option<Flyer>,
    copies: Vec<Copy>,
    next: f32,
    thrown: i32,
    last: f32,
}

impl Drop {
    pub fn new() -> Self {
        Self {
            skull: Skull::new(),
            frame: CellFrame::default(),
            flyer: None,
            copies: Vec::new(),
            next: 3.0,
            thrown: 0,
            last: 0.0,
        }
    }

    /// The skull in `pose`, `tall` rows high, as cells inside its outline at `(left, top)`:
    /// characters where it is lit, blanks where it is dark.
    fn picture(
        &mut self,
        pose: Pose,
        tall: u16,
        left: i32,
        top: i32,
        seconds: f32,
    ) -> Vec<(i32, i32, char, f32)> {
        let wide = tall * 2;
        let light = self.skull.light(pose, wide, tall);
        let mut cells = Vec::new();
        for row in 0..usize::from(tall) {
            let line = &light[row * usize::from(wide)..(row + 1) * usize::from(wide)];
            let inside = |value: f32| value * 1.2 >= 0.1;
            let Some(first) = line.iter().position(|&value| inside(value)) else {
                continue;
            };
            let last = line
                .iter()
                .rposition(|&value| inside(value))
                .unwrap_or(first);
            for (column, &value) in line.iter().enumerate().take(last + 1).skip(first) {
                let lit = (value * 1.2).min(1.0);
                let (x, y) = (left + column as i32, top + row as i32);
                if lit < 0.14 {
                    cells.push((x, y, ' ', 0.0));
                } else {
                    let (glyph, bright) = cell_glyph(lit, x, y, seconds);
                    cells.push((x, y, glyph, 0.2 + 0.8 * bright));
                }
            }
        }
        cells
    }
}

impl Scene for Drop {
    fn see_through(&self) -> bool {
        true
    }

    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        let (columns, rows) = (area.width, area.height);
        let step = (seconds - self.last).clamp(0.0, 0.1);
        self.last = seconds;
        let tall = (f32::from(rows) * 0.28).clamp(6.0, 14.0) as u16;
        let wide = f32::from(tall * 2);

        // Now and then a skull drops in from the top.
        if self.flyer.is_none() && seconds >= self.next {
            let n = self.thrown;
            self.thrown += 1;
            let direction = if hash(n, 1, 21) < 0.5 { 1.0 } else { -1.0 };
            self.flyer = Some(Flyer {
                x: f32::from(columns) * (0.15 + 0.7 * hash(n, 2, 21)) - wide / 2.0,
                y: -f32::from(tall),
                across: direction * (9.0 + 8.0 * hash(n, 3, 21)),
                down: 0.0,
                born: seconds,
                spin: direction * (1.0 + 1.5 * hash(n, 4, 21)),
                hit: -10.0,
                copied: None,
                tint: n % 4 == 3,
            });
        }

        // [snippet:drop]
        // It falls, bounces along the bottom and leaves by a side, leaving a copy of itself
        // every so far.
        let mut live = None;
        if let Some(flyer) = &mut self.flyer {
            flyer.down += GRAVITY * step;
            flyer.x += flyer.across * step;
            flyer.y += flyer.down * step;
            let floor = f32::from(rows) - f32::from(tall);
            if flyer.y > floor {
                flyer.y = floor;
                flyer.down = -flyer.down.abs() * BOUNCE;
                flyer.hit = seconds;
            }
            let age = seconds - flyer.born;
            let pose = Pose {
                jaw: if seconds - flyer.hit < 0.3 {
                    0.42
                } else {
                    0.04 + 0.12 * (PI * seconds * 5.0).sin().abs()
                },
                yaw: flyer.spin * age,
                pitch: 0.12 * (age * 2.5).sin(),
                roll: 0.18 * (age * 1.8).sin(),
                ..Pose::default()
            };
            let gone = flyer
                .copied
                .map_or(f32::MAX, |(x, y)| (flyer.x - x).hypot(2.0 * (flyer.y - y)));
            let copy = gone >= wide * SPACING;
            if copy {
                flyer.copied = Some((flyer.x, flyer.y));
            }
            let place = (flyer.x.round() as i32, flyer.y.round() as i32, flyer.tint);
            if flyer.x > f32::from(columns) + 1.0 || flyer.x + wide < -1.0 {
                self.flyer = None;
                self.next = seconds + 12.0 + 12.0 * hash(self.thrown, 5, 21);
            } else {
                live = Some((pose, place, copy));
            }
        }
        let mut on_top = None;
        if let Some((pose, (left, top, tint), copy)) = live {
            let cells = self.picture(pose, tall, left, top, seconds);
            if copy {
                // A copy starts to go after it has stayed a while, and never before the one
                // left before it: the oldest go first.
                let after = self.copies.last().map_or(0.0, |copy| copy.fades + STAGGER);
                self.copies.push(Copy {
                    cells: cells.clone(),
                    fades: (seconds + HOLD).max(after),
                    tint,
                    seed: self.thrown * 64 + self.copies.len() as i32,
                });
            }
            on_top = Some((cells, tint));
        }
        // [/snippet]
        self.copies.retain(|copy| seconds < copy.fades + DISSOLVE);

        self.frame.resize(columns, rows).ok();
        blank(&mut self.frame, true);
        let mut paint = |cells: &[(i32, i32, char, f32)],
                         tint: bool,
                         keep: &dyn Fn(i32, i32) -> Option<f32>| {
            for &(x, y, glyph, bright) in cells {
                if x < 0 || y < 0 || x >= i32::from(columns) || y >= i32::from(rows) {
                    continue;
                }
                let Some(dim) = keep(x, y) else {
                    continue;
                };
                let cell =
                    &mut self.frame.cells_mut()[y as usize * usize::from(columns) + x as usize];
                cell.glyph = glyph as u32;
                let level = bright * dim;
                cell.foreground = if tint && glyph != ' ' {
                    Color::rgb(
                        (f32::from(PINK.red) * (0.2 + 0.8 * level)) as u8,
                        (f32::from(PINK.green) * (0.2 + 0.8 * level)) as u8,
                        (f32::from(PINK.blue) * (0.2 + 0.8 * level)) as u8,
                    )
                } else {
                    grey(0.05 + 0.95 * level)
                };
            }
        };
        // Copies, oldest first, so each covers the ones before it; each dissolving a
        // character at a time once its turn comes.
        for copy in &self.copies {
            let progress = ((seconds - copy.fades) / DISSOLVE).clamp(0.0, 1.0);
            let seed = copy.seed;
            paint(&copy.cells, copy.tint, &|x, y| {
                let gone = hash(x, y, seed) < progress;
                (!gone).then_some(0.75 * (1.0 - 0.5 * progress))
            });
        }
        if let Some((cells, tint)) = on_top {
            paint(&cells, tint, &|_, _| Some(1.0));
        }
        ui.cells(i32::from(area.x), i32::from(area.y), &self.frame);
    }
}
