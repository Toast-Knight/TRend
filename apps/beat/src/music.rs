//! The music: a file read on a thread of its own, or a tune made here.
//!
//! A [`Track`] is the whole of a piece as plain samples, stereo, arriving as they are read.
//! The player feeds the sound output from it and the pictures are drawn from the same
//! samples, so what is seen is what is heard.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error as ReadError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, MetadataRevision, StandardTagKey};
use symphonia::core::probe::Hint;

/// The longest piece kept, in minutes: its samples are all held in memory (about 10 MB a
/// minute), and anything past this is left unread.
const LONGEST_MINUTES: u64 = 45;

/// The kinds of file offered in the list of music.
pub const KINDS: [&str; 8] = ["mp3", "ogg", "oga", "flac", "wav", "wave", "m4a", "aac"];

/// Whether `path` looks like music this can read, by its ending.
pub fn is_music(path: &Path) -> bool {
    path.extension()
        .and_then(|ending| ending.to_str())
        .is_some_and(|ending| KINDS.contains(&ending.to_ascii_lowercase().as_str()))
}

/// One piece of music: its samples (left then right for each moment) as far as they have been
/// read.
pub struct Track {
    /// Its title if the file gives one, else the file's name.
    pub name: String,
    /// Who made it, if the file says.
    pub artist: Option<String>,
    /// Moments a second.
    pub rate: u32,
    samples: RwLock<Vec<i16>>,
    /// All of it has been read (or reading stopped).
    done: AtomicBool,
    /// How many moments the file said it has, to show its length before all is read.
    expected: AtomicU64,
    /// Why reading stopped early, if it did.
    failed: Mutex<Option<String>>,
    /// Set when nobody wants the rest: the reading thread stops.
    unwanted: AtomicBool,
    /// Whether it goes round: the tune made here does.
    pub looping: bool,
}

impl Track {
    fn empty(name: String, rate: u32, looping: bool) -> Self {
        Self {
            name,
            artist: None,
            rate: rate.max(1),
            samples: RwLock::new(Vec::new()),
            done: AtomicBool::new(false),
            expected: AtomicU64::new(0),
            failed: Mutex::new(None),
            unwanted: AtomicBool::new(false),
            looping,
        }
    }

    /// A track holding `samples` (left then right for each moment), all there at once.
    pub fn from_samples(name: &str, rate: u32, samples: Vec<i16>, looping: bool) -> Arc<Self> {
        let track = Self::empty(name.to_owned(), rate, looping);
        let frames = samples.len() as u64 / 2;
        *track
            .samples
            .write()
            .unwrap_or_else(|held| held.into_inner()) = samples;
        track.expected.store(frames, Ordering::Relaxed);
        track.done.store(true, Ordering::Release);
        Arc::new(track)
    }

    /// How many moments have been read so far.
    pub fn frames(&self) -> usize {
        self.samples
            .read()
            .unwrap_or_else(|held| held.into_inner())
            .len()
            / 2
    }

    /// How many moments it has in all, as far as is known: what the file said until all of
    /// it is read, then what was read.
    pub fn length(&self) -> usize {
        let read = self.frames();
        if self.is_done() {
            read
        } else {
            read.max(self.expected.load(Ordering::Relaxed) as usize)
        }
    }

    pub fn seconds(&self) -> f32 {
        self.length() as f32 / self.rate as f32
    }

    pub fn is_done(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }

    /// Why reading stopped early, if it did.
    pub fn failure(&self) -> Option<String> {
        self.failed
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .clone()
    }

    /// Tells the reading thread that the rest is not wanted.
    pub fn forget(&self) {
        self.unwanted.store(true, Ordering::Release);
    }

    /// Copies samples from moment `from` into `out` (left then right), as many whole moments
    /// as there are. Returns how many moments were copied.
    pub fn read(&self, from: usize, out: &mut [i16]) -> usize {
        let samples = self.samples.read().unwrap_or_else(|held| held.into_inner());
        let start = (from * 2).min(samples.len());
        let count = (out.len() & !1).min(samples.len() - start);
        out[..count].copy_from_slice(&samples[start..start + count]);
        count / 2
    }

    /// The `out.len()` moments ending at moment `end`, both sides mixed to one, each from
    /// -1 to 1. Before the start, and past what has been read, it is silent.
    pub fn window(&self, end: usize, out: &mut [f32]) {
        self.window_sides(end, out, None);
    }

    /// The same, and the left and right sides apart in `sides` when it is given.
    pub fn window_sides(&self, end: usize, out: &mut [f32], mut sides: Option<&mut [[f32; 2]]>) {
        let samples = self.samples.read().unwrap_or_else(|held| held.into_inner());
        let frames = samples.len() / 2;
        let count = out.len();
        for (index, value) in out.iter_mut().enumerate() {
            let at = (end + index).checked_sub(count).filter(|at| *at < frames);
            let (left, right) = at.map_or((0.0, 0.0), |at| {
                (
                    f32::from(samples[at * 2]) / 32_768.0,
                    f32::from(samples[at * 2 + 1]) / 32_768.0,
                )
            });
            *value = (left + right) * 0.5;
            if let Some(sides) = sides.as_deref_mut()
                && let Some(side) = sides.get_mut(index)
            {
                *side = [left, right];
            }
        }
    }

    /// Starts reading the file at `path` on a thread of its own. The track is given back at
    /// once, empty; its samples arrive as they are read. If the file cannot be read at all,
    /// that is said in [`Self::failure`] a moment later.
    pub fn open(path: &Path) -> Arc<Self> {
        Self::open_as(path, false)
    }

    /// The same, for a piece that goes round when `looping`: it starts again at its end.
    pub fn open_as(path: &Path, looping: bool) -> Arc<Self> {
        let name = path.file_stem().map_or_else(
            || "Music".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
        // The rate is not known until the file is opened, so that part is done here, and
        // the reading on the thread.
        match Reading::start(path) {
            Ok(mut reading) => {
                // What the file calls itself comes before what the file is called.
                let name = reading.title.take().unwrap_or(name);
                let mut track = Self::empty(name, reading.rate, looping);
                track.artist = reading.artist.take();
                let track = Arc::new(track);
                track.expected.store(reading.expected, Ordering::Relaxed);
                let shared = track.clone();
                let spawned =
                    std::thread::Builder::new()
                        .name("music".to_owned())
                        .spawn(move || {
                            if let Err(why) = reading.run(&shared) {
                                shared.fail(why);
                            }
                            shared.done.store(true, Ordering::Release);
                        });
                if spawned.is_err() {
                    track.fail("could not start a thread to read it".to_owned());
                    track.done.store(true, Ordering::Release);
                }
                track
            }
            Err(why) => {
                let track = Self::empty(name, 44_100, looping);
                track.fail(why);
                track.done.store(true, Ordering::Release);
                Arc::new(track)
            }
        }
    }

    fn fail(&self, why: String) {
        *self.failed.lock().unwrap_or_else(|held| held.into_inner()) = Some(why);
    }
}

/// A file opened and ready to be read to its end.
struct Reading {
    format: Box<dyn symphonia::core::formats::FormatReader>,
    decoder: Box<dyn symphonia::core::codecs::Decoder>,
    track: u32,
    rate: u32,
    expected: u64,
    title: Option<String>,
    artist: Option<String>,
}

/// The title and the artist a WAV file gives in its list of notes, wherever in the file that
/// is. (The reader stops looking at the sound, and many programs write the notes after it.)
fn wav_notes(path: &Path) -> (Option<String>, Option<String>) {
    let (mut title, mut artist) = (None, None);
    let Ok(mut file) = File::open(path) else {
        return (title, artist);
    };
    let mut start = [0_u8; 12];
    if file.read_exact(&mut start).is_err() || &start[..4] != b"RIFF" || &start[8..] != b"WAVE" {
        return (title, artist);
    }
    // Chunk by chunk: a name, a length, and that many bytes (and one more if that is odd).
    for _ in 0..64 {
        let mut head = [0_u8; 8];
        if file.read_exact(&mut head).is_err() {
            break;
        }
        let size = u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
        if &head[..4] != b"LIST" || size > 65_536 {
            if file
                .seek(SeekFrom::Current((size + size % 2) as i64))
                .is_err()
            {
                break;
            }
            continue;
        }
        let mut body = vec![0_u8; size as usize];
        if file.read_exact(&mut body).is_err() {
            break;
        }
        if size % 2 == 1 {
            let _ = file.seek(SeekFrom::Current(1));
        }
        if body.get(..4) != Some(b"INFO") {
            continue;
        }
        let mut at = 4;
        while at + 8 <= body.len() {
            let length =
                u32::from_le_bytes([body[at + 4], body[at + 5], body[at + 6], body[at + 7]])
                    as usize;
            let Some(text) = body.get(at + 8..at + 8 + length) else {
                break;
            };
            let text = String::from_utf8_lossy(text);
            let text = text.trim_matches(|letter: char| letter == '\0' || letter.is_whitespace());
            if !text.is_empty() {
                match &body[at..at + 4] {
                    b"INAM" if title.is_none() => title = Some(text.to_owned()),
                    b"IART" if artist.is_none() => artist = Some(text.to_owned()),
                    _ => {}
                }
            }
            at += 8 + length + length % 2;
        }
    }
    (title, artist)
}

/// The title and the artist among a file's notes about itself, where it has them.
fn named(notes: &MetadataRevision, title: &mut Option<String>, artist: &mut Option<String>) {
    for tag in notes.tags() {
        let value = tag.value.to_string();
        // Some files end their notes with an empty character.
        let value = value.trim_matches(|letter: char| letter == '\0' || letter.is_whitespace());
        if value.is_empty() {
            continue;
        }
        match tag.std_key {
            Some(StandardTagKey::TrackTitle) if title.is_none() => *title = Some(value.to_owned()),
            Some(StandardTagKey::Artist) if artist.is_none() => *artist = Some(value.to_owned()),
            Some(StandardTagKey::AlbumArtist) if artist.is_none() => {
                *artist = Some(value.to_owned());
            }
            _ => {}
        }
    }
}

impl Reading {
    fn start(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|error| format!("could not open it: {error}"))?;
        let stream = MediaSourceStream::new(Box::new(file), Default::default());
        let mut hint = Hint::new();
        if let Some(ending) = path.extension().and_then(|ending| ending.to_str()) {
            hint.with_extension(ending);
        }
        let mut probed = symphonia::default::get_probe()
            .format(
                &hint,
                stream,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .map_err(|_| "it is not a kind of music file this reads".to_owned())?;
        let mut format = probed.format;
        // Notes can sit inside the file's own format or in front of it; the first title and
        // artist found are used.
        let (mut title, mut artist) = (None, None);
        if let Some(notes) = format.metadata().current() {
            named(notes, &mut title, &mut artist);
        }
        if let Some(notes) = probed
            .metadata
            .get()
            .as_ref()
            .and_then(|notes| notes.current())
        {
            named(notes, &mut title, &mut artist);
        }
        if title.is_none() || artist.is_none() {
            let (found_title, found_artist) = wav_notes(path);
            title = title.or(found_title);
            artist = artist.or(found_artist);
        }
        let track = format
            .tracks()
            .iter()
            .find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| "there is no sound in it".to_owned())?;
        let rate = track
            .codec_params
            .sample_rate
            .ok_or_else(|| "it does not say how fast it plays".to_owned())?;
        let expected = track.codec_params.n_frames.unwrap_or(0);
        let id = track.id;
        let decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|_| "its sound is packed in a way this does not read".to_owned())?;
        Ok(Self {
            format,
            decoder,
            track: id,
            rate,
            expected,
            title,
            artist,
        })
    }

    fn run(mut self, into: &Track) -> Result<(), String> {
        let most = u64::from(self.rate) * 60 * LONGEST_MINUTES;
        let mut buffer: Option<SampleBuffer<i16>> = None;
        let mut stereo: Vec<i16> = Vec::new();
        let mut read = 0_u64;
        // A few bad packets are skipped; a file of nothing but them is given up on.
        let mut bad = 0;
        while !into.unwanted.load(Ordering::Acquire) {
            let packet = match self.format.next_packet() {
                Ok(packet) => packet,
                // The end of the file arrives as an error of this kind.
                Err(ReadError::IoError(_)) | Err(ReadError::ResetRequired) => break,
                Err(error) => return Err(format!("reading stopped: {error}")),
            };
            if packet.track_id() != self.track {
                continue;
            }
            let decoded = match self.decoder.decode(&packet) {
                Ok(decoded) => decoded,
                Err(ReadError::DecodeError(_)) => {
                    bad += 1;
                    if bad > 200 && read == 0 {
                        return Err("none of it could be read".to_owned());
                    }
                    continue;
                }
                Err(ReadError::IoError(_)) => break,
                Err(error) => return Err(format!("reading stopped: {error}")),
            };
            let spec = *decoded.spec();
            let channels = spec.channels.count().max(1);
            let room = decoded.capacity() as u64;
            let samples = buffer.get_or_insert_with(|| SampleBuffer::<i16>::new(room, spec));
            if samples.capacity() < decoded.frames() * channels {
                *samples = SampleBuffer::<i16>::new(room, spec);
            }
            samples.copy_interleaved_ref(decoded);
            // Two sides, whatever the file has: one is doubled, more than two lose the rest.
            stereo.clear();
            for frame in samples.samples().chunks_exact(channels) {
                stereo.push(frame[0]);
                stereo.push(frame[if channels > 1 { 1 } else { 0 }]);
            }
            read += stereo.len() as u64 / 2;
            into.samples
                .write()
                .unwrap_or_else(|held| held.into_inner())
                .extend_from_slice(&stereo);
            if read >= most {
                into.fail(format!(
                    "only the first {LONGEST_MINUTES} minutes are played"
                ));
                break;
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------- the tune made here

/// A small pseudo-random source: the same numbers every time.
struct Noise(u32);

impl Noise {
    /// The next number, from -1 to 1.
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 8_388_608.0 - 1.0
    }
}

/// The pitch of a note, `semitones` above the A at 110 Hz.
fn pitch(semitones: i32) -> f32 {
    110.0 * 2.0_f32.powf(semitones as f32 / 12.0)
}

/// A tune made here, so that there is something to see and hear with no file at all: eight
/// bars of drums, a bass, a plucked pattern and soft chords, sixteen seconds that go round.
pub fn tune() -> Arc<Track> {
    const RATE: u32 = 44_100;
    // 120 beats a minute: half a second a beat, four beats a bar.
    let beat = RATE as usize / 2;
    let bar = beat * 4;
    let frames = bar * 8;
    let mut left = vec![0.0_f32; frames];
    let mut right = vec![0.0_f32; frames];
    let seconds = |frame: usize| frame as f32 / RATE as f32;
    // Each bar's chord, as semitones above A: A minor, F, C, G; then the same again with
    // the last two a little different.
    let chords: [[i32; 3]; 8] = [
        [0, 3, 7],
        [-4, 0, 3],
        [3, 7, 10],
        [-2, 2, 5],
        [0, 3, 7],
        [-4, 0, 3],
        [-7, -4, 0],
        [-5, -1, 2],
    ];
    let mut noise = Noise(0x1234_5678);
    let mut add = |at: usize, length: usize, mut voice: Box<dyn FnMut(f32) -> (f32, f32)>| {
        for offset in 0..length {
            // It goes round: what runs off the end comes in at the start.
            let frame = (at + offset) % frames;
            let (l, r) = voice(seconds(offset));
            left[frame] += l;
            right[frame] += r;
        }
    };
    for (index, chord) in chords.iter().enumerate() {
        let start = index * bar;
        // Drums: a kick on every beat, a snare on the second and fourth, a hat between.
        for step in 0..8 {
            let at = start + step * beat / 2;
            if step % 2 == 0 {
                add(
                    at,
                    beat / 2,
                    Box::new(|t| {
                        // A low thump that falls in pitch and dies away.
                        let hertz = 45.0 + 110.0 * (-t * 28.0).exp();
                        let value =
                            (t * hertz * std::f32::consts::TAU).sin() * (-t * 9.0).exp() * 0.75;
                        (value, value)
                    }),
                );
            } else {
                let mut hiss = Noise(noise.0 ^ (at as u32));
                let mut last = 0.0;
                add(
                    at,
                    beat / 6,
                    Box::new(move |t| {
                        // Only the quick changes of the noise: a bright tick.
                        let now = hiss.next();
                        let value = (now - last) * (-t * 60.0).exp() * 0.16;
                        last = now;
                        (value * 0.7, value)
                    }),
                );
            }
            if step == 2 || step == 6 {
                let mut hiss = Noise(noise.0 ^ (at as u32).rotate_left(7));
                add(
                    at,
                    beat / 2,
                    Box::new(move |t| {
                        let body = (t * 185.0 * std::f32::consts::TAU).sin() * (-t * 22.0).exp();
                        let value = (hiss.next() * (-t * 16.0).exp() * 0.5 + body * 0.4) * 0.5;
                        (value, value * 0.9)
                    }),
                );
            }
            noise.next();
        }
        // Bass: the chord's lowest note, eight to the bar.
        for step in 0..8 {
            let hertz = pitch(chord[0] - 12) * if step == 7 { 2.0 } else { 1.0 };
            add(
                start + step * beat / 2,
                beat / 2,
                Box::new(move |t| {
                    let turn = t * hertz * std::f32::consts::TAU;
                    let value =
                        (turn.sin() + (turn * 2.0).sin() * 0.35 + (turn * 3.0).sin() * 0.15)
                            * (-t * 5.0).exp()
                            * 0.3;
                    (value, value)
                }),
            );
        }
        // A plucked pattern up and down the chord, sixteen to the bar, from side to side.
        let pattern = [0, 1, 2, 1, 0, 2, 1, 2, 0, 1, 2, 1, 2, 1, 0, 1];
        for (step, note) in pattern.iter().enumerate() {
            let octave = if step % 4 == 3 { 24 } else { 12 };
            let hertz = pitch(chord[*note] + octave);
            let side = if step % 2 == 0 { 0.25 } else { 0.75 };
            add(
                start + step * beat / 4,
                beat,
                Box::new(move |t| {
                    let turn = t * hertz * std::f32::consts::TAU;
                    let value = (turn.sin() + (turn * 2.0).sin() * 0.5 + (turn * 4.0).sin() * 0.12)
                        * (-t * 7.0).exp()
                        * 0.12;
                    (value * (1.0 - side) * 2.0, value * side * 2.0)
                }),
            );
        }
        // Soft chords under it all, swelling in and out over the bar.
        for (voice, note) in chord.iter().enumerate() {
            let hertz = pitch(*note + 12);
            let length = seconds(bar);
            add(
                start,
                bar,
                Box::new(move |t| {
                    let swell = (t / length * std::f32::consts::PI).sin();
                    let turn = t * hertz * std::f32::consts::TAU;
                    let value = (turn.sin() + (turn * 1.003).sin()) * swell * 0.035;
                    if voice == 1 {
                        (value * 0.6, value * 1.4)
                    } else {
                        (value * 1.2, value * 0.8)
                    }
                }),
            );
        }
    }
    let mut samples = Vec::with_capacity(frames * 2);
    for (l, r) in left.iter().zip(&right) {
        for value in [l, r] {
            // Loud moments are rounded off, not cut.
            samples.push((value.tanh() * 30_000.0) as i16);
        }
    }
    Track::from_samples("The built-in tune", RATE, samples, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV file of one second of a tone on the left side only.
    fn wav(rate: u32, hertz: f32) -> Vec<u8> {
        let frames = rate as usize;
        let mut bytes = Vec::new();
        let data = frames as u32 * 4;
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 4).to_le_bytes());
        bytes.extend_from_slice(&4_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        for frame in 0..frames {
            let value = ((frame as f32 / rate as f32 * hertz * std::f32::consts::TAU).sin()
                * 20_000.0) as i16;
            bytes.extend_from_slice(&value.to_le_bytes());
            bytes.extend_from_slice(&0_i16.to_le_bytes());
        }
        bytes
    }

    fn wait(track: &Track) {
        for _ in 0..500 {
            if track.is_done() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the file was never read to its end");
    }

    #[test]
    fn the_tune_goes_round_and_is_neither_silent_nor_too_loud() {
        let tune = tune();
        assert!(tune.is_done() && tune.looping);
        assert_eq!(tune.frames(), 44_100 * 16);
        assert!((tune.seconds() - 16.0).abs() < 0.001);
        let mut all = vec![0_i16; tune.frames() * 2];
        assert_eq!(tune.read(0, &mut all), tune.frames());
        let loudest = all.iter().map(|value| value.unsigned_abs()).max().unwrap();
        assert!(loudest > 12_000 && loudest <= 30_000, "{loudest}");
        // Every half second has sound in it.
        for part in all.chunks(44_100) {
            assert!(part.iter().any(|value| value.unsigned_abs() > 1_500));
        }
        // And both sides differ: it is in stereo.
        assert!(
            all.as_chunks::<2>()
                .0
                .iter()
                .any(|frame| (frame[0] - frame[1]).abs() > 2_000)
        );
    }

    #[test]
    fn a_file_is_read_on_its_own_thread_into_two_sides() {
        let folder = std::env::temp_dir().join(format!("trend-beat-music-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("A tone.wav");
        std::fs::write(&path, wav(22_050, 441.0)).unwrap();
        assert!(is_music(&path) && !is_music(&folder.join("notes.txt")));
        let track = Track::open(&path);
        wait(&track);
        assert_eq!(track.failure(), None);
        assert_eq!((track.name.as_str(), track.rate), ("A tone", 22_050));
        assert_eq!((track.frames(), track.length()), (22_050, 22_050));
        // The left side has the tone; the right is silent.
        let mut some = [0_i16; 200];
        assert_eq!(track.read(100, &mut some), 100);
        assert!(
            some.as_chunks::<2>()
                .0
                .iter()
                .any(|frame| frame[0].abs() > 10_000)
        );
        assert!(some.as_chunks::<2>().0.iter().all(|frame| frame[1] == 0));
        // Reading past the end gives what there is.
        assert_eq!(track.read(22_000, &mut some), 50);
        // A window ending before anything was played starts with silence.
        let mut window = [1.0_f32; 64];
        let mut sides = [[1.0_f32; 2]; 64];
        track.window_sides(32, &mut window, Some(&mut sides));
        assert!(window[..32].iter().all(|value| *value == 0.0));
        assert!(window[32..].iter().any(|value| value.abs() > 0.01));
        assert!(sides[32..].iter().all(|side| side[1] == 0.0));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn notes_after_the_sound_are_read_and_chunks_it_does_not_know_are_passed_over() {
        let folder = std::env::temp_dir().join(format!("trend-beat-notes-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut bytes = wav(8_000, 300.0);
        // A list of notes (a title, an artist of odd length), then a chunk of some other
        // program's, as files that have been through several hands end up.
        let mut list = b"INFO".to_vec();
        for (name, text) in [(b"INAM", &b"Named\0"[..]), (b"IART", &b"Somebody\0"[..])] {
            list.extend_from_slice(name);
            list.extend_from_slice(&(text.len() as u32).to_le_bytes());
            list.extend_from_slice(text);
            if text.len() % 2 == 1 {
                list.push(0);
            }
        }
        bytes.extend_from_slice(b"LIST");
        bytes.extend_from_slice(&(list.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&list);
        bytes.extend_from_slice(b"C2PA");
        bytes.extend_from_slice(&7_u32.to_le_bytes());
        bytes.extend_from_slice(b"unknown\0");
        let whole = bytes.len() as u32 - 8;
        bytes[4..8].copy_from_slice(&whole.to_le_bytes());
        let path = folder.join("file name.wav");
        std::fs::write(&path, bytes).unwrap();
        let track = Track::open_as(&path, true);
        wait(&track);
        assert_eq!(track.failure(), None);
        assert_eq!(
            (track.name.as_str(), track.artist.as_deref()),
            ("Named", Some("Somebody"))
        );
        assert_eq!((track.frames(), track.looping), (8_000, true));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_file_that_is_not_music_says_so() {
        let folder = std::env::temp_dir().join(format!("trend-beat-bad-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("words.mp3");
        std::fs::write(&path, b"these are only words").unwrap();
        let track = Track::open(&path);
        wait(&track);
        assert!(track.failure().is_some());
        assert_eq!(track.frames(), 0);
        let missing = Track::open(&folder.join("nothing.wav"));
        assert!(missing.failure().unwrap().contains("could not open"));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
