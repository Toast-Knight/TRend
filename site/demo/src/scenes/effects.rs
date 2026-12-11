//! Old demo-scene effects, worked out pixel by pixel each frame, in any encoder.

use trend::text::TextStyle;
use trend::{Color, PixelViewMut};
use trend_ui::{Rect, Ui};

use super::{Scene, Style, mix, palette};
use crate::Dyn;

const EFFECTS: [&str; 4] = ["Fire", "Tunnel", "Metaballs", "Starfield"];

#[derive(Default)]
pub struct Effects {
    effect: usize,
    encoder: usize,
    /// The fire's heat, one value a pixel, kept between frames.
    heat: Vec<f32>,
    heat_size: (u32, u32),
    /// A small random number generator's state.
    seed: u32,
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

impl Scene for Effects {
    fn style(&self) -> Style {
        Style::ALL[self.encoder]
    }

    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        let effect = self.effect;
        ui.backdrop(|pixels| match effect {
            0 => self.fire(pixels),
            1 => tunnel(pixels, seconds),
            2 => metaballs(pixels, seconds),
            _ => starfield(pixels, seconds),
        });
        let bar = Rect::new(area.x, area.bottom().saturating_sub(1), area.width, 1);
        ui.fill(bar, Color::rgb(10, 10, 10));
        let mut bar = bar.inset_by(1, 0);
        ui.text(
            bar.take_left(8),
            "Effect",
            TextStyle::new(Color::rgb(150, 158, 170)),
        );
        ui.cycler(bar.take_left(16), "effect", &EFFECTS, &mut self.effect);
        bar.take_left(2);
        ui.text(
            bar.take_left(7),
            "Cells",
            TextStyle::new(Color::rgb(150, 158, 170)),
        );
        ui.cycler(
            bar.take_left(16),
            "encoder",
            &Style::LABELS,
            &mut self.encoder,
        );
    }
}
