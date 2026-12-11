//! A player for ProTracker modules (`.mod`, four channels, 31 samples): it turns the song into
//! stereo sound, for the music ExploreMinal plays as it starts.
//!
//! It follows ProTracker's timing (a row is `speed` ticks, a tick 2.5 / `tempo` seconds) and
//! its common effects: arpeggio, slides, portamento to a note, vibrato, sample offset, volume
//! slides and settings, position jumps and pattern breaks, fine slides, pattern loops,
//! retriggers, note cuts and delays, pattern delays, and speed and tempo. Channels 1 and 4 lean
//! left and 2 and 3 right, as on an Amiga, but not all the way, so headphones are bearable.

/// PAL Amiga clock over 2: a period of `p` plays at this / `p` hertz.
const PAL: f64 = 3_546_894.6;

#[derive(Clone, Debug, Default)]
struct Sample {
    data: Vec<i8>,
    /// −8 to 7, in eighths of a semitone, as ProTracker has it.
    finetune: i8,
    volume: u8,
    repeat_start: usize,
    repeat_length: usize,
}

#[derive(Clone, Copy, Debug, Default)]
struct Note {
    sample: u8,
    period: u16,
    effect: u8,
    parameter: u8,
}

/// A module, read.
#[derive(Clone, Debug)]
pub struct Module {
    pub title: String,
    samples: Vec<Sample>,
    order: Vec<u8>,
    /// Each pattern: 64 rows of four notes.
    patterns: Vec<Vec<[Note; 4]>>,
}

impl Module {
    /// Reads a four-channel ProTracker module (`M.K.`, `M!K!`, `FLT4`, `4CHN`).
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let signature = bytes.get(1080..1084).ok_or("too short to be a module")?;
        if !matches!(signature, b"M.K." | b"M!K!" | b"FLT4" | b"4CHN") {
            return Err("not a four-channel ProTracker module".into());
        }
        let word = |at: usize| -> usize {
            bytes.get(at..at + 2).map_or(0, |pair| {
                usize::from(u16::from_be_bytes([pair[0], pair[1]]))
            })
        };
        let title = String::from_utf8_lossy(&bytes[..20])
            .trim_end_matches('\0')
            .trim()
            .to_owned();
        let mut samples = Vec::with_capacity(31);
        for index in 0..31 {
            let at = 20 + index * 30;
            let finetune = (bytes[at + 24] & 0x0f) as i8;
            samples.push(Sample {
                data: Vec::new(),
                finetune: if finetune > 7 {
                    finetune - 16
                } else {
                    finetune
                },
                volume: bytes[at + 25].min(64),
                repeat_start: word(at + 26) * 2,
                repeat_length: word(at + 28) * 2,
            });
            // The length, kept for reading the data below.
            samples[index].data = vec![0; word(at + 22) * 2];
        }
        let length = usize::from(bytes[950]).clamp(1, 128);
        let order: Vec<u8> = bytes[952..952 + length].to_vec();
        let pattern_count = usize::from(*bytes[952..1080].iter().max().unwrap_or(&0)) + 1;
        let mut patterns = Vec::with_capacity(pattern_count);
        let mut at = 1084;
        for _ in 0..pattern_count {
            let mut rows = Vec::with_capacity(64);
            for _ in 0..64 {
                let mut row = [Note::default(); 4];
                for note in &mut row {
                    let cell = bytes.get(at..at + 4).ok_or("the patterns are cut short")?;
                    *note = Note {
                        sample: (cell[0] & 0xf0) | (cell[2] >> 4),
                        period: (u16::from(cell[0] & 0x0f) << 8) | u16::from(cell[1]),
                        effect: cell[2] & 0x0f,
                        parameter: cell[3],
                    };
                    at += 4;
                }
                rows.push(row);
            }
            patterns.push(rows);
        }
        for sample in &mut samples {
            let length = sample.data.len();
            let end = (at + length).min(bytes.len());
            let available = end.saturating_sub(at);
            sample.data = bytes[at.min(bytes.len())..end]
                .iter()
                .map(|&byte| byte as i8)
                .collect();
            sample
                .data
                .resize(length.min(available.max(sample.data.len())), 0);
            at += length;
            if sample.repeat_start + sample.repeat_length > sample.data.len() {
                sample.repeat_length = sample.data.len().saturating_sub(sample.repeat_start);
            }
        }
        Ok(Self {
            title,
            samples,
            order,
            patterns,
        })
    }

    /// The song as 16-bit stereo at `rate` hertz, from `from` seconds into it to `to`
    /// (or to its end, if that comes first).
    pub fn render(&self, rate: u32, from: f64, to: f64) -> Vec<i16> {
        let mut player = Player::new(self, rate);
        let mut out = Vec::with_capacity(((to - from).max(0.0) * f64::from(rate) * 2.0) as usize);
        let mut time = 0.0_f64;
        let mut frame = [0.0_f32; 2];
        while time < to && player.tick() {
            let seconds = 2.5 / f64::from(player.tempo);
            let frames = (seconds * f64::from(rate)).round() as usize;
            for _ in 0..frames {
                let keep = time >= from && time < to;
                if keep {
                    player.mix(&mut frame);
                    for value in frame {
                        out.push((value.clamp(-1.0, 1.0) * 32_000.0) as i16);
                    }
                } else {
                    player.skip();
                }
                time += 1.0 / f64::from(rate);
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Channel {
    sample: usize,
    /// Where in the sample, in its frames.
    position: f64,
    playing: bool,
    period: u16,
    /// The period actually played this tick (with arpeggio and vibrato).
    shown: u16,
    volume: u8,
    finetune: i8,
    effect: u8,
    parameter: u8,
    porta_target: u16,
    porta_speed: u8,
    vibrato: (u8, u8),
    vibrato_at: u8,
    loop_row: usize,
    loop_count: u8,
    offset_memory: u8,
    delayed: Option<Note>,
}

struct Player<'a> {
    module: &'a Module,
    rate: u32,
    channels: [Channel; 4],
    speed: u8,
    tempo: u8,
    /// Where in the song, and which tick of the row.
    position: usize,
    row: usize,
    tick: u8,
    pattern_delay: u8,
    /// Where the next row comes from, after a jump or a break.
    next: Option<(usize, usize)>,
    ended: bool,
}

const SINE: [u8; 32] = [
    0, 24, 49, 74, 97, 120, 141, 161, 180, 197, 212, 224, 235, 244, 250, 253, 255, 253, 250, 244,
    235, 224, 212, 197, 180, 161, 141, 120, 97, 74, 49, 24,
];

impl<'a> Player<'a> {
    fn new(module: &'a Module, rate: u32) -> Self {
        Self {
            module,
            rate,
            channels: [Channel::default(); 4],
            speed: 6,
            tempo: 125,
            position: 0,
            row: 0,
            tick: 0,
            pattern_delay: 0,
            next: None,
            ended: false,
        }
    }

    /// Plays one tick's worth of notes and effects. `false` once the song has ended.
    fn tick(&mut self) -> bool {
        if self.ended {
            return false;
        }
        if self.tick == 0 {
            self.row_start();
        } else {
            for index in 0..4 {
                self.effects_on_tick(index);
            }
        }
        self.tick += 1;
        if self.tick >= self.speed.max(1) {
            self.tick = 0;
            if self.pattern_delay > 0 {
                self.pattern_delay -= 1;
                // The same row again, without its notes.
                self.tick = 1;
                return !self.ended;
            }
            self.advance();
        }
        !self.ended
    }

    fn advance(&mut self) {
        if let Some((position, row)) = self.next.take() {
            if position >= self.module.order.len() {
                self.ended = true;
            }
            self.position = position;
            self.row = row;
            return;
        }
        self.row += 1;
        if self.row >= 64 {
            self.row = 0;
            self.position += 1;
            if self.position >= self.module.order.len() {
                self.ended = true;
            }
        }
    }

    fn row_start(&mut self) {
        let Some(&pattern) = self.module.order.get(self.position) else {
            self.ended = true;
            return;
        };
        let Some(row) = self
            .module
            .patterns
            .get(usize::from(pattern))
            .and_then(|rows| rows.get(self.row))
        else {
            self.ended = true;
            return;
        };
        let row = *row;
        for (index, note) in row.iter().enumerate() {
            let delayed = note.effect == 0x0e && note.parameter >> 4 == 0x0d;
            if delayed && note.parameter & 0x0f > 0 {
                self.channels[index].delayed = Some(*note);
                self.channels[index].effect = note.effect;
                self.channels[index].parameter = note.parameter;
                continue;
            }
            self.trigger(index, *note);
            self.effects_on_row(index);
        }
    }

    /// A row's note on a channel: a new sample, a new note, a portamento's target.
    fn trigger(&mut self, index: usize, note: Note) {
        let samples = &self.module.samples;
        let channel = &mut self.channels[index];
        channel.effect = note.effect;
        channel.parameter = note.parameter;
        if note.sample > 0
            && let Some(sample) = samples.get(usize::from(note.sample) - 1)
        {
            channel.sample = usize::from(note.sample) - 1;
            channel.volume = sample.volume;
            channel.finetune = sample.finetune;
        }
        if note.period > 0 {
            if matches!(note.effect, 0x03 | 0x05) {
                channel.porta_target = note.period;
            } else {
                channel.period = note.period;
                channel.position = 0.0;
                channel.playing = true;
                channel.vibrato_at = 0;
            }
        }
        channel.shown = channel.period;
    }

    fn effects_on_row(&mut self, index: usize) {
        let channel = &mut self.channels[index];
        let (effect, parameter) = (channel.effect, channel.parameter);
        let (high, low) = (parameter >> 4, parameter & 0x0f);
        match effect {
            0x03 if parameter > 0 => channel.porta_speed = parameter,
            0x04 => {
                if high > 0 {
                    channel.vibrato.0 = high;
                }
                if low > 0 {
                    channel.vibrato.1 = low;
                }
            }
            0x09 => {
                if parameter > 0 {
                    channel.offset_memory = parameter;
                }
                channel.position = f64::from(channel.offset_memory) * 256.0;
            }
            0x0b => self.next = Some((usize::from(parameter), 0)),
            0x0c => channel.volume = parameter.min(64),
            0x0d => {
                let row = usize::from(high) * 10 + usize::from(low);
                let position = self
                    .next
                    .map_or(self.position + 1, |(position, _)| position);
                self.next = Some((position, row.min(63)));
            }
            0x0e => match high {
                0x1 => channel.period = channel.period.saturating_sub(u16::from(low)).max(113),
                0x2 => channel.period = (channel.period + u16::from(low)).min(856),
                0x6 => {
                    if low == 0 {
                        channel.loop_row = self.row;
                    } else if channel.loop_count == 0 {
                        channel.loop_count = low;
                        self.next = Some((self.position, channel.loop_row));
                    } else {
                        channel.loop_count -= 1;
                        if channel.loop_count > 0 {
                            self.next = Some((self.position, channel.loop_row));
                        }
                    }
                }
                0xa => channel.volume = (channel.volume + low).min(64),
                0xb => channel.volume = channel.volume.saturating_sub(low),
                0xc if low == 0 => channel.volume = 0,
                0xe => self.pattern_delay = low,
                _ => {}
            },
            0x0f => {
                if parameter == 0 {
                } else if parameter < 32 {
                    self.speed = parameter;
                } else {
                    self.tempo = parameter;
                }
            }
            _ => {}
        }
        self.channels[index].shown = self.channels[index].period;
    }

    fn effects_on_tick(&mut self, index: usize) {
        let tick = self.tick;
        if let Some(note) = self.channels[index].delayed
            && tick == note.parameter & 0x0f
        {
            self.channels[index].delayed = None;
            self.trigger(
                index,
                Note {
                    effect: 0,
                    parameter: 0,
                    ..note
                },
            );
        }
        let channel = &mut self.channels[index];
        let (effect, parameter) = (channel.effect, channel.parameter);
        let (high, low) = (parameter >> 4, parameter & 0x0f);
        channel.shown = channel.period;
        let slide_volume = |channel: &mut Channel| {
            if high > 0 {
                channel.volume = (channel.volume + high).min(64);
            } else {
                channel.volume = channel.volume.saturating_sub(low);
            }
        };
        let porta = |channel: &mut Channel| {
            let speed = u16::from(channel.porta_speed);
            if channel.porta_target == 0 {
                return;
            }
            if channel.period < channel.porta_target {
                channel.period = (channel.period + speed).min(channel.porta_target);
            } else {
                channel.period = channel
                    .period
                    .saturating_sub(speed)
                    .max(channel.porta_target);
            }
            channel.shown = channel.period;
        };
        let vibrato = |channel: &mut Channel| {
            let (speed, depth) = channel.vibrato;
            let at = channel.vibrato_at & 63;
            let size = i32::from(SINE[usize::from(at & 31)]) * i32::from(depth) / 128;
            let size = if at < 32 { size } else { -size };
            channel.shown = (i32::from(channel.period) + size).clamp(113, 856) as u16;
            channel.vibrato_at = channel.vibrato_at.wrapping_add(speed);
        };
        match effect {
            0x00 if parameter > 0 => {
                let step = match tick % 3 {
                    0 => 0,
                    1 => high,
                    _ => low,
                };
                let factor = 2f64.powf(-f64::from(step) / 12.0);
                channel.shown = (f64::from(channel.period) * factor).round() as u16;
            }
            0x01 => {
                channel.period = channel.period.saturating_sub(u16::from(parameter)).max(113);
                channel.shown = channel.period;
            }
            0x02 => {
                channel.period = (channel.period + u16::from(parameter)).min(856);
                channel.shown = channel.period;
            }
            0x03 => porta(channel),
            0x04 => vibrato(channel),
            0x05 => {
                porta(channel);
                slide_volume(channel);
            }
            0x06 => {
                vibrato(channel);
                slide_volume(channel);
            }
            0x0a => slide_volume(channel),
            0x0e => match high {
                0x9 if low > 0 && tick.is_multiple_of(low) => channel.position = 0.0,
                0xc if tick == low => channel.volume = 0,
                _ => {}
            },
            _ => {}
        }
    }

    /// One frame of all four channels, stereo.
    fn mix(&mut self, out: &mut [f32; 2]) {
        *out = [0.0, 0.0];
        for index in 0..4 {
            let value = self.step(index, true);
            // 1 and 4 lean left, 2 and 3 right.
            let left = if index == 0 || index == 3 { 0.75 } else { 0.25 };
            out[0] += value * left;
            out[1] += value * (1.0 - left);
        }
        out[0] *= 0.6;
        out[1] *= 0.6;
    }

    /// Moves on a frame without making sound.
    fn skip(&mut self) {
        for index in 0..4 {
            self.step(index, false);
        }
    }

    /// The channel's sound this frame, and moves it on.
    fn step(&mut self, index: usize, sound: bool) -> f32 {
        let rate = f64::from(self.rate);
        let channel = &mut self.channels[index];
        let Some(sample) = self.module.samples.get(channel.sample) else {
            return 0.0;
        };
        if !channel.playing || channel.shown == 0 || sample.data.is_empty() {
            return 0.0;
        }
        let looped = sample.repeat_length > 2;
        let end = if looped {
            sample.repeat_start + sample.repeat_length
        } else {
            sample.data.len()
        };
        if channel.position >= end as f64 {
            if looped {
                let span = sample.repeat_length as f64;
                channel.position =
                    sample.repeat_start as f64 + (channel.position - end as f64) % span;
            } else {
                channel.playing = false;
                return 0.0;
            }
        }
        let value = if sound {
            let at = channel.position as usize;
            let part = (channel.position - at as f64) as f32;
            let here = f32::from(sample.data[at.min(sample.data.len() - 1)]);
            let next_at = if at + 1 >= end && looped {
                sample.repeat_start
            } else {
                at + 1
            };
            let next = f32::from(*sample.data.get(next_at).unwrap_or(&0));
            (here + (next - here) * part) / 128.0 * f32::from(channel.volume) / 64.0
        } else {
            0.0
        };
        let hertz = PAL / f64::from(channel.shown) * 2f64.powf(f64::from(channel.finetune) / 96.0);
        channel.position += hertz / rate;
        value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A module with one looping square-wave sample and a pattern that plays it, slides its
    /// volume down and sets a faster tempo.
    fn tiny_module() -> Vec<u8> {
        let mut bytes = vec![0u8; 1084];
        bytes[..4].copy_from_slice(b"tiny");
        // Sample 1: 64 bytes, volume 64, looping all of it.
        let at = 20;
        bytes[at + 22..at + 24].copy_from_slice(&32u16.to_be_bytes());
        bytes[at + 25] = 64;
        bytes[at + 28..at + 30].copy_from_slice(&32u16.to_be_bytes());
        bytes[950] = 1;
        bytes[1080..1084].copy_from_slice(b"M.K.");
        let mut pattern = vec![0u8; 1024];
        // Row 0, channel 1: sample 1 at period 428 (C-2), tempo 150.
        pattern[0..4].copy_from_slice(&[0x01, 0xac, 0x1f, 150]);
        // Row 1: slide the volume down by 15 a tick.
        pattern[16..20].copy_from_slice(&[0x00, 0x00, 0x0a, 0x0f]);
        bytes.extend(pattern);
        bytes.extend((0..64).map(|index| if index < 32 { 100u8 } else { 156u8 }));
        bytes
    }

    #[test]
    fn a_module_plays_from_a_point_and_its_volume_slides() {
        let module = Module::parse(&tiny_module()).unwrap();
        assert_eq!(module.title, "tiny");
        let rate = 8_000;
        let sound = module.render(rate, 0.0, 10.0);
        // 64 rows at speed 6 and tempo 150: 64 × 6 × 2.5 / 150 = 6.4 seconds, then it ends.
        let seconds = sound.len() as f64 / 2.0 / f64::from(rate);
        assert!((seconds - 6.4).abs() < 0.05, "{seconds}");
        // Loud at the start, quiet once the slide has run (5 ticks of −15 empty 64).
        let loudness = |from: usize, to: usize| {
            sound[from * 2..to * 2]
                .iter()
                .map(|&value| i32::from(value).abs())
                .max()
                .unwrap()
        };
        assert!(loudness(0, 400) > 10_000);
        assert_eq!(loudness(16_000, 20_000), 0);
        // Rendering from later on gives the same sound as the same part of the whole.
        let later = module.render(rate, 0.05, 0.1);
        assert!((798..=802).contains(&later.len()), "{}", later.len());
        assert!(
            (796..=804)
                .step_by(2)
                .any(|start| later[..100] == sound[start..start + 100])
        );
        assert!(Module::parse(b"not a module").is_err());
    }
}
