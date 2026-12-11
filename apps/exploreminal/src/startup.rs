//! The music ExploreMinal plays as it starts: a tracker module from its music folder, from 9
//! seconds in, fading out from 25 seconds over five. It is rendered once, in a moment, and
//! played on a thread of its own, so the explorer is not kept waiting; with no sound device, or
//! no module, there is simply no music.

use std::path::PathBuf;

use crate::tracker::Module;

/// Where in the song the music starts, where it starts to fade, and how long the fade takes.
pub const FROM: f64 = 9.0;
pub const FADE_AT: f64 = 25.0;
pub const FADE_FOR: f64 = 5.0;
/// How long the music takes to rise from silence when it starts, in seconds.
pub const FADE_IN: f64 = 1.5;
/// How loud the music plays, as a share of the piece's own level.
pub const VOLUME: f64 = 0.5;

/// The rate the music is made at; the sound output changes it to its own.
pub const RATE: u32 = 44_100;

/// Where the start-up music is kept: the first `.mod` in a `music` folder next to the program,
/// or in the source folder it was built from.
pub fn music_file() -> Option<PathBuf> {
    let mut places = Vec::new();
    if let Ok(program) = std::env::current_exe()
        && let Some(folder) = program.parent()
    {
        places.push(folder.join("music"));
        places.push(folder.join("../../assets/music"));
    }
    places.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/music"));
    places.into_iter().find_map(|place| {
        let mut modules: Vec<PathBuf> = std::fs::read_dir(place)
            .ok()?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| {
                path.extension()
                    .and_then(|extension| extension.to_str())
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("mod"))
            })
            .collect();
        modules.sort();
        modules.into_iter().next()
    })
}

/// The music as 16-bit stereo at [`RATE`] and [`VOLUME`]: the song from [`FROM`] seconds,
/// rising from silence over [`FADE_IN`] seconds, and fading out from [`FADE_AT`] to silence
/// [`FADE_FOR`] seconds later.
pub fn prepare(module: &Module) -> Vec<i16> {
    let mut sound = module.render(RATE, FROM, FADE_AT + FADE_FOR);
    let rate = f64::from(RATE);
    let fade_from = (FADE_AT - FROM) * rate;
    // A soft curve that goes from 1 to 0 as `along` goes from 0 to 1: slow to begin, slow to end.
    let soft = |along: f64| 0.5 + 0.5 * (along.clamp(0.0, 1.0) * std::f64::consts::PI).cos();
    for (frame, pair) in sound.chunks_mut(2).enumerate() {
        let frame = frame as f64;
        let rise = 1.0 - soft(frame / (FADE_IN * rate));
        let fall = soft((frame - fade_from) / (FADE_FOR * rate));
        let gain = VOLUME * rise * fall;
        for value in pair {
            *value = (f64::from(*value) * gain) as i16;
        }
    }
    sound
}

/// Starts the music on a thread of its own, which ends when it has played. Does nothing
/// without a module or a sound device.
#[cfg(not(target_os = "android"))]
pub fn play_in_background() {
    std::thread::spawn(|| {
        let Some(path) = music_file() else {
            return;
        };
        let Ok(bytes) = std::fs::read(path) else {
            return;
        };
        let Ok(module) = Module::parse(&bytes) else {
            return;
        };
        let samples = prepare(&module);
        let Ok(output) = trend_audio::Output::open() else {
            return;
        };
        let seconds = samples.len() as f64 / 2.0 / f64::from(RATE);
        let sound = std::sync::Arc::new(trend_audio::Sound::from_samples(&samples, 2, RATE));
        output.mixer().play(&sound, trend_audio::Play::new());
        // The output plays only while it is kept.
        std::thread::sleep(std::time::Duration::from_secs_f64(seconds + 0.5));
    });
}

/// No sound output is built for Android.
#[cfg(target_os = "android")]
pub fn play_in_background() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_music_starts_at_nine_seconds_at_half_volume_rises_and_fades_out_from_twenty_five() {
        let Some(path) = music_file() else {
            return;
        };
        let module = Module::parse(&std::fs::read(path).unwrap()).unwrap();
        let sound = prepare(&module);
        let rate = RATE as usize;
        let seconds = sound.len() / 2 / rate;
        assert_eq!(seconds as f64, FADE_AT + FADE_FOR - FROM);
        let loudest = |from: f64, to: f64| {
            let (from, to) = ((from * rate as f64) as usize, (to * rate as f64) as usize);
            sound[from * 2..to * 2]
                .iter()
                .map(|&value| i32::from(value).abs())
                .max()
                .unwrap_or(0)
        };
        // Half the piece's own level once it has risen.
        let raw = module.render(RATE, FROM, FADE_AT);
        let raw_peak = raw[(rate * 4) * 2..(rate * 16) * 2]
            .iter()
            .map(|&value| i32::from(value).abs())
            .max()
            .unwrap();
        let peak = loudest(4.0, 16.0);
        assert!((peak - raw_peak / 2).abs() <= 1, "{peak} of {raw_peak}");
        // It rises from silence.
        assert!(loudest(0.0, 0.02) < 50, "{}", loudest(0.0, 0.02));
        assert!(loudest(0.0, 0.3) < loudest(FADE_IN, FADE_IN + 0.3));
        // Full before the fade, softer through it, silent at its end.
        let before = loudest(FADE_AT - FROM - 3.0, FADE_AT - FROM);
        let late = loudest(FADE_AT - FROM + 4.0, FADE_AT - FROM + 4.9);
        assert!(before > 2_000, "{before}");
        assert!(late < before / 4, "{late} of {before}");
        assert!(loudest(FADE_AT - FROM + 4.99, FADE_AT - FROM + FADE_FOR) < 200);
    }
}
