//! The top of the page: a moving picture behind the name, lit by the pointer.

use trend::Color;
use trend::text::TextStyle;
use trend_term::MouseAction;
use trend_text::{Font, draw_text};
use trend_ui::{Align, Ease, Motion, Side, Ui};

use super::{Scene, mix};
use crate::Dyn;

#[derive(Default)]
pub struct Hero {
    /// The pointer, in cells, once it has been over the picture.
    pointer: Option<(f32, f32)>,
    /// Rings sent out by clicks: where, and when.
    ripples: Vec<(f32, f32, f32)>,
}

impl Scene for Hero {
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        for input in ui.mouse(area, "hero") {
            self.pointer = Some((input.x, input.y));
            if matches!(input.action, MouseAction::Down(_)) {
                self.ripples.push((input.x, input.y, seconds));
            }
        }
        self.ripples.retain(|ripple| seconds - ripple.2 < 2.5);
        let (cell_x, cell_y) = ui.cell_pixels();
        let light = self
            .pointer
            .map(|(x, y)| (x * cell_x as f32, y * cell_y as f32));
        let ripples: Vec<(f32, f32, f32)> = self
            .ripples
            .iter()
            .map(|&(x, y, at)| (x * cell_x as f32, y * cell_y as f32, seconds - at))
            .collect();
        // [snippet:hero]
        // Every pixel of the screen, worked out each frame: TRend turns them into cells.
        ui.backdrop(|mut pixels| {
            let (width, height) = (pixels.width() as f32, pixels.height() as f32);
            let horizon = height * 0.58;
            for y in 0..pixels.height() {
                for (x, pixel) in pixels
                    .row_mut(y)
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    let (fx, fy) = (x as f32, y as f32);
                    let (u, v) = (fx / width, fy / height);
                    // A dark sky with slow cyan and magenta haze.
                    let haze = 0.5
                        + 0.5
                            * ((u * 4.0 + seconds * 0.25).sin() * (v * 6.0 - seconds * 0.2).cos());
                    let mut color = mix(
                        [3, 5, 9],
                        mix([0, 40, 60], [60, 0, 40], haze),
                        0.35 * (1.0 - v),
                    );
                    // A grid floor running away to the horizon.
                    if fy > horizon {
                        let depth = 40.0 / (fy - horizon + 0.5);
                        let across = (fx - width / 2.0) * depth / 40.0;
                        let along = depth * 4.0 + seconds * 1.5;
                        let line = |value: f32, thickness: f32| {
                            let distance = (value - value.round()).abs();
                            (1.0 - distance / thickness).max(0.0)
                        };
                        let near = ((fy - horizon) / (height - horizon)).clamp(0.0, 1.0);
                        let grid = line(across, 0.06 + 0.04 * near).max(line(along, 0.12));
                        color = mix(color, [0, 229, 255], grid * (0.25 + 0.75 * near));
                    }
                    // The pointer is a lamp.
                    if let Some((lx, ly)) = light {
                        let distance = ((fx - lx).powi(2) + (fy - ly).powi(2)).sqrt();
                        color = mix(
                            color,
                            [0, 229, 255],
                            (1.0 - distance / 70.0).max(0.0) * 0.45,
                        );
                    }
                    // Clicks send out rings.
                    for &(rx, ry, age) in &ripples {
                        let distance = ((fx - rx).powi(2) + (fy - ry).powi(2)).sqrt();
                        let ring = (1.0 - (distance - age * 120.0).abs() / 5.0).max(0.0);
                        color = mix(color, [255, 42, 109], ring * (1.0 - age / 2.5));
                    }
                    pixel.copy_from_slice(&[color[0], color[1], color[2], 255]);
                }
            }
            // The name, in the built-in pixel font, dropping in with a bounce, split into
            // magenta and cyan at its edges.
            let font = Font::pixel();
            let size = title_size(width, height);
            let ink = trend_text::TextStyle::new(size, [245, 252, 255, 255]);
            let left = ((width - font.measure("TRend", &ink).width) / 2.0).round();
            let drop = Ease::Overshoot.at((seconds / 1.2).min(1.0));
            let top = height * 0.16 * drop - height * 0.4 * (1.0 - drop);
            let split = (size / 24.0).max(1.0).round();
            let magenta = trend_text::TextStyle::new(size, [255, 42, 109, 220]);
            let cyan = trend_text::TextStyle::new(size, [0, 229, 255, 220]);
            draw_text(&mut pixels, left - split, top, "TRend", &font, &magenta);
            draw_text(&mut pixels, left + split, top, "TRend", &font, &cyan);
            draw_text(&mut pixels, left, top, "TRend", &font, &ink);
            // Now and then a few rows tear sideways, for a moment.
            let beat = (seconds * 3.0) as u32;
            let hash = beat.wrapping_mul(2_654_435_761) >> 16;
            if hash.is_multiple_of(7) {
                let band = (hash % pixels.height().max(1)) as usize;
                let tall = 1 + (hash / 7 % 3) as usize;
                let shift = 2 + (hash / 3 % 6) as usize;
                for y in band..(band + tall).min(pixels.height() as usize) {
                    let row = pixels.row_mut(y as u32);
                    let shift = (shift * 4).min(row.len());
                    row.rotate_right(shift);
                }
            }
        });
        // [/snippet]
        let title_bottom = {
            let (across, down) = ui.cell_pixels();
            let (width, height) = (
                f32::from(area.width) * across as f32,
                f32::from(area.height) * down as f32,
            );
            ((height * 0.18 + title_size(width, height) * 0.95) / down as f32).ceil() as u16 + 1
        };
        let tagline = if area.width >= 64 {
            "// PIXELS, 3D AND INTERFACES IN ANY TERMINAL. IN RUST."
        } else {
            "// PIXELS, 3D, INTERFACES. IN RUST."
        };
        let line = area.row(title_bottom.min(area.bottom().saturating_sub(3)));
        ui.entering(
            "tagline",
            Motion::slide(Side::Bottom).with_fade().lasting(700),
            line,
            |ui| {
                let style =
                    TextStyle::new(Color::rgb(0, 229, 255)).with_attributes(trend::Cell::BOLD);
                ui.text_aligned(line, tagline, style, Align::Center);
            },
        );
        let hint = area.row(area.bottom().saturating_sub(1));
        ui.text_aligned(
            hint,
            "> MOVE THE POINTER OVER IT. CLICK.",
            TextStyle::new(Color::rgb(255, 42, 109)),
            Align::Center,
        );
    }
}

/// The name's size in the pixel font: as large as fits 60% of the width and a third of the
/// height of a picture `width` by `height` pixels.
fn title_size(width: f32, height: f32) -> f32 {
    let font = Font::pixel();
    let mut size = (height * 0.36).max(7.0);
    while size > 7.0
        && font
            .measure("TRend", &trend_text::TextStyle::new(size, [0; 4]))
            .width
            > width * 0.6
    {
        size -= 1.0;
    }
    size
}
