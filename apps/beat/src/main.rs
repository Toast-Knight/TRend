//! TRend Beat: music as pictures in the terminal, with trend-ui's menus and motion to play
//! with.
//!
//! ```text
//! trend-beat [FILE or FOLDER] [--no-sound] [--audio-device NAME]
//! ```
//!
//! With no file it plays its default music, or a tune of its own if it has none.

use std::error::Error;
use std::path::PathBuf;

use trend_beat::app::{Beat, usual_folder};
use trend_beat::music;
use trend_beat::player::Player;
use trend_ui::App;

const HELP: &str = "TRend Beat: music as pictures in the terminal, built on TRend.

Usage: trend-beat [FILE or FOLDER] [options]

  FILE                 Play this piece (MP3, Ogg Vorbis, FLAC, WAV, M4A), then the rest of its folder
  FOLDER               Open the music drawer on this folder
  --no-sound           Move the pictures to the music without playing it
  --audio-device NAME  Play through the output whose name contains NAME
  --help               This text

With no file it plays its default music: the first piece in the `music` folder beside it,
or a tune of its own if there is none. Press ? inside for the keys.";

/// The app's default music: the first piece (by name) in a folder called `music` next to the
/// program, in the current folder, or in this app's source folder.
fn default_music() -> Option<PathBuf> {
    let mut places = Vec::new();
    if let Ok(program) = std::env::current_exe()
        && let Some(beside) = program.parent()
    {
        places.push(beside.join("music"));
    }
    places.push(PathBuf::from("music"));
    places.push(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("music"));
    places.into_iter().find_map(|folder| {
        let mut pieces: Vec<PathBuf> = std::fs::read_dir(folder)
            .ok()?
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_file() && music::is_music(path))
            .collect();
        pieces.sort();
        pieces.into_iter().next()
    })
}

fn main() {
    if let Err(error) = run() {
        eprintln!("TRend Beat stopped: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let mut arguments = std::env::args().skip(1);
    let (mut path, mut sound, mut device): (Option<PathBuf>, bool, Option<String>) =
        (None, true, None);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--no-sound" => sound = false,
            "--audio-device" => {
                device = Some(arguments.next().ok_or("--audio-device expects a name")?);
            }
            "--help" | "-h" => {
                println!("{HELP}");
                return Ok(());
            }
            other if other.starts_with("--") => {
                return Err(format!("unknown option: {other} (try --help)").into());
            }
            other => path = Some(PathBuf::from(other)),
        }
    }
    // What plays when nothing is asked for: the app's own default piece, going round, or the
    // tune made here if it has none.
    let default = default_music();
    let first = if path.as_ref().is_some_and(|path| path.is_file()) {
        // A piece was asked for: it is opened below, and nothing else is heard first.
        music::Track::from_samples("", 44_100, Vec::new(), false)
    } else {
        default
            .as_deref()
            .map_or_else(music::tune, |piece| music::Track::open_as(piece, true))
    };
    let player = Player::new(first, sound, device.as_deref());
    let folder = match &path {
        Some(path) if path.is_dir() => path.clone(),
        Some(path) => path
            .parent()
            .filter(|folder| !folder.as_os_str().is_empty())
            .map_or_else(usual_folder, PathBuf::from),
        None => usual_folder(),
    };
    let mut beat = Beat::new(player, folder, default);
    match &path {
        Some(path) if path.is_dir() => beat.music_open = true,
        Some(path) if path.is_file() => {
            // Its folder is listed with its full name, so that the rest of it lines up.
            let whole = path.canonicalize().unwrap_or_else(|_| path.clone());
            beat.open(&whole);
        }
        Some(path) => return Err(format!("there is no {}", path.display()).into()),
        None => {}
    }
    App::new()
        .title("TRend Beat")
        .theme(beat.theme())
        .encoder(trend_gpu::Switchable::new(
            trend_gpu::GpuEncoding::Sextant,
            beat.gpu.clone(),
        ))
        .frames_per_second(60)
        .run(|ui| beat.frame(ui))?;
    Ok(())
}
