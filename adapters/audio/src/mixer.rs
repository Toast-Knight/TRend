//! Playing several sounds at once.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::Sound;

/// A sound that is playing, for changing or stopping it later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Voice(u64);

/// A stream of samples the program feeds itself, such as a video's sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Stream(u64);

/// How to play a sound. Start from [`Play::new`] and change what differs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Play {
    volume: f32,
    looping: bool,
    speed: f32,
    fade_in: f32,
}

impl Default for Play {
    fn default() -> Self {
        Self::new()
    }
}

impl Play {
    /// Once through, at full volume and its own speed.
    pub const fn new() -> Self {
        Self {
            volume: 1.0,
            looping: false,
            speed: 1.0,
            fade_in: 0.0,
        }
    }

    /// From 0 (silent) to 1 (as recorded); up to 4 to make it louder.
    pub const fn volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    /// Round and round until it is stopped.
    pub const fn looping(mut self) -> Self {
        self.looping = true;
        self
    }

    /// Faster and higher above 1, slower and lower below it.
    pub const fn speed(mut self, speed: f32) -> Self {
        self.speed = speed;
        self
    }

    /// Rising from silence over this many seconds.
    pub const fn fade_in(mut self, seconds: f32) -> Self {
        self.fade_in = seconds;
        self
    }
}

struct Playing {
    id: u64,
    sound: Arc<Sound>,
    /// Where it is in the sound, in the sound's own moments.
    at: f64,
    speed: f32,
    looping: bool,
    volume: f32,
    /// Where the volume is heading, and by how much a second.
    target: f32,
    slope: f32,
    /// It ends when the volume gets there.
    ending: bool,
}

struct Fed {
    id: u64,
    rate: u32,
    samples: VecDeque<i16>,
    /// A place between two moments of its own rate.
    part: f64,
    volume: f32,
    paused: bool,
    played: u64,
}

/// Plays any number of sounds at once into one output.
///
/// Give it sounds to play and it mixes them, each at its own rate and volume, whenever
/// [`Self::render`] asks for the next stretch: [`crate::Output`] asks by itself, or call it for
/// an output of your own.
pub struct Mixer {
    voices: Vec<Playing>,
    streams: Vec<Fed>,
    next: u64,
    master: f32,
}

impl Default for Mixer {
    fn default() -> Self {
        Self::new()
    }
}

fn level(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 4.0)
    } else {
        0.0
    }
}

impl Mixer {
    /// A mixer with nothing playing, at full volume.
    pub const fn new() -> Self {
        Self {
            voices: Vec::new(),
            streams: Vec::new(),
            next: 1,
            master: 1.0,
        }
    }

    /// Starts `sound` playing and returns a handle to it.
    pub fn play(&mut self, sound: &Arc<Sound>, how: Play) -> Voice {
        let id = self.next;
        self.next += 1;
        let volume = level(how.volume);
        let rising = how.fade_in > 0.0;
        self.voices.push(Playing {
            id,
            sound: sound.clone(),
            at: 0.0,
            speed: if how.speed.is_finite() {
                how.speed.clamp(0.05, 16.0)
            } else {
                1.0
            },
            looping: how.looping,
            volume: if rising { 0.0 } else { volume },
            target: volume,
            slope: if rising { volume / how.fade_in } else { 0.0 },
            ending: false,
        });
        Voice(id)
    }

    fn voice(&mut self, voice: Voice) -> Option<&mut Playing> {
        self.voices.iter_mut().find(|playing| playing.id == voice.0)
    }

    /// Stops a sound at once. (At once can click; [`Self::fade_out`] does not.)
    pub fn stop(&mut self, voice: Voice) {
        self.voices.retain(|playing| playing.id != voice.0);
    }

    /// Stops every sound and empties every stream.
    pub fn stop_all(&mut self) {
        self.voices.clear();
        for stream in &mut self.streams {
            stream.samples.clear();
        }
    }

    /// Sets one sound's volume at once, from 0 to 1 (up to 4 to make it louder).
    pub fn set_volume(&mut self, voice: Voice, volume: f32) {
        if let Some(playing) = self.voice(voice) {
            playing.volume = level(volume);
            playing.target = playing.volume;
            playing.slope = 0.0;
        }
    }

    /// Brings a sound's volume to `volume` over `seconds`.
    pub fn fade(&mut self, voice: Voice, volume: f32, seconds: f32) {
        if let Some(playing) = self.voice(voice) {
            playing.target = level(volume);
            playing.slope = (playing.target - playing.volume).abs() / seconds.max(0.001);
        }
    }

    /// Fades a sound to silence over `seconds`, and then stops it.
    pub fn fade_out(&mut self, voice: Voice, seconds: f32) {
        self.fade(voice, 0.0, seconds);
        if let Some(playing) = self.voice(voice) {
            playing.ending = true;
        }
    }

    /// Whether a sound is still playing.
    pub fn is_playing(&self, voice: Voice) -> bool {
        self.voices.iter().any(|playing| playing.id == voice.0)
    }

    /// How many sounds are playing.
    pub fn playing(&self) -> usize {
        self.voices.len()
    }

    /// The volume of everything together, from 0 to 1 (up to 4 to make it louder).
    pub fn set_master(&mut self, volume: f32) {
        self.master = level(volume);
    }

    /// The volume of everything together.
    pub const fn master(&self) -> f32 {
        self.master
    }

    // ------------------------------------------------------------------ streams

    /// A stream to feed with samples at `rate` moments a second, stereo: for sound that
    /// arrives as it is decoded.
    pub fn stream(&mut self, rate: u32) -> Stream {
        let id = self.next;
        self.next += 1;
        self.streams.push(Fed {
            id,
            rate: rate.max(1),
            samples: VecDeque::new(),
            part: 0.0,
            volume: 1.0,
            paused: false,
            played: 0,
        });
        Stream(id)
    }

    fn fed(&mut self, stream: Stream) -> Option<&mut Fed> {
        self.streams.iter_mut().find(|fed| fed.id == stream.0)
    }

    /// Adds samples to a stream: left then right, for each moment in turn.
    pub fn feed(&mut self, stream: Stream, samples: &[i16]) {
        if let Some(fed) = self.fed(stream) {
            fed.samples.extend(&samples[..samples.len() & !1]);
        }
    }

    /// How many moments of a stream have been played since it was made or last cleared: the
    /// clock to show a video's pictures by.
    pub fn played(&self, stream: Stream) -> u64 {
        self.streams
            .iter()
            .find(|fed| fed.id == stream.0)
            .map_or(0, |fed| fed.played)
    }

    /// How many moments of a stream are waiting to be played: feed more when this runs low.
    pub fn waiting(&self, stream: Stream) -> usize {
        self.streams
            .iter()
            .find(|fed| fed.id == stream.0)
            .map_or(0, |fed| fed.samples.len() / 2)
    }

    /// Holds a stream where it is, or lets it go on.
    pub fn pause_stream(&mut self, stream: Stream, paused: bool) {
        if let Some(fed) = self.fed(stream) {
            fed.paused = paused;
        }
    }

    /// Sets a stream's volume, from 0 to 1 (up to 4 to make it louder).
    pub fn set_stream_volume(&mut self, stream: Stream, volume: f32) {
        if let Some(fed) = self.fed(stream) {
            fed.volume = level(volume);
        }
    }

    /// Throws away what a stream has waiting and starts its count again: after a seek.
    pub fn clear_stream(&mut self, stream: Stream) {
        if let Some(fed) = self.fed(stream) {
            fed.samples.clear();
            fed.part = 0.0;
            fed.played = 0;
        }
    }

    /// Ends a stream.
    pub fn close_stream(&mut self, stream: Stream) {
        self.streams.retain(|fed| fed.id != stream.0);
    }

    // ------------------------------------------------------------------ mixing

    /// Fills `out` with the next stretch of sound: `channels` values for each moment, at
    /// `rate` moments a second, each from -1 to 1. One channel gets both sides mixed; more
    /// than two get left and right in the first two and silence in the rest.
    pub fn render(&mut self, out: &mut [f32], channels: usize, rate: u32) {
        out.fill(0.0);
        let channels = channels.max(1);
        let rate = rate.max(1);
        let moment = 1.0 / rate as f32;
        let master = self.master;
        let put = |frame: &mut [f32], left: f32, right: f32| {
            if channels == 1 {
                frame[0] += (left + right) * 0.5;
            } else {
                frame[0] += left;
                frame[1] += right;
            }
        };
        for playing in &mut self.voices {
            let frames = playing.sound.frames();
            if frames == 0 {
                playing.ending = true;
                playing.volume = 0.0;
                playing.target = 0.0;
                continue;
            }
            let step = f64::from(playing.sound.rate) / f64::from(rate) * f64::from(playing.speed);
            let samples = &playing.sound.samples;
            for frame in out.chunks_exact_mut(channels) {
                if playing.at >= frames as f64 {
                    if !playing.looping {
                        break;
                    }
                    playing.at %= frames as f64;
                }
                // Between two moments of the sound, by how far along it is.
                let first = playing.at as usize;
                let second = if first + 1 < frames {
                    first + 1
                } else if playing.looping {
                    0
                } else {
                    first
                };
                let along = (playing.at - first as f64) as f32;
                let mix = |side: usize| {
                    let (a, b) = (
                        f32::from(samples[first * 2 + side]),
                        f32::from(samples[second * 2 + side]),
                    );
                    (a + (b - a) * along) / 32_768.0
                };
                let gain = playing.volume * master;
                put(frame, mix(0) * gain, mix(1) * gain);
                playing.at += step;
                if playing.volume != playing.target {
                    let change = playing.slope * moment;
                    playing.volume = if playing.volume < playing.target {
                        (playing.volume + change).min(playing.target)
                    } else {
                        (playing.volume - change).max(playing.target)
                    };
                }
            }
        }
        self.voices.retain(|playing| {
            let over = !playing.looping && playing.at >= playing.sound.frames() as f64;
            let faded = playing.ending && playing.volume <= 0.0;
            !(over || faded)
        });
        for fed in &mut self.streams {
            if fed.paused {
                continue;
            }
            let step = f64::from(fed.rate) / f64::from(rate);
            let gain = fed.volume * master;
            for frame in out.chunks_exact_mut(channels) {
                if fed.samples.len() < 2 {
                    break;
                }
                let (left, right) = (f32::from(fed.samples[0]), f32::from(fed.samples[1]));
                put(frame, left / 32_768.0 * gain, right / 32_768.0 * gain);
                fed.part += step;
                // Whole moments of the stream that have gone by.
                while fed.part >= 1.0 && fed.samples.len() >= 2 {
                    fed.samples.drain(..2);
                    fed.part -= 1.0;
                    fed.played += 1;
                }
            }
        }
        for value in out.iter_mut() {
            *value = value.clamp(-1.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A steady sound: `frames` moments at `value`, 1000 moments a second.
    fn steady(frames: usize, value: i16) -> Arc<Sound> {
        Arc::new(Sound::from_samples(&vec![value; frames], 1, 1000))
    }

    fn render(mixer: &mut Mixer, frames: usize) -> Vec<f32> {
        let mut out = vec![9.0; frames * 2];
        mixer.render(&mut out, 2, 1000);
        out
    }

    const HALF: f32 = 16_384.0 / 32_768.0;

    #[test]
    fn sounds_play_once_and_are_gone_or_go_round() {
        let mut mixer = Mixer::new();
        let once = mixer.play(&steady(3, 16_384), Play::new());
        let out = render(&mut mixer, 5);
        assert_eq!(
            out,
            [HALF, HALF, HALF, HALF, HALF, HALF, 0.0, 0.0, 0.0, 0.0]
        );
        assert!(!mixer.is_playing(once));
        let round = mixer.play(&steady(3, 16_384), Play::new().looping());
        assert!(render(&mut mixer, 10).iter().all(|&value| value == HALF));
        assert!(mixer.is_playing(round));
        mixer.stop(round);
        assert_eq!(mixer.playing(), 0);
        assert!(render(&mut mixer, 2).iter().all(|&value| value == 0.0));
    }

    #[test]
    fn sounds_are_added_together_and_kept_within_bounds() {
        let mut mixer = Mixer::new();
        mixer.play(&steady(4, 8192), Play::new());
        mixer.play(&steady(4, 8192), Play::new().volume(0.5));
        assert_eq!(render(&mut mixer, 1), [0.375, 0.375]);
        // Too much is held at full, not wrapped round.
        for _ in 0..5 {
            mixer.play(&steady(4, 30_000), Play::new());
        }
        assert_eq!(render(&mut mixer, 1), [1.0, 1.0]);
        mixer.stop_all();
        // The volume of everything.
        mixer.set_master(0.5);
        mixer.play(&steady(4, 16_384), Play::new());
        assert_eq!(render(&mut mixer, 1), [HALF / 2.0, HALF / 2.0]);
        // One channel gets both sides mixed; a third gets nothing.
        let mut mono = [9.0; 1];
        mixer.render(&mut mono, 1, 1000);
        assert_eq!(mono, [HALF / 2.0]);
        let mut three = [9.0; 3];
        mixer.render(&mut three, 3, 1000);
        assert_eq!(three, [HALF / 2.0, HALF / 2.0, 0.0]);
    }

    #[test]
    fn a_sound_is_played_at_its_own_rate_whatever_the_outputs() {
        // Four moments at 1000 a second, rising. Output at 2000 a second: each lasts two, with
        // the step between filled in.
        let rising = Arc::new(Sound::from_samples(&[0, 8192, 16_384, 24_576], 1, 1000));
        let mut mixer = Mixer::new();
        mixer.play(&rising, Play::new());
        let mut out = [0.0; 16];
        mixer.render(&mut out, 2, 2000);
        let left: Vec<f32> = out.chunks(2).map(|frame| frame[0]).collect();
        assert_eq!(left, [0.0, 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.75]);
        // Twice as fast is over in half the time.
        let fast = mixer.play(&steady(10, 100), Play::new().speed(2.0));
        render(&mut mixer, 5);
        assert!(!mixer.is_playing(fast));
    }

    #[test]
    fn fades_rise_fall_and_end_a_sound() {
        let mut mixer = Mixer::new();
        // Rising over a tenth of a second: 100 moments at this rate.
        let voice = mixer.play(&steady(1000, 32_767), Play::new().looping().fade_in(0.1));
        let out = render(&mut mixer, 100);
        assert_eq!(out[0], 0.0);
        assert!(out[100] > 0.45 && out[100] < 0.55, "{}", out[100]);
        let full = render(&mut mixer, 10);
        assert!(full[18] > 0.99);
        // Down to half, then out; when it is silent it is gone.
        mixer.fade(voice, 0.5, 0.05);
        render(&mut mixer, 60);
        let half = render(&mut mixer, 1);
        assert!((half[0] - 0.5).abs() < 0.01, "{}", half[0]);
        assert!(mixer.is_playing(voice));
        mixer.fade_out(voice, 0.05);
        render(&mut mixer, 60);
        assert!(!mixer.is_playing(voice));
        // Setting the volume is at once.
        let voice = mixer.play(&steady(1000, 32_767), Play::new().looping());
        mixer.set_volume(voice, 0.25);
        assert!((render(&mut mixer, 1)[0] - 0.25).abs() < 0.001);
    }

    #[test]
    fn a_stream_plays_what_it_is_fed_and_counts_it() {
        let mut mixer = Mixer::new();
        let stream = mixer.stream(1000);
        assert_eq!((mixer.played(stream), mixer.waiting(stream)), (0, 0));
        // Nothing fed: silence, and nothing counted.
        assert!(render(&mut mixer, 3).iter().all(|&value| value == 0.0));
        mixer.feed(stream, &[16_384, -16_384, 16_384, -16_384, 16_384, -16_384]);
        assert_eq!(mixer.waiting(stream), 3);
        let out = render(&mut mixer, 2);
        assert_eq!(out, [HALF, -HALF, HALF, -HALF]);
        assert_eq!((mixer.played(stream), mixer.waiting(stream)), (2, 1));
        // Held, it neither plays nor counts.
        mixer.pause_stream(stream, true);
        assert!(render(&mut mixer, 2).iter().all(|&value| value == 0.0));
        assert_eq!(mixer.played(stream), 2);
        mixer.pause_stream(stream, false);
        mixer.set_stream_volume(stream, 0.5);
        assert_eq!(render(&mut mixer, 2), [HALF / 2.0, -HALF / 2.0, 0.0, 0.0]);
        assert_eq!(mixer.played(stream), 3);
        // After a seek: emptied, and counting from nothing again.
        mixer.feed(stream, &[1, 1, 1, 1]);
        mixer.clear_stream(stream);
        assert_eq!((mixer.played(stream), mixer.waiting(stream)), (0, 0));
        // At twice the stream's rate each moment is heard twice, and counted once.
        mixer.set_stream_volume(stream, 1.0);
        mixer.feed(stream, &[16_384, 16_384, 0, 0]);
        let mut out = [0.0; 8];
        mixer.render(&mut out, 2, 2000);
        assert_eq!(out, [HALF, HALF, HALF, HALF, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(mixer.played(stream), 2);
        mixer.close_stream(stream);
        assert_eq!(mixer.played(stream), 0);
    }
}
