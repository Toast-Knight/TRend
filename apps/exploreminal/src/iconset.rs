//! ExploreMinal's own icons, drawn in code: one for every kind of file and place, and the
//! toolbar's. They share the logo's look: flat shapes with a soft fall of light from the top,
//! a lighter rim along top edges, and the folder's orange and yellow as the accent.
//!
//! Each is drawn once on a 128-pixel square with every pixel sampled 16 times, so edges are
//! smooth however small it is shown.

use trend::PixelBuffer;
use trend_text::{Font, TextStyle, draw_text};

use crate::filesystem::IconKind;
use crate::icons::{IconAsset, UiIcon};

pub const SIZE: u32 = 128;

type Rgba = [u8; 4];

const ORANGE: Rgba = [255, 106, 0, 255];
const YELLOW: Rgba = [255, 214, 40, 255];
const INK: Rgba = [32, 30, 34, 255];
const PAPER_TOP: Rgba = [246, 247, 249, 255];
const PAPER_BOTTOM: Rgba = [208, 213, 220, 255];
const FOLD: Rgba = [170, 178, 190, 255];
const LINE: Rgba = [150, 160, 174, 255];
const BUTTON: Rgba = [226, 230, 236, 255];

fn mix(from: Rgba, to: Rgba, part: f32) -> Rgba {
    let part = part.clamp(0.0, 1.0);
    let channel = |from: u8, to: u8| {
        (f32::from(from) + (f32::from(to) - f32::from(from)) * part).round() as u8
    };
    [
        channel(from[0], to[0]),
        channel(from[1], to[1]),
        channel(from[2], to[2]),
        channel(from[3], to[3]),
    ]
}

/// A square of straight RGBA in floating point, painted shape by shape.
struct Canvas {
    pixels: Vec<[f32; 4]>,
}

impl Canvas {
    fn new() -> Self {
        Self {
            pixels: vec![[0.0; 4]; (SIZE * SIZE) as usize],
        }
    }

    /// Paints where `inside` says, in the colour `color` gives at each pixel, smoothed at the
    /// edges by 4 × 4 samples a pixel.
    fn paint(&mut self, inside: impl Fn(f32, f32) -> bool, color: impl Fn(f32, f32) -> Rgba) {
        for y in 0..SIZE {
            for x in 0..SIZE {
                let mut hits = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let (px, py) = (
                            x as f32 + (sx as f32 + 0.5) / 4.0,
                            y as f32 + (sy as f32 + 0.5) / 4.0,
                        );
                        if inside(px, py) {
                            hits += 1;
                        }
                    }
                }
                if hits == 0 {
                    continue;
                }
                let (cx, cy) = (x as f32 + 0.5, y as f32 + 0.5);
                let source = color(cx, cy);
                let alpha = f32::from(source[3]) / 255.0 * hits as f32 / 16.0;
                let pixel = &mut self.pixels[(y * SIZE + x) as usize];
                let under = pixel[3];
                let out = alpha + under * (1.0 - alpha);
                if out <= 0.0 {
                    continue;
                }
                for channel in 0..3 {
                    pixel[channel] = (f32::from(source[channel]) * alpha
                        + pixel[channel] * under * (1.0 - alpha))
                        / out;
                }
                pixel[3] = out;
            }
        }
    }

    fn fill(&mut self, inside: impl Fn(f32, f32) -> bool, color: Rgba) {
        self.paint(inside, |_, _| color);
    }

    /// Top to bottom from `top` to `bottom` between rows `from` and `to`.
    fn fall(
        &mut self,
        inside: impl Fn(f32, f32) -> bool,
        top: Rgba,
        bottom: Rgba,
        from: f32,
        to: f32,
    ) {
        self.paint(inside, |_, y| mix(top, bottom, (y - from) / (to - from)));
    }

    fn finish(self) -> IconAsset {
        let pixels = self
            .pixels
            .iter()
            .flat_map(|pixel| {
                [
                    pixel[0].round().clamp(0.0, 255.0) as u8,
                    pixel[1].round().clamp(0.0, 255.0) as u8,
                    pixel[2].round().clamp(0.0, 255.0) as u8,
                    (pixel[3] * 255.0).round().clamp(0.0, 255.0) as u8,
                ]
            })
            .collect();
        IconAsset {
            width: SIZE,
            height: SIZE,
            pixels,
        }
    }
}

// Shapes.

fn rounded(left: f32, top: f32, right: f32, bottom: f32, radius: f32) -> impl Fn(f32, f32) -> bool {
    move |x, y| {
        if x < left || x >= right || y < top || y >= bottom {
            return false;
        }
        let nx = x.clamp(left + radius, right - radius);
        let ny = y.clamp(top + radius, bottom - radius);
        (x - nx).powi(2) + (y - ny).powi(2) <= radius * radius
    }
}

fn circle(cx: f32, cy: f32, radius: f32) -> impl Fn(f32, f32) -> bool {
    move |x, y| (x - cx).powi(2) + (y - cy).powi(2) <= radius * radius
}

fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32) -> impl Fn(f32, f32) -> bool {
    move |x, y| ((x - cx) / rx).powi(2) + ((y - cy) / ry).powi(2) <= 1.0
}

/// A ring from `inner` to `outer`, from angle `from` to `to` (radians, clockwise from the
/// right, as the screen's y runs down).
fn arc(cx: f32, cy: f32, inner: f32, outer: f32, from: f32, to: f32) -> impl Fn(f32, f32) -> bool {
    move |x, y| {
        let distance = ((x - cx).powi(2) + (y - cy).powi(2)).sqrt();
        if distance < inner || distance > outer {
            return false;
        }
        let tau = std::f32::consts::TAU;
        let angle = (y - cy).atan2(x - cx).rem_euclid(tau);
        let (from, to) = (from.rem_euclid(tau), to.rem_euclid(tau));
        if from <= to {
            angle >= from && angle <= to
        } else {
            angle >= from || angle <= to
        }
    }
}

/// A thick line with round ends.
fn stroke(a: (f32, f32), b: (f32, f32), width: f32) -> impl Fn(f32, f32) -> bool {
    move |x, y| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = dx * dx + dy * dy;
        let part = if length > 0.0 {
            (((x - a.0) * dx + (y - a.1) * dy) / length).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (nx, ny) = (a.0 + dx * part, a.1 + dy * part);
        (x - nx).powi(2) + (y - ny).powi(2) <= (width / 2.0).powi(2)
    }
}

/// Inside a convex polygon whose points go round in either direction.
fn polygon(points: Vec<(f32, f32)>) -> impl Fn(f32, f32) -> bool {
    move |x, y| {
        let mut sign = 0.0_f32;
        for (index, a) in points.iter().enumerate() {
            let b = points[(index + 1) % points.len()];
            let cross = (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0);
            if cross != 0.0 {
                if sign == 0.0 {
                    sign = cross.signum();
                } else if cross.signum() != sign {
                    return false;
                }
            }
        }
        true
    }
}

fn either(a: impl Fn(f32, f32) -> bool, b: impl Fn(f32, f32) -> bool) -> impl Fn(f32, f32) -> bool {
    move |x, y| a(x, y) || b(x, y)
}

fn but_not(
    a: impl Fn(f32, f32) -> bool,
    b: impl Fn(f32, f32) -> bool,
) -> impl Fn(f32, f32) -> bool {
    move |x, y| a(x, y) && !b(x, y)
}

// Pieces several icons share.

/// The folder: its tab, its front with a lighter rim, from yellow at the top to orange.
fn folder(canvas: &mut Canvas) {
    let (left, right, top, bottom) = (10.0, 118.0, 22.0, 108.0);
    canvas.fall(
        rounded(left, top, 60.0, top + 26.0, 8.0),
        mix(YELLOW, [120, 40, 0, 255], 0.3),
        mix(ORANGE, [120, 40, 0, 255], 0.3),
        top,
        bottom,
    );
    let front = top + 14.0;
    canvas.fall(
        rounded(left, front, right, bottom, 9.0),
        YELLOW,
        ORANGE,
        front,
        bottom,
    );
    canvas.fill(
        but_not(
            rounded(left, front, right, bottom, 9.0),
            rounded(left, front + 5.0, right, bottom + 20.0, 9.0),
        ),
        [255, 246, 210, 255],
    );
}

/// A page with its top right corner folded; returns its inside, for what is printed on it.
fn page(canvas: &mut Canvas) -> (f32, f32, f32, f32) {
    let (left, right, top, bottom) = (24.0, 104.0, 8.0, 120.0);
    let corner = 26.0;
    let sheet = polygon(vec![
        (left, top),
        (right - corner, top),
        (right, top + corner),
        (right, bottom),
        (left, bottom),
    ]);
    let round = rounded(left, top, right, bottom, 7.0);
    canvas.fall(
        move |x, y| sheet(x, y) && round(x, y),
        PAPER_TOP,
        PAPER_BOTTOM,
        top,
        bottom,
    );
    canvas.fill(
        polygon(vec![
            (right - corner, top),
            (right - corner, top + corner),
            (right, top + corner),
        ]),
        FOLD,
    );
    (left + 12.0, top + 34.0, right - 12.0, bottom - 12.0)
}

/// Lines of text on a page, the last one short.
fn text_lines(canvas: &mut Canvas, area: (f32, f32, f32, f32), count: usize, color: Rgba) {
    let (left, top, right, bottom) = area;
    let step = (bottom - top) / count as f32;
    for line in 0..count {
        let y = top + step * (line as f32 + 0.5);
        let end = if line + 1 == count {
            left + (right - left) * 0.55
        } else {
            right
        };
        canvas.fill(stroke((left, y), (end, y), 7.0), color);
    }
}

/// A bold arrow pointing at `angle` (0 = right, clockwise).
fn arrow(canvas: &mut Canvas, angle: f32, color: Rgba) {
    let (cx, cy) = (64.0, 64.0);
    let (along, across) = ((angle.cos(), angle.sin()), (-angle.sin(), angle.cos()));
    let at = |forward: f32, side: f32| {
        (
            cx + along.0 * forward + across.0 * side,
            cy + along.1 * forward + across.1 * side,
        )
    };
    canvas.fill(stroke(at(-40.0, 0.0), at(18.0, 0.0), 22.0), color);
    canvas.fill(
        polygon(vec![at(46.0, 0.0), at(2.0, -40.0), at(2.0, 40.0)]),
        color,
    );
}

pub fn file_icon(kind: IconKind) -> IconAsset {
    let mut canvas = Canvas::new();
    match kind {
        IconKind::Folder => folder(&mut canvas),
        IconKind::File => {
            let area = page(&mut canvas);
            text_lines(&mut canvas, area, 4, LINE);
        }
        IconKind::Text => {
            let area = page(&mut canvas);
            text_lines(&mut canvas, area, 6, [92, 132, 196, 255]);
        }
        IconKind::Code => {
            page(&mut canvas);
            let teal = [24, 160, 170, 255];
            let (y, h) = (80.0, 22.0);
            canvas.fill(stroke((50.0, y - h), (34.0, y), 9.0), teal);
            canvas.fill(stroke((34.0, y), (50.0, y + h), 9.0), teal);
            canvas.fill(stroke((78.0, y - h), (94.0, y), 9.0), teal);
            canvas.fill(stroke((94.0, y), (78.0, y + h), 9.0), teal);
            canvas.fill(
                stroke((70.0, y - h - 4.0), (58.0, y + h + 4.0), 8.0),
                ORANGE,
            );
        }
        IconKind::Pdf => {
            let area = page(&mut canvas);
            text_lines(
                &mut canvas,
                (area.0, area.1, area.2, area.1 + 28.0),
                2,
                LINE,
            );
            let red = [220, 52, 52, 255];
            canvas.fall(
                rounded(14.0, 74.0, 94.0, 108.0, 6.0),
                mix(red, [255, 255, 255, 255], 0.15),
                mix(red, [0, 0, 0, 255], 0.15),
                74.0,
                108.0,
            );
            let mut asset = canvas.finish();
            letters(&mut asset, "PDF", 22.0, 80.0, [255, 255, 255, 255]);
            return asset;
        }
        IconKind::Image => {
            let (left, top, right, bottom) = (10.0, 20.0, 118.0, 108.0);
            canvas.fall(
                rounded(left, top, right, bottom, 10.0),
                [96, 176, 240, 255],
                [190, 228, 250, 255],
                top,
                bottom,
            );
            canvas.fill(circle(88.0, 46.0, 12.0), YELLOW);
            let hills = either(
                polygon(vec![(left, bottom), (46.0, 56.0), (84.0, bottom)]),
                polygon(vec![
                    (52.0, bottom),
                    (86.0, 70.0),
                    (right, 96.0),
                    (right, bottom),
                ]),
            );
            let frame = rounded(left, top, right, bottom, 10.0);
            canvas.fall(
                move |x, y| hills(x, y) && frame(x, y),
                [70, 186, 110, 255],
                [30, 120, 70, 255],
                56.0,
                bottom,
            );
        }
        IconKind::Video => {
            let (left, top, right, bottom) = (8.0, 22.0, 120.0, 106.0);
            canvas.fall(
                rounded(left, top, right, bottom, 10.0),
                [58, 62, 72, 255],
                [30, 32, 38, 255],
                top,
                bottom,
            );
            // Sprocket holes along the top and bottom.
            for index in 0..7 {
                let x = 18.0 + index as f32 * 15.6;
                canvas.fill(
                    rounded(x, top + 5.0, x + 8.0, top + 12.0, 2.0),
                    [200, 204, 210, 255],
                );
                canvas.fill(
                    rounded(x, bottom - 12.0, x + 8.0, bottom - 5.0, 2.0),
                    [200, 204, 210, 255],
                );
            }
            canvas.fall(
                polygon(vec![(52.0, 44.0), (84.0, 64.0), (52.0, 84.0)]),
                YELLOW,
                ORANGE,
                44.0,
                84.0,
            );
        }
        IconKind::Audio => {
            let pink = [236, 72, 140, 255];
            let violet = [130, 72, 220, 255];
            let notes = either(
                either(
                    ellipse(40.0, 96.0, 17.0, 13.0),
                    ellipse(94.0, 84.0, 17.0, 13.0),
                ),
                either(
                    either(
                        rounded(48.0, 30.0, 58.0, 97.0, 3.0),
                        rounded(102.0, 18.0, 112.0, 85.0, 3.0),
                    ),
                    polygon(vec![
                        (48.0, 30.0),
                        (112.0, 16.0),
                        (112.0, 34.0),
                        (48.0, 48.0),
                    ]),
                ),
            );
            canvas.fall(notes, pink, violet, 16.0, 110.0);
        }
        IconKind::Archive => {
            let (left, top, right, bottom) = (14.0, 24.0, 114.0, 112.0);
            canvas.fall(
                rounded(left, top + 16.0, right, bottom, 8.0),
                [214, 160, 100, 255],
                [168, 112, 60, 255],
                top,
                bottom,
            );
            canvas.fall(
                rounded(left - 4.0, top, right + 4.0, top + 22.0, 6.0),
                [232, 184, 124, 255],
                [196, 140, 80, 255],
                top,
                top + 22.0,
            );
            // A zip down the middle.
            for step in 0..8 {
                let y = top + 26.0 + step as f32 * 9.0;
                let x = if step % 2 == 0 { 58.0 } else { 64.0 };
                canvas.fill(rounded(x, y, x + 8.0, y + 6.0, 2.0), INK);
            }
            canvas.fill(rounded(56.0, 98.0, 72.0, 108.0, 3.0), [60, 58, 64, 255]);
        }
        IconKind::Executable => {
            let (left, top, right, bottom) = (8.0, 18.0, 120.0, 110.0);
            canvas.fill(rounded(left, top, right, bottom, 10.0), [36, 38, 46, 255]);
            canvas.fall(
                but_not(
                    rounded(left, top, right, bottom, 10.0),
                    rounded(left - 1.0, top + 20.0, right + 1.0, bottom + 1.0, 0.0),
                ),
                [92, 164, 230, 255],
                [52, 120, 196, 255],
                top,
                top + 20.0,
            );
            for (index, color) in [[255, 96, 90, 255], YELLOW, [80, 200, 110, 255]]
                .into_iter()
                .enumerate()
            {
                canvas.fill(circle(22.0 + index as f32 * 12.0, top + 10.0, 4.0), color);
            }
            // The prompt, as on the logo.
            canvas.fill(stroke((28.0, 56.0), (48.0, 72.0), 9.0), YELLOW);
            canvas.fill(stroke((48.0, 72.0), (28.0, 88.0), 9.0), YELLOW);
            canvas.fill(rounded(56.0, 84.0, 90.0, 92.0, 2.0), ORANGE);
        }
        IconKind::Model => {
            let top = [(64.0, 14.0), (112.0, 40.0), (64.0, 66.0), (16.0, 40.0)];
            let left = [(16.0, 40.0), (64.0, 66.0), (64.0, 118.0), (16.0, 92.0)];
            let right = [(64.0, 66.0), (112.0, 40.0), (112.0, 92.0), (64.0, 118.0)];
            canvas.fill(polygon(top.to_vec()), [130, 226, 220, 255]);
            canvas.fall(
                polygon(left.to_vec()),
                [40, 172, 176, 255],
                [24, 124, 132, 255],
                40.0,
                118.0,
            );
            canvas.fall(
                polygon(right.to_vec()),
                [22, 120, 140, 255],
                [12, 80, 100, 255],
                40.0,
                118.0,
            );
            // Its edges, faintly.
            let edge = [220, 250, 248, 255];
            canvas.fill(stroke(top[0], top[1], 2.5), edge);
            canvas.fill(stroke(top[0], top[3], 2.5), edge);
            canvas.fill(stroke(top[2], left[2], 2.5), edge);
        }
        IconKind::Unknown => {
            page(&mut canvas);
            let grey = [120, 128, 140, 255];
            canvas.fill(arc(64.0, 64.0, 12.0, 24.0, -3.4, 0.9), grey);
            canvas.fill(stroke((78.0, 80.0), (64.0, 88.0), 12.0), grey);
            canvas.fill(stroke((64.0, 88.0), (64.0, 94.0), 12.0), grey);
            canvas.fill(circle(64.0, 108.0, 6.5), grey);
        }
        IconKind::Drive => {
            canvas.fall(
                rounded(8.0, 40.0, 120.0, 96.0, 12.0),
                [196, 202, 212, 255],
                [120, 128, 140, 255],
                40.0,
                96.0,
            );
            canvas.fill(rounded(16.0, 76.0, 112.0, 88.0, 4.0), [70, 76, 88, 255]);
            canvas.fill(circle(100.0, 58.0, 6.0), [80, 220, 120, 255]);
            canvas.fill(rounded(18.0, 52.0, 70.0, 62.0, 3.0), [150, 158, 170, 255]);
        }
        IconKind::Network => {
            let blue = [70, 150, 240, 255];
            canvas.fall(
                circle(64.0, 64.0, 52.0),
                [110, 186, 250, 255],
                [40, 110, 210, 255],
                12.0,
                116.0,
            );
            let line = [220, 240, 255, 255];
            canvas.fill(
                but_not(
                    ellipse(64.0, 64.0, 22.0, 52.0),
                    ellipse(64.0, 64.0, 16.0, 48.0),
                ),
                line,
            );
            canvas.fill(rounded(60.0, 12.0, 68.0, 116.0, 0.0), line);
            for y in [40.0, 64.0, 88.0] {
                let globe = circle(64.0, 64.0, 52.0);
                canvas.fill(move |x, py| globe(x, py) && (py - y).abs() <= 3.0, line);
            }
            let _ = blue;
        }
        IconKind::Device => {
            canvas.fall(
                rounded(34.0, 8.0, 94.0, 120.0, 12.0),
                [70, 74, 86, 255],
                [36, 38, 46, 255],
                8.0,
                120.0,
            );
            canvas.fall(
                rounded(40.0, 20.0, 88.0, 100.0, 4.0),
                [96, 176, 240, 255],
                [60, 110, 220, 255],
                20.0,
                100.0,
            );
            canvas.fill(circle(64.0, 110.0, 4.0), [170, 176, 186, 255]);
        }
    }
    canvas.finish()
}

/// Writes `text` in the pixel font onto a finished icon.
fn letters(asset: &mut IconAsset, text: &str, x: f32, y: f32, color: Rgba) {
    let Ok(mut buffer) = PixelBuffer::new(asset.width, asset.height) else {
        return;
    };
    buffer.pixels_mut().copy_from_slice(&asset.pixels);
    draw_text(
        &mut buffer.view_mut(),
        x,
        y,
        text,
        &Font::pixel(),
        &TextStyle::new(20.0, color),
    );
    asset.pixels.copy_from_slice(buffer.pixels());
}

// The TRend look's icons: hard-edged plates in white and grey, each with one bright mark.

const WHITE: Rgba = [238, 238, 238, 255];
const SILVER: Rgba = [156, 156, 156, 255];
const STEEL: Rgba = [78, 78, 78, 255];
const NIGHT: Rgba = [18, 18, 18, 255];
const CYAN: Rgba = [0, 215, 215, 255];
const PINK: Rgba = [255, 0, 135, 255];
const AMBER: Rgba = [255, 135, 0, 255];
const GOLD: Rgba = [255, 215, 0, 255];

fn block(left: f32, top: f32, right: f32, bottom: f32) -> impl Fn(f32, f32) -> bool {
    move |x, y| x >= left && x < right && y >= top && y < bottom
}

/// A page with its top right corner cut off; returns its inside, for what is printed on it.
fn hud_page(canvas: &mut Canvas) -> (f32, f32, f32, f32) {
    let (left, right, top, bottom) = (24.0, 104.0, 8.0, 120.0);
    canvas.fall(
        polygon(vec![
            (left, top),
            (right - 22.0, top),
            (right, top + 22.0),
            (right, bottom),
            (left, bottom),
        ]),
        WHITE,
        SILVER,
        top,
        bottom + 40.0,
    );
    (left + 12.0, top + 32.0, right - 12.0, bottom - 12.0)
}

/// Bars of text on a page, the last one short, the first in `first`.
fn hud_lines(canvas: &mut Canvas, area: (f32, f32, f32, f32), count: usize, first: Rgba) {
    let (left, top, right, bottom) = area;
    let step = (bottom - top) / count as f32;
    for line in 0..count {
        let y = top + step * line as f32 + step * 0.2;
        let end = if line + 1 == count {
            left + (right - left) * 0.55
        } else {
            right
        };
        let color = if line == 0 { first } else { NIGHT };
        canvas.fill(block(left, y, end, y + step * 0.55), color);
    }
}

/// A white frame round a dark middle: a screen.
fn hud_screen(canvas: &mut Canvas, left: f32, top: f32, right: f32, bottom: f32, edge: f32) {
    canvas.fall(
        block(left, top, right, bottom),
        WHITE,
        SILVER,
        top,
        bottom + 60.0,
    );
    canvas.fill(
        block(left + edge, top + edge, right - edge, bottom - edge),
        NIGHT,
    );
}

pub fn hud_file_icon(kind: IconKind) -> IconAsset {
    let mut canvas = Canvas::new();
    match kind {
        IconKind::Folder => {
            // The tab is the one place the project's orange and yellow go.
            canvas.paint(
                polygon(vec![
                    (10.0, 22.0),
                    (50.0, 22.0),
                    (62.0, 34.0),
                    (62.0, 50.0),
                    (10.0, 50.0),
                ]),
                |x, _| mix(AMBER, GOLD, (x - 10.0) / 52.0),
            );
            canvas.fall(
                polygon(vec![
                    (10.0, 38.0),
                    (118.0, 38.0),
                    (118.0, 96.0),
                    (106.0, 108.0),
                    (10.0, 108.0),
                ]),
                WHITE,
                SILVER,
                38.0,
                130.0,
            );
            canvas.fill(block(22.0, 50.0, 106.0, 56.0), NIGHT);
            canvas.fill(block(22.0, 90.0, 34.0, 98.0), CYAN);
        }
        IconKind::File => {
            let area = hud_page(&mut canvas);
            hud_lines(&mut canvas, area, 4, NIGHT);
        }
        IconKind::Text => {
            let area = hud_page(&mut canvas);
            hud_lines(&mut canvas, area, 6, CYAN);
        }
        IconKind::Code => {
            hud_page(&mut canvas);
            let (y, h) = (78.0, 22.0);
            canvas.fill(stroke((50.0, y - h), (34.0, y), 9.0), NIGHT);
            canvas.fill(stroke((34.0, y), (50.0, y + h), 9.0), NIGHT);
            canvas.fill(stroke((78.0, y - h), (94.0, y), 9.0), NIGHT);
            canvas.fill(stroke((94.0, y), (78.0, y + h), 9.0), NIGHT);
            canvas.fill(stroke((70.0, y - h - 4.0), (58.0, y + h + 4.0), 8.0), PINK);
        }
        IconKind::Pdf => {
            let area = hud_page(&mut canvas);
            hud_lines(
                &mut canvas,
                (area.0, area.1, area.2, area.1 + 26.0),
                2,
                NIGHT,
            );
            canvas.fill(block(14.0, 74.0, 96.0, 108.0), PINK);
            let mut asset = canvas.finish();
            letters(&mut asset, "PDF", 22.0, 80.0, [255, 255, 255, 255]);
            return asset;
        }
        IconKind::Image => {
            hud_screen(&mut canvas, 10.0, 20.0, 118.0, 108.0, 7.0);
            let inside = block(17.0, 27.0, 111.0, 101.0);
            let near = polygon(vec![(17.0, 101.0), (46.0, 58.0), (78.0, 101.0)]);
            canvas.fill(move |x, y| near(x, y) && inside(x, y), WHITE);
            let inside = block(17.0, 27.0, 111.0, 101.0);
            let far = polygon(vec![
                (54.0, 101.0),
                (86.0, 70.0),
                (111.0, 92.0),
                (111.0, 101.0),
            ]);
            canvas.fill(move |x, y| far(x, y) && inside(x, y), SILVER);
            // A square sun, as a terminal would draw one.
            canvas.fill(block(82.0, 36.0, 100.0, 54.0), CYAN);
        }
        IconKind::Video => {
            hud_screen(&mut canvas, 8.0, 22.0, 120.0, 106.0, 14.0);
            for index in 0..7 {
                let x = 18.0 + index as f32 * 15.0;
                canvas.fill(block(x, 26.0, x + 8.0, 32.0), NIGHT);
                canvas.fill(block(x, 96.0, x + 8.0, 102.0), NIGHT);
            }
            canvas.fill(
                polygon(vec![(52.0, 46.0), (82.0, 64.0), (52.0, 82.0)]),
                PINK,
            );
        }
        IconKind::Audio => {
            // The bars of a visualizer, with their peaks lit.
            for (index, height) in [40.0, 72.0, 98.0, 58.0, 30.0].into_iter().enumerate() {
                let x = 14.0 + index as f32 * 21.0;
                let top = 114.0 - height;
                canvas.fall(block(x, top, x + 15.0, 114.0), WHITE, SILVER, top, 140.0);
                canvas.fill(block(x, top, x + 15.0, top + 9.0), CYAN);
            }
        }
        IconKind::Archive => {
            canvas.fall(
                polygon(vec![
                    (14.0, 24.0),
                    (114.0, 24.0),
                    (114.0, 112.0),
                    (28.0, 112.0),
                    (14.0, 98.0),
                ]),
                WHITE,
                SILVER,
                24.0,
                140.0,
            );
            canvas.fill(block(14.0, 44.0, 114.0, 50.0), NIGHT);
            for step in 0..7 {
                let y = 26.0 + step as f32 * 10.0;
                let x = if step % 2 == 0 { 56.0 } else { 64.0 };
                canvas.fill(block(x, y, x + 8.0, y + 7.0), NIGHT);
            }
            canvas.fill(block(54.0, 96.0, 74.0, 108.0), GOLD);
        }
        IconKind::Executable => {
            canvas.fall(block(8.0, 18.0, 120.0, 110.0), WHITE, SILVER, 18.0, 150.0);
            canvas.fill(block(14.0, 38.0, 114.0, 104.0), NIGHT);
            for (index, color) in [PINK, GOLD, CYAN].into_iter().enumerate() {
                let x = 16.0 + index as f32 * 14.0;
                canvas.fill(block(x, 23.0, x + 9.0, 32.0), color);
            }
            canvas.fill(stroke((28.0, 56.0), (48.0, 71.0), 9.0), CYAN);
            canvas.fill(stroke((48.0, 71.0), (28.0, 86.0), 9.0), CYAN);
            canvas.fill(block(58.0, 84.0, 92.0, 92.0), GOLD);
        }
        IconKind::Model => {
            let top = [(64.0, 14.0), (112.0, 40.0), (64.0, 66.0), (16.0, 40.0)];
            let left = [(16.0, 40.0), (64.0, 66.0), (64.0, 118.0), (16.0, 92.0)];
            let right = [(64.0, 66.0), (112.0, 40.0), (112.0, 92.0), (64.0, 118.0)];
            canvas.fill(polygon(top.to_vec()), WHITE);
            canvas.fill(polygon(left.to_vec()), SILVER);
            canvas.fill(polygon(right.to_vec()), STEEL);
            for (from, to) in [
                (top[0], top[1]),
                (top[1], top[2]),
                (top[2], top[3]),
                (top[3], top[0]),
            ] {
                canvas.fill(stroke(from, to, 4.0), AMBER);
            }
        }
        IconKind::Unknown => {
            hud_page(&mut canvas);
            canvas.fill(arc(64.0, 62.0, 12.0, 24.0, -3.4, 0.9), PINK);
            canvas.fill(stroke((78.0, 78.0), (64.0, 86.0), 12.0), PINK);
            canvas.fill(block(58.0, 86.0, 70.0, 94.0), PINK);
            canvas.fill(block(58.0, 102.0, 70.0, 114.0), PINK);
        }
        IconKind::Drive => {
            canvas.fall(
                polygon(vec![
                    (8.0, 40.0),
                    (108.0, 40.0),
                    (120.0, 52.0),
                    (120.0, 96.0),
                    (8.0, 96.0),
                ]),
                WHITE,
                SILVER,
                40.0,
                116.0,
            );
            canvas.fill(block(16.0, 76.0, 112.0, 86.0), NIGHT);
            canvas.fill(block(18.0, 52.0, 70.0, 62.0), STEEL);
            canvas.fill(block(90.0, 54.0, 104.0, 66.0), CYAN);
        }
        IconKind::Network => {
            // Three machines and the lines between them.
            let nodes = [(64.0, 28.0), (26.0, 96.0), (102.0, 96.0)];
            for (from, to) in [
                (nodes[0], nodes[1]),
                (nodes[0], nodes[2]),
                (nodes[1], nodes[2]),
            ] {
                canvas.fill(stroke(from, to, 7.0), SILVER);
            }
            for (index, (x, y)) in nodes.into_iter().enumerate() {
                let color = if index == 0 { CYAN } else { WHITE };
                canvas.fill(block(x - 16.0, y - 16.0, x + 16.0, y + 16.0), color);
                canvas.fill(block(x - 7.0, y - 7.0, x + 7.0, y + 7.0), NIGHT);
            }
        }
        IconKind::Device => {
            canvas.fall(
                polygon(vec![
                    (34.0, 8.0),
                    (84.0, 8.0),
                    (94.0, 18.0),
                    (94.0, 120.0),
                    (34.0, 120.0),
                ]),
                WHITE,
                SILVER,
                8.0,
                160.0,
            );
            canvas.fill(block(41.0, 22.0, 87.0, 100.0), NIGHT);
            canvas.fill(block(47.0, 30.0, 81.0, 38.0), CYAN);
            canvas.fill(block(47.0, 46.0, 69.0, 52.0), STEEL);
            canvas.fill(block(56.0, 106.0, 72.0, 113.0), NIGHT);
        }
    }
    canvas.finish()
}

/// A chevron pointing at `angle` (0 = right, clockwise).
fn chevron(canvas: &mut Canvas, angle: f32, color: Rgba) {
    let (cx, cy) = (64.0, 64.0);
    let (along, across) = ((angle.cos(), angle.sin()), (-angle.sin(), angle.cos()));
    let at = |forward: f32, side: f32| {
        (
            cx + along.0 * forward + across.0 * side,
            cy + along.1 * forward + across.1 * side,
        )
    };
    // Two straight arms meeting at the point: no round ends in this family.
    for side in [-46.0, 46.0] {
        canvas.fill(
            polygon(vec![
                at(-30.0, side),
                at(-4.0, side),
                at(40.0, 0.0),
                at(14.0, 0.0),
            ]),
            color,
        );
    }
}

pub fn hud_ui_icon(icon: UiIcon) -> IconAsset {
    let mut canvas = Canvas::new();
    match icon {
        UiIcon::Back => chevron(&mut canvas, std::f32::consts::PI, BUTTON),
        UiIcon::Forward => chevron(&mut canvas, 0.0, BUTTON),
        UiIcon::Up => chevron(&mut canvas, -std::f32::consts::FRAC_PI_2, BUTTON),
        UiIcon::Refresh => {
            // A square loop with a gap, and an arrowhead closing it.
            let ring = but_not(
                block(18.0, 22.0, 110.0, 110.0),
                block(38.0, 42.0, 90.0, 90.0),
            );
            canvas.fill(but_not(ring, block(64.0, 10.0, 120.0, 56.0)), BUTTON);
            canvas.fill(
                polygon(vec![(56.0, 4.0), (96.0, 32.0), (56.0, 60.0)]),
                BUTTON,
            );
        }
        UiIcon::Settings => {
            // Three sliders.
            for (y, knob) in [(26.0, 74.0), (59.0, 30.0), (92.0, 62.0)] {
                canvas.fill(block(14.0, y, 114.0, y + 10.0), BUTTON);
                canvas.fill(block(knob, y - 10.0, knob + 22.0, y + 20.0), BUTTON);
            }
        }
        UiIcon::Logo => return ui_icon(icon),
    }
    canvas.finish()
}

pub fn ui_icon(icon: UiIcon) -> IconAsset {
    let mut canvas = Canvas::new();
    match icon {
        UiIcon::Back => arrow(&mut canvas, std::f32::consts::PI, BUTTON),
        UiIcon::Forward => arrow(&mut canvas, 0.0, BUTTON),
        UiIcon::Up => arrow(&mut canvas, -std::f32::consts::FRAC_PI_2, BUTTON),
        UiIcon::Refresh => {
            canvas.fill(arc(64.0, 64.0, 30.0, 48.0, -1.1, 4.0), BUTTON);
            // The head at the open end, pointing on round.
            let (angle, middle) = (-1.1_f32, 39.0);
            let at = |radius: f32, turn: f32| {
                (
                    64.0 + radius * (angle + turn).cos(),
                    64.0 + radius * (angle + turn).sin(),
                )
            };
            canvas.fill(
                polygon(vec![
                    at(middle - 22.0, 0.05),
                    at(middle + 22.0, 0.05),
                    at(middle, -0.62),
                ]),
                BUTTON,
            );
        }
        UiIcon::Settings => {
            let teeth = 8;
            let gear = move |x: f32, y: f32| {
                let (dx, dy) = (x - 64.0, y - 64.0);
                let distance = (dx * dx + dy * dy).sqrt();
                let angle = dy.atan2(dx);
                let tooth = ((angle * teeth as f32 / std::f32::consts::TAU).rem_euclid(1.0) - 0.5)
                    .abs()
                    < 0.22;
                (distance <= 42.0 || (tooth && distance <= 56.0)) && distance >= 18.0
            };
            canvas.fill(gear, BUTTON);
        }
        UiIcon::Logo => {
            folder(&mut canvas);
            canvas.fill(stroke((34.0, 60.0), (54.0, 76.0), 10.0), INK);
            canvas.fill(stroke((54.0, 76.0), (34.0, 92.0), 10.0), INK);
            canvas.fill(rounded(62.0, 86.0, 94.0, 94.0, 2.0), INK);
        }
    }
    canvas.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hud_family_draws_every_icon_its_own_way() {
        let kinds = crate::icons::IconRegistry.kinds();
        let mut seen: Vec<Vec<u8>> = Vec::new();
        for &kind in kinds {
            let hud = hud_file_icon(kind);
            assert_eq!(hud.pixels.len(), (SIZE * SIZE * 4) as usize);
            let inked = hud
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 200)
                .count();
            assert!(inked > 1200, "{kind:?} is nearly empty: {inked}");
            assert_ne!(hud.pixels, file_icon(kind).pixels, "{kind:?}");
            assert!(!seen.contains(&hud.pixels), "{kind:?} repeats another");
            seen.push(hud.pixels);
        }
        for icon in [
            UiIcon::Back,
            UiIcon::Forward,
            UiIcon::Up,
            UiIcon::Refresh,
            UiIcon::Settings,
        ] {
            assert_ne!(hud_ui_icon(icon).pixels, ui_icon(icon).pixels, "{icon:?}");
        }
        // The logo is the logo in every family.
        assert_eq!(
            hud_ui_icon(UiIcon::Logo).pixels,
            ui_icon(UiIcon::Logo).pixels
        );
        // Back and forward are mirror images.
        let (back, forward) = (hud_ui_icon(UiIcon::Back), hud_ui_icon(UiIcon::Forward));
        let size = SIZE as usize;
        let alpha = |asset: &IconAsset, x: usize, y: usize| asset.pixels[(y * size + x) * 4 + 3];
        assert_eq!(
            alpha(&back, 30, 64) > 128,
            alpha(&forward, size - 1 - 30, 64) > 128
        );
    }

    #[test]
    fn every_icon_is_drawn_and_kinds_look_different() {
        let kinds = [
            IconKind::Folder,
            IconKind::File,
            IconKind::Image,
            IconKind::Video,
            IconKind::Audio,
            IconKind::Archive,
            IconKind::Executable,
            IconKind::Code,
            IconKind::Text,
            IconKind::Pdf,
            IconKind::Model,
            IconKind::Unknown,
            IconKind::Drive,
            IconKind::Network,
            IconKind::Device,
        ];
        let drawn: Vec<IconAsset> = kinds.iter().map(|&kind| file_icon(kind)).collect();
        for (kind, asset) in kinds.iter().zip(&drawn) {
            assert_eq!(asset.pixels.len(), (SIZE * SIZE * 4) as usize);
            let covered = asset
                .pixels
                .chunks(4)
                .filter(|pixel| pixel[3] > 200)
                .count();
            assert!(covered > 1500, "{kind:?} covers {covered} pixels");
            // Edges are smoothed: some pixels are part covered.
            assert!(
                asset
                    .pixels
                    .chunks(4)
                    .any(|pixel| pixel[3] > 20 && pixel[3] < 230)
            );
        }
        for (index, a) in drawn.iter().enumerate() {
            for b in &drawn[index + 1..] {
                assert_ne!(a.pixels, b.pixels);
            }
        }
        for icon in [
            UiIcon::Back,
            UiIcon::Forward,
            UiIcon::Up,
            UiIcon::Refresh,
            UiIcon::Settings,
            UiIcon::Logo,
        ] {
            let asset = ui_icon(icon);
            assert!(
                asset
                    .pixels
                    .chunks(4)
                    .filter(|pixel| pixel[3] > 200)
                    .count()
                    > 800
            );
        }
    }
}
