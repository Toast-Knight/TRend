//! The smallest complete TRend program: an animated picture that follows the terminal's size,
//! a square you move with the arrow keys, and a clean exit on Esc or Q.
//!
//! ```text
//! cargo run --release -p trend-term --example starter
//! ```
//!
//! Change the `draw` closure to draw anything: every pixel is yours.

use trend_term::prelude::*;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut session = Session::enter(SessionOptions::new())?;
    let mut surface = session.surface(HalfBlock)?;
    let mut clock = FrameClock::new(60);
    let (mut time, mut square) = (0.0_f32, (0.5_f32, 0.5_f32));
    loop {
        while let Some(event) = session.poll_now()? {
            match event {
                Event::Resize(viewport) => surface.resize(viewport)?,
                Event::Key {
                    key: Key::Esc | Key::Char('q'),
                    ..
                } => return Ok(()),
                _ => {}
            }
        }
        // The clock waits for the next frame and says how long the last one took, so held keys
        // move the square at the same speed whatever the frame rate.
        let seconds = clock.tick().as_secs_f32();
        time += seconds;
        let held = |key: Key| f32::from(session.is_down(key));
        let step = 0.6 * seconds;
        square.0 = (square.0 + step * (held(Key::Right) - held(Key::Left))).clamp(0.0, 1.0);
        square.1 = (square.1 + step * (held(Key::Down) - held(Key::Up))).clamp(0.0, 1.0);
        surface.draw(|mut pixels, _spec| {
            let (width, height) = (pixels.width() as f32, pixels.height() as f32);
            // A background made one pixel at a time: each row is plain RGBA bytes.
            for y in 0..pixels.height() {
                for (x, pixel) in pixels
                    .row_mut(y)
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .enumerate()
                {
                    let (u, v) = (x as f32 / width, y as f32 / height);
                    let wave = (u * 9.0 + time).sin() + (v * 7.0 - time * 0.7).cos();
                    let color = |phase: f32| (127.0 + 120.0 * (wave + phase).sin()) as u8;
                    pixel.copy_from_slice(&[color(0.0), color(2.1), color(4.2), 255]);
                }
            }
            // And a shape drawn over it.
            let (side_x, side_y) = ((width * 0.08) as u32, (height * 0.14) as u32);
            let left = (square.0 * width) as i32 - side_x as i32 / 2;
            let top = (square.1 * height) as i32 - side_y as i32 / 2;
            pixels.fill_rect(left, top, side_x, side_y, [255, 255, 255, 255]);
        })?;
        session.present(&mut surface)?;
    }
}
