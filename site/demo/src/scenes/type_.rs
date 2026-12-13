//! Type: what you write, set in pixels in one of three typefaces, filled and bent in different
//! ways, and turned into cells by any encoder.

use trend::text::TextStyle;
use trend::{Color, PixelBuffer, PixelViewMut};
use trend_text::Font;
use trend_ui::{TextState, Ui};

use super::{Scene, Style, chance, palette};
use crate::Dyn;

const FILLS: [&str; 5] = ["TRend", "Rainbow", "Chrome", "Fire", "Plain"];
const EFFECTS: [&str; 5] = ["Wave", "Shadow", "Outline", "Glitch", "None"];

pub struct Type {
    text: TextState,
    fonts: Vec<(&'static str, Font)>,
    font: usize,
    fill: usize,
    effect: usize,
    encoder: usize,
    /// The letters as coverage, 0 to 255, drawn where pixels are square; kept between frames.
    mask: Option<PixelBuffer>,
    /// The size the letters were last set at, in pixels.
    size: f32,
}

impl Type {
    pub fn new() -> Self {
        let mut fonts = vec![("Pixel font", Font::pixel())];
        // [snippet:type]
        // Any TrueType or OpenType font draws text in pixels.
        let vt323 = Font::from_ttf(include_bytes!("../../assets/fonts/VT323-Regular.ttf").to_vec());
        // [/snippet]
        if let Ok(font) = vt323 {
            fonts.push(("VT323", font));
        }
        if let Ok(font) =
            Font::from_ttf(include_bytes!("../../assets/fonts/KarmaFuture.otf").to_vec())
        {
            fonts.push(("Karma Future", font));
        }
        Self {
            text: TextState::new("Hello, terminal"),
            fonts,
            // It opens in Karma Future, in rainbow colours, waving, drawn in Braille dots.
            font: 2,
            fill: 1,
            effect: 0,
            encoder: 3,
            mask: None,
            size: 0.0,
        }
    }
}

/// The colour of the letters at `(x, y)` of a picture `width` by `height`.
fn fill(kind: usize, x: f32, y: f32, width: f32, height: f32, seconds: f32) -> [u8; 3] {
    let (u, v) = (x / width.max(1.0), y / height.max(1.0));
    match kind {
        // TRend's own colours: orange into yellow, with a light sweeping across.
        0 => {
            let base = mix([255, 135, 0], [255, 215, 0], u);
            let sweep = (1.0 - ((u - (seconds * 0.35).rem_euclid(1.6) + 0.3).abs() * 6.0)).max(0.0);
            mix(base, [255, 255, 235], sweep * 0.7)
        }
        1 => palette(u * 0.8 + seconds * 0.12),
        // Chrome: light above, a dark horizon, light again below.
        2 => {
            let band = (v * 2.0 - 1.0).abs();
            let shine = if v < 0.5 {
                0.35 + 0.65 * band
            } else {
                0.15 + 0.8 * band * band
            };
            let level = (shine * 255.0) as u8;
            mix([level, level, level], [95, 215, 255], 0.18 * (1.0 - band))
        }
        // Fire: yellow at the bottom, red at the top, flickering.
        3 => {
            let flicker = 0.12 * (x * 0.3 + seconds * 9.0).sin() * (y * 0.2 - seconds * 5.0).cos();
            let heat = (v + flicker).clamp(0.0, 1.0);
            if heat < 0.5 {
                mix([200, 20, 0], [255, 120, 0], heat * 2.0)
            } else {
                mix([255, 120, 0], [255, 240, 140], (heat - 0.5) * 2.0)
            }
        }
        _ => [228, 228, 228],
    }
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * t) as u8)
}

impl Scene for Type {
    fn style(&self) -> Style {
        Style::ALL[self.encoder]
    }

    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let theme = *ui.theme();
        let mut area = ui.area();
        ui.fill(area, theme.background);

        // What to write, and how.
        let mut top = area.take_top(3).inset_by(1, 1);
        ui.text(top.take_left(11), "Write here", TextStyle::new(theme.muted));
        ui.text_field(top, "text", &mut self.text, "Type something");
        let mut labels = area.take_top(2).inset_by(1, 0);
        let mut choices = labels.take_bottom(1);
        let mut names: Vec<&str> = self.fonts.iter().map(|(name, _)| *name).collect();
        names.push("All three");
        let quarter = labels.width / 4;
        for (label, name, options, value) in [
            ("Typeface", "font", names.as_slice(), &mut self.font),
            ("Fill", "fill", &FILLS[..], &mut self.fill),
            ("Effect", "effect", &EFFECTS[..], &mut self.effect),
            ("Cells", "encoder", &Style::LABELS[..], &mut self.encoder),
        ] {
            ui.text(
                labels.take_left(quarter),
                label,
                TextStyle::new(theme.muted),
            );
            let mut slot = choices.take_left(quarter);
            slot.take_right(2);
            ui.cycler(slot, name, options, value);
        }
        let caption = area.take_bottom(1).inset_by(1, 0);
        area.take_bottom(1);
        let stage = area.inset_by(1, 1);

        let shown = if self.text.text.trim().is_empty() {
            "TRend".to_owned()
        } else {
            self.text.text.clone()
        };
        // One typeface, or every one on a line of its own.
        let chosen: Vec<&Font> = match self.fonts.get(self.font) {
            Some((_, font)) => vec![font],
            None => self.fonts.iter().map(|(_, font)| font).collect(),
        };
        let font_name = self
            .fonts
            .get(self.font)
            .map_or("All three", |(name, _)| *name);
        let aspect = ui.spec().pixel_aspect();
        let (fill_kind, effect) = (self.fill, self.effect);
        let mask = &mut self.mask;
        let size = &mut self.size;
        ui.picture(stage, |mut pixels| {
            draw(
                &mut pixels,
                mask,
                size,
                &shown,
                &chosen,
                (aspect.width as f32, aspect.height as f32),
                fill_kind,
                effect,
                seconds,
            );
        });

        let line = format!(
            "draw_text(&mut pixels, x, y, \"{}\", &{}, &TextStyle::new({:.0}.0, ink))",
            if shown.chars().count() > 18 {
                format!("{}…", shown.chars().take(17).collect::<String>())
            } else {
                shown.clone()
            },
            match font_name {
                "Pixel font" => "Font::pixel()",
                "VT323" => "vt323",
                "Karma Future" => "karma_future",
                _ => "font",
            },
            self.size,
        );
        ui.text(caption, &line, TextStyle::new(Color::rgb(255, 214, 120)));
    }
}

/// Sets `text` as large as fits, once in each of `fonts` on a line of its own, as coverage in
/// square pixels, then paints it into `pixels` (whose pixels are `aspect` wide to tall) with
/// its fill and effect.
#[allow(clippy::too_many_arguments)]
fn draw(
    pixels: &mut PixelViewMut<'_>,
    mask: &mut Option<PixelBuffer>,
    size: &mut f32,
    text: &str,
    fonts: &[&Font],
    aspect: (f32, f32),
    fill_kind: usize,
    effect: usize,
    seconds: f32,
) {
    let (width, height) = (pixels.width(), pixels.height());
    if width < 4 || height < 4 {
        return;
    }
    // A faint grid of dots behind, like graph paper on a screen.
    pixels.clear([0, 0, 0, 255]);
    let step = (width / 48).max(4);
    for y in (0..height).step_by(step as usize) {
        for x in (0..width).step_by(step as usize) {
            pixels.set(x as i32, y as i32, [28, 28, 28, 255]);
        }
    }

    // The letters are set where pixels are square, as many as the screen's pixels allow.
    let wide = aspect.0 / aspect.1.max(0.01);
    let (square_width, square_height) = if wide >= 1.0 {
        ((width as f32 * wide) as u32, height)
    } else {
        (width, (height as f32 / wide) as u32)
    };
    let buffer = match mask {
        Some(buffer) if buffer.width() == square_width && buffer.height() == square_height => {
            buffer
        }
        _ => {
            let Ok(buffer) = PixelBuffer::new(square_width.max(1), square_height.max(1)) else {
                return;
            };
            mask.insert(buffer)
        }
    };
    let margin = (square_height as f32 * 0.12).max(2.0);
    let lines = fonts.len().max(1) as f32;
    let band = square_height as f32 / lines;
    // One size for every line, so they can be compared: the largest that fits them all.
    *size = fonts
        .iter()
        .map(|font| {
            font.fit(
                text,
                square_width as f32 - margin * 2.0,
                band * if lines > 1.0 { 0.85 } else { 0.62 },
            )
        })
        .fold(f32::MAX, f32::min);
    {
        let mut view = buffer.view_mut();
        view.clear([0, 0, 0, 255]);
        for (line, font) in fonts.iter().enumerate() {
            let style = trend_text::TextStyle::new(*size, [255, 255, 255, 255]);
            let measured = font.measure(text, &style);
            let (left, top) = (
                ((square_width as f32 - measured.width) / 2.0).max(0.0),
                (band * line as f32 + (band - *size) / 2.0).max(0.0),
            );
            trend_text::draw_text(&mut view, left, top, text, font, &style);
        }
    }
    let coverage = |x: i32, y: i32| -> f32 {
        if x < 0 || y < 0 || x >= square_width as i32 || y >= square_height as i32 {
            return 0.0;
        }
        f32::from(buffer.pixels()[(y as usize * square_width as usize + x as usize) * 4]) / 255.0
    };
    let (to_x, to_y) = (
        square_width as f32 / width as f32,
        square_height as f32 / height as f32,
    );
    let unit = (square_height as f32 / 60.0).max(1.0);
    let moment = (seconds * 7.0) as u32;
    for y in 0..height {
        // Glitch: now and then a band of rows jumps sideways.
        let torn = if effect == 3 {
            let band = y / (height / 14).max(1);
            if chance(moment, band) < 0.18 {
                ((chance(moment + 9, band) - 0.5) * 24.0 * unit) as i32
            } else {
                0
            }
        } else {
            0
        };
        for x in 0..width {
            let (sx, sy) = (x as f32 * to_x, y as f32 * to_y);
            // Wave: each column rises and falls.
            let lift = if effect == 0 {
                (sx * 0.035 / unit + seconds * 3.0).sin() * 5.0 * unit
            } else {
                0.0
            };
            let (cx, cy) = (sx as i32 + torn, (sy + lift) as i32);
            let here = coverage(cx, cy);
            let mut colour = None;
            match effect {
                1 => {
                    // A hard shadow down and to the right, in pink.
                    let reach = (3.0 * unit) as i32;
                    let shadow = coverage(cx - reach, cy - reach);
                    if shadow > 0.4 {
                        colour = Some(mix([0, 0, 0], [255, 0, 95], shadow));
                    }
                }
                2 => {
                    // A cyan outline round each letter; the inside left dark.
                    let reach = (2.0 * unit).max(1.0) as i32;
                    let mut near: f32 = 0.0;
                    for (dx, dy) in [
                        (reach, 0),
                        (-reach, 0),
                        (0, reach),
                        (0, -reach),
                        (reach, reach),
                        (-reach, -reach),
                        (reach, -reach),
                        (-reach, reach),
                    ] {
                        near = near.max(coverage(cx + dx, cy + dy));
                    }
                    if near > 0.4 && here < 0.5 {
                        colour = Some([95, 215, 255]);
                    }
                }
                3 => {
                    // The red and blue parts of the letters pulled apart.
                    let shift = (3.0 * unit) as i32;
                    let (red, blue) = (coverage(cx - shift, cy), coverage(cx + shift, cy));
                    if (red > 0.4 || blue > 0.4) && here < 0.5 {
                        colour = Some([(red * 255.0) as u8, 0, (blue * 255.0) as u8]);
                    }
                }
                _ => {}
            }
            if here > 0.05 {
                // Each line is filled on its own, top to bottom.
                let line_y = sy.rem_euclid(band);
                let ink = fill(fill_kind, sx, line_y, square_width as f32, band, seconds);
                let ink = if effect == 2 {
                    mix(ink, [0, 0, 0], 0.55)
                } else {
                    ink
                };
                let under = colour.unwrap_or([0, 0, 0]);
                colour = Some(mix(under, ink, here));
            }
            if let Some([red, green, blue]) = colour {
                pixels.set(x as i32, y as i32, [red, green, blue, 255]);
            }
        }
    }
}
