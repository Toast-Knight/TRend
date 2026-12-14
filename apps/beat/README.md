# TRend Beat

A small music visualizer that runs in the terminal: a place to play with `trend-ui`'s menus,
drawers and motion over a picture that never stops moving. The picture is drawn into TRend
pixels; everything over it is `trend-ui`; the sound goes out through `trend-audio`.

<img src="../../docs/images/beat.webp" width="100%" alt="TRend Beat in a terminal: orange bars with falling peaks, mirrored bars, two waves, a colour change to green, and a settings drawer sliding in">

```text
cargo run --release                     (or Run.bat on Windows)
cargo run --release -- song.mp3         play a piece, then the rest of its folder
cargo run --release -- D:\Music         open the music drawer on a folder
cargo run --release -- --no-sound       pictures only
```

With no file it plays its **default music**, going round: the first piece (by name) in the
`music` folder here, which holds "5-6-2019 - 1" by Skye Ash (CC0; see
[music/README.md](music/README.md)). Put another piece there, or replace that one, to change it. If the folder is empty or missing it plays a tune of its own
instead (sixteen seconds of drums, bass and a plucked pattern), which is also in the File
menu. It reads MP3, Ogg Vorbis, FLAC, WAV and M4A/AAC, and shows a piece's title and artist
where the file gives them.

## What is on the screen

- **The picture**, behind everything: bars, a mirror of them, the wave itself (left above,
  right below), or rings, in five sets of colours. It is drawn from the very samples being
  played, about a twentieth of a second of them at a time.
- **The menu** along the top: File, View, Motion, Help.
- **The controls** along the bottom: a bar to seek along (the paler stretch is how much of the
  file has been read), previous, play or pause, next, a light that jumps on the beat, the time,
  the piece's name, and the volume. Under them, the keys, which can also be clicked.
- **The music drawer** (O), from the left: the folder's music and the folders in it. Enter or
  a double click plays a piece or goes into a folder; the path along the top goes back up. The
  rest of the folder plays after the piece chosen.
- **The look drawer** (S), from the right: the picture, the colours, how many bands, how
  sensitive and how smooth they are, peak marks, trails, how things arrive, and a larger
  interface for a terminal zoomed far out.
- **The motion lab** (M): see below.

The interface takes its colours from the picture's, so changing the colours (C) changes
everything.

## Playing with motion

*Motion* in the menu (or *Arrivals* in the look drawer) chooses how the drawers, menus,
dialogs and messages arrive: **Off**, **Gentle** (short slides and fades), **Bounce** (they
slide in, go past their place, back out, in once more by less, and settle), or **Custom**.

The **motion lab** is where Custom is made. Its controls describe a motion:

| Control | What it sets |
| --- | --- |
| Kind | Slide, Bounce (a slide that lands with the overshoot), or Fade only |
| From | The side it comes from |
| Ease | For a slide: linear, in, out, in and out, back (one overshoot), overshoot |
| Time | A tenth of a second to a second and a half |
| Fade | Whether it fades up as it comes |
| In box | Whether it stays inside its own rectangle, like a menu coming out of its bar |
| Repeat | Sends the card in again and again |

A card arrives on the stage by that motion every time a control changes (or Play or Enter is
pressed), and the line under the stage is the code that asks for it, such as
`Motion::bounce(Side::Left).with_fade().lasting(600)`. **Use everywhere** makes it the way
the whole app moves.

The piece's name sliding in at the top left when the music changes is a motion of the app's
own, made from the same curves (`Ease::Overshoot.at(..)`) and drawn into the picture.

## Keys

| Keys | Do |
| --- | --- |
| Space | Play or pause |
| Left, Right | Back or forward five seconds |
| Up, Down | Louder or quieter |
| N, P | Next or previous piece in the folder |
| T | The default music |
| O, S, M | The music drawer, the look drawer, the motion lab |
| V, C | The next picture, the next colours |
| F | The picture alone, and back |
| ? or F1 | The keys |
| Esc | Close what is open; with nothing open, ask to leave |
| Ctrl+Q, Ctrl+C | Leave at once |

Tab moves between the controls of whatever is open, and the mouse works everywhere. While a
slider or a list has the keyboard the arrows belong to it; Esc gives them back.

## Things to know

- **Sound** goes to the system's usual output (WASAPI on Windows, ALSA on Linux, Core Audio on
  macOS). `--audio-device NAME` picks another by part of its name. If no output can be opened
  the app says so once and the pictures move silently, in time all the same.
- **A whole piece is held in memory** as it is read (about 10 MB a minute), which is what
  lets it seek at once. Anything past 45 minutes is left unread, and the app says so.
- **Zoom the terminal out** for a finer picture (Ctrl and minus in most terminals), then turn
  on *Large interface* in the look drawer so the text stays readable.
- **Draw on the GPU**, at the bottom of the look drawer, turns the picture into cells on the
  graphics card (through `trend-gpu`) once the window is large enough for the card to be the
  quicker, about 10,000 cells; smaller windows stay on the CPU. The picture is the same either
  way, and with no card the CPU carries on.
- `cargo build --release --no-default-features` builds it without the sound library.
- **On Android** (in Termux) it builds and runs, silently for now: sound output there needs
  Oboe, which only builds inside an Android app. Build it with the NDK's linker set, the same
  way [`scripts/build-android.sh`](../../scripts/build-android.sh) does for TRend itself, and
  `cargo build --release --target aarch64-linux-android`.

## How it is built

`music` reads a file on a thread of its own (with `symphonia`) into plain stereo samples, or
makes the built-in tune; `player` feeds the sound output from them and knows which moment is being
heard; `spectrum` turns the newest samples into bands, peaks and beats; `visual` draws the
pictures into a canvas of the app's own, kept between frames so that a picture can leave a
trail; `app` is the interface, one frame at a time, on `trend-ui`. `tests/session.rs` runs the
whole app without a terminal or a sound device, with the clock set by the test; `tests/kinds.rs` makes
each kind of music file with ffmpeg and reads it back (and passes without checking anything
where there is no ffmpeg).
