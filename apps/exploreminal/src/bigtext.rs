//! Scaled text for ExploreMinal's labels and headings, drawn with `trend-text`.
//!
//! Terminal text stays one cell tall however many cells the window has. When a label has three or
//! more rows to itself (the UI scale gives it that on big terminals), it is drawn as pixels through
//! the sextant encoder instead: 2×3 pixels per cell and two colours per cell, which is exactly what
//! text needs. Small labels use the built-in pixel font, crisp at its whole-number sizes; larger
//! ones use a system font (Segoe UI on Windows, DejaVu Sans or similar elsewhere) when one is found.
//! Rendered labels are cached, so redrawing an unchanged screen costs nothing.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use trend::{CellFrame, Color, Viewport};
use trend_text::{Font, TextStyle, draw_text};

use crate::imaging::CellImager;
use crate::layout::Rect;
use crate::settings::{CellStyle, ScaledText};

/// Pixels per cell row with the sextant encoder.
const PIXELS_PER_ROW: u16 = 3;
/// Pixels per cell column with the sextant encoder.
const PIXELS_PER_COLUMN: u16 = 2;
/// The smallest line the pixel font is drawn at (9 rows of glyph; the spacing row may be cut).
const MIN_PIXEL_SIZE: f32 = 9.0;
/// A system font is used from this line height up; below it the pixel font is sharper.
const MIN_OUTLINE_SIZE: f32 = 15.0;
/// Labels are never drawn taller than this, however much room they have.
const MAX_SIZE: f32 = 42.0;
/// Rendered labels kept for reuse.
const CACHE_LIMIT: usize = 768;

/// How a label sits in its box.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Align {
    Left,
    Center,
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Key {
    text: String,
    width: u16,
    height: u16,
    foreground: (u8, u8, u8),
    background: (u8, u8, u8),
    align: Align,
    outline: bool,
}

/// Draws labels as scaled text; see the module documentation.
pub struct BigText {
    mode: ScaledText,
    imager: CellImager,
    cache: HashMap<Key, CellFrame>,
    generation: u64,
}

impl std::fmt::Debug for BigText {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BigText")
            .field("mode", &self.mode)
            .field("cached", &self.cache.len())
            .finish()
    }
}

impl Default for BigText {
    fn default() -> Self {
        Self {
            mode: ScaledText::Auto,
            imager: CellImager::new(),
            cache: HashMap::new(),
            generation: 0,
        }
    }
}

/// Font files tried for the system font, in order.
fn system_font_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(windows) = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) {
        let fonts = PathBuf::from(windows).join("Fonts");
        for name in ["segoeui.ttf", "arial.ttf", "tahoma.ttf", "verdana.ttf"] {
            candidates.push(fonts.join(name));
        }
    }
    for path in [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
    ] {
        candidates.push(PathBuf::from(path));
    }
    candidates
}

/// The system font, read once; `None` when no usable TrueType font was found.
fn system_font() -> Option<&'static Font> {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        system_font_candidates().into_iter().find_map(|path| {
            let bytes = std::fs::read(path).ok()?;
            (bytes.len() < 64 * 1024 * 1024)
                .then(|| Font::from_ttf(bytes).ok())
                .flatten()
        })
    })
    .as_ref()
}

fn rgb(color: Color) -> (u8, u8, u8) {
    (color.red, color.green, color.blue)
}

/// `text` shortened with "…" until `fits` accepts it (or nothing is left).
fn shorten(text: &str, fits: impl Fn(&str) -> bool) -> Option<String> {
    if fits(text) {
        return Some(text.to_owned());
    }
    let characters: Vec<char> = text.chars().collect();
    (1..characters.len()).rev().find_map(|keep| {
        let candidate: String = characters[..keep].iter().collect::<String>() + "…";
        fits(&candidate).then_some(candidate)
    })
}

impl BigText {
    pub fn set_mode(&mut self, mode: ScaledText) {
        if self.mode != mode {
            self.mode = mode;
            self.cache.clear();
        }
    }

    pub const fn mode(&self) -> ScaledText {
        self.mode
    }

    /// The smallest number of rows a label needs to be drawn scaled.
    pub const fn min_rows() -> u16 {
        (MIN_PIXEL_SIZE as u16).div_ceil(PIXELS_PER_ROW)
    }

    /// Draws `text` as scaled text filling `rect` (its height sets the size, up to a maximum).
    /// Returns false, leaving `frame` untouched, when scaled text is off, `rect` is too small, or
    /// not even a shortened label fits; callers then draw ordinary text.
    pub fn draw(
        &mut self,
        frame: &mut CellFrame,
        rect: Rect,
        text: &str,
        foreground: Color,
        background: Color,
        align: Align,
    ) -> bool {
        let Some(cells) = self.cells(rect.width, rect.height, text, foreground, background, align)
        else {
            return false;
        };
        let width = usize::from(frame.width());
        for y in 0..cells.height().min(frame.height().saturating_sub(rect.y)) {
            for x in 0..cells.width().min(frame.width().saturating_sub(rect.x)) {
                let source =
                    cells.cells()[usize::from(y) * usize::from(cells.width()) + usize::from(x)];
                frame.cells_mut()[usize::from(rect.y + y) * width + usize::from(rect.x + x)] =
                    source;
            }
        }
        true
    }

    /// `text` drawn big in a box of `width` × `height` cells, or `None` where it is not drawn
    /// big (scaled text off, too small a box, nothing to draw): then use ordinary text.
    pub fn cells(
        &mut self,
        width: u16,
        height: u16,
        text: &str,
        foreground: Color,
        background: Color,
        align: Align,
    ) -> Option<&CellFrame> {
        if self.mode == ScaledText::Off
            || text.trim().is_empty()
            || height < Self::min_rows()
            || width < 4
        {
            return None;
        }
        let outline = self.mode == ScaledText::Auto
            && f32::from(height * PIXELS_PER_ROW).min(MAX_SIZE) >= MIN_OUTLINE_SIZE
            && system_font().is_some();
        let key = Key {
            text: text.to_owned(),
            width,
            height,
            foreground: rgb(foreground),
            background: rgb(background),
            align,
            outline,
        };
        if !self.cache.contains_key(&key) {
            let cells = self.render(&key)?;
            if self.cache.len() >= CACHE_LIMIT {
                self.cache.clear();
            }
            self.cache.insert(key.clone(), cells);
        }
        self.cache.get(&key)
    }

    fn render(&mut self, key: &Key) -> Option<CellFrame> {
        let font = if key.outline {
            system_font()?.clone()
        } else {
            Font::pixel()
        };
        let pixel_width = f32::from(key.width * PIXELS_PER_COLUMN);
        let pixel_height = f32::from(key.height * PIXELS_PER_ROW);
        let wanted = pixel_height.min(MAX_SIZE);
        let minimum = if key.outline {
            MIN_OUTLINE_SIZE
        } else {
            MIN_PIXEL_SIZE
        };
        // The pixel font comes in whole-number sizes; never more than the box allows.
        let size = if font.is_pixel() {
            (wanted / 10.0).floor().max(1.0) * 10.0
        } else {
            wanted.floor()
        };
        let size = size.min(pixel_height.max(MIN_PIXEL_SIZE));
        if size < minimum.min(pixel_height) {
            return None;
        }
        // Shrink to fit the width (outline fonts only shrink so far), then shorten.
        let style_at = |size: f32| TextStyle::new(size, [0; 4]);
        let mut size = size;
        if !font.is_pixel() {
            let natural = font.measure(&key.text, &style_at(size)).width;
            if natural > pixel_width - 1.0 {
                size = (size * (pixel_width - 1.0) / natural).floor().max(minimum);
            }
        }
        let style = TextStyle::new(
            size,
            [key.foreground.0, key.foreground.1, key.foreground.2, 255],
        );
        let label = shorten(&key.text, |candidate| {
            font.measure(candidate, &style).width <= pixel_width - 1.0
        })?;
        let measured = font.measure(&label, &style);
        let x = match key.align {
            Align::Left => 1.0,
            Align::Center => ((pixel_width - measured.width) / 2.0).max(0.0).floor(),
        };
        let y = ((pixel_height - size) / 2.0).max(0.0).floor();
        let background = [key.background.0, key.background.1, key.background.2, 255];
        let mut out = CellFrame::default();
        self.generation = self.generation.wrapping_add(1);
        self.imager
            .draw_native(
                CellStyle::Sextant,
                Viewport {
                    width: key.width,
                    height: key.height,
                },
                0,
                self.generation,
                &mut out,
                |mut pixels, _spec| {
                    for row in 0..pixels.height() {
                        for pixel in pixels.row_mut(row).as_chunks_mut::<4>().0 {
                            pixel.copy_from_slice(&background);
                        }
                    }
                    draw_text(&mut pixels, x, y, &label, &font, &style);
                },
            )
            .ok()?;
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u16, height: u16) -> CellFrame {
        let mut frame = CellFrame::default();
        frame.resize(width, height).unwrap();
        frame
    }

    #[test]
    fn labels_draw_when_there_is_room_and_fall_back_otherwise() {
        let mut big = BigText::default();
        big.set_mode(ScaledText::PixelFont);
        let mut target = frame(40, 8);
        let rect = Rect {
            x: 2,
            y: 1,
            width: 30,
            height: 4,
        };
        let white = Color::rgb(255, 255, 255);
        let black = Color::rgb(0, 0, 0);
        assert!(big.draw(&mut target, rect, "Home", white, black, Align::Left));
        // Glyph cells landed inside the box and nowhere else.
        let inked = |frame: &CellFrame, x: u16, y: u16| {
            let cell = frame.cells()[usize::from(y) * usize::from(frame.width()) + usize::from(x)];
            cell != frame.cells()[0]
        };
        assert!(
            (rect.x..rect.right()).any(|x| (rect.y..rect.bottom()).any(|y| inked(&target, x, y)))
        );
        assert!(!inked(&target, 35, 6));
        // Two rows is too small: ordinary text instead.
        let short = Rect { height: 2, ..rect };
        assert!(!big.draw(&mut target, short, "Home", white, black, Align::Left));
        big.set_mode(ScaledText::Off);
        assert!(!big.draw(&mut target, rect, "Home", white, black, Align::Left));
    }

    #[test]
    fn long_labels_are_shortened_and_cached() {
        let mut big = BigText::default();
        big.set_mode(ScaledText::PixelFont);
        let mut target = frame(12, 4);
        let rect = Rect {
            x: 0,
            y: 0,
            width: 12,
            height: 4,
        };
        let colors = (Color::rgb(250, 250, 250), Color::rgb(10, 10, 10));
        assert!(big.draw(
            &mut target,
            rect,
            "a very long file name.png",
            colors.0,
            colors.1,
            Align::Center
        ));
        assert_eq!(big.cache.len(), 1);
        assert!(big.draw(
            &mut target,
            rect,
            "a very long file name.png",
            colors.0,
            colors.1,
            Align::Center
        ));
        assert_eq!(big.cache.len(), 1);
        assert_eq!(
            shorten("abcdef", |text| text.chars().count() <= 4).as_deref(),
            Some("abc…")
        );
        assert_eq!(shorten("abcdef", |_| false), None);
    }
}
