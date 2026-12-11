//! The top of the page: a moving picture behind the name, lit by the pointer.

use trend::Color;
use trend::text::TextStyle;
use trend_term::MouseAction;
use trend_text::{Font, draw_text};
use trend_ui::{Align, Ease, Motion, Side, Ui};

use super::{Scene, mix, palette};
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
            for y in 0..pixels.height() {
                for (x, pixel) in pixels
                    .row_mut(y)
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    let (u, v) = (x as f32 / width, y as f32 / height);
                    // Slow waves of colour, darker towards the bottom.
                    let wave = (u * 5.0 + seconds * 0.4).sin()
                        + (v * 7.0 - seconds * 0.3).cos()
                        + ((u + v) * 4.0 + seconds * 0.5).sin();
                    let mut color = palette(wave * 0.12 + seconds * 0.03);
                    color = mix([8, 10, 18], color, 0.35 + 0.25 * (1.0 - v));
                    // The pointer is a lamp.
                    if let Some((lx, ly)) = light {
                        let distance = ((x as f32 - lx).powi(2) + (y as f32 - ly).powi(2)).sqrt();
                        color = mix(
                            color,
                            [255, 240, 210],
                            (1.0 - distance / 90.0).max(0.0) * 0.6,
                        );
                    }
                    // Clicks send out rings.
                    for &(rx, ry, age) in &ripples {
                        let distance = ((x as f32 - rx).powi(2) + (y as f32 - ry).powi(2)).sqrt();
                        let ring = (1.0 - (distance - age * 120.0).abs() / 6.0).max(0.0);
                        color = mix(color, [255, 255, 255], ring * (1.0 - age / 2.5));
                    }
                    pixel.copy_from_slice(&[color[0], color[1], color[2], 255]);
                }
            }
            // The name, in the built-in pixel font, dropping in with a bounce.
            let font = Font::pixel();
            let size = title_size(width, height);
            let measure = |style: &trend_text::TextStyle| font.measure("TRend", style).width;
            let drop = Ease::Overshoot.at((seconds / 1.2).min(1.0));
            let top = height * 0.18 * drop - height * 0.4 * (1.0 - drop);
            let ink = trend_text::TextStyle::new(size, [255, 252, 240, 255]);
            let left = ((width - measure(&ink)) / 2.0).round();
            let shadow = trend_text::TextStyle::new(size, [0, 0, 0, 150]);
            let offset = (size / 20.0).max(1.0).round();
            draw_text(
                &mut pixels,
                left + offset,
                top + offset,
                "TRend",
                &font,
                &shadow,
            );
            draw_text(&mut pixels, left, top, "TRend", &font, &ink);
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
        let tagline = if area.width >= 56 {
            "Pixels, 3D and interfaces in any terminal. In Rust."
        } else {
            "Pixels, 3D and interfaces. In Rust."
        };
        let line = area.row(title_bottom.min(area.bottom().saturating_sub(3)));
        ui.entering(
            "tagline",
            Motion::slide(Side::Bottom).with_fade().lasting(700),
            line,
            |ui| {
                let style =
                    TextStyle::new(Color::rgb(235, 235, 240)).with_attributes(trend::Cell::BOLD);
                ui.text_aligned(line, tagline, style, Align::Center);
            },
        );
        let hint = area.row(area.bottom().saturating_sub(1));
        ui.text_aligned(
            hint,
            "Move the pointer over it, and click.",
            TextStyle::new(Color::rgb(200, 205, 215)),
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
