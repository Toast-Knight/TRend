//! What the music is doing right now: how loud each pitch is, the shape of the wave, and
//! where the beats fall.

use crate::music::Track;

/// How many moments are looked at each time: about a twentieth of a second.
pub const WINDOW: usize = 2048;

/// The lowest and highest pitches shown, in hertz.
const LOWEST: f32 = 40.0;
const HIGHEST: f32 = 16_000.0;

pub struct Analyser {
    /// The curve each window is shaped by, so that its ends do not show as noise.
    shape: Vec<f32>,
    real: Vec<f32>,
    imaginary: Vec<f32>,
    mono: Vec<f32>,
    /// The newest moments, left and right: the wave to draw.
    pub sides: Vec<[f32; 2]>,
    /// How loud each band is, from 0 to 1, smoothed: low pitches first.
    pub bands: Vec<f32>,
    /// The highest each band has lately been, falling slowly.
    pub peaks: Vec<f32>,
    held: Vec<f32>,
    /// 1 on a beat, falling to 0 after it.
    pub beat: f32,
    bass: f32,
    since_beat: f32,
    /// How loud it all is, from 0 to 1.
    pub level: f32,
}

/// Turns `real` and `imaginary` (a wave, in order of time) into how much of each pitch is in
/// it. Their length is a power of two.
fn transform(real: &mut [f32], imaginary: &mut [f32]) {
    let count = real.len();
    debug_assert!(count.is_power_of_two() && imaginary.len() == count);
    // Put each value where its index read backwards in binary says.
    let mut swap = 0;
    for index in 1..count {
        let mut bit = count >> 1;
        while swap & bit != 0 {
            swap ^= bit;
            bit >>= 1;
        }
        swap |= bit;
        if index < swap {
            real.swap(index, swap);
            imaginary.swap(index, swap);
        }
    }
    let mut size = 2;
    while size <= count {
        let turn = -std::f32::consts::TAU / size as f32;
        let (step_real, step_imaginary) = (turn.cos(), turn.sin());
        for start in (0..count).step_by(size) {
            let (mut spin_real, mut spin_imaginary) = (1.0_f32, 0.0_f32);
            for offset in 0..size / 2 {
                let (low, high) = (start + offset, start + offset + size / 2);
                let (re, im) = (
                    real[high] * spin_real - imaginary[high] * spin_imaginary,
                    real[high] * spin_imaginary + imaginary[high] * spin_real,
                );
                real[high] = real[low] - re;
                imaginary[high] = imaginary[low] - im;
                real[low] += re;
                imaginary[low] += im;
                (spin_real, spin_imaginary) = (
                    spin_real * step_real - spin_imaginary * step_imaginary,
                    spin_real * step_imaginary + spin_imaginary * step_real,
                );
            }
        }
        size *= 2;
    }
}

impl Analyser {
    pub fn new(bands: usize) -> Self {
        let shape = (0..WINDOW)
            .map(|index| {
                0.5 - 0.5 * (index as f32 / (WINDOW - 1) as f32 * std::f32::consts::TAU).cos()
            })
            .collect();
        let mut analyser = Self {
            shape,
            real: vec![0.0; WINDOW],
            imaginary: vec![0.0; WINDOW],
            mono: vec![0.0; WINDOW],
            sides: vec![[0.0; 2]; WINDOW],
            bands: Vec::new(),
            peaks: Vec::new(),
            held: Vec::new(),
            beat: 0.0,
            bass: 0.0,
            since_beat: 1.0,
            level: 0.0,
        };
        analyser.set_bands(bands);
        analyser
    }

    /// Changes how many bands the pitches are sorted into.
    pub fn set_bands(&mut self, bands: usize) {
        let bands = bands.clamp(4, 256);
        if self.bands.len() != bands {
            self.bands = vec![0.0; bands];
            self.peaks = vec![0.0; bands];
            self.held = vec![0.0; bands];
        }
    }

    /// The pitch at the middle of band `index`, in hertz, for a track of `rate`.
    pub fn pitch_of(&self, index: usize, rate: u32) -> f32 {
        let top = HIGHEST.min(rate as f32 * 0.45);
        let along = (index as f32 + 0.5) / self.bands.len() as f32;
        LOWEST * (top / LOWEST).powf(along)
    }

    /// Looks at the music just before `position` and moves the bands, peaks and beat on by
    /// `seconds`. `gain` (0 to 1, half is neutral) makes the bands taller or shorter;
    /// `smooth` (0 to 1) makes them fall more slowly.
    pub fn update(&mut self, track: &Track, position: usize, seconds: f32, gain: f32, smooth: f32) {
        track.window_sides(position, &mut self.mono, Some(&mut self.sides));
        let mut power = 0.0;
        for index in 0..WINDOW {
            let value = self.mono[index];
            power += value * value;
            self.real[index] = value * self.shape[index];
            self.imaginary[index] = 0.0;
        }
        self.level = ((power / WINDOW as f32).sqrt() * 3.0).min(1.0);
        transform(&mut self.real, &mut self.imaginary);
        // A steady tone as loud as can be comes out as 1.
        let scale = 4.0 / WINDOW as f32;
        let rate = track.rate as f32;
        let hertz_a_bin = rate / WINDOW as f32;
        let size = |bin: usize, real: &[f32], imaginary: &[f32]| {
            (real[bin] * real[bin] + imaginary[bin] * imaginary[bin]).sqrt() * scale
        };
        let top = HIGHEST.min(rate * 0.45);
        let count = self.bands.len();
        let lift = (gain.clamp(0.0, 1.0) - 0.5) * 30.0;
        let fall = 3.6 - smooth.clamp(0.0, 1.0) * 3.0;
        for band in 0..count {
            let edge = |at: usize| LOWEST * (top / LOWEST).powf(at as f32 / count as f32);
            let (from, to) = (edge(band) / hertz_a_bin, edge(band + 1) / hertz_a_bin);
            let (first, last) = (
                from.ceil() as usize,
                (to.floor() as usize).min(WINDOW / 2 - 1),
            );
            let loudest = if first > last {
                // Narrower than the gap between two measured pitches: between its neighbours.
                let middle = (from + to) * 0.5;
                let below = (middle.floor() as usize).min(WINDOW / 2 - 2);
                let part = middle - below as f32;
                size(below, &self.real, &self.imaginary) * (1.0 - part)
                    + size(below + 1, &self.real, &self.imaginary) * part
            } else {
                (first..=last)
                    .map(|bin| size(bin, &self.real, &self.imaginary))
                    .fold(0.0, f32::max)
            };
            // Music is quieter the higher it goes; this evens the picture out.
            let pitch = (edge(band) * edge(band + 1)).sqrt();
            let decibels = 20.0 * loudest.max(1e-6).log10() + 3.0 * (pitch / 100.0).log2() + lift;
            let now = ((decibels + 52.0) / 46.0).clamp(0.0, 1.0);
            let shown = &mut self.bands[band];
            *shown = if now > *shown {
                *shown + (now - *shown) * 0.7
            } else {
                (*shown - fall * seconds).max(now)
            };
            // The mark above each band stays a moment, then drops.
            if *shown >= self.peaks[band] {
                self.peaks[band] = *shown;
                self.held[band] = 0.0;
            } else {
                self.held[band] += seconds;
                if self.held[band] > 0.35 {
                    self.peaks[band] =
                        (self.peaks[band] - (self.held[band] - 0.35) * 2.4 * seconds).max(*shown);
                }
            }
        }
        // A beat: the low pitches suddenly much louder than they have been.
        let (first, last) = (
            (LOWEST / hertz_a_bin).floor().max(1.0) as usize,
            ((150.0 / hertz_a_bin).ceil() as usize).min(WINDOW / 2 - 1),
        );
        let low: f32 = (first..=last)
            .map(|bin| size(bin, &self.real, &self.imaginary).powi(2))
            .sum::<f32>()
            / (last - first + 1) as f32;
        self.since_beat += seconds;
        if low > self.bass * 1.6 + 0.000_4 && self.since_beat > 0.18 {
            self.beat = 1.0;
            self.since_beat = 0.0;
        } else {
            self.beat *= (-seconds * 7.0).exp();
        }
        self.bass += (low - self.bass) * (seconds * 3.0).min(1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A track of `seconds` of a steady tone.
    fn tone(hertz: f32, seconds: f32, loud: f32) -> std::sync::Arc<Track> {
        let frames = (44_100.0 * seconds) as usize;
        let samples = (0..frames)
            .flat_map(|frame| {
                let value = ((frame as f32 / 44_100.0 * hertz * std::f32::consts::TAU).sin()
                    * loud
                    * 32_000.0) as i16;
                [value, value]
            })
            .collect();
        Track::from_samples("tone", 44_100, samples, false)
    }

    #[test]
    fn a_wave_of_one_pitch_shows_at_that_pitch() {
        let (mut real, mut imaginary) = (vec![0.0_f32; 64], vec![0.0_f32; 64]);
        for (index, value) in real.iter_mut().enumerate() {
            *value = (index as f32 / 64.0 * 5.0 * std::f32::consts::TAU).cos();
        }
        transform(&mut real, &mut imaginary);
        let size = |bin: usize| (real[bin].powi(2) + imaginary[bin].powi(2)).sqrt();
        assert!((size(5) - 32.0).abs() < 0.01);
        assert!((0..32).filter(|bin| *bin != 5).all(|bin| size(bin) < 0.01));
    }

    #[test]
    fn a_tone_lifts_its_own_band_and_silence_lets_it_fall() {
        let track = tone(1_000.0, 1.0, 0.5);
        let mut analyser = Analyser::new(32);
        for _ in 0..10 {
            analyser.update(&track, 22_050, 1.0 / 60.0, 0.5, 0.5);
        }
        let tallest = (0..32)
            .max_by(|a, b| analyser.bands[*a].total_cmp(&analyser.bands[*b]))
            .unwrap();
        let pitch = analyser.pitch_of(tallest, 44_100);
        assert!((800.0..1_250.0).contains(&pitch), "{pitch}");
        assert!(analyser.bands[tallest] > 0.8, "{}", analyser.bands[tallest]);
        // Far from it there is nothing.
        assert!(analyser.bands[2] < 0.05 && analyser.bands[30] < 0.05);
        assert!(analyser.level > 0.5);
        assert!(analyser.sides.iter().any(|side| side[0].abs() > 0.4));
        // Past the end the music is silent: the band falls, its mark after it.
        let before = analyser.bands[tallest];
        for _ in 0..12 {
            analyser.update(&track, 200_000, 1.0 / 60.0, 0.5, 0.5);
        }
        assert!(analyser.bands[tallest] < before - 0.3);
        assert!(analyser.peaks[tallest] > analyser.bands[tallest]);
        for _ in 0..240 {
            analyser.update(&track, 200_000, 1.0 / 60.0, 0.5, 0.5);
        }
        assert_eq!(
            (analyser.bands[tallest], analyser.peaks[tallest]),
            (0.0, 0.0)
        );
        assert_eq!(analyser.level, 0.0);
    }

    #[test]
    fn sensitivity_makes_the_bands_taller() {
        let track = tone(440.0, 1.0, 0.02);
        let height = |gain: f32| {
            let mut analyser = Analyser::new(24);
            for _ in 0..10 {
                analyser.update(&track, 22_050, 1.0 / 60.0, gain, 0.5);
            }
            analyser.bands.iter().copied().fold(0.0, f32::max)
        };
        assert!(height(0.0) < height(0.5) && height(0.5) < height(1.0));
    }

    #[test]
    fn the_tunes_drum_is_felt_as_a_beat() {
        let tune = crate::music::tune();
        let mut analyser = Analyser::new(32);
        let (mut beats, mut was) = (0, 0.0);
        // Four seconds, sixty looks a second: eight drum beats.
        for frame in 0..240 {
            analyser.update(&tune, frame * 735, 1.0 / 60.0, 0.5, 0.5);
            if analyser.beat > was {
                beats += 1;
            }
            was = analyser.beat;
        }
        assert!((6..=12).contains(&beats), "{beats}");
        // And the whole range of pitches is in use.
        assert!(analyser.peaks.iter().filter(|peak| **peak > 0.15).count() > 16);
    }
}
