//! The system's sound output, fed from a mixer.

use std::sync::{Arc, Mutex, MutexGuard};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::{AudioError, Mixer};

/// The system's sound output. It plays what its [`Mixer`] is given for as long as it lives;
/// dropping it stops the sound.
pub struct Output {
    mixer: Arc<Mutex<Mixer>>,
    rate: u32,
    // Held so the output keeps running.
    _stream: cpal::Stream,
}

impl Output {
    /// The names of the outputs there are, the usual one first.
    pub fn devices() -> Vec<String> {
        let host = cpal::default_host();
        let usual = host
            .default_output_device()
            .and_then(|device| device.name().ok());
        let mut names: Vec<String> = host
            .output_devices()
            .map(|devices| devices.filter_map(|device| device.name().ok()).collect())
            .unwrap_or_default();
        names.sort_by_key(|name| Some(name) != usual.as_ref());
        names
    }

    /// Opens the usual output.
    pub fn open() -> Result<Self, AudioError> {
        Self::open_named(None)
    }

    /// Opens the output whose name contains `wanted` (whatever its capitals), or the usual one.
    pub fn open_named(wanted: Option<&str>) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = match wanted {
            Some(wanted) => {
                let wanted = wanted.to_lowercase();
                host.output_devices()
                    .map_err(|_| AudioError::NoDevice)?
                    .find(|device| {
                        device
                            .name()
                            .is_ok_and(|name| name.to_lowercase().contains(&wanted))
                    })
            }
            None => host.default_output_device(),
        }
        .ok_or(AudioError::NoDevice)?;
        let supported = device
            .default_output_config()
            .map_err(|_| AudioError::NoDevice)?;
        let format = supported.sample_format();
        let config: cpal::StreamConfig = supported.into();
        let channels = usize::from(config.channels);
        let rate = config.sample_rate.0;
        let mixer = Arc::new(Mutex::new(Mixer::new()));
        let source = mixer.clone();
        // A mixer left locked by a panic elsewhere is still good for sound.
        let fill = move |out: &mut [f32]| {
            source
                .lock()
                .unwrap_or_else(|held| held.into_inner())
                .render(out, channels, rate);
        };
        let failed = |_| {};
        let mut scratch: Vec<f32> = Vec::new();
        let stream = match format {
            cpal::SampleFormat::F32 => device.build_output_stream(
                &config,
                move |data: &mut [f32], _: &cpal::OutputCallbackInfo| fill(data),
                failed,
                None,
            ),
            cpal::SampleFormat::I16 => device.build_output_stream(
                &config,
                move |data: &mut [i16], _: &cpal::OutputCallbackInfo| {
                    scratch.resize(data.len(), 0.0);
                    fill(&mut scratch);
                    for (out, value) in data.iter_mut().zip(&scratch) {
                        *out = (value * 32_767.0) as i16;
                    }
                },
                failed,
                None,
            ),
            cpal::SampleFormat::U16 => device.build_output_stream(
                &config,
                move |data: &mut [u16], _: &cpal::OutputCallbackInfo| {
                    scratch.resize(data.len(), 0.0);
                    fill(&mut scratch);
                    for (out, value) in data.iter_mut().zip(&scratch) {
                        *out = ((value + 1.0) * 32_767.5) as u16;
                    }
                },
                failed,
                None,
            ),
            _ => return Err(AudioError::NoDevice),
        }
        .map_err(|_| AudioError::NoDevice)?;
        stream.play().map_err(|_| AudioError::NoDevice)?;
        Ok(Self {
            mixer,
            rate,
            _stream: stream,
        })
    }

    /// The mixer this output plays: give it sounds, change them, feed its streams. Let go of
    /// it promptly (do not keep it in a variable), because the output waits for it.
    pub fn mixer(&self) -> MutexGuard<'_, Mixer> {
        self.mixer.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Moments a second the output plays at.
    pub const fn rate(&self) -> u32 {
        self.rate
    }
}
