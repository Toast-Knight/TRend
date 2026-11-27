//! Plays a WAV file, or a little tune of tones without one.
//!
//! ```text
//! cargo run -p trend-audio --features device --example beep -- [FILE.wav]
//! ```

use std::sync::Arc;
use std::time::Duration;

use trend_audio::{AudioError, Output, Play, Sound};

fn main() -> Result<(), AudioError> {
    let output = Output::open()?;
    println!(
        "Playing at {} Hz through {:?}",
        output.rate(),
        Output::devices().first()
    );
    match std::env::args().nth(1) {
        Some(path) => {
            let sound = Arc::new(Sound::load(&path)?);
            println!("{path}: {:.1} seconds", sound.seconds());
            let voice = output.mixer().play(&sound, Play::new().fade_in(0.2));
            while output.mixer().is_playing(voice) {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        None => {
            for hertz in [523.25, 659.25, 783.99, 1046.5] {
                let note = Arc::new(Sound::tone(hertz, 0.25, 0.3));
                output.mixer().play(&note, Play::new());
                std::thread::sleep(Duration::from_millis(220));
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    Ok(())
}
