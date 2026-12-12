//! A row of skulls at the foot of the page. They sing in turn, a wave running along the row, and
//! all turn to look at the pointer. A click makes them all scream at once.

use std::f32::consts::TAU;

use trend::{CellFrame, Color};
use trend_term::MouseAction;
use trend_ui::Ui;

use super::Scene;
use super::hero::PINK;
use super::skull::{Pose, Skull, cell_glyph, grey, hash};
use crate::Dyn;

pub struct Chorus {
    skull: Skull,
    pointer: Option<(f32, f32)>,
    /// Where each skull is looking (yaw, pitch), eased toward the pointer.
    looks: Vec<(f32, f32)>,
    scream: Option<f32>,
    /// The page asked them to breathe out a quote (signal 3); started on the next frame.
    exhale_asked: bool,
    exhale: Option<f32>,
    last: f32,
    frame: CellFrame,
    /// Each skull's light from its last render. Half the skulls are rendered each frame, in
    /// turn, which halves the work and still looks smooth.
    lights: Vec<Vec<f32>>,
    turn: usize,
}

impl Chorus {
    pub fn new() -> Self {
        Self {
            skull: Skull::new(),
            pointer: None,
            looks: Vec::new(),
            scream: None,
            exhale_asked: false,
            exhale: None,
            last: 0.0,
            frame: CellFrame::default(),
            lights: Vec::new(),
            turn: 0,
        }
    }
}

impl Scene for Chorus {
    fn signal(&mut self, code: u32, _values: [i32; 4]) {
        if code == 3 {
            self.exhale_asked = true;
        }
    }

    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        let (columns, rows) = (area.width, area.height);
        let step = (seconds - self.last).clamp(0.0, 0.1);
        self.last = seconds;
        for input in ui.mouse(area, "chorus") {
            self.pointer = Some((input.x, input.y));
            if matches!(input.action, MouseAction::Down(_)) {
                self.scream = Some(seconds);
            }
        }
        let screaming = self.scream.map(|at| seconds - at).filter(|age| *age < 1.2);
        if std::mem::take(&mut self.exhale_asked) {
            self.exhale = Some(seconds);
        }
        let exhaling = self.exhale.map(|at| seconds - at).filter(|age| *age < 1.8);

        // As many skulls as fit, each in a square space (a cell is twice as tall as wide).
        let tall = rows.max(1);
        let wide = tall * 2;
        let count = (columns / (wide + 2)).clamp(1, 9);
        let gap = (columns - count * wide) / (count + 1);
        self.looks.resize(usize::from(count), (0.0, 0.0));
        let cells = usize::from(wide) * usize::from(tall);
        if self.lights.len() != usize::from(count) || self.lights.iter().any(|l| l.len() != cells) {
            self.lights = vec![Vec::new(); usize::from(count)];
        }
        self.turn += 1;

        self.frame.resize(columns, rows).ok();
        for cell in self.frame.cells_mut() {
            cell.glyph = ' ' as u32;
            cell.foreground = grey(0.0);
            cell.background = Color::rgb(0, 0, 0);
            cell.attributes = 0;
        }
        for singer in 0..count {
            let left = gap + singer * (wide + gap);
            let centre = f32::from(left) + f32::from(wide) / 2.0;
            let phase = f32::from(singer) / f32::from(count);
            // The pointer, or a slow look around when there is none.
            let target = match self.pointer {
                Some((x, y)) => (
                    ((x - centre) / f32::from(columns) * 2.4).clamp(-0.8, 0.8),
                    ((y - f32::from(rows) * 0.5) / f32::from(rows) * 0.6).clamp(-0.3, 0.3),
                ),
                None => (0.35 * (TAU * (seconds / 9.0 + phase * 0.5)).sin(), 0.0),
            };
            let look = &mut self.looks[usize::from(singer)];
            let ease = 1.0 - (-step * (3.0 + 2.0 * phase)).exp();
            look.0 += (target.0 - look.0) * ease;
            look.1 += (target.1 - look.1) * ease;
            // A wave of singing runs along the row.
            let sing = (TAU * (seconds * 0.8 - phase)).sin().max(0.0).powi(2);
            let mut pose = Pose {
                jaw: 0.03 + 0.3 * sing,
                yaw: look.0,
                pitch: look.1 - 0.12 * sing,
                roll: 0.07 * (TAU * seconds * 0.5 + f32::from(singer)).sin(),
                y: 1.2 * sing,
                ..Pose::default()
            };
            if let Some(age) = exhaling {
                // Mouths open slowly and heads tip up, as the quote rises out of them.
                let open = (age / 0.5).min(1.0) * (1.0 - ((age - 1.2) / 0.6).clamp(0.0, 1.0));
                pose.jaw = pose.jaw.max(0.05 + 0.32 * open);
                pose.pitch -= 0.35 * open;
            }
            if let Some(age) = screaming {
                let open = (age / 0.15).min(1.0) * (1.0 - ((age - 0.9) / 0.3).clamp(0.0, 1.0));
                pose.jaw = 0.05 + 0.45 * open;
                pose.pitch -= 0.25 * open;
                pose.x += 0.5 * (seconds * 60.0 + f32::from(singer)).sin() * open;
            }
            let slot = usize::from(singer);
            if self.lights[slot].len() != cells || (self.turn + slot).is_multiple_of(2) {
                self.lights[slot] = self.skull.light(pose, wide, tall).to_vec();
            }
            let light = &self.lights[slot];
            for row in 0..i32::from(tall) {
                for column in 0..i32::from(wide) {
                    let lit = (light[(row * i32::from(wide) + column) as usize] * 1.2).min(1.0);
                    if lit < 0.1 {
                        continue;
                    }
                    let x = i32::from(left) + column;
                    let (glyph, bright) = cell_glyph(lit, x, row, seconds);
                    let color =
                        if screaming.is_some() && hash(x, row, (seconds * 12.0) as i32) < 0.3 {
                            PINK
                        } else {
                            grey(0.12 + 0.88 * bright)
                        };
                    if x >= 0 && x < i32::from(columns) {
                        let cell = &mut self.frame.cells_mut()
                            [row as usize * usize::from(columns) + x as usize];
                        cell.glyph = glyph as u32;
                        cell.foreground = color;
                    }
                }
            }
        }
        ui.cells(i32::from(area.x), i32::from(area.y), &self.frame);
    }
}
