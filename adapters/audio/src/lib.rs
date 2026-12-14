//! A basic sound adapter for programs built on TRend.
//!
//! TRend renders; it has no sound in it, and nothing in the core or the other adapters depends
//! on this crate. It is here for a program that wants a click, a tune or a video's sound
//! beside its pictures, without choosing and wiring an audio stack first:
//!
//! - [`Sound`]: a WAV file, or a tone made on the spot, decoded to plain samples.
//! - [`Mixer`]: plays any number of sounds at once, each with its own volume, looping and
//!   fades, plus streams of samples the program feeds itself (a video's sound), with a count
//!   of what has been played to keep pictures in step.
//! - [`Output`] (feature `device`, not on Android): the system's sound output, fed from a mixer.
//!
//! ```no_run
//! # #[cfg(all(feature = "device", not(target_os = "android")))]
//! # fn main() -> Result<(), trend_audio::AudioError> {
//! use std::sync::Arc;
//! use trend_audio::{Output, Play, Sound};
//!
//! let output = Output::open()?;
//! let click = Arc::new(Sound::tone(880.0, 0.08, 0.4));
//! let music = Arc::new(Sound::load("music.wav")?);
//! let playing = output.mixer().play(&music, Play::new().looping().volume(0.5));
//! output.mixer().play(&click, Play::new());
//! // Later:
//! output.mixer().fade_out(playing, 1.5);
//! # Ok(())
//! # }
//! # #[cfg(not(all(feature = "device", not(target_os = "android"))))]
//! # fn main() {}
//! ```
//!
//! Without the `device` feature there are no dependencies at all: [`Mixer::render`] fills a
//! buffer of yours, for another output library, a file, or a test.

mod mixer;
#[cfg(all(feature = "device", not(target_os = "android")))]
mod output;
mod sound;

pub use mixer::{Mixer, Play, Stream, Voice};
#[cfg(all(feature = "device", not(target_os = "android")))]
pub use output::Output;
pub use sound::Sound;

/// What can go wrong.
#[derive(Debug)]
pub enum AudioError {
    /// The file could not be read.
    Io(std::io::Error),
    /// The bytes are not a WAV file, or one cut short.
    NotWav(&'static str),
    /// A WAV file in a format this crate does not read: its format tag and bits a sample.
    Unsupported {
        /// The WAV format tag.
        format: u16,
        /// Bits in one sample.
        bits: u16,
    },
    /// There is no sound output, or it could not be opened.
    NoDevice,
}

impl std::fmt::Display for AudioError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "the sound file could not be read: {error}"),
            Self::NotWav(why) => write!(formatter, "not a WAV file that can be read: {why}"),
            Self::Unsupported { format, bits } => write!(
                formatter,
                "a WAV format this cannot read (format {format}, {bits} bits a sample)"
            ),
            Self::NoDevice => formatter.write_str("no sound output could be opened"),
        }
    }
}

impl std::error::Error for AudioError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for AudioError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}
