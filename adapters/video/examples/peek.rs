//! Prints what a video decoder makes of a file: its size and length, then a few frames, each
//! with its timestamp and the colours at nine points across the picture. Handy for checking a
//! new backend against another one, or against a phone you can only reach by text.
//!
//! ```text
//! cargo run --example peek -p trend-video -- clip.mp4 [frames]
//! ```

use std::error::Error;
use std::path::Path;
use std::time::Instant;

use trend_video::{DecodeLimits, VideoDecoder};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or("usage: peek <video-file> [frames]")?;
    let wanted: usize = match args.next() {
        Some(count) => count.to_string_lossy().parse()?,
        None => 5,
    };
    let opened = Instant::now();
    let mut decoder = VideoDecoder::open(Path::new(&path), DecodeLimits::default())?;
    let info = decoder.info().clone();
    println!(
        "{} x {}, {:.3} s, {:?} fps, sound: {}, decoder: {} (opened in {:.1} ms)",
        info.width,
        info.height,
        info.duration.as_secs_f64(),
        info.nominal_frame_rate,
        info.audio_present,
        info.decoder,
        opened.elapsed().as_secs_f64() * 1000.0
    );

    let started = Instant::now();
    let mut shown = 0;
    let mut last = None;
    // Ask for each frame by the time just after the last one, so every frame comes out once.
    let mut target = std::time::Duration::ZERO;
    while shown < wanted {
        let Some(frame) = decoder.frame_for_time(target)? else {
            break;
        };
        if last == Some(frame.timestamp()) {
            target += std::time::Duration::from_millis(1);
            if target > info.duration + std::time::Duration::from_secs(1) {
                break;
            }
            continue;
        }
        last = Some(frame.timestamp());
        let view = frame.view()?;
        let (width, height) = (view.width() as usize, view.height() as usize);
        let mut samples = Vec::new();
        for y in [1, 3, 5] {
            for x in [1, 3, 5] {
                let (px, py) = (width * x / 6, height * y / 6);
                let at = py * view.stride() + px * 4;
                let pixel = &view.pixels()[at..at + 3];
                samples.push(format!("{:02x}{:02x}{:02x}", pixel[0], pixel[1], pixel[2]));
            }
        }
        println!(
            "{:>8.3} s  {}x{}  {}",
            frame.timestamp().as_secs_f64(),
            width,
            height,
            samples.join(" ")
        );
        shown += 1;
        target = frame.timestamp() + std::time::Duration::from_millis(1);
    }
    println!(
        "{} frames decoded in {:.1} ms",
        decoder.decoded_frames(),
        started.elapsed().as_secs_f64() * 1000.0
    );
    Ok(())
}
