//! ExploreMinal's logo: a folder with a terminal prompt on it, and the name beside it.
//!
//! It is drawn as pixels with square proportions at four times the detail it is shown at, then
//! shrunk (each shown pixel the average of what it covers) and encoded with the sextant
//! encoder, so its curves and letters come out smooth at any terminal size. The prompt's
//! cursor can blink: both looks are kept, so blinking costs nothing.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use trend::{CellFrame, Color, PixelBuffer, PixelViewMut, RenderError, Viewport};
use trend_text::{Font, TextStyle, draw_text};

use crate::icons::{IconAsset, IconFamily, IconRegistry, UiIcon};
use crate::imaging::CellImager;
use crate::settings::CellStyle;

/// What to draw.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum LogoKind {
    /// The folder alone.
    Mark,
    /// The folder and the name.
    Full,
}

/// Square drawing pixels to one cell, across and down: a cell is about twice as tall as wide.
const ACROSS: u32 = 6;
const DOWN: u32 = 12;

/// The name, in two colours.
const FIRST: &str = "Explore";
const SECOND: &str = "Minal";

const ORANGE: [u8; 3] = [255, 106, 0];
const YELLOW: [u8; 3] = [255, 214, 40];
const INK: [u8; 3] = [28, 24, 22];

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct Key {
    kind: LogoKind,
    /// The most cells the name may take, as [`fitted_room`] gives it.
    room: u16,
    rows: u16,
    cursor: bool,
    /// The colour of "Explore".
    ink: (u8, u8, u8),
}

/// The logo, drawn once per size and look.
#[derive(Default)]
pub struct Logo {
    imager: CellImager,
    cache: HashMap<Key, CellFrame>,
    icons: HashMap<IconKey, CellFrame>,
    generation: u64,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct IconKey {
    icon: UiIcon,
    family: IconFamily,
    columns: u16,
    rows: u16,
    /// The colour it is drawn in, if not its own.
    ink: Option<(u8, u8, u8)>,
}

impl std::fmt::Debug for Logo {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Logo")
            .field("cached", &self.cache.len())
            .finish()
    }
}

/// The font the name is set in for this run, and its file's name when it came from the logo
/// fonts folder.
struct NameFont {
    font: Font,
    picked: Option<String>,
}

/// Where fonts for the name are kept: one folder per family, holding `.ttf` and `.otf` files.
/// Next to the program first, then in the source folder it was built from.
fn fonts_folder() -> Option<PathBuf> {
    let mut places = Vec::new();
    if let Ok(program) = std::env::current_exe()
        && let Some(folder) = program.parent()
    {
        places.push(folder.join("fonts").join("logo"));
        // target/release -> the app's folder.
        places.push(folder.join("../../assets/fonts/logo"));
    }
    places.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/logo"));
    places.into_iter().find(|place| place.is_dir())
}

fn is_font(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| matches!(extension.to_ascii_lowercase().as_str(), "ttf" | "otf"))
}

/// A number that differs from run to run: the clock's nanoseconds, stirred.
fn dice() -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos() as u64);
    let mut value = nanos ^ u64::from(std::process::id()).rotate_left(32);
    value ^= value >> 33;
    value = value.wrapping_mul(0xff51_afd7_ed55_8ccd);
    value ^ (value >> 33)
}

/// A font picked at random from the logo fonts folder: a family first, so each family has the
/// same chance, then one of its files. `EXPLOREMINAL_LOGO_FONT` names a file to use instead.
fn picked_font() -> Option<(Font, String)> {
    let load = |path: &std::path::Path| -> Option<(Font, String)> {
        let bytes = std::fs::read(path).ok()?;
        let font = Font::from_ttf(bytes).ok()?;
        let name = path.file_stem()?.to_string_lossy().into_owned();
        Some((font, name))
    };
    // Tests draw with the system's font, the same every run.
    if cfg!(test) {
        return None;
    }
    if let Some(chosen) = std::env::var_os("EXPLOREMINAL_LOGO_FONT") {
        return load(std::path::Path::new(&chosen));
    }
    let folder = fonts_folder()?;
    let mut families: Vec<Vec<PathBuf>> = std::fs::read_dir(&folder)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter_map(|path| {
            if path.is_dir() {
                let mut files: Vec<PathBuf> = std::fs::read_dir(&path)
                    .ok()?
                    .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                    .filter(|file| is_font(file))
                    .collect();
                files.sort();
                (!files.is_empty()).then_some(files)
            } else {
                is_font(&path).then(|| vec![path])
            }
        })
        .collect();
    families.sort();
    let mut roll = dice();
    // A family that will not load gives way to the next.
    for _ in 0..families.len() {
        let family = families.remove((roll % families.len() as u64) as usize);
        roll /= 7;
        let file = &family[(roll % family.len() as u64) as usize];
        roll /= 7;
        if let Some(found) = load(file) {
            return Some(found);
        }
        if families.is_empty() {
            break;
        }
    }
    None
}

fn name_font() -> &'static NameFont {
    static FONT: OnceLock<NameFont> = OnceLock::new();
    FONT.get_or_init(|| {
        if let Some((font, picked)) = picked_font() {
            return NameFont {
                font,
                picked: Some(picked),
            };
        }
        NameFont {
            font: system_bold(),
            picked: None,
        }
    })
}

fn font() -> &'static Font {
    &name_font().font
}

/// The font file the name is set in this run, when one was picked from the logo fonts folder.
pub fn font_name() -> Option<&'static str> {
    name_font().picked.as_deref()
}

/// Whether the name is set in the pixel font at small sizes: only with the system's font. A
/// picked font is shown at every size, however it comes out.
fn pixel_when_small() -> bool {
    name_font().picked.is_none()
}

/// A bold font for the name where the system has one, else a regular one, else the pixel font.
fn system_bold() -> Font {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(windows) = std::env::var_os("WINDIR").or_else(|| std::env::var_os("SystemRoot")) {
        let fonts = PathBuf::from(windows).join("Fonts");
        for name in ["segoeuib.ttf", "arialbd.ttf", "segoeui.ttf", "arial.ttf"] {
            candidates.push(fonts.join(name));
        }
    }
    for path in [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans-Bold.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
        "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "/Library/Fonts/Arial Bold.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ] {
        candidates.push(PathBuf::from(path));
    }
    candidates
        .into_iter()
        .find_map(|path| {
            let bytes = std::fs::read(path).ok()?;
            (bytes.len() < 64 * 1024 * 1024)
                .then(|| Font::from_ttf(bytes).ok())
                .flatten()
        })
        .unwrap_or_else(Font::pixel)
}

/// How far the name's letters reach above and below the top of their line, as parts of the
/// font's size: (top, bottom). Fonts differ a lot here; one with small letters in a big line,
/// or capitals only, would otherwise come out small.
fn ink_reach(font: &Font) -> (f32, f32) {
    const PROBE: f32 = 80.0;
    let style = TextStyle::new(PROBE, [255, 255, 255, 255]);
    let text = format!("{FIRST}{SECOND}");
    let wide = font.measure(&text, &style).width.ceil().max(1.0) as u32 + 8;
    let tall = (PROBE * 2.0) as u32;
    let Ok(mut probe) = PixelBuffer::new(wide, tall) else {
        return (0.0, 1.0);
    };
    let line = PROBE * 0.5;
    draw_text(&mut probe.view_mut(), 4.0, line, &text, font, &style);
    let stride = wide as usize * 4;
    let inked: Vec<usize> = probe
        .pixels()
        .chunks(stride)
        .enumerate()
        .filter(|(_, row)| row.chunks(4).any(|pixel| pixel[3] > 96))
        .map(|(row, _)| row)
        .collect();
    match (inked.first(), inked.last()) {
        (Some(&top), Some(&bottom)) => (
            (top as f32 - line) / PROBE,
            (bottom as f32 + 1.0 - line) / PROBE,
        ),
        _ => (0.0, 1.0),
    }
}

/// [`ink_reach`] for the name's font, worked out once.
fn reach() -> (f32, f32) {
    static REACH: OnceLock<(f32, f32)> = OnceLock::new();
    *REACH.get_or_init(|| ink_reach(font()))
}

/// The share of the logo's height the name's letters fill, top of the tallest to the foot of
/// the lowest.
const NAME_FILL: f32 = 0.8;

/// The fewest shown pixel rows the name's letters may take when it is set smaller to fit its
/// room: fewer, and they turn to blobs. A name that will not fit at this size is not shown.
const SMALLEST_SHOWN: f32 = 8.0;

/// The name's size (a line this many drawing pixels tall) for a logo `height` pixels tall:
/// sized so its letters fill [`NAME_FILL`] of the height, then made smaller if it would be
/// wider than `room` cells.
fn name_size(height: f32, room: u16) -> f32 {
    let (top, bottom) = reach();
    let natural = (height * NAME_FILL / (bottom - top).max(0.2))
        .floor()
        .max(1.0);
    let widest = f32::from(room) * ACROSS as f32;
    let wide = full_name_width(natural);
    if wide <= widest {
        return natural;
    }
    // Drawing pixels to a shown pixel, down.
    let per_shown = (DOWN / SHOWN.1) as f32;
    let smallest = (SMALLEST_SHOWN * per_shown / (bottom - top).max(0.2)).ceil();
    (natural * widest / wide)
        .floor()
        .max(smallest.min(natural))
        .max(1.0)
}

/// The name's width in drawing pixels at `size`.
fn full_name_width(size: f32) -> f32 {
    let style = TextStyle::new(size, [0; 4]);
    font().measure(FIRST, &style).width + font().measure(SECOND, &style).width
}

/// The room the name is given for a logo `rows` tall within `room` cells: never more than it
/// takes at its full size, so a window wider than that draws the same logo (and the cache keeps
/// it) at every width.
fn fitted_room(rows: u16, room: u16) -> u16 {
    if rows < OUTLINE_ROWS && pixel_when_small() {
        return 0;
    }
    let height = f32::from(rows) * DOWN as f32;
    let (top, bottom) = reach();
    let natural = (height * NAME_FILL / (bottom - top).max(0.2))
        .floor()
        .max(1.0);
    let full = (full_name_width(natural) / ACROSS as f32).ceil() as u16;
    room.min(full)
}

/// The folder's width for a logo `height` drawing pixels tall.
fn mark_width(height: f32) -> f32 {
    (height * 1.22).round()
}

/// Below this many rows the name is set in the built-in pixel font, one font pixel to one
/// shown pixel: an outline font that small loses the gaps between strokes (the dot of the i).
const OUTLINE_ROWS: u16 = 7;

/// Shown pixels to a cell, across and down, for the sextant encoder.
const SHOWN: (u32, u32) = (2, 3);

/// The pixel font's line for a logo `rows` tall, in shown pixels.
fn pixel_size(rows: u16) -> f32 {
    let line = (f32::from(rows) * SHOWN.1 as f32 * 0.8 / 10.0)
        .floor()
        .max(1.0);
    line * 10.0
}

/// The name's width in drawing pixels for a logo `rows` tall.
fn name_width(rows: u16, room: u16) -> f32 {
    if rows < OUTLINE_ROWS && pixel_when_small() {
        let style = TextStyle::new(pixel_size(rows), [0; 4]);
        let shown = Font::pixel()
            .measure(&format!("{FIRST}{SECOND}"), &style)
            .width;
        return shown * (ACROSS / SHOWN.0) as f32;
    }
    let height = f32::from(rows) * DOWN as f32;
    full_name_width(name_size(height, room))
}

/// Where the name starts, in drawing pixels, for a logo `height` tall.
fn name_x(height: f32) -> f32 {
    mark_width(height) + (height * 0.24).round()
}

/// The name in the pixel font on the shown pixels, from shown column `x`.
fn draw_pixel_name(view: &mut PixelViewMut<'_>, x: f32, rows: u16, ink: [u8; 3]) {
    let font = Font::pixel();
    let size = pixel_size(rows);
    let top = ((view.height() as f32 - size) / 2.0).round();
    let mut pen = x;
    pen += draw_text(
        view,
        pen,
        top,
        FIRST,
        &font,
        &TextStyle::new(size, opaque(ink)),
    );
    let count = SECOND.chars().count().max(2) - 1;
    for (index, letter) in SECOND.chars().enumerate() {
        let color = mix(ORANGE, YELLOW, index as f32 / count as f32);
        let mut one = [0; 4];
        let letter = letter.encode_utf8(&mut one);
        let style = TextStyle::new(size, opaque(color));
        draw_text(view, pen, top, letter, &font, &style);
        // The pixel font's advance between letters.
        pen += font.measure(&format!("{letter}{letter}"), &style).width
            - font.measure(letter, &style).width;
    }
}

impl Logo {
    /// How many cells wide the logo is at `rows` rows, with `room` cells to spare for it. A
    /// wide font's name is set smaller to fit the room, but its letters stay at least
    /// [`SMALLEST_SHOWN`] pixels tall, so the answer can be wider than `room`: then there is no
    /// room for the name.
    pub fn width(kind: LogoKind, rows: u16, room: u16) -> u16 {
        let height = f32::from(rows) * DOWN as f32;
        let mut wide = mark_width(height);
        if kind == LogoKind::Full {
            let name_room = Self::name_room(rows, room);
            wide = name_x(height) + name_width(rows, name_room) + height * 0.08;
        }
        (wide / ACROSS as f32).ceil() as u16
    }

    /// The cells left for the name out of `room` for the whole logo, as [`fitted_room`] gives
    /// them.
    fn name_room(rows: u16, room: u16) -> u16 {
        let height = f32::from(rows) * DOWN as f32;
        let before = ((name_x(height) + height * 0.08) / ACROSS as f32).ceil() as u16;
        fitted_room(rows, room.saturating_sub(before))
    }

    /// The logo `rows` rows tall within `room` cells (see [`Self::width`]), with "Explore" in
    /// `ink` and the prompt's cursor shown or not. What it does not cover is left as the
    /// terminal's default colour, so it takes the colour of whatever it is laid on. `None` if
    /// it could not be drawn.
    pub fn cells(
        &mut self,
        kind: LogoKind,
        rows: u16,
        room: u16,
        cursor: bool,
        ink: Color,
    ) -> Option<&CellFrame> {
        if rows == 0 {
            return None;
        }
        let key = Key {
            kind,
            room: if kind == LogoKind::Full {
                Self::name_room(rows, room)
            } else {
                0
            },
            rows,
            cursor,
            ink: (ink.red, ink.green, ink.blue),
        };
        if !self.cache.contains_key(&key) {
            let cells = self.render(key).ok()?;
            if self.cache.len() > 32 {
                self.cache.clear();
            }
            self.cache.insert(key, cells);
        }
        self.cache.get(&key)
    }

    /// A toolbar icon the same way: hard edged, in sextants, as large a square as
    /// `columns` × `rows` holds, centred. Small icons keep their shape this way where smooth
    /// shrinking would blur them into blobs.
    pub fn icon(
        &mut self,
        icon: UiIcon,
        family: IconFamily,
        columns: u16,
        rows: u16,
        ink: Option<Color>,
    ) -> Option<&CellFrame> {
        if columns == 0 || rows == 0 {
            return None;
        }
        let key = IconKey {
            icon,
            family,
            columns,
            rows,
            ink: ink.map(|ink| (ink.red, ink.green, ink.blue)),
        };
        if !self.icons.contains_key(&key) {
            let asset = IconRegistry.ui_asset(icon, family);
            let cells = self.render_icon(asset, columns, rows, ink).ok()?;
            if self.icons.len() > 64 {
                self.icons.clear();
            }
            self.icons.insert(key, cells);
        }
        self.icons.get(&key)
    }

    fn render_icon(
        &mut self,
        asset: &IconAsset,
        columns: u16,
        rows: u16,
        ink: Option<Color>,
    ) -> Result<CellFrame, RenderError> {
        let mut source = PixelBuffer::new(asset.width, asset.height)
            .map_err(|_| RenderError::CellBuffer("the icon is too big"))?;
        source.pixels_mut().copy_from_slice(&asset.pixels);
        if let Some(ink) = ink {
            for pixel in source.pixels_mut().chunks_mut(4) {
                pixel[..3].copy_from_slice(&[ink.red, ink.green, ink.blue]);
            }
        }
        // Clear: what the icon does not cover takes the colour it is laid on.
        let ground = [0, 0, 0, 0];
        // The largest square, in cell widths: a cell is two widths tall.
        let side = u32::from(columns).min(u32::from(rows) * 2);
        let (wide, tall) = (side * SHOWN.0, side * SHOWN.1 / 2);
        let (full_wide, full_tall) = (u32::from(columns) * SHOWN.0, u32::from(rows) * SHOWN.1);
        let area = ((full_wide - wide) / 2, (full_tall - tall) / 2, wide, tall);
        let mut out = CellFrame::default();
        self.generation = self.generation.wrapping_add(1);
        self.imager.draw_native(
            CellStyle::Sextant,
            Viewport {
                width: columns,
                height: rows,
            },
            0,
            self.generation,
            &mut out,
            |mut pixels, _spec| {
                pixels.clear(ground);
                shrink_into(&source, &mut pixels, ground, area);
            },
        )?;
        Ok(out)
    }

    fn render(&mut self, key: Key) -> Result<CellFrame, RenderError> {
        let height = f32::from(key.rows) * DOWN as f32;
        let columns = if key.kind == LogoKind::Full {
            let wide = name_x(height) + name_width(key.rows, key.room) + height * 0.08;
            (wide / ACROSS as f32).ceil() as u16
        } else {
            Self::width(key.kind, key.rows, 0)
        };
        let (wide, tall) = (u32::from(columns) * ACROSS, u32::from(key.rows) * DOWN);
        let ground = [0, 0, 0, 0];
        let ink = [key.ink.0, key.ink.1, key.ink.2];
        let mut source = PixelBuffer::new(wide, tall)
            .map_err(|_| RenderError::CellBuffer("the logo is too big"))?;
        {
            // Drawn clear: each pixel's alpha says how much of it the logo covers.
            let mut view = source.view_mut();
            view.clear([0, 0, 0, 0]);
            draw_mark(&mut view, tall as f32, key.cursor);
            if key.kind == LogoKind::Full && (key.rows >= OUTLINE_ROWS || !pixel_when_small()) {
                draw_name(&mut view, name_x(tall as f32), tall as f32, key.room, ink)?;
            }
        }
        // A picked font is shown small too; thickening its strokes by a drawing pixel keeps
        // thin ones from vanishing when they are shrunk.
        if key.kind == LogoKind::Full
            && key.rows < OUTLINE_ROWS
            && !pixel_when_small()
            && thin(&source, name_x(tall as f32) as u32, (columns, key.rows))
        {
            thicken(&mut source);
        }
        let mut out = CellFrame::default();
        self.generation = self.generation.wrapping_add(1);
        self.imager.draw_native(
            CellStyle::Sextant,
            Viewport {
                width: columns,
                height: key.rows,
            },
            0,
            self.generation,
            &mut out,
            |mut pixels, _spec| {
                shrink(&source, &mut pixels, ground);
                if key.kind == LogoKind::Full && key.rows < OUTLINE_ROWS && pixel_when_small() {
                    let x = (name_x(tall as f32) / (ACROSS / SHOWN.0) as f32).round();
                    draw_pixel_name(&mut pixels, x, key.rows, ink);
                }
            },
        )?;
        Ok(out)
    }
}

/// Whether the strokes right of drawing column `from` are too thin to survive shrinking to
/// `cells` (columns, rows) of sextants: more than a fifth of their ink falls in shown pixels
/// too little covered to be lit.
fn thin(source: &PixelBuffer, from: u32, cells: (u16, u16)) -> bool {
    let view = source.view();
    let (source_wide, source_tall) = (view.width(), view.height());
    let (wide, tall) = (u32::from(cells.0) * SHOWN.0, u32::from(cells.1) * SHOWN.1);
    let pixels = source.pixels();
    let stride = source_wide as usize * 4;
    let (block_x, block_y) = (source_wide / wide.max(1), source_tall / tall.max(1));
    let (mut kept, mut ink) = (0_u64, 0_u64);
    for row in 0..tall {
        for column in from / block_x.max(1)..wide {
            let mut cover = 0_u32;
            for y in row * block_y..((row + 1) * block_y).min(source_tall) {
                for x in column * block_x..((column + 1) * block_x).min(source_wide) {
                    cover += u32::from(pixels[y as usize * stride + x as usize * 4 + 3]);
                }
            }
            ink += u64::from(cover);
            if cover * 10 >= block_x * block_y * 255 * 4 {
                kept += u64::from(cover);
            }
        }
    }
    kept * 5 < ink * 4
}

/// Grows what is drawn by one pixel all round: each clear or part-covered pixel takes its most
/// covered neighbour's colour.
fn thicken(buffer: &mut PixelBuffer) {
    let (wide, tall) = {
        let view = buffer.view();
        (view.width() as usize, view.height() as usize)
    };
    let before = buffer.pixels().to_vec();
    let pixels = buffer.pixels_mut();
    for y in 0..tall {
        for x in 0..wide {
            let mut best = [0_u8; 4];
            for (dx, dy) in [(0, 0), (-1, 0), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                if nx < 0 || ny < 0 || nx as usize >= wide || ny as usize >= tall {
                    continue;
                }
                let at = (ny as usize * wide + nx as usize) * 4;
                if before[at + 3] > best[3] {
                    best.copy_from_slice(&before[at..at + 4]);
                }
            }
            let at = (y * wide + x) * 4;
            pixels[at..at + 4].copy_from_slice(&best);
        }
    }
}

/// Shrinks the drawing onto `target`. Each pixel shown is either the logo, in the average
/// colour of what covers it, or the background: never a blend of the two. A cell of the
/// sextant encoder holds only two colours, and soft edges would cost the letters their shape.
fn shrink(source: &PixelBuffer, target: &mut PixelViewMut<'_>, ground: [u8; 4]) {
    let whole = (0, 0, target.width(), target.height());
    shrink_into(source, target, ground, whole);
}

/// [`shrink`] into the part of `target` at `(x, y)`, `wide` × `tall`.
fn shrink_into(
    source: &PixelBuffer,
    target: &mut PixelViewMut<'_>,
    ground: [u8; 4],
    (origin_x, origin_y, wide, tall): (u32, u32, u32, u32),
) {
    let (wide, tall) = (wide.max(1), tall.max(1));
    let view = source.view();
    let (source_wide, source_tall) = (view.width(), view.height());
    let pixels = source.pixels();
    let stride = source_wide as usize * 4;
    for row in 0..tall {
        let (top, bottom) = (
            row * source_tall / tall,
            ((row + 1) * source_tall / tall).max(row * source_tall / tall + 1),
        );
        for column in 0..wide {
            let (left, right) = (
                column * source_wide / wide,
                ((column + 1) * source_wide / wide).max(column * source_wide / wide + 1),
            );
            let (mut cover, mut sums, mut count) = (0_u32, [0_u32; 3], 0_u32);
            for y in top..bottom.min(source_tall) {
                for x in left..right.min(source_wide) {
                    let at = y as usize * stride + x as usize * 4;
                    let alpha = u32::from(pixels[at + 3]);
                    cover += alpha;
                    for channel in 0..3 {
                        sums[channel] += u32::from(pixels[at + channel]) * alpha;
                    }
                    count += 1;
                }
            }
            let color = if count > 0 && cover * 10 >= count * 255 * 4 {
                [
                    (sums[0] / cover) as u8,
                    (sums[1] / cover) as u8,
                    (sums[2] / cover) as u8,
                    255,
                ]
            } else {
                ground
            };
            target.set((origin_x + column) as i32, (origin_y + row) as i32, color);
        }
    }
}

fn mix(from: [u8; 3], to: [u8; 3], part: f32) -> [u8; 3] {
    let part = part.clamp(0.0, 1.0);
    let channel = |from: u8, to: u8| {
        (f32::from(from) + (f32::from(to) - f32::from(from)) * part).round() as u8
    };
    [
        channel(from[0], to[0]),
        channel(from[1], to[1]),
        channel(from[2], to[2]),
    ]
}

fn opaque(color: [u8; 3]) -> [u8; 4] {
    [color[0], color[1], color[2], 255]
}

/// Whether `(x, y)` is inside the rectangle from `(left, top)` to `(right, bottom)` with corners
/// rounded by `radius`.
fn in_rounded(x: f32, y: f32, left: f32, top: f32, right: f32, bottom: f32, radius: f32) -> bool {
    if x < left || x >= right || y < top || y >= bottom {
        return false;
    }
    let nearest_x = x.clamp(left + radius, right - radius);
    let nearest_y = y.clamp(top + radius, bottom - radius);
    let (dx, dy) = (x - nearest_x, y - nearest_y);
    dx * dx + dy * dy <= radius * radius
}

/// How far `(x, y)` is from the segment from `a` to `b`.
fn from_segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (along_x, along_y) = (b.0 - a.0, b.1 - a.1);
    let length = along_x * along_x + along_y * along_y;
    let part = if length > 0.0 {
        (((x - a.0) * along_x + (y - a.1) * along_y) / length).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (near_x, near_y) = (a.0 + along_x * part, a.1 + along_y * part);
    ((x - near_x).powi(2) + (y - near_y).powi(2)).sqrt()
}

/// The folder, its tab, and a prompt (`>` and a cursor) on its front, in a square `height` tall
/// at the left.
fn draw_mark(view: &mut PixelViewMut<'_>, height: f32, cursor: bool) {
    let width = mark_width(height);
    let pad = (height * 0.08).max(1.0);
    let (left, right) = (pad, width - pad);
    let (top, bottom) = (pad, height - pad);
    let radius = height * 0.1;
    // The tab sits behind the front, at the top left.
    let tab = (left, top, left + (right - left) * 0.44, top + height * 0.24);
    // The front.
    let front_top = top + height * 0.16;
    // The prompt.
    let stroke = (height * 0.085).max(1.0);
    let chevron_left = left + (right - left) * 0.2;
    let chevron_tip = left + (right - left) * 0.42;
    let middle = front_top + (bottom - front_top) * 0.52;
    let reach = (bottom - front_top) * 0.2;
    let cursor_box = (
        left + (right - left) * 0.5,
        middle + reach - stroke * 0.5,
        left + (right - left) * 0.8,
        middle + reach + stroke * 0.5,
    );
    for row in 0..view.height() {
        let y = row as f32 + 0.5;
        if y < top || y >= bottom {
            continue;
        }
        for column in 0..(width.ceil() as u32).min(view.width()) {
            let x = column as f32 + 0.5;
            let shade = (y - top) / (bottom - top);
            let color = if in_rounded(x, y, left, front_top, right, bottom, radius) {
                // A lighter rim along the front's top edge.
                if y < front_top + stroke * 0.7 {
                    mix(YELLOW, [255, 250, 220], 0.55)
                } else {
                    mix(YELLOW, ORANGE, shade)
                }
            } else if in_rounded(x, y, tab.0, tab.1, tab.2, tab.3, radius * 0.8) {
                mix(mix(YELLOW, ORANGE, shade), [120, 40, 0], 0.35)
            } else {
                continue;
            };
            let on_front = in_rounded(x, y, left, front_top, right, bottom, radius);
            let chevron =
                from_segment(x, y, (chevron_left, middle - reach), (chevron_tip, middle)).min(
                    from_segment(x, y, (chevron_tip, middle), (chevron_left, middle + reach)),
                ) <= stroke * 0.5;
            let bar = cursor
                && x >= cursor_box.0
                && x < cursor_box.2
                && y >= cursor_box.1
                && y < cursor_box.3;
            let color = if on_front && (chevron || bar) {
                INK
            } else {
                color
            };
            view.set(column as i32, row as i32, opaque(color));
        }
    }
}

/// The name from `x`, "Explore" light and "Minal" from orange to yellow.
fn draw_name(
    view: &mut PixelViewMut<'_>,
    x: f32,
    height: f32,
    room: u16,
    ink: [u8; 3],
) -> Result<(), RenderError> {
    let font = font();
    let size = name_size(height, room);
    // Centred by where the letters reach, not by the line they sit in.
    let (reach_top, reach_bottom) = reach();
    let top = ((height - (reach_bottom - reach_top) * size) / 2.0 - reach_top * size).floor();
    let first = draw_text(
        view,
        x,
        top,
        FIRST,
        font,
        &TextStyle::new(size, opaque(ink)),
    );
    // The second word on its own, then coloured across its width.
    let style = TextStyle::new(size, [255, 255, 255, 255]);
    let wide = font.measure(SECOND, &style).width.ceil().max(1.0) as u32;
    let mut word = PixelBuffer::new(wide + 2, view.height())
        .map_err(|_| RenderError::CellBuffer("the logo is too big"))?;
    draw_text(&mut word.view_mut(), 1.0, top, SECOND, font, &style);
    let start = (x + first).round() as i32 - 1;
    let pixels = word.pixels();
    let stride = (wide + 2) as usize * 4;
    for row in 0..view.height() {
        for column in 0..wide + 2 {
            let at = row as usize * stride + column as usize * 4;
            let coverage = pixels[at + 3];
            if coverage == 0 {
                continue;
            }
            let color = mix(ORANGE, YELLOW, column as f32 / wide.max(1) as f32);
            let target = start + column as i32;
            if target < 0 || target as u32 >= view.width() {
                continue;
            }
            view.set(target, row as i32, [color[0], color[1], color[2], coverage]);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo_is_drawn_at_its_width_and_cached() {
        let mut logo = Logo::default();
        let background = Color::rgb(235, 237, 239);
        for rows in [1, 4, 8] {
            for kind in [LogoKind::Mark, LogoKind::Full] {
                let cells = logo.cells(kind, rows, 200, true, background).unwrap();
                assert_eq!(
                    (cells.width(), cells.height()),
                    (Logo::width(kind, rows, 200), rows)
                );
                // Something orange is drawn.
                assert!(
                    cells
                        .cells()
                        .iter()
                        .any(|cell| cell.foreground.red > 200 && cell.foreground.blue < 120)
                );
            }
        }
        assert!(Logo::width(LogoKind::Full, 4, 200) > Logo::width(LogoKind::Mark, 4, 200) * 3);
        let before = logo.cache.len();
        logo.cells(LogoKind::Full, 4, 200, true, background)
            .unwrap();
        assert_eq!(logo.cache.len(), before);
        // The cursor's two looks differ.
        let on = logo
            .cells(LogoKind::Mark, 4, 200, true, background)
            .unwrap()
            .clone();
        let off = logo
            .cells(LogoKind::Mark, 4, 200, false, background)
            .unwrap();
        assert_ne!(on.cells(), off.cells());
    }

    #[test]
    fn the_name_is_sized_by_its_letters_and_shrinks_only_to_fit_its_room() {
        let (top, bottom) = reach();
        assert!(
            (0.0..0.6).contains(&top) && bottom > top + 0.4,
            "{top} {bottom}"
        );
        let height = 8.0 * DOWN as f32;
        let full = name_size(height, 1000);
        // Its letters fill the share of the height they should.
        let letters = (bottom - top) * full;
        assert!((letters - height * NAME_FILL).abs() <= 1.5, "{letters}");
        // Room to spare changes nothing; less room sets it smaller, down to a floor.
        assert_eq!(name_size(height, 500), full);
        let squeezed = name_size(height, 20);
        assert!(squeezed < full);
        let floor = (SMALLEST_SHOWN * (DOWN / SHOWN.1) as f32 / (bottom - top)).ceil();
        assert!(squeezed >= floor.min(full));
        assert!(name_size(height, 1) >= floor.min(full));
        // A wider window than the logo needs draws the same logo.
        assert_eq!(fitted_room(8, 300), fitted_room(8, 900));
        assert_eq!(
            Logo::width(LogoKind::Full, 8, 300),
            Logo::width(LogoKind::Full, 8, 900)
        );
        assert!(Logo::width(LogoKind::Full, 8, 40) <= Logo::width(LogoKind::Full, 8, 900));
    }

    #[test]
    fn toolbar_icons_fill_their_box_and_keep_a_square() {
        let mut logo = Logo::default();
        let gear = logo
            .icon(UiIcon::Settings, IconFamily::Classic, 8, 4, None)
            .unwrap()
            .clone();
        assert_eq!((gear.width(), gear.height()), (8, 4));
        assert!(gear.cells().iter().any(|cell| cell.foreground.red > 200));
        // A wide box: the icon stays square, in the middle, with background either side.
        let wide = logo
            .icon(UiIcon::Settings, IconFamily::Classic, 20, 4, None)
            .unwrap();
        let edge = |x: u16| wide.cells()[usize::from(x)];
        assert_eq!(edge(0).background, Color::DEFAULT);
        assert_eq!(edge(19).background, Color::DEFAULT);
        // Drawn in another colour on request.
        let tinted = logo
            .icon(
                UiIcon::Settings,
                IconFamily::Classic,
                8,
                4,
                Some(Color::rgb(0, 0, 0)),
            )
            .unwrap();
        assert!(
            tinted
                .cells()
                .iter()
                .all(|cell| cell.foreground.red < 60 || cell.foreground == Color::DEFAULT)
        );
    }

    #[test]
    fn every_font_in_the_logo_folder_reads_and_draws_the_name() {
        let Some(folder) = fonts_folder() else {
            return;
        };
        let mut checked = 0;
        for family in std::fs::read_dir(folder).unwrap().flatten() {
            for file in std::fs::read_dir(family.path())
                .into_iter()
                .flatten()
                .flatten()
            {
                if !is_font(&file.path()) {
                    continue;
                }
                let font = Font::from_ttf(std::fs::read(file.path()).unwrap())
                    .unwrap_or_else(|error| panic!("{:?}: {error}", file.path()));
                let style = TextStyle::new(40.0, [255; 4]);
                assert!(font.measure("ExploreMinal", &style).width > 100.0);
                checked += 1;
            }
        }
        assert!(checked > 0);
    }
}
