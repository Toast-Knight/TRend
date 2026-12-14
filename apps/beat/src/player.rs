//! Playing a track: feeding the sound output from it, and knowing which moment is heard now.
//!
//! With no sound device (or when sound is turned off) the same mixer is run by the clock
//! instead, so the pictures move to the music all the same.

use std::sync::Arc;
use std::time::Instant;

use trend_audio::{Mixer, Stream};

use crate::music::Track;

/// The rate the silent mixer is run at when there is no device to say.
const QUIET_RATE: u32 = 48_000;

pub struct Player {
    #[cfg(all(feature = "sound", not(target_os = "android")))]
    output: Option<trend_audio::Output>,
    /// The mixer used when there is no output.
    quiet: Mixer,
    stream: Option<Stream>,
    track: Arc<Track>,
    /// The moment of the track the stream's own count started from.
    base: usize,
    /// The next moment of the track to feed.
    cursor: usize,
    paused: bool,
    volume: f32,
    last: Instant,
    chunk: Vec<i16>,
    scratch: Vec<f32>,
    /// Why there is no sound, when there is none.
    pub silent_because: Option<String>,
    /// Sound was asked for and could not be had.
    pub sound_failed: bool,
}

impl Player {
    /// A player for `track`, playing at once. `sound` says whether to try for a sound
    /// device, and `device` picks one by part of its name.
    pub fn new(track: Arc<Track>, sound: bool, device: Option<&str>) -> Self {
        #[cfg(all(feature = "sound", not(target_os = "android")))]
        let (output, silent_because) = if sound {
            match trend_audio::Output::open_named(device) {
                Ok(output) => (Some(output), None),
                Err(error) => (None, Some(error.to_string())),
            }
        } else {
            (None, Some("sound is turned off".to_owned()))
        };
        #[cfg(not(all(feature = "sound", not(target_os = "android"))))]
        let silent_because = {
            let _ = (sound, device);
            Some(if cfg!(target_os = "android") {
                "no sound output on Android yet".to_owned()
            } else {
                "built without sound".to_owned()
            })
        };
        let mut player = Self {
            #[cfg(all(feature = "sound", not(target_os = "android")))]
            output,
            quiet: Mixer::new(),
            stream: None,
            track: track.clone(),
            base: 0,
            cursor: 0,
            paused: false,
            volume: 0.8,
            last: Instant::now(),
            chunk: Vec::new(),
            scratch: Vec::new(),
            sound_failed: sound
                && silent_because.is_some()
                && cfg!(all(feature = "sound", not(target_os = "android"))),
            silent_because,
        };
        player.play(track);
        player
    }

    /// Whether a sound device is playing what this plays.
    pub fn has_sound(&self) -> bool {
        self.silent_because.is_none()
    }

    fn mixer<R>(&mut self, with: impl FnOnce(&mut Mixer) -> R) -> R {
        #[cfg(all(feature = "sound", not(target_os = "android")))]
        if let Some(output) = &self.output {
            // Held only for this call: the output waits for it.
            return with(&mut output.mixer());
        }
        with(&mut self.quiet)
    }

    /// Starts `track` from its beginning. What was playing stops.
    pub fn play(&mut self, track: Arc<Track>) {
        if !Arc::ptr_eq(&self.track, &track) {
            self.track.forget();
        }
        let rate = track.rate;
        let (old, volume, paused) = (self.stream.take(), self.volume, self.paused);
        let stream = self.mixer(|mixer| {
            if let Some(old) = old {
                mixer.close_stream(old);
            }
            let stream = mixer.stream(rate);
            mixer.set_stream_volume(stream, volume * volume);
            mixer.pause_stream(stream, paused);
            stream
        });
        self.stream = Some(stream);
        self.track = track;
        self.base = 0;
        self.cursor = 0;
        self.feed();
    }

    pub fn track(&self) -> &Arc<Track> {
        &self.track
    }

    /// Call once a frame: keeps the output fed, and without a device moves time on by the
    /// clock.
    pub fn update(&mut self) {
        let now = Instant::now();
        let passed = now.duration_since(self.last).as_secs_f32().min(0.25);
        self.last = now;
        self.advance(passed);
    }

    /// The same with the time passed given, for a clock of the caller's own.
    pub fn advance(&mut self, seconds: f32) {
        self.feed();
        if !self.has_sound() {
            // In short stretches, feeding between them: the mixer never holds much ahead.
            let mut left = seconds.max(0.0);
            let mut scratch = std::mem::take(&mut self.scratch);
            while left > 0.0 {
                let step = left.min(0.05);
                left -= step;
                let frames = (step * QUIET_RATE as f32).round() as usize;
                scratch.resize(frames * 2, 0.0);
                self.quiet.render(&mut scratch, 2, QUIET_RATE);
                self.feed();
            }
            self.scratch = scratch;
        }
    }

    /// Hands the output the next of the track while it has less than a fifth of a second
    /// waiting.
    fn feed(&mut self) {
        let Some(stream) = self.stream else {
            return;
        };
        let rate = self.track.rate as usize;
        let mut chunk = std::mem::take(&mut self.chunk);
        loop {
            let waiting = self.mixer(|mixer| mixer.waiting(stream));
            if waiting >= rate / 5 {
                break;
            }
            let read = self.track.frames();
            if self.cursor >= read {
                // At the end of what there is. A track that goes round starts again.
                if self.track.looping && self.track.is_done() && read > 0 {
                    self.cursor = 0;
                    continue;
                }
                break;
            }
            chunk.resize((rate / 10).max(64) * 2, 0);
            let got = self.track.read(self.cursor, &mut chunk);
            if got == 0 {
                break;
            }
            self.cursor += got;
            self.mixer(|mixer| mixer.feed(stream, &chunk[..got * 2]));
        }
        self.chunk = chunk;
    }

    /// The moment of the track being heard now.
    pub fn position(&mut self) -> usize {
        let Some(stream) = self.stream else {
            return 0;
        };
        let played = self.mixer(|mixer| mixer.played(stream)) as usize;
        let at = self.base + played;
        let frames = self.track.frames();
        if self.track.looping && self.track.is_done() && frames > 0 {
            at % frames
        } else {
            at.min(self.track.length())
        }
    }

    pub fn seconds(&mut self) -> f32 {
        self.position() as f32 / self.track.rate as f32
    }

    /// How far through the track it is, from 0 to 1.
    pub fn fraction(&mut self) -> f32 {
        let length = self.track.length();
        if length == 0 {
            0.0
        } else {
            (self.position() as f32 / length as f32).clamp(0.0, 1.0)
        }
    }

    /// How much of the track has been read, from 0 to 1: as far as it can be played yet.
    pub fn read_fraction(&self) -> f32 {
        let length = self.track.length();
        if length == 0 {
            0.0
        } else {
            (self.track.frames() as f32 / length as f32).clamp(0.0, 1.0)
        }
    }

    /// Goes to `moment` of the track (or as far as has been read).
    pub fn seek(&mut self, moment: usize) {
        let moment = moment.min(self.track.frames().saturating_sub(1));
        if let Some(stream) = self.stream {
            self.mixer(|mixer| mixer.clear_stream(stream));
        }
        self.base = moment;
        self.cursor = moment;
        self.feed();
    }

    pub fn seek_to_fraction(&mut self, fraction: f32) {
        let moment = (fraction.clamp(0.0, 1.0) * self.track.length() as f32) as usize;
        self.seek(moment);
    }

    /// Forward or back by `seconds`.
    pub fn seek_by(&mut self, seconds: f32) {
        let step = (seconds.abs() * self.track.rate as f32) as usize;
        let now = self.position();
        self.seek(if seconds < 0.0 {
            now.saturating_sub(step)
        } else {
            now + step
        });
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if let Some(stream) = self.stream {
            self.mixer(|mixer| mixer.pause_stream(stream, paused));
        }
    }

    pub fn toggle(&mut self) {
        self.set_paused(!self.paused);
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// Sets how loud it is, from 0 to 1.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        let level = self.volume * self.volume;
        if let Some(stream) = self.stream {
            self.mixer(|mixer| mixer.set_stream_volume(stream, level));
        }
    }

    /// Whether a track that does not go round has been played to its end.
    pub fn finished(&mut self) -> bool {
        let Some(stream) = self.stream else {
            return false;
        };
        !self.track.looping
            && self.track.is_done()
            && self.cursor >= self.track.frames()
            && self.mixer(|mixer| mixer.waiting(stream)) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One second at 1,000 moments a second: each moment's left sample is its own number.
    fn counting(looping: bool) -> Arc<Track> {
        let samples = (0..1_000_i16)
            .flat_map(|moment| [moment, -moment])
            .collect();
        Track::from_samples("count", 1_000, samples, looping)
    }

    #[test]
    fn time_moves_with_what_has_been_played_and_stops_at_the_end() {
        let mut player = Player::new(counting(false), false, None);
        assert!(!player.has_sound());
        assert_eq!(player.position(), 0);
        player.advance(0.25);
        assert!(
            (player.seconds() - 0.25).abs() < 0.01,
            "{}",
            player.seconds()
        );
        assert!((player.fraction() - 0.25).abs() < 0.01);
        assert!(!player.finished());
        // Paused, nothing moves; going on, it does.
        player.toggle();
        player.advance(0.2);
        assert!((player.seconds() - 0.25).abs() < 0.01);
        player.toggle();
        player.advance(0.2);
        assert!((player.seconds() - 0.45).abs() < 0.01);
        // To a place, and back and forth from it.
        player.seek_to_fraction(0.8);
        assert_eq!(player.position(), 800);
        player.seek_by(-0.5);
        assert_eq!(player.position(), 300);
        player.seek_by(-5.0);
        assert_eq!(player.position(), 0);
        // Played to the end, in steps as a program's frames would be.
        for _ in 0..80 {
            player.advance(0.02);
        }
        assert!(player.finished());
        assert_eq!(player.position(), 1_000);
        assert_eq!(player.fraction(), 1.0);
    }

    #[test]
    fn a_track_that_goes_round_never_finishes() {
        let mut player = Player::new(counting(true), false, None);
        for _ in 0..125 {
            player.advance(0.02);
        }
        // Two and a half times round: half way through again.
        assert!(!player.finished());
        let at = player.position();
        assert!((480..=520).contains(&at), "{at}");
    }

    #[test]
    fn another_track_takes_over_from_its_start() {
        let mut player = Player::new(counting(false), false, None);
        player.advance(0.5);
        player.set_volume(0.5);
        let next = Track::from_samples("next", 2_000, vec![0; 8_000], false);
        player.play(next);
        assert_eq!(
            (player.position(), player.track().name.as_str()),
            (0, "next")
        );
        assert_eq!(player.volume(), 0.5);
        player.advance(0.5);
        // Its own rate: half a second is a thousand of its moments.
        assert!(
            (990..=1_010).contains(&player.position()),
            "{}",
            player.position()
        );
        assert_eq!(player.read_fraction(), 1.0);
    }
}
