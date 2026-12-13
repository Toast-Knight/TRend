//! The ASCII studio: a picture, or a moving effect, turned into characters and painted back as
//! a picture the page can show and save.
//!
//! It is the library used end to end, outside a terminal. A picture is scaled into the raster
//! an encoder wants, its tones are adjusted, TRend's encoders (or two small ones here) turn it
//! into cells, [`trend::shown_cells`] shows them as a terminal of some colour depth would,
//! [`trend_text::paint_cells`] paints them into pixels, and [`trend::plain_text`] and
//! [`trend::ansi_text`] give them as text.
//!
//! The page passes numbers only. Bytes (a picture's pixels, a set of characters) go through
//! one buffer the page asks for with [`studio_input`] and writes into.

use std::cell::RefCell;
use std::f32::consts::TAU;

use trend::color::luminance;
use trend::{
    Braille, Cell, CellEncoder, CellFrame, CellPaint, Color, HalfBlock, PixelBuffer, PixelViewMut,
    Quadrant, Sextant, TerminalCapabilities, TerminalColorMode, ansi_text, plain_text, shown_cells,
};
use trend_text::Font;

use crate::scenes::{mix, palette};

/// The most columns of characters a picture is made into.
pub const MAX_COLUMNS: u16 = 240;
/// The most rows.
pub const MAX_ROWS: u16 = 160;
/// The longest side, in pixels, of a picture the page may hand in. It shrinks larger ones.
pub const MAX_PICTURE_SIDE: u32 = 2400;

/// How pixels become characters.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Style {
    /// One character a pixel, picked by brightness from a set.
    Text,
    /// TRend's `HalfBlock`: two pixels a cell.
    HalfBlock,
    /// TRend's `Quadrant`: four.
    Quadrant,
    /// TRend's `Sextant`: six.
    Sextant,
    /// TRend's `Braille`: eight dots in two colours.
    Braille,
    /// Eight dots in one colour: a dot is raised where the pixel is bright enough.
    Dots,
}

impl Style {
    fn from_number(number: u32) -> Self {
        match number {
            1 => Self::HalfBlock,
            2 => Self::Quadrant,
            3 => Self::Sextant,
            4 => Self::Braille,
            5 => Self::Dots,
            _ => Self::Text,
        }
    }

    /// How many pixels across and down one cell takes.
    const fn grid(self) -> (u32, u32) {
        match self {
            Self::Text => (1, 1),
            Self::HalfBlock => (1, 2),
            Self::Quadrant => (2, 2),
            Self::Sextant => (2, 3),
            Self::Braille | Self::Dots => (2, 4),
        }
    }
}

/// The sets of characters the text style picks from, lightest first.
pub const RAMPS: [&str; 6] = [
    " .:-=+*#%@",
    " ░▒▓█",
    " .'`^\",:;Il!i><~+_-?][}{1)(|\\/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$",
    " ▁▂▃▄▅▆▇█",
    " .oO0@",
    " 01",
];

/// The inks a picture can be printed in: a name is the page's business, these are the colours.
const TINTS: [[u8; 3]; 5] = [
    [51, 255, 102],
    [255, 176, 0],
    [95, 215, 255],
    [255, 0, 95],
    [228, 228, 228],
];

/// Everything the page can set.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub columns: u16,
    pub style: Style,
    /// 0 for 24-bit colour, 1 for 256 colours, 2 for 16, 3 for none.
    pub depth: u32,
    /// -1 to 1.
    pub brightness: f32,
    /// -1 to 1.
    pub contrast: f32,
    /// 0 (grey) to 2 (twice as strong); 1 leaves it alone.
    pub saturation: f32,
    /// TRend's ordered dither, 0 for none.
    pub dither: u8,
    pub invert: bool,
    /// How bright a pixel must be to raise a dot, in the one-colour dots.
    pub threshold: u8,
    /// Which of [`RAMPS`], or past the end for the set the page gave.
    pub ramp: usize,
    /// 0 for the picture's own colours, otherwise one of the inks.
    pub tint: usize,
    /// The height of one character in the painted picture, in pixels. Its width is half.
    pub cell_height: u32,
    pub scanlines: bool,
    pub tear: bool,
    pub split: bool,
    /// 0 for the picture; otherwise a moving effect.
    pub effect: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            columns: 100,
            style: Style::Text,
            depth: 0,
            brightness: 0.0,
            contrast: 0.0,
            saturation: 1.0,
            dither: 0,
            invert: false,
            threshold: 128,
            ramp: 0,
            tint: 0,
            cell_height: 12,
            scanlines: false,
            tear: false,
            split: false,
            effect: 1,
        }
    }
}

impl Settings {
    /// Sets the setting numbered `key` from the page (see `studio.js` for the numbers).
    pub fn set(&mut self, key: u32, value: f64) {
        let whole = value.round().max(0.0) as u32;
        let part = |least: f32, most: f32| (value as f32).clamp(least, most);
        match key {
            0 => self.columns = (whole.clamp(16, u32::from(MAX_COLUMNS))) as u16,
            1 => self.style = Style::from_number(whole),
            2 => self.depth = whole.min(3),
            3 => self.brightness = part(-1.0, 1.0),
            4 => self.contrast = part(-1.0, 1.0),
            5 => self.saturation = part(0.0, 2.0),
            6 => self.dither = whole.min(255) as u8,
            7 => self.invert = whole != 0,
            8 => self.threshold = whole.clamp(1, 255) as u8,
            9 => self.ramp = whole as usize,
            10 => self.tint = (whole as usize).min(TINTS.len()),
            11 => self.cell_height = if whole >= 24 { 24 } else { 12 },
            12 => self.scanlines = whole != 0,
            13 => self.tear = whole != 0,
            14 => self.split = whole != 0,
            15 => self.effect = whole.min(EFFECTS),
            _ => {}
        }
    }

    fn capabilities(&self) -> TerminalCapabilities {
        TerminalCapabilities {
            color: match self.depth {
                1 => TerminalColorMode::Ansi256,
                2 => TerminalColorMode::Ansi16,
                3 => TerminalColorMode::Monochrome,
                _ => TerminalColorMode::TrueColor,
            },
            unicode: true,
        }
    }
}

/// How many moving effects there are, numbered from 1.
pub const EFFECTS: u32 = 6;

/// The studio: what it was given, and what it last made.
pub struct Studio {
    pub settings: Settings,
    input: Vec<u8>,
    source: Option<PixelBuffer>,
    custom_ramp: Vec<char>,
    raster: PixelBuffer,
    cells: CellFrame,
    shown: CellFrame,
    picture: PixelBuffer,
    text: String,
    font: Font,
}

impl Default for Studio {
    fn default() -> Self {
        Self::new()
    }
}

impl Studio {
    pub fn new() -> Self {
        Self {
            settings: Settings::default(),
            input: Vec::new(),
            source: None,
            custom_ramp: Vec::new(),
            raster: PixelBuffer::new(1, 1).expect("one pixel"),
            cells: CellFrame::default(),
            shown: CellFrame::default(),
            picture: PixelBuffer::new(1, 1).expect("one pixel"),
            text: String::new(),
            font: Font::pixel(),
        }
    }

    /// Room for `length` bytes from the page, which writes them where this points.
    pub fn input(&mut self, length: usize) -> &mut [u8] {
        self.input.clear();
        self.input.resize(length, 0);
        &mut self.input
    }

    /// Takes the bytes in the input as a picture of `width` by `height` straight RGBA pixels.
    /// False if they are not that many bytes, or the picture is empty or too large.
    pub fn load_picture(&mut self, width: u32, height: u32) -> bool {
        let fits = width > 0
            && height > 0
            && width <= MAX_PICTURE_SIDE
            && height <= MAX_PICTURE_SIDE
            && self.input.len() == width as usize * height as usize * 4;
        if !fits {
            return false;
        }
        let Ok(mut buffer) = PixelBuffer::new(width, height) else {
            return false;
        };
        buffer.pixels_mut().copy_from_slice(&self.input);
        self.source = Some(buffer);
        self.settings.effect = 0;
        self.input = Vec::new();
        true
    }

    /// Takes the bytes in the input as UTF-8: the characters to pick from, lightest first.
    /// Only characters one cell wide are kept; false if fewer than two are left.
    pub fn load_ramp(&mut self) -> bool {
        let Ok(text) = std::str::from_utf8(&self.input) else {
            return false;
        };
        let ramp: Vec<char> = text
            .chars()
            .filter(|&glyph| !glyph.is_control() && trend::text::columns(glyph) == 1)
            .take(256)
            .collect();
        if ramp.len() < 2 {
            return false;
        }
        self.custom_ramp = ramp;
        self.settings.ramp = RAMPS.len();
        true
    }

    /// Whether a picture has been handed in.
    pub fn has_picture(&self) -> bool {
        self.source.is_some()
    }

    fn ramp(&self) -> Vec<char> {
        match RAMPS.get(self.settings.ramp) {
            Some(ramp) => ramp.chars().collect(),
            None if self.custom_ramp.len() >= 2 => self.custom_ramp.clone(),
            None => RAMPS[0].chars().collect(),
        }
    }

    /// The size in cells for the settings: as many columns as asked for, and the rows that
    /// keep the picture's shape in cells twice as tall as wide.
    pub fn size(&self) -> (u16, u16) {
        let columns = self.settings.columns.clamp(16, MAX_COLUMNS);
        let (width, height) = match (&self.source, self.settings.effect) {
            (Some(source), 0) => (source.width() as f32, source.height() as f32),
            _ => (16.0, 9.0),
        };
        let rows = f32::from(columns) * height / width / 2.0;
        if rows <= f32::from(MAX_ROWS) {
            return (columns, (rows.round() as u16).max(1));
        }
        // A tall picture runs out of rows first: it gets fewer columns and keeps its shape.
        let columns = (f32::from(MAX_ROWS) * 2.0 * width / height).round() as u16;
        (columns.max(1), MAX_ROWS)
    }

    /// Makes the picture for `seconds`: cells, then pixels. False only if it is too large to
    /// hold.
    pub fn render(&mut self, seconds: f32) -> bool {
        self.make(seconds).is_some()
    }

    fn make(&mut self, seconds: f32) -> Option<()> {
        let settings = self.settings.clone();
        let (columns, rows) = self.size();
        self.cells.resize(columns, rows).ok()?;

        // [snippet:studio-pipeline]
        // The picture, scaled to the grid of pixels this style reads: one, two, four, six or
        // eight to a cell.
        let (across, down) = settings.style.grid();
        let (width, height) = (u32::from(columns) * across, u32::from(rows) * down);
        self.raster.resize(width, height).ok()?;
        self.fill_raster(&settings, seconds);

        // A character and two colours for every cell.
        self.encode(&settings, seconds);

        // The cells as a terminal with this many colours would show them.
        self.shown = shown_cells(self.cells.view(), settings.capabilities());
        let ink = self.touch_up(&settings, seconds);

        // The cells painted back into pixels, letters and all.
        let paint = CellPaint::new(settings.cell_height / 2, settings.cell_height)
            .with_colors(ink, Color::rgb(0, 0, 0));
        let (width, height) = paint.size(columns, rows);
        self.picture.resize(width, height).ok()?;
        trend_text::paint_cells(
            self.shown.view(),
            &paint,
            &self.font,
            &mut self.picture.view_mut(),
        );
        // [/snippet]

        if settings.split {
            split(
                &mut self.picture,
                (settings.cell_height / 6).max(1) as usize,
            );
        }
        if settings.scanlines {
            scanlines(&mut self.picture);
        }
        Some(())
    }

    /// The picture or the moving effect, at the raster's size, with its tones adjusted.
    fn fill_raster(&mut self, settings: &Settings, seconds: f32) {
        if settings.effect == RAIN {
            return;
        }
        let (width, height) = (self.raster.width(), self.raster.height());
        match (&self.source, settings.effect) {
            (Some(source), 0) => {
                let mut raster = self.raster.view_mut();
                raster.clear([0, 0, 0, 255]);
                raster.draw_image_smooth(source.view(), 0, 0, width, height);
            }
            (_, effect) => draw_effect(effect.max(1), self.raster.view_mut(), seconds),
        }
        tone(&mut self.raster, settings);
        if settings.dither > 0 {
            trend::dither::ordered_4x4_in_place(&mut self.raster, settings.dither);
        }
    }

    /// The raster into cells: TRend's encoders for blocks and Braille, the two here for a set
    /// of characters and for dots in one colour.
    fn encode(&mut self, settings: &Settings, seconds: f32) {
        if settings.effect == RAIN {
            return rain(&mut self.cells, seconds);
        }
        let ramp = self.ramp();
        let (pixels, cells) = (&self.raster, &mut self.cells);
        // The raster is exactly the size each encoder asks for, so none of these can fail.
        let _ = match settings.style {
            Style::Text => {
                ramp_cells(pixels, cells, &ramp);
                Ok(())
            }
            Style::Dots => {
                dot_cells(pixels, cells, settings.threshold);
                Ok(())
            }
            Style::HalfBlock => HalfBlock.encode(pixels.view(), cells.view_mut()),
            Style::Quadrant => Quadrant.encode(pixels.view(), cells.view_mut()),
            Style::Sextant => Sextant.encode(pixels.view(), cells.view_mut()),
            Style::Braille => Braille.encode(pixels.view(), cells.view_mut()),
        };
    }

    /// The ink and the tearing, on the cells as shown. Gives the colour that cells with no
    /// colour of their own are painted in.
    fn touch_up(&mut self, settings: &Settings, seconds: f32) -> Color {
        let ink = settings.tint.checked_sub(1).map(|index| TINTS[index]);
        if let Some(ink) = ink {
            // A character or a dot already says how bright its pixel was, so it takes the ink
            // at full strength. Blocks carry brightness in their colours and keep it.
            let flat =
                matches!(settings.style, Style::Text | Style::Dots) && settings.effect != RAIN;
            for cell in self.shown.cells_mut() {
                cell.foreground = if flat && cell.foreground.kind != 0 {
                    Color::rgb(ink[0], ink[1], ink[2])
                } else {
                    inked(cell.foreground, ink)
                };
                cell.background = inked(cell.background, ink);
            }
        }
        if settings.tear {
            tear(&mut self.shown, seconds);
        }
        let [red, green, blue] = ink.unwrap_or([228, 228, 228]);
        Color::rgb(red, green, blue)
    }

    /// The cells last made, as they are shown.
    pub fn shown(&self) -> &CellFrame {
        &self.shown
    }

    /// The picture last made: straight RGBA, row by row.
    pub fn picture(&self) -> &PixelBuffer {
        &self.picture
    }

    /// The cells last made as text: `kind` 0 plain, 1 with ANSI colour at the depth set, 2
    /// with every colour written out in full exactly as it is painted (which is what a page
    /// turning the text into markup wants).
    pub fn export(&mut self, kind: u32) -> &str {
        self.text = match kind {
            1 => ansi_text(self.shown.view(), self.settings.capabilities()),
            2 => ansi_text(
                self.shown.view(),
                TerminalCapabilities {
                    color: TerminalColorMode::TrueColor,
                    unicode: true,
                },
            ),
            _ => plain_text(self.shown.view(), true),
        };
        &self.text
    }
}

/// A colour reduced to how bright it is, in `ink`. The terminal's default stays the default.
fn inked(color: Color, ink: [u8; 3]) -> Color {
    if color.kind == 0 {
        return color;
    }
    let light = u16::from(luminance(color));
    let channel = |value: u8| (u16::from(value) * light / 255) as u8;
    Color::rgb(channel(ink[0]), channel(ink[1]), channel(ink[2]))
}

/// Brightness, contrast, saturation and inversion, on every pixel of the raster.
fn tone(raster: &mut PixelBuffer, settings: &Settings) {
    let plain = !settings.invert
        && settings.brightness == 0.0
        && settings.contrast == 0.0
        && settings.saturation == 1.0;
    if plain {
        return;
    }
    // The usual contrast curve: steeper through the middle as the setting rises.
    let level = settings.contrast * 255.0;
    let factor = 259.0 * (level + 255.0) / (255.0 * (259.0 - level));
    let lift = settings.brightness * 255.0;
    for pixel in raster.pixels_mut().as_chunks_mut::<4>().0 {
        let mut colour = [
            f32::from(pixel[0]),
            f32::from(pixel[1]),
            f32::from(pixel[2]),
        ];
        if settings.invert {
            colour = colour.map(|value| 255.0 - value);
        }
        let grey = 0.2126 * colour[0] + 0.7152 * colour[1] + 0.0722 * colour[2];
        for (channel, value) in pixel.iter_mut().zip(colour) {
            let value = grey + (value - grey) * settings.saturation;
            let value = factor * (value - 128.0) + 128.0 + lift;
            *channel = value.round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// A colour at full strength: the same hue with its strongest channel raised to 255. A
/// character already carries how bright the pixel was, so its colour should not dim it again.
fn vivid(pixel: [u8; 4]) -> Color {
    let most = pixel[0].max(pixel[1]).max(pixel[2]);
    if most == 0 {
        return Color::rgb(255, 255, 255);
    }
    let raise = |value: u8| (u16::from(value) * 255 / u16::from(most)) as u8;
    Color::rgb(raise(pixel[0]), raise(pixel[1]), raise(pixel[2]))
}

/// One character a pixel: the character says how bright, its colour says which hue.
fn ramp_cells(raster: &PixelBuffer, cells: &mut CellFrame, ramp: &[char]) {
    let pixels = raster.pixels().as_chunks::<4>().0;
    for (cell, &pixel) in cells.cells_mut().iter_mut().zip(pixels) {
        let light = usize::from(luminance(Color::rgb(pixel[0], pixel[1], pixel[2])));
        // Each character gets an equal share of the range, the last one included.
        let glyph = ramp[light * ramp.len() / 256];
        *cell = if glyph == ' ' {
            Cell::default()
        } else {
            Cell::with_glyph(glyph, vivid(pixel), Color::DEFAULT)
        };
    }
}

/// Which Braille dot (bit of the code point) sits at each place of the 2 × 4 cell, row by row.
const BRAILLE_DOTS: [u32; 8] = [0, 3, 1, 4, 2, 5, 6, 7];

/// Eight dots a cell in one colour: a dot is raised where the pixel is at least `threshold`
/// bright. The dots take the mean colour of the pixels that raised them, at full strength.
fn dot_cells(raster: &PixelBuffer, cells: &mut CellFrame, threshold: u8) {
    let width = usize::from(cells.width());
    let pixels = raster.pixels().as_chunks::<4>().0;
    let across = width * 2;
    for (index, cell) in cells.cells_mut().iter_mut().enumerate() {
        let (column, row) = (index % width, index / width);
        let (mut dots, mut sum, mut count) = (0_u32, [0_u32; 3], 0_u32);
        for (place, bit) in BRAILLE_DOTS.into_iter().enumerate() {
            let (x, y) = (column * 2 + place % 2, row * 4 + place / 2);
            let pixel = pixels[y * across + x];
            if luminance(Color::rgb(pixel[0], pixel[1], pixel[2])) >= threshold {
                dots |= 1 << bit;
                for (total, value) in sum.iter_mut().zip(pixel) {
                    *total += u32::from(value);
                }
                count += 1;
            }
        }
        let glyph = char::from_u32(0x2800 + dots).unwrap_or(' ');
        *cell = if count == 0 {
            Cell::with_glyph(glyph, Color::DEFAULT, Color::DEFAULT)
        } else {
            let mean = sum.map(|total| (total / count) as u8);
            Cell::with_glyph(
                glyph,
                vivid([mean[0], mean[1], mean[2], 255]),
                Color::DEFAULT,
            )
        };
    }
}

/// A number from 0 to 1 that depends only on what goes in: the same every time.
fn chance(a: u32, b: u32) -> f32 {
    let mut value = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA6B);
    value ^= value >> 15;
    value = value.wrapping_mul(0x2C1B_3C6D);
    value ^= value >> 12;
    (value & 0xFFFF) as f32 / 65535.0
}

/// A few rows slide sideways, differently eight times a second: a bad signal.
fn tear(cells: &mut CellFrame, seconds: f32) {
    let (width, height) = (usize::from(cells.width()), cells.height());
    if width < 4 {
        return;
    }
    let moment = (seconds * 8.0) as u32;
    for row in 0..height {
        if chance(moment, u32::from(row)) > 0.12 {
            continue;
        }
        let by = 1 + (chance(moment + 7, u32::from(row)) * 6.0) as usize;
        let line = &mut cells.cells_mut()[usize::from(row) * width..][..width];
        if chance(moment + 3, u32::from(row)) > 0.5 {
            line.rotate_left(by.min(width - 1));
        } else {
            line.rotate_right(by.min(width - 1));
        }
    }
}

/// Red pulled one way and blue the other by `shift` pixels: a cheap lens, or a tired tube.
fn split(picture: &mut PixelBuffer, shift: usize) {
    let width = picture.width() as usize;
    if shift == 0 || width <= shift * 2 {
        return;
    }
    let mut line = vec![0_u8; width * 4];
    for row in picture.pixels_mut().chunks_exact_mut(width * 4) {
        line.copy_from_slice(row);
        for x in 0..width {
            row[x * 4] = line[x.saturating_sub(shift) * 4];
            row[x * 4 + 2] = line[(x + shift).min(width - 1) * 4 + 2];
        }
    }
}

/// Every other pair of rows a little darker.
fn scanlines(picture: &mut PixelBuffer) {
    let width = picture.width() as usize;
    for (y, row) in picture.pixels_mut().chunks_exact_mut(width * 4).enumerate() {
        if y % 4 < 2 {
            continue;
        }
        for pixel in row.as_chunks_mut::<4>().0 {
            for channel in &mut pixel[..3] {
                *channel = (u16::from(*channel) * 150 / 255) as u8;
            }
        }
    }
}

const RAIN: u32 = 6;

/// The moving effects that are pictures first: 1 plasma, 2 rings, 3 a tunnel, 4 blobs,
/// 5 stars. (6 is rain, which is made of characters from the start.)
fn draw_effect(effect: u32, mut pixels: PixelViewMut<'_>, seconds: f32) {
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    let colour = |pixels: &mut PixelViewMut<'_>, x: u32, y: u32, rgb: [u8; 3]| {
        pixels.set(x as i32, y as i32, [rgb[0], rgb[1], rgb[2], 255]);
    };
    for y in 0..pixels.height() {
        for x in 0..pixels.width() {
            // -1 to 1 down the picture, and as far across as its shape goes.
            let v = (y as f32 + 0.5) / height * 2.0 - 1.0;
            let u = ((x as f32 + 0.5) / width * 2.0 - 1.0) * (16.0 / 9.0);
            let (distance, angle) = ((u * u + v * v).sqrt(), v.atan2(u));
            let rgb = match effect {
                2 => {
                    // Rings opening from the middle, with a sweep going round them.
                    let ring = (distance * 9.0 - seconds * 2.2).sin();
                    let sweep = 0.5 + 0.5 * (angle * 3.0 + seconds * 0.9).sin();
                    let light = ring.max(0.0) * (0.3 + 0.7 * sweep) * (1.2 - distance * 0.5);
                    mix([0, 0, 0], [255, 255, 255], light)
                }
                3 => {
                    // A tunnel of checkered walls, darker the further down it you look.
                    let depth = 0.5 / distance.max(0.02) + seconds * 1.1;
                    let turn = angle / std::f32::consts::PI + seconds * 0.08;
                    let checker = ((depth * 3.0).floor() as i32 + (turn * 6.0).floor() as i32) & 1;
                    let fog = (distance * 1.5).min(1.0);
                    let shade = fog * if checker == 0 { 1.0 } else { 0.22 };
                    mix([0, 0, 0], palette(depth * 0.07 + turn * 0.5), shade)
                }
                4 => {
                    let mut field = 0.0;
                    for ball in 0..5 {
                        let phase = ball as f32 * 1.7;
                        let (bx, by) = (
                            1.1 * (seconds * 0.6 + phase).sin(),
                            0.7 * (seconds * 0.8 + phase * 1.3).cos(),
                        );
                        field += 0.11 / ((u - bx).powi(2) + (v - by).powi(2)).max(0.0005);
                    }
                    // A soft glow round each blob, and a bright body where they run together.
                    let glow = (field * 0.28).min(0.35);
                    let body = ((field - 1.0) * 1.6).clamp(0.0, 0.65);
                    mix(
                        [0, 0, 0],
                        palette(field * 0.07 + seconds * 0.05),
                        glow + body,
                    )
                }
                5 => {
                    // Stars drifting out from the middle, a few to a cell of a turning grid.
                    let mut light = 0.0_f32;
                    for layer in 0..3_u32 {
                        let speed = 0.25 + layer as f32 * 0.22;
                        let reach = (distance * (1.0 + layer as f32 * 0.6) - seconds * speed)
                            .rem_euclid(1.0);
                        let slot = ((angle + TAU) * 28.0) as u32 + layer * 97;
                        let at = chance(slot, layer + 11);
                        let near = 1.0 - ((reach - at).abs() * 40.0).min(1.0);
                        light = light.max(near * (0.4 + distance.min(1.0) * 0.6));
                    }
                    mix([0, 0, 8], [255, 255, 255], light)
                }
                _ => {
                    // Plasma: four waves added up and run through the palette.
                    let wave = (u * 3.1 + seconds).sin()
                        + (v * 4.3 - seconds * 1.3).sin()
                        + ((u + v) * 2.7 + seconds * 0.7).sin()
                        + (distance * 6.0 - seconds * 1.9).sin();
                    let light = 0.55 + 0.45 * (wave * 1.3).sin();
                    mix([0, 0, 0], palette(wave * 0.12 + seconds * 0.04), light)
                }
            };
            colour(&mut pixels, x, y, rgb);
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

// What the page calls.

thread_local! {
    static STUDIO: RefCell<Studio> = RefCell::new(Studio::new());
}

fn with<R>(run: impl FnOnce(&mut Studio) -> R) -> R {
    STUDIO.with(|studio| run(&mut studio.borrow_mut()))
}

/// Room for `length` bytes in the module's memory, for the page to write a picture's pixels or
/// a set of characters into. The room lasts until the next call here.
#[unsafe(no_mangle)]
pub extern "C" fn studio_input(length: u32) -> *mut u8 {
    with(|studio| studio.input(length as usize).as_mut_ptr())
}

/// Takes what was written as a picture of `width` by `height` RGBA pixels. 1 if it was taken.
#[unsafe(no_mangle)]
pub extern "C" fn studio_picture(width: u32, height: u32) -> u32 {
    with(|studio| u32::from(studio.load_picture(width, height)))
}

/// Takes what was written as the characters to pick from, lightest first. 1 if it was taken.
#[unsafe(no_mangle)]
pub extern "C" fn studio_ramp() -> u32 {
    with(|studio| u32::from(studio.load_ramp()))
}

/// Sets setting `key` (see [`Settings::set`]).
#[unsafe(no_mangle)]
pub extern "C" fn studio_set(key: u32, value: f64) {
    with(|studio| studio.settings.set(key, value));
}

/// Makes the picture for `seconds`. 1 if it was made.
#[unsafe(no_mangle)]
pub extern "C" fn studio_render(seconds: f64) -> u32 {
    with(|studio| u32::from(studio.render(seconds as f32)))
}

/// One fact about what was last made: 0 the picture's width in pixels, 1 its height, 2 the
/// columns of characters, 3 the rows, 4 whether a picture has been handed in.
#[unsafe(no_mangle)]
pub extern "C" fn studio_made(what: u32) -> u32 {
    with(|studio| match what {
        0 => studio.picture.width(),
        1 => studio.picture.height(),
        2 => u32::from(studio.shown.width()),
        3 => u32::from(studio.shown.height()),
        4 => u32::from(studio.has_picture()),
        _ => 0,
    })
}

/// Where the picture last made is: [`studio_made`] 0 by 1 RGBA pixels.
#[unsafe(no_mangle)]
pub extern "C" fn studio_pixels() -> *const u8 {
    with(|studio| studio.picture.pixels().as_ptr())
}

/// Makes the text of what was last made (`kind` 0 plain, 1 ANSI at the depth set, 2 ANSI with
/// every colour in full) and returns its length in bytes; [`studio_text`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn studio_export(kind: u32) -> u32 {
    with(|studio| studio.export(kind).len() as u32)
}

/// Where the text made by [`studio_export`] is, as UTF-8.
#[unsafe(no_mangle)]
pub extern "C" fn studio_text() -> *const u8 {
    with(|studio| studio.text.as_ptr())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(studio: &mut Studio, width: u32, height: u32) {
        let input = studio.input((width * height * 4) as usize);
        for (index, pixel) in input.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (index as u32 % width, index as u32 / width);
            *pixel = [
                (x * 255 / width) as u8,
                (y * 255 / height) as u8,
                if x < width / 2 { 30 } else { 220 },
                255,
            ];
        }
        assert!(studio.load_picture(width, height));
    }

    #[test]
    fn every_style_at_every_depth_makes_cells_a_picture_and_text() {
        let mut studio = Studio::new();
        picture(&mut studio, 64, 48);
        for style in 0..6 {
            for depth in 0..4 {
                studio.settings.set(0, 40.0);
                studio.settings.set(1, f64::from(style));
                studio.settings.set(2, f64::from(depth));
                assert!(studio.render(0.0));
                let (columns, rows) = (studio.shown().width(), studio.shown().height());
                // 64 by 48 in cells twice as tall as wide: 40 columns need 15 rows.
                assert_eq!((columns, rows), (40, 15), "style {style}");
                assert_eq!(studio.picture().width(), 40 * 6);
                assert_eq!(studio.picture().height(), 15 * 12);
                let lit = studio
                    .picture()
                    .pixels()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|pixel| pixel[..3] != [0, 0, 0])
                    .count();
                assert!(lit > 200, "style {style} depth {depth}: {lit} pixels lit");
                let plain = studio.export(0).to_owned();
                assert_eq!(plain.lines().count(), 15);
                assert!(!plain.contains('\x1b'));
                let ansi = studio.export(1).to_owned();
                assert_eq!(ansi.lines().count(), 15);
                let colour = match depth {
                    0 => ansi.contains("\x1b[38;2;"),
                    1 => ansi.contains("\x1b[38;5;"),
                    2 => (30..38)
                        .chain(90..98)
                        .any(|code| ansi.contains(&format!("\x1b[{code}m"))),
                    _ => !ansi.contains("\x1b[3") && !ansi.contains("\x1b[9"),
                };
                assert!(colour, "style {style} depth {depth}: {ansi:?}");
            }
        }
    }

    #[test]
    fn a_set_of_characters_from_the_page_is_what_the_text_is_made_of() {
        let mut studio = Studio::new();
        picture(&mut studio, 64, 48);
        let set = " ·+日X";
        studio.input(set.len()).copy_from_slice(set.as_bytes());
        assert!(studio.load_ramp());
        assert!(studio.render(0.0));
        let text = studio.export(0).to_owned();
        // The wide character was left out; the rest are all that is used.
        assert!(text.chars().all(|glyph| " ·+X\n".contains(glyph)), "{text}");
        assert!(text.contains('X') && text.contains('·'));
        // One character is not a set.
        studio.input(1).copy_from_slice(b"#");
        assert!(!studio.load_ramp());
    }

    #[test]
    fn a_tall_picture_keeps_its_shape_when_it_runs_out_of_rows() {
        let mut studio = Studio::new();
        picture(&mut studio, 100, 300);
        studio.settings.set(0, 240.0);
        // 240 columns would need 360 rows; at the most rows there are, 107 columns keep the shape.
        assert_eq!(studio.size(), (107, MAX_ROWS));
        studio.settings.set(0, 60.0);
        assert_eq!(studio.size(), (60, 90));
    }

    #[test]
    fn a_picture_of_the_wrong_size_is_refused_and_the_last_one_kept() {
        let mut studio = Studio::new();
        picture(&mut studio, 8, 8);
        studio.input(10);
        assert!(!studio.load_picture(8, 8));
        studio.input(0);
        assert!(!studio.load_picture(0, 0));
        assert!(!studio.load_picture(MAX_PICTURE_SIDE + 1, 1));
        assert!(studio.has_picture());
        assert!(studio.render(0.0));
    }

    #[test]
    fn effects_move_and_the_signal_touches_change_the_picture() {
        let mut studio = Studio::new();
        studio.settings.set(0, 48.0);
        for effect in 1..=EFFECTS {
            studio.settings.set(15, f64::from(effect));
            assert!(studio.render(1.0));
            // Sixteen by nine in cells twice as tall as wide.
            assert_eq!((studio.shown().width(), studio.shown().height()), (48, 14));
            let first = studio.picture().pixels().to_vec();
            assert!(
                first
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[..3] != [0, 0, 0])
            );
            assert!(studio.render(2.3));
            assert_ne!(
                first,
                studio.picture().pixels(),
                "effect {effect} stands still"
            );
        }
        studio.settings.set(15, 1.0);
        assert!(studio.render(1.0));
        let plain = studio.picture().pixels().to_vec();
        for key in [12, 14, 7, 10] {
            studio.settings.set(key, 1.0);
            assert!(studio.render(1.0));
            assert_ne!(
                plain,
                studio.picture().pixels(),
                "setting {key} changed nothing"
            );
            studio.settings.set(key, 0.0);
        }
        // The same moment gives the same picture: nothing here is left to chance.
        assert!(studio.render(1.0));
        assert_eq!(plain, studio.picture().pixels());
    }

    #[test]
    fn one_colour_dots_rise_only_where_the_picture_is_bright() {
        let mut studio = Studio::new();
        let input = studio.input(32 * 32 * 4);
        for (index, pixel) in input.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let bright = index % 32 >= 16;
            *pixel = if bright {
                [240, 240, 240, 255]
            } else {
                [10, 10, 10, 255]
            };
        }
        assert!(studio.load_picture(32, 32));
        studio.settings.set(0, 16.0);
        studio.settings.set(1, 5.0);
        assert!(studio.render(0.0));
        let width = usize::from(studio.shown().width());
        for (index, cell) in studio.shown().cells().iter().enumerate() {
            let expected = if index % width >= width / 2 {
                '⣿'
            } else {
                '⠀'
            };
            assert_eq!(char::from_u32(cell.glyph), Some(expected));
        }
    }
}
