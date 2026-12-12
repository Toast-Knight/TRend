//! Decoded sound: WAV files and generated tones.

use std::path::Path;

use crate::AudioError;

/// A sound held in memory: stereo, 16 bits a sample, at its own rate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sound {
    /// Left then right, for each moment in turn.
    pub(crate) samples: Vec<i16>,
    pub(crate) rate: u32,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes([
        *bytes.get(at)?,
        *bytes.get(at + 1)?,
        *bytes.get(at + 2)?,
        *bytes.get(at + 3)?,
    ]))
}

impl Sound {
    /// A sound from samples of your own: `channels` values for each moment (the first two are
    /// kept; one is played on both sides), `rate` moments a second.
    pub fn from_samples(samples: &[i16], channels: u16, rate: u32) -> Self {
        let channels = usize::from(channels.max(1));
        let mut stereo = Vec::with_capacity(samples.len() / channels * 2);
        for moment in samples.chunks_exact(channels) {
            stereo.push(moment[0]);
            stereo.push(if channels > 1 { moment[1] } else { moment[0] });
        }
        Self {
            samples: stereo,
            rate: rate.max(1),
        }
    }

    /// A plain tone of `hertz` lasting `seconds`, at `volume` from 0 to 1, with its start and
    /// end softened so it does not click: a beep, or a note.
    pub fn tone(hertz: f32, seconds: f32, volume: f32) -> Self {
        const RATE: u32 = 44_100;
        let frames = (seconds.clamp(0.0, 60.0) * RATE as f32) as usize;
        // Five milliseconds to rise and to fall, or less for a very short tone.
        let edge = (RATE as usize / 200).min(frames / 2).max(1);
        let mut samples = Vec::with_capacity(frames * 2);
        for frame in 0..frames {
            let envelope = (frame.min(frames - 1 - frame) as f32 / edge as f32).min(1.0);
            let angle = frame as f32 / RATE as f32 * hertz * std::f32::consts::TAU;
            let value = (angle.sin() * volume.clamp(0.0, 1.0) * envelope * 32_767.0) as i16;
            samples.push(value);
            samples.push(value);
        }
        Self {
            samples,
            rate: RATE,
        }
    }

    /// Decodes a WAV file: plain PCM at 8, 16, 24 or 32 bits, or 32-bit float; one channel
    /// (played on both sides) or more (the first two are kept); any rate.
    pub fn from_wav(bytes: &[u8]) -> Result<Self, AudioError> {
        if bytes.get(0..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
            return Err(AudioError::NotWav("it does not start as one"));
        }
        let mut at = 12;
        let mut format: Option<(u16, u16, u32, u16)> = None;
        let mut data: Option<&[u8]> = None;
        while at + 8 <= bytes.len() {
            let id = &bytes[at..at + 4];
            let size =
                u32_at(bytes, at + 4).ok_or(AudioError::NotWav("a part is cut short"))? as usize;
            let body = bytes
                .get(at + 8..(at + 8).saturating_add(size).min(bytes.len()))
                .ok_or(AudioError::NotWav("a part is cut short"))?;
            match id {
                b"fmt " => {
                    let short = AudioError::NotWav("its description is cut short");
                    let (Some(mut tag), Some(channels), Some(rate), Some(bits)) = (
                        u16_at(body, 0),
                        u16_at(body, 2),
                        u32_at(body, 4),
                        u16_at(body, 14),
                    ) else {
                        return Err(short);
                    };
                    if tag == 0xFFFE {
                        // The extensible form: the real format begins its longer name.
                        tag = u16_at(body, 24).ok_or(short)?;
                    }
                    format = Some((tag, channels, rate, bits));
                }
                b"data" => data = Some(body),
                _ => {}
            }
            at = at.saturating_add(8 + size + (size & 1));
        }
        let (tag, channels, rate, bits) =
            format.ok_or(AudioError::NotWav("it has no description"))?;
        let data = data.ok_or(AudioError::NotWav("it has no samples"))?;
        if channels == 0 || rate == 0 || rate > 384_000 {
            return Err(AudioError::NotWav(
                "its channel count or rate makes no sense",
            ));
        }
        let width = usize::from(bits / 8);
        let sample: fn(&[u8]) -> i16 = match (tag, bits) {
            (1, 8) => |b| (i16::from(b[0]) - 128) << 8,
            (1, 16) => |b| i16::from_le_bytes([b[0], b[1]]),
            (1, 24) => |b| i16::from_le_bytes([b[1], b[2]]),
            (1, 32) => |b| i16::from_le_bytes([b[2], b[3]]),
            (3, 32) => |b| {
                (f32::from_le_bytes([b[0], b[1], b[2], b[3]]).clamp(-1.0, 1.0) * 32_767.0) as i16
            },
            _ => return Err(AudioError::Unsupported { format: tag, bits }),
        };
        let frame = width * usize::from(channels);
        let mut samples = Vec::with_capacity(data.len() / frame * 2);
        for chunk in data.chunks_exact(frame) {
            let left = sample(&chunk[..width]);
            let right = if channels > 1 {
                sample(&chunk[width..2 * width])
            } else {
                left
            };
            samples.push(left);
            samples.push(right);
        }
        Ok(Self { samples, rate })
    }

    /// Reads and decodes a WAV file (up to 512 MB).
    pub fn load(path: impl AsRef<Path>) -> Result<Self, AudioError> {
        let path = path.as_ref();
        if std::fs::metadata(path)?.len() > 512 << 20 {
            return Err(AudioError::NotWav("it is larger than 512 MB"));
        }
        Self::from_wav(&std::fs::read(path)?)
    }

    /// How many moments it has (a left and a right sample each).
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }

    /// Moments a second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// How long the sound lasts, in seconds.
    pub fn seconds(&self) -> f32 {
        self.frames() as f32 / self.rate.max(1) as f32
    }

    /// The samples: left then right, for each moment in turn.
    pub fn samples(&self) -> &[i16] {
        &self.samples
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A WAV file around `data`.
    pub(crate) fn wav(channels: u16, bits: u16, tag: u16, rate: u32, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&tag.to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        let block = channels * (bits / 8);
        out.extend_from_slice(&(rate * u32::from(block)).to_le_bytes());
        out.extend_from_slice(&block.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    }

    #[test]
    fn wav_files_of_each_kind_become_stereo_samples() {
        // 16-bit stereo, as it is.
        let sound = Sound::from_wav(&wav(2, 16, 1, 8000, &[1, 0, 2, 0, 3, 0, 4, 0])).unwrap();
        assert_eq!(
            (sound.samples(), sound.rate(), sound.frames()),
            (&[1, 2, 3, 4][..], 8000, 2)
        );
        assert_eq!(sound.seconds(), 2.0 / 8000.0);
        // 8-bit mono: the middle is silence, and it plays on both sides.
        let sound = Sound::from_wav(&wav(1, 8, 1, 8000, &[128, 255])).unwrap();
        assert_eq!(sound.samples(), [0, 0, 127 << 8, 127 << 8]);
        // 24 and 32 bits keep their top 16; float is scaled.
        let sound = Sound::from_wav(&wav(1, 24, 1, 8000, &[9, 0x34, 0x12])).unwrap();
        assert_eq!(sound.samples(), [0x1234, 0x1234]);
        let sound = Sound::from_wav(&wav(1, 32, 1, 8000, &[9, 9, 0x34, 0x12])).unwrap();
        assert_eq!(sound.samples(), [0x1234, 0x1234]);
        let half = 0.5f32.to_le_bytes();
        let sound = Sound::from_wav(&wav(1, 32, 3, 8000, &half)).unwrap();
        assert_eq!(sound.samples(), [16_383, 16_383]);
        // A third channel is dropped.
        let sound = Sound::from_wav(&wav(3, 16, 1, 8000, &[1, 0, 2, 0, 3, 0])).unwrap();
        assert_eq!(sound.samples(), [1, 2]);
    }

    #[test]
    fn what_is_not_a_readable_wav_file_is_refused() {
        assert!(matches!(
            Sound::from_wav(b"nonsense"),
            Err(AudioError::NotWav(_))
        ));
        assert!(matches!(
            Sound::from_wav(&wav(1, 16, 85, 8000, &[0, 0])),
            Err(AudioError::Unsupported {
                format: 85,
                bits: 16
            })
        ));
        assert!(matches!(
            Sound::from_wav(&wav(0, 16, 1, 8000, &[0, 0])),
            Err(AudioError::NotWav(_))
        ));
        let mut cut = wav(1, 16, 1, 8000, &[0, 0]);
        cut.truncate(20);
        assert!(Sound::from_wav(&cut).is_err());
        assert!(matches!(
            Sound::load("/no/such/file.wav"),
            Err(AudioError::Io(_))
        ));
    }

    #[test]
    fn tones_and_samples_of_ones_own_are_sounds_too() {
        let tone = Sound::tone(440.0, 0.5, 0.5);
        assert_eq!((tone.rate(), tone.frames()), (44_100, 22_050));
        // It starts and ends at nothing, and in between reaches about half of full.
        assert_eq!(
            (tone.samples()[0], tone.samples()[tone.samples().len() - 1]),
            (0, 0)
        );
        let peak = tone
            .samples()
            .iter()
            .map(|sample| sample.abs())
            .max()
            .unwrap();
        assert!((16_000..=16_384).contains(&peak), "{peak}");
        assert_eq!(Sound::tone(440.0, 0.0, 1.0).frames(), 0);
        let mono = Sound::from_samples(&[5, -5], 1, 22_050);
        assert_eq!((mono.samples(), mono.rate()), (&[5, 5, -5, -5][..], 22_050));
    }
}
