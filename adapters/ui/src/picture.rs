//! Pixels in the layout: pictures of your own, images, charts and big text.

use trend::text::TextStyle;
use trend::{CellEncoder, CellRect, Color, PixelFrameView, PixelViewMut};

use crate::Rect;
#[allow(unused_imports)]
use crate::UiState;
use crate::text::Align;
use crate::ui::{Op, Ui, rgba};

/// How [`Ui::image`] fits a picture into its rectangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fit {
    /// All of the picture, with bars beside or above it if the shapes differ.
    #[default]
    Contain,
    /// The whole rectangle covered, the picture cut where it overhangs.
    Cover,
    /// Stretched to the rectangle, whatever that does to its shape.
    Stretch,
}

/// One line of a [`Ui::line_chart`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Series<'a> {
    /// Shown under the chart; leave empty for no legend.
    pub name: &'a str,
    pub values: &'a [f32],
    pub color: Color,
}

impl<'a> Series<'a> {
    pub const fn new(name: &'a str, values: &'a [f32], color: Color) -> Self {
        Self {
            name,
            values,
            color,
        }
    }
}

/// Where a whole rectangle lies in the pixels [`Ui::canvas`] hands out, which are only the
/// part of it that shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Whole {
    /// The rectangle's top left corner. Negative when its left or top is scrolled out of
    /// view.
    pub x: i32,
    pub y: i32,
    /// Its full size in pixels, shown or not.
    pub width: u32,
    pub height: u32,
}

/// A number short enough for the side of a chart.
fn short(value: f32) -> String {
    let size = value.abs();
    if size >= 1_000_000.0 {
        format!("{:.1}M", value / 1_000_000.0)
    } else if size >= 10_000.0 {
        format!("{:.0}k", value / 1000.0)
    } else if size >= 1000.0 {
        format!("{:.1}k", value / 1000.0)
    } else if (value - value.round()).abs() < 0.05 {
        format!("{value:.0}")
    } else {
        format!("{value:.1}")
    }
}

/// The lowest and highest of `values`, opened out so that zero is in range and the two differ.
fn range(values: impl Iterator<Item = f32>) -> (f32, f32) {
    let (mut low, mut high) = (0.0f32, 0.0f32);
    for value in values.filter(|value| value.is_finite()) {
        low = low.min(value);
        high = high.max(value);
    }
    if (high - low).abs() < f32::EPSILON {
        high = low + 1.0;
    }
    (low, high)
}

impl<E: CellEncoder> Ui<'_, E> {
    /// Hands `draw` the pixels behind the part of `rect` that shows, and where the whole of
    /// `rect` lies in them: inside a scrolled area, part of it may be out of view. Use this
    /// rather than [`Self::picture`] for a drawing that should slide out of view instead of
    /// being squeezed into what is left. Returns `None` if nothing of `rect` shows.
    pub fn canvas<R>(
        &mut self,
        rect: Rect,
        draw: impl FnOnce(PixelViewMut<'_>, Whole) -> R,
    ) -> Option<R> {
        let shown = self.visible(rect);
        if shown.is_empty() {
            return None;
        }
        let spec = *self.surface.spec();
        let scale = self.scale as u16;
        let (across, down) = self.cell_pixels();
        let (across, down) = (across as i32, down as i32);
        let whole = Whole {
            x: (i32::from(rect.x) + self.shift.0 - i32::from(shown.x)) * across,
            y: (i32::from(rect.y) + self.shift.1 - i32::from(shown.y)) * down,
            width: u32::from(rect.width) * across as u32,
            height: u32::from(rect.height) * down as u32,
        };
        let pixels = spec
            .pixel_rect(CellRect::new(
                shown.x * scale,
                shown.y * scale,
                shown.width * scale,
                shown.height * scale,
            ))
            .ok()?;
        let mut all = self.surface.pixels_mut();
        let result = draw(all.sub(pixels).ok()?, whole);
        self.push(Op::Picture(shown));
        Some(result)
    }

    /// Hands `draw` the pixels behind `rect` to draw anything on: a chart, a video frame, a 3D
    /// view. The pixels keep what was drawn last frame. Text and widgets made after this can
    /// go on top of it. Returns what `draw` returns, or `None` if `rect` is off the screen.
    ///
    /// How many pixels a cell has depends on the surface's encoder and the interface's scale
    /// ([`Self::cell_pixels`]); [`Self::spec`] gives the shape of a pixel. In a scaled
    /// interface ([`UiState::set_scale`]) whatever is made over a picture is drawn into these
    /// pixels, so draw the picture again every frame there. Inside a scrolled area the pixels are those of the part that shows;
    /// see [`Self::canvas`].
    pub fn picture<R>(
        &mut self,
        rect: Rect,
        draw: impl FnOnce(PixelViewMut<'_>) -> R,
    ) -> Option<R> {
        self.canvas(rect, |pixels, _| draw(pixels))
    }

    /// Shows `image` in `rect`, scaled smoothly and keeping its shape as `fit` says. What it
    /// does not cover is the colour of whatever it was put on.
    pub fn image(&mut self, rect: Rect, image: PixelFrameView<'_>, fit: Fit) {
        let aspect = self.surface.spec().pixel_aspect();
        let background = rgba(self.behind(rect));
        self.canvas(rect, |mut pixels, whole| {
            pixels.clear(background);
            let (across, down) = (whole.width as f32, whole.height as f32);
            let (wide, tall) = (image.width() as f32, image.height() as f32);
            if wide < 1.0 || tall < 1.0 {
                return;
            }
            // A pixel here is `shape` times as wide as it is tall; the picture's are square.
            let shape = aspect.width as f32 / aspect.height.max(1) as f32;
            let (fit_across, fit_down) = (across * shape / wide, down / tall);
            let scale = match fit {
                Fit::Contain => fit_across.min(fit_down),
                Fit::Cover => fit_across.max(fit_down),
                Fit::Stretch => 0.0,
            };
            let (width, height) = if fit == Fit::Stretch {
                (across, down)
            } else {
                (wide * scale / shape, tall * scale)
            };
            let (width, height) = (width.round().max(1.0), height.round().max(1.0));
            pixels.draw_image_smooth(
                image,
                whole.x + ((across - width) / 2.0).round() as i32,
                whole.y + ((down - height) / 2.0).round() as i32,
                width as u32,
                height as u32,
            );
        });
    }

    /// A small chart with no axes: `values` as columns rising from the bottom of `rect`,
    /// scaled so the highest fills it. For a row or two beside a number.
    pub fn sparkline(&mut self, rect: Rect, values: &[f32], color: Color) {
        let background = rgba(self.behind(rect));
        let ink = rgba(color);
        self.canvas(rect, |mut pixels, whole| {
            pixels.clear(background);
            if values.is_empty() || whole.width == 0 || whole.height == 0 {
                return;
            }
            let (low, high) = range(values.iter().copied());
            for x in 0..whole.width {
                let value = values[(x as usize * values.len()) / whole.width as usize];
                if !value.is_finite() {
                    continue;
                }
                let part = (value - low) / (high - low);
                // Even the lowest shows as one pixel, so an empty chart is told from no chart.
                let tall = ((part * whole.height as f32).round() as u32).clamp(1, whole.height);
                pixels.fill_rect(
                    whole.x + x as i32,
                    whole.y + (whole.height - tall) as i32,
                    1,
                    tall,
                    ink,
                );
            }
        });
    }

    /// A chart of lines against a scale down its left side, with a legend under it when the
    /// lines have names. Each line is spread across the whole width, however many values it
    /// has.
    pub fn line_chart(&mut self, rect: Rect, series: &[Series<'_>]) {
        if rect.is_empty() {
            return;
        }
        let theme = self.theme;
        let (low, high) = range(series.iter().flat_map(|line| line.values.iter().copied()));
        let (top, bottom) = (short(high), short(low));
        let mut plot = rect;
        if rect.height >= 4 && series.iter().any(|line| !line.name.is_empty()) {
            let legend = plot.take_bottom(1);
            let mut x = legend.x;
            for line in series.iter().filter(|line| !line.name.is_empty()) {
                let wide = crate::width_of(line.name) as u16 + 2;
                if x + wide > legend.right() {
                    break;
                }
                self.glyph(x, legend.y, theme.glyphs.checked, line.color);
                self.text(
                    Rect::new(x + 2, legend.y, wide - 2, 1),
                    line.name,
                    TextStyle::new(theme.muted),
                );
                x += wide + 2;
            }
        }
        let gutter = (crate::width_of(&top).max(crate::width_of(&bottom)) as u16 + 1)
            .min(plot.width.saturating_sub(4));
        if gutter > 1 {
            let side = plot.take_left(gutter);
            let labels = Rect::new(side.x, side.y, side.width - 1, side.height);
            let muted = TextStyle::new(theme.muted);
            self.text_aligned(labels.row(0), &top, muted, Align::Right);
            if side.height > 1 {
                self.text_aligned(labels.row(side.height - 1), &bottom, muted, Align::Right);
            }
        }
        let (background, faint) = (rgba(self.behind(plot)), rgba(theme.border));
        self.canvas(plot, |mut pixels, whole| {
            pixels.clear(background);
            if whole.width < 2 || whole.height < 2 {
                return;
            }
            let (right, base) = ((whole.width - 1) as f32, (whole.height - 1) as f32);
            let height_of = |value: f32| -> i32 {
                whole.y + (base - (value - low) / (high - low) * base).round() as i32
            };
            // Faint lines at the top, the middle and the bottom, and a firmer one at zero.
            for part in [0.0, 0.5, 1.0] {
                let y = whole.y + (base * part).round() as i32;
                let mut x = 0;
                while x < whole.width as i32 {
                    pixels.set(whole.x + x, y, faint);
                    x += 3;
                }
            }
            if low < 0.0 {
                let y = height_of(0.0);
                pixels.line((whole.x, y), (whole.x + right as i32, y), faint);
            }
            for line in series {
                let ink = rgba(line.color);
                let count = line.values.len();
                let place = |index: usize| -> Option<(i32, i32)> {
                    let value = line.values[index];
                    let along = if count > 1 {
                        index as f32 / (count - 1) as f32
                    } else {
                        0.5
                    };
                    value
                        .is_finite()
                        .then(|| (whole.x + (along * right).round() as i32, height_of(value)))
                };
                if count == 1 {
                    if let Some((_, y)) = place(0) {
                        pixels.line((whole.x, y), (whole.x + right as i32, y), ink);
                    }
                    continue;
                }
                for index in 1..count {
                    if let (Some(from), Some(to)) = (place(index - 1), place(index)) {
                        pixels.line(from, to, ink);
                    }
                }
            }
        });
    }

    /// A chart of upright bars, each with its name under it; bars below zero hang down from
    /// the zero line. Returns the bar the pointer is over, for showing its value.
    pub fn bar_chart(&mut self, rect: Rect, bars: &[(&str, f32)], color: Color) -> Option<usize> {
        if rect.is_empty() || bars.is_empty() {
            return None;
        }
        let theme = self.theme;
        let mut plot = rect;
        // A row for the names, unless there is no room or there are none.
        let named = rect.height >= 3 && bars.iter().any(|(name, _)| !name.is_empty());
        let names = named.then(|| plot.take_bottom(1));
        let count = bars.len() as u16;
        // Each bar's cells: the width shared out, with a cell between bars when there is room.
        let each = (plot.width / count).max(1);
        let gap = u16::from(each >= 3);
        let slot = |index: usize| -> Rect {
            let x = plot.x + index as u16 * each;
            let wide = each.saturating_sub(gap).max(1);
            Rect::new(x, plot.y, wide, plot.height).intersect(plot)
        };
        let mut over = None;
        for (index, (name, _)) in bars.iter().enumerate() {
            let spot = slot(index);
            if spot.is_empty() {
                break;
            }
            let hovered = self.hovered(Rect::new(spot.x, rect.y, spot.width, rect.height));
            if hovered {
                over = Some(index);
            }
            if let Some(names) = names {
                let color = if hovered { theme.text } else { theme.muted };
                // Under a narrow bar a name is simply cut short: a mark to say so would take
                // a column the name needs more.
                let mut short = String::new();
                for letter in name.chars() {
                    if crate::width_of(&short) + crate::width_of(letter.encode_utf8(&mut [0; 4]))
                        > usize::from(spot.width)
                    {
                        break;
                    }
                    short.push(letter);
                }
                self.text_aligned(
                    Rect::new(spot.x, names.y, spot.width, 1),
                    &short,
                    TextStyle::new(color),
                    Align::Center,
                );
            }
        }
        let (low, high) = range(bars.iter().map(|(_, value)| *value));
        let (background, ink, lit) = (rgba(self.behind(plot)), rgba(color), rgba(theme.text));
        let columns = self.cell_pixels().0;
        self.canvas(plot, |mut pixels, whole| {
            pixels.clear(background);
            if whole.height == 0 {
                return;
            }
            let base = whole.height as f32;
            let zero = (base - (0.0 - low) / (high - low) * base).round() as i32;
            for (index, (_, value)) in bars.iter().enumerate() {
                let spot = slot(index);
                if spot.is_empty() || !value.is_finite() {
                    continue;
                }
                let at = (base - (value - low) / (high - low) * base).round() as i32;
                let (from, to) = (at.min(zero), at.max(zero));
                pixels.fill_rect(
                    whole.x + (u32::from(spot.x - plot.x) * columns) as i32,
                    whole.y + from,
                    u32::from(spot.width) * columns,
                    ((to - from).max(1)) as u32,
                    if over == Some(index) { lit } else { ink },
                );
            }
        });
        over
    }

    /// Text drawn in pixels with the built-in pixel font, as large as fits `rect` in whole
    /// steps: for a clock, a score or a title. One line; printable ASCII and a few symbols.
    /// Where even the smallest size does not fit, it is written as ordinary bold text.
    pub fn big_text(&mut self, rect: Rect, text: &str, color: Color, align: Align) {
        use trend_text::{Font, TextStyle as PixelStyle, draw_text};
        if rect.is_empty() {
            return;
        }
        let grid = self.cell_pixels();
        let room = (
            f32::from(rect.width) * grid.0 as f32,
            f32::from(rect.height) * grid.1 as f32,
        );
        let font = Font::pixel();
        let smallest = font.measure(
            text,
            &PixelStyle::new(font.fit(text, room.0, room.1), [0; 4]),
        );
        if smallest.width > room.0 || smallest.height > room.1 {
            let line = Rect::new(rect.x, rect.y + (rect.height - 1) / 2, rect.width, 1);
            let style = TextStyle::new(color).with_attributes(trend::Cell::BOLD);
            return self.text_aligned(line, text, style, align);
        }
        let background = rgba(self.behind(rect));
        self.canvas(rect, |mut pixels, whole| {
            pixels.clear(background);
            if text.is_empty() || whole.width == 0 || whole.height == 0 {
                return;
            }
            let font = Font::pixel();
            let size = font.fit(text, whole.width as f32, whole.height as f32);
            let style = PixelStyle::new(size, rgba(color));
            let measured = font.measure(text, &style);
            let spare = (whole.width as f32 - measured.width).max(0.0);
            let x = match align {
                Align::Left => 0.0,
                Align::Center => (spare / 2.0).floor(),
                Align::Right => spare,
            };
            let y = ((whole.height as f32 - measured.height) / 2.0)
                .max(0.0)
                .floor();
            draw_text(
                &mut pixels,
                whole.x as f32 + x,
                whole.y as f32 + y,
                text,
                &font,
                &style,
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_shortened_for_the_side_of_a_chart() {
        assert_eq!(short(0.0), "0");
        assert_eq!(short(12.0), "12");
        assert_eq!(short(2.5), "2.5");
        assert_eq!(short(1500.0), "1.5k");
        assert_eq!(short(42_000.0), "42k");
        assert_eq!(short(-3_200_000.0), "-3.2M");
    }

    #[test]
    fn a_range_always_has_room_and_holds_zero() {
        assert_eq!(range([3.0, 7.0].into_iter()), (0.0, 7.0));
        assert_eq!(range([-2.0, 5.0].into_iter()), (-2.0, 5.0));
        assert_eq!(range([].into_iter()), (0.0, 1.0));
        assert_eq!(range([f32::NAN, 4.0].into_iter()), (0.0, 4.0));
    }
}
