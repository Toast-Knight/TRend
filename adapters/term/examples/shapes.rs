//! Drawing without pixel loops: fills, outlines, lines, circles and a small picture stamped
//! around the screen, all with the methods on the pixel view a surface hands to `draw`.
//!
//! ```text
//! cargo run --release -p trend-term --example shapes
//! ```
//!
//! Esc or Q quits; Space changes the encoder's detail (the circles stay round, because their
//! radii follow the shape of a pixel).

use trend_term::prelude::*;

/// An 8 × 8 picture drawn in text: `#` is ink, `+` is half-transparent ink, the rest is clear.
const STAMP: [&str; 8] = [
    "..####..", ".#++++#.", "#+#++#+#", "#++++++#", "#+#++#+#", "#++##++#", ".#++++#.", "..####..",
];

fn stamp() -> Result<PixelBuffer, Box<dyn std::error::Error>> {
    let mut picture = PixelBuffer::new(8, 8)?;
    let mut pixels = picture.view_mut();
    for (y, row) in STAMP.iter().enumerate() {
        for (x, mark) in row.bytes().enumerate() {
            match mark {
                b'#' => pixels.set(x as i32, y as i32, [30, 30, 40, 255]),
                b'+' => pixels.set(x as i32, y as i32, [255, 220, 60, 200]),
                _ => {}
            }
        }
    }
    Ok(picture)
}

fn scene(pixels: &mut PixelViewMut<'_>, spec: &RasterSpec, stamp: &PixelBuffer, time: f32) {
    let (width, height) = (pixels.width() as i32, pixels.height() as i32);
    pixels.clear([18, 20, 28, 255]);
    // A floor, a frame around the picture, and rays from the middle.
    pixels.fill_rect(
        0,
        height * 3 / 4,
        width as u32,
        height as u32,
        [34, 40, 52, 255],
    );
    pixels.stroke_rect(
        1,
        1,
        width as u32 - 2,
        height as u32 - 2,
        [90, 100, 130, 255],
    );
    let (cx, cy) = (width / 2, height / 2);
    for ray in 0..12 {
        let angle = ray as f32 / 12.0 * std::f32::consts::TAU + time * 0.4;
        let end = (
            cx + (angle.cos() * width as f32) as i32,
            cy + (angle.sin() * height as f32) as i32,
        );
        pixels.line((cx, cy), end, [70, 80, 110, 160]);
    }
    // A pixel is `aspect.width` wide for every `aspect.height` tall: scale the upright radius
    // by that, and a circle is round with any encoder.
    let aspect = spec.pixel_aspect();
    let upright = |radius: f32| (radius * aspect.width as f32 / aspect.height as f32) as u32;
    let radius = width as f32 * 0.12;
    let bob = (time * 1.7).sin() * height as f32 * 0.1;
    let sun = (
        cx + (width as f32 * 0.25) as i32,
        cy - (height as f32 * 0.1) as i32 + bob as i32,
    );
    pixels.fill_ellipse(
        sun.0,
        sun.1,
        radius as u32,
        upright(radius),
        [250, 200, 60, 255],
    );
    pixels.stroke_ellipse(
        sun.0,
        sun.1,
        (radius * 1.3) as u32,
        upright(radius * 1.3),
        [250, 200, 60, 140],
    );
    // See-through panes: any colour with alpha below 255 is blended.
    for pane in 0..3 {
        let x = width / 8 + pane * width / 14;
        let y = height / 5 + pane * height / 9;
        let tint = [[220, 70, 70, 150], [70, 200, 110, 150], [80, 130, 240, 150]][pane as usize];
        pixels.fill_rect(x, y, width as u32 / 5, height as u32 / 4, tint);
    }
    // A small picture, as it is and enlarged; the enlarged copies march along the floor.
    pixels.draw_image(stamp.view(), 4, 4);
    let size = (height / 6).max(8) as u32;
    let tall = upright(size as f32).max(4);
    for copy in 0..5 {
        let x = ((time * 14.0) as i32 + copy * width / 4).rem_euclid(width + size as i32);
        pixels.draw_image_scaled(
            stamp.view(),
            x - size as i32,
            height * 3 / 4 - tall as i32,
            size,
            tall,
        );
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let stamp = stamp()?;
    let mut session = Session::enter(SessionOptions::new().with_title("TRend shapes"))?;
    // Three surfaces, one per level of detail; only the chosen one is drawn and shown.
    let mut half = session.surface(HalfBlock)?;
    let mut quadrant = session.surface(Quadrant)?;
    let mut sextant = session.surface(Sextant)?;
    let (mut detail, mut time) = (0, 0.0);
    let mut clock = FrameClock::new(30);
    loop {
        while let Some(event) = session.poll_now()? {
            match event {
                Event::Resize(viewport) => {
                    half.resize(viewport)?;
                    quadrant.resize(viewport)?;
                    sextant.resize(viewport)?;
                }
                Event::Key {
                    key: Key::Esc | Key::Char('q'),
                    ..
                } => return Ok(()),
                Event::Key {
                    key: Key::Char(' '),
                    state: KeyState::Press,
                    ..
                } => {
                    detail = (detail + 1) % 3;
                    // The other surface last showed an older frame: have it send everything.
                    half.invalidate();
                    quadrant.invalidate();
                    sextant.invalidate();
                }
                _ => {}
            }
        }
        time += clock.tick().as_secs_f32();
        match detail {
            0 => {
                half.draw(|mut pixels, spec| scene(&mut pixels, spec, &stamp, time))?;
                session.present(&mut half)?;
            }
            1 => {
                quadrant.draw(|mut pixels, spec| scene(&mut pixels, spec, &stamp, time))?;
                session.present(&mut quadrant)?;
            }
            _ => {
                sextant.draw(|mut pixels, spec| scene(&mut pixels, spec, &stamp, time))?;
                session.present(&mut sextant)?;
            }
        }
    }
}
