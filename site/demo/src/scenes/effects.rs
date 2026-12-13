//! Old demo-scene effects, worked out pixel by pixel each frame, in any encoder, with a bad
//! signal to put them through.

use trend::color::luminance;
use trend::text::TextStyle;
use trend::{Cell, CellFrame, Color, PixelViewMut};
use trend_ui::{Rect, Ui};

use super::{Scene, Style, chance, mix, palette, tear};
use crate::Dyn;

const EFFECTS: [&str; 7] = [
    "Fire",
    "Tunnel",
    "Metaballs",
    "Starfield",
    "Plasma",
    "Rings",
    "Rain",
];
/// Rain is made of characters from the start, so it is not a picture for an encoder.
const RAIN: usize = 6;

/// What is done to the picture on its way to the screen.
const SIGNALS: [&str; 5] = ["Clean", "Torn", "Split", "Phosphor", "Amber"];
const TORN: usize = 1;
const SPLIT: usize = 2;
/// The inks of the last two signals: an old green screen and an amber one.
const INKS: [[u8; 3]; 2] = [[51, 255, 102], [255, 176, 0]];

pub struct Effects {
    effect: usize,
    encoder: usize,
    signal: usize,
    /// The rain's characters.
    rain: CellFrame,
    /// The fire's heat, one value a pixel, kept between frames.
    heat: Vec<f32>,
    heat_size: (u32, u32),
    /// A small random number generator's state.
    seed: u32,
}

impl Default for Effects {
    /// It opens on the fire, in ASCII, with its colours split.
    fn default() -> Self {
        Self {
            effect: 0,
            encoder: 5,
            signal: SPLIT,
            rain: CellFrame::default(),
            heat: Vec::new(),
            heat_size: (0, 0),
            seed: 0,
        }
    }
}

impl Effects {
    fn random(&mut self) -> f32 {
        // xorshift: plenty for flames.
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed % 10_000) as f32 / 10_000.0
    }

    fn fire(&mut self, mut pixels: PixelViewMut<'_>) {
        let (width, height) = (pixels.width(), pixels.height());
        if self.heat_size != (width, height) {
            self.heat = vec![0.0; (width * height) as usize];
            self.heat_size = (width, height);
            self.seed = 0x9E37_79B9;
        }
        let at = |x: u32, y: u32| (y * width + x) as usize;
        // New heat along the bottom row.
        for x in 0..width {
            let spark = self.random();
            self.heat[at(x, height - 1)] = if spark > 0.35 { 1.0 } else { spark };
        }
        // [snippet:fire]
        // Each pixel takes the heat of those below it, a little cooler.
        for y in 0..height - 1 {
            for x in 0..width {
                let below = |dx: i32| {
                    let nx = (x as i32 + dx).clamp(0, width as i32 - 1) as u32;
                    self.heat[at(nx, y + 1)]
                };
                let further = self.heat[at(x, (y + 2).min(height - 1))];
                let average = (below(-1) + below(0) + below(1) + further) / 4.0;
                self.heat[at(x, y)] = (average - 1.1 / height as f32).max(0.0);
            }
        }
        for y in 0..height {
            for x in 0..width {
                let heat = self.heat[at(x, y)];
                let color = if heat < 0.4 {
                    mix([0, 0, 0], [180, 20, 0], heat / 0.4)
                } else if heat < 0.75 {
                    mix([180, 20, 0], [255, 170, 0], (heat - 0.4) / 0.35)
                } else {
                    mix([255, 170, 0], [255, 255, 220], (heat - 0.75) / 0.25)
                };
                pixels.set(x as i32, y as i32, [color[0], color[1], color[2], 255]);
            }
        }
        // [/snippet]
    }
}

fn tunnel(mut pixels: PixelViewMut<'_>, seconds: f32) {
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    for y in 0..pixels.height() {
        for x in 0..pixels.width() {
            let (dx, dy) = (x as f32 - width / 2.0, (y as f32 - height / 2.0) * 1.0);
            let distance = (dx * dx + dy * dy).sqrt().max(1.0);
            let angle = dy.atan2(dx);
            let depth = 40.0 / distance + seconds * 0.8;
            let turn = angle / std::f32::consts::PI + seconds * 0.1;
            let checker = ((depth * 4.0).floor() as i32 + (turn * 8.0).floor() as i32) & 1;
            let base = palette(depth * 0.1);
            let shade = (distance / (width.min(height) * 0.5)).min(1.0);
            let color = mix(
                [0, 0, 0],
                base,
                shade * if checker == 0 { 1.0 } else { 0.55 },
            );
            pixels.set(x as i32, y as i32, [color[0], color[1], color[2], 255]);
        }
    }
}

fn metaballs(mut pixels: PixelViewMut<'_>, seconds: f32) {
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    let balls: Vec<(f32, f32)> = (0..5)
        .map(|index| {
            let phase = index as f32 * 1.7;
            (
                width * (0.5 + 0.35 * (seconds * 0.6 + phase).sin()),
                height * (0.5 + 0.35 * (seconds * 0.8 + phase * 1.3).cos()),
            )
        })
        .collect();
    let size = width.min(height) * 0.12;
    for y in 0..pixels.height() {
        for x in 0..pixels.width() {
            let field: f32 = balls
                .iter()
                .map(|&(bx, by)| {
                    size * size / ((x as f32 - bx).powi(2) + (y as f32 - by).powi(2) + 1.0)
                })
                .sum();
            let color = if field > 1.0 {
                mix(
                    palette(field * 0.05 + seconds * 0.05),
                    [255, 255, 255],
                    (field - 1.0) * 0.1,
                )
            } else {
                mix([6, 8, 14], [40, 20, 70], field)
            };
            pixels.set(x as i32, y as i32, [color[0], color[1], color[2], 255]);
        }
    }
}

fn starfield(mut pixels: PixelViewMut<'_>, seconds: f32) {
    pixels.clear([2, 3, 8, 255]);
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    for star in 0..400_u32 {
        // Each star's place comes from its number, so nothing needs keeping between frames.
        let hash = |n: u32| (n.wrapping_mul(2_654_435_761) >> 8) as f32 / 16_777_216.0;
        let (sx, sy) = (hash(star * 3 + 1) - 0.5, hash(star * 3 + 2) - 0.5);
        let depth = 1.0 - ((hash(star * 3 + 3) + seconds * 0.15) % 1.0);
        let (x, y) = (
            width / 2.0 + sx * width / depth * 0.5,
            height / 2.0 + sy * height / depth * 0.5,
        );
        let bright = ((1.0 - depth) * 255.0) as u8;
        let radius = if depth < 0.25 { 1 } else { 0 };
        pixels.fill_circle(
            x as i32,
            y as i32,
            radius,
            [bright, bright, bright.saturating_add(20), 255],
        );
    }
}

/// Four waves added up and run through the palette. `shape` is how many times wider than tall
/// the picture is, so the waves are as round on a wide screen as a square one.
fn plasma(mut pixels: PixelViewMut<'_>, seconds: f32, shape: f32) {
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    for y in 0..pixels.height() {
        for x in 0..pixels.width() {
            let v = (y as f32 + 0.5) / height * 2.0 - 1.0;
            let u = ((x as f32 + 0.5) / width * 2.0 - 1.0) * shape;
            let distance = (u * u + v * v).sqrt();
            let wave = (u * 3.1 + seconds).sin()
                + (v * 4.3 - seconds * 1.3).sin()
                + ((u + v) * 2.7 + seconds * 0.7).sin()
                + (distance * 6.0 - seconds * 1.9).sin();
            let light = 0.55 + 0.45 * (wave * 1.3).sin();
            let color = mix([0, 0, 0], palette(wave * 0.12 + seconds * 0.04), light);
            pixels.set(x as i32, y as i32, [color[0], color[1], color[2], 255]);
        }
    }
}

/// Rings opening from the middle, with a sweep going round them.
fn rings(mut pixels: PixelViewMut<'_>, seconds: f32, shape: f32) {
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    for y in 0..pixels.height() {
        for x in 0..pixels.width() {
            let v = (y as f32 + 0.5) / height * 2.0 - 1.0;
            let u = ((x as f32 + 0.5) / width * 2.0 - 1.0) * shape;
            let (distance, angle) = ((u * u + v * v).sqrt(), v.atan2(u));
            let ring = (distance * 9.0 - seconds * 2.2).sin().max(0.0);
            let sweep = 0.5 + 0.5 * (angle * 3.0 + seconds * 0.9).sin();
            let fade = (1.15 - distance * 0.3).clamp(0.25, 1.0);
            let color = mix(
                [0, 0, 0],
                mix(
                    [255, 255, 255],
                    palette(distance * 0.2 - seconds * 0.1),
                    0.35,
                ),
                ring * (0.3 + 0.7 * sweep) * fade,
            );
            pixels.set(x as i32, y as i32, [color[0], color[1], color[2], 255]);
        }
    }
}

/// Rain made of characters: each column has drops falling at its own pace, bright at the head
/// and fading behind it. The characters change as they fall.
fn rain(cells: &mut CellFrame, seconds: f32) {
    const GLYPHS: &[u8] = b"01<>[]{}/\\|=+-*#%&$@TREND";
    let (width, height) = (cells.width(), cells.height());
    let tall = f32::from(height);
    let tick = (seconds * 10.0) as u32;
    for row in 0..height {
        for column in 0..width {
            let lane = u32::from(column);
            let speed = 6.0 + chance(lane, 1) * 14.0;
            let length = 5.0 + chance(lane, 2) * (tall * 0.6);
            let gap = tall + length + chance(lane, 3) * tall;
            let head = (seconds * speed + chance(lane, 4) * gap).rem_euclid(gap) - length * 0.3;
            let behind = head - f32::from(row);
            let cell =
                &mut cells.cells_mut()[usize::from(row) * usize::from(width) + usize::from(column)];
            if !(0.0..length).contains(&behind) {
                *cell = Cell::default();
                continue;
            }
            let pick = chance(lane * 131 + u32::from(row), tick / 2 + lane) * GLYPHS.len() as f32;
            let glyph = char::from(GLYPHS[(pick as usize).min(GLYPHS.len() - 1)]);
            let fade = 1.0 - behind / length;
            let colour = if behind < 1.0 {
                [220, 255, 230]
            } else {
                mix([0, 40, 10], [40, 255, 110], fade)
            };
            *cell = Cell::with_glyph(
                glyph,
                Color::rgb(colour[0], colour[1], colour[2]),
                Color::DEFAULT,
            );
        }
    }
}

/// A bad signal, done to the pixels before they are made into cells. `cell` is how many
/// pixels a cell has across and down, so what tears is whole rows of cells.
fn distort(mut pixels: PixelViewMut<'_>, signal: usize, seconds: f32, cell: (u32, u32)) {
    let width = pixels.width() as usize;
    let (across, down) = (cell.0.max(1), cell.1.max(1));
    match signal {
        TORN => {
            // A few rows of cells slide sideways, differently eight times a second.
            let moment = (seconds * 8.0) as u32;
            for row in 0..pixels.height() / down {
                if chance(moment, row) > 0.14 {
                    continue;
                }
                let cells = 1 + (chance(moment + 7, row) * 8.0) as usize;
                let by = (cells * across as usize * 4).min(width.saturating_sub(1) * 4);
                for y in row * down..(row + 1) * down {
                    let line = &mut pixels.row_mut(y)[..width * 4];
                    if chance(moment + 3, row) > 0.5 {
                        line.rotate_left(by);
                    } else {
                        line.rotate_right(by);
                    }
                }
            }
        }
        SPLIT => {
            // Red pulled one way and blue the other, a cell or so: a tired tube.
            let shift = (across as usize).max(2).min(width / 2);
            let mut copy = vec![0_u8; width * 4];
            for y in 0..pixels.height() {
                let line = &mut pixels.row_mut(y)[..width * 4];
                copy.copy_from_slice(line);
                for x in 0..width {
                    line[x * 4] = copy[x.saturating_sub(shift) * 4];
                    line[x * 4 + 2] = copy[(x + shift).min(width - 1) * 4 + 2];
                }
            }
        }
        3 | 4 => {
            // One ink: how bright each pixel was, in green or amber.
            let ink = INKS[signal - 3];
            for y in 0..pixels.height() {
                for pixel in pixels.row_mut(y)[..width * 4].as_chunks_mut::<4>().0 {
                    let light = u16::from(luminance(Color::rgb(pixel[0], pixel[1], pixel[2])));
                    for (channel, full) in pixel.iter_mut().zip(ink) {
                        *channel = (u16::from(full) * light / 255) as u8;
                    }
                }
            }
        }
        _ => {}
    }
}

impl Scene for Effects {
    fn style(&self) -> Style {
        Style::ALL[self.encoder]
    }

    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        let (effect, signal) = (self.effect, self.signal);
        let cell = ui.cell_pixels();
        ui.backdrop(|mut pixels| {
            // How many times wider than tall the picture is: a cell is twice as tall as wide,
            // however many pixels the encoder splits it into.
            let shape = (pixels.width() * cell.1) as f32 / (2 * pixels.height() * cell.0) as f32;
            match effect {
                0 => self.fire(pixels.reborrow()),
                1 => tunnel(pixels.reborrow(), seconds),
                2 => metaballs(pixels.reborrow(), seconds),
                3 => starfield(pixels.reborrow(), seconds),
                4 => plasma(pixels.reborrow(), seconds, shape),
                5 => rings(pixels.reborrow(), seconds, shape),
                _ => pixels.clear([0, 0, 0, 255]),
            }
            if effect != RAIN {
                distort(pixels, signal, seconds, cell);
            }
        });
        if effect == RAIN {
            // The rain's characters go on as cells of their own, above the bar.
            let rows = area.height.saturating_sub(1);
            if rows > 0 && self.rain.resize(area.width, rows).is_ok() {
                rain(&mut self.rain, seconds);
                match signal {
                    TORN => tear(&mut self.rain, seconds),
                    3 | 4 => {
                        let ink = INKS[signal - 3];
                        for cell in self.rain.cells_mut() {
                            let light = u16::from(luminance(cell.foreground));
                            let shade = |full: u8| (u16::from(full) * light / 255) as u8;
                            cell.foreground =
                                Color::rgb(shade(ink[0]), shade(ink[1]), shade(ink[2]));
                        }
                    }
                    _ => {}
                }
                ui.cells(i32::from(area.x), i32::from(area.y), &self.rain);
            }
        }

        let bar = Rect::new(area.x, area.bottom().saturating_sub(1), area.width, 1);
        ui.fill(bar, Color::rgb(10, 10, 10));
        let mut bar = bar.inset_by(1, 0);
        // With room, each choice has its name beside it; on a narrow screen the three share
        // the row.
        let roomy = bar.width >= 72;
        let share = bar.width / 3;
        let choices: [(&str, &str, &[&str], &mut usize, u16); 3] = [
            ("Effect", "effect", &EFFECTS, &mut self.effect, 16),
            ("Cells", "encoder", &Style::LABELS, &mut self.encoder, 16),
            ("Signal", "signal", &SIGNALS, &mut self.signal, 14),
        ];
        for (label, name, options, value, width) in choices {
            if roomy {
                ui.text(
                    bar.take_left(label.len() as u16 + 2),
                    label,
                    TextStyle::new(Color::rgb(150, 158, 170)),
                );
                ui.cycler(bar.take_left(width), name, options, value);
                bar.take_left(2);
            } else {
                ui.cycler(bar.take_left(share), name, options, value);
            }
        }
    }
}
