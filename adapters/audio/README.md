# trend-audio

A basic sound adapter for programs built on TRend. TRend renders; it has no sound in it, and
nothing in the core or the other adapters depends on this crate. It is here for a program that
wants a click, a tune or a video's sound beside its pictures without choosing and wiring an
audio stack first.

It stands apart from the rest on purpose. It is **not a member of the workspace**: build and
test it from this folder. That way none of the suite's builds, on any platform, ever needs a
sound library.

```rust
use std::sync::Arc;
use trend_audio::{Output, Play, Sound};

fn main() -> Result<(), trend_audio::AudioError> {
    let output = Output::open()?;
    let click = Arc::new(Sound::tone(880.0, 0.08, 0.4));
    let music = Arc::new(Sound::load("music.wav")?);
    let playing = output.mixer().play(&music, Play::new().looping().volume(0.5));
    output.mixer().play(&click, Play::new());
    std::thread::sleep(std::time::Duration::from_secs(5));
    output.mixer().fade_out(playing, 1.5);
    std::thread::sleep(std::time::Duration::from_secs(2));
    Ok(())
}
```

In another crate's `Cargo.toml`: `trend-audio = { path = "…/adapters/audio", features = ["device"] }`.

## What is in it

| | |
| --- | --- |
| `Sound` | Sound held in memory. `Sound::load(path)` and `Sound::from_wav(bytes)` read WAV files: PCM at 8, 16, 24 or 32 bits, or 32-bit float; one channel or more (the first two are kept); any rate. `Sound::tone(hertz, seconds, volume)` makes a beep or a note. `Sound::from_samples` takes samples of your own. |
| `Mixer` | Plays any number of sounds at once, each at its own rate: `play(&sound, Play::new().volume(..).looping().speed(..).fade_in(..))` returns a `Voice` to `stop`, `set_volume`, `fade` or `fade_out` later. `set_master` is the volume of everything. |
| Streams | `mixer.stream(rate)` is sound the program feeds as it goes, such as a video's: `feed` adds samples, `waiting` says how much is left, and `played` counts what has been heard, which is the clock to show the pictures by. `pause_stream`, `clear_stream` (after a seek), `close_stream`. |
| `Output` | The system's sound output (feature `device`): `Output::open()`, or `open_named(Some("headphones"))`; `Output::devices()` lists them. It plays whatever its `mixer()` is given until it is dropped. |

Without the `device` feature the crate has **no dependencies**: `Mixer::render(&mut buffer,
channels, rate)` fills a buffer of yours, for another output library, a file, or a test. With
it, the output is [`cpal`](https://crates.io/crates/cpal), which on Linux needs the ALSA
development files to build (`libasound2-dev` on Debian and Ubuntu).

`cargo run --features device --example beep -- [FILE.wav]` plays a file, or four notes without
one.

## What it does not do

- **Only WAV.** No MP3, Ogg, FLAC or anything compressed. Decode those with a crate of your
  choice and hand the samples to `Sound::from_samples` or to a stream.
- **No effects**: no panning, filters, reverb or 3D placement. Volume, speed, looping, fades.
- **A sound is held whole in memory.** For something long, feed a stream instead.
- **The output has not been heard here.** It was built and its mixer tested on Linux, in a
  container with no sound device; the same output code runs in two of the private apps this
  crate was drawn from.
