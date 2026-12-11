//! The kinds of music file, each made from the built-in tune by ffmpeg and read back. Passes
//! without checking anything where there is no ffmpeg.

use std::process::{Command, Stdio};

use trend_beat::music::{self, Track};

#[test]
fn packed_music_is_read_as_well_as_plain() {
    let have = Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !have {
        return;
    }
    let folder = std::env::temp_dir().join(format!("trend-beat-kinds-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    // Four seconds of the tune as a plain WAV file.
    let tune = music::tune();
    let mut samples = vec![0_i16; 44_100 * 4 * 2];
    tune.read(0, &mut samples);
    let mut bytes = Vec::new();
    let data = samples.len() as u32 * 2;
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16_u32.to_le_bytes());
    bytes.extend_from_slice(&1_u16.to_le_bytes());
    bytes.extend_from_slice(&2_u16.to_le_bytes());
    bytes.extend_from_slice(&44_100_u32.to_le_bytes());
    bytes.extend_from_slice(&(44_100_u32 * 4).to_le_bytes());
    bytes.extend_from_slice(&4_u16.to_le_bytes());
    bytes.extend_from_slice(&16_u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data.to_le_bytes());
    for sample in &samples {
        bytes.extend_from_slice(&sample.to_le_bytes());
    }
    let plain = folder.join("tune.wav");
    std::fs::write(&plain, bytes).unwrap();

    let mut read = Vec::new();
    for (ending, extra) in [
        ("wav", vec![]),
        ("flac", vec![]),
        ("mp3", vec![]),
        ("ogg", vec!["-c:a", "libvorbis"]),
        ("m4a", vec!["-c:a", "aac"]),
        // One side only, at another rate: it is doubled to two sides.
        ("mono.wav", vec!["-ac", "1", "-ar", "22050"]),
    ] {
        let path = folder.join(format!("made.{ending}"));
        if ending != "wav" {
            let made = Command::new("ffmpeg")
                .args(["-loglevel", "error", "-y", "-i"])
                .arg(&plain)
                .args(["-metadata", "title=A Tune", "-metadata", "artist=Someone"])
                .args(&extra)
                .arg(&path)
                .status()
                .is_ok_and(|status| status.success());
            if !made {
                // This ffmpeg cannot make that kind: nothing to read back.
                continue;
            }
        } else {
            std::fs::copy(&plain, &path).unwrap();
        }
        assert!(music::is_music(&path), "{ending}");
        let track = Track::open(&path);
        for _ in 0..1_000 {
            if track.is_done() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(track.is_done(), "{ending} was never read to its end");
        assert_eq!(track.failure(), None, "{ending}");
        let seconds = track.frames() as f32 / track.rate as f32;
        assert!((3.9..4.2).contains(&seconds), "{ending}: {seconds} seconds");
        // It is the tune: loud enough, and the same on both sides only where it was made so.
        let mut some = vec![0_i16; track.rate as usize * 2];
        track.read(track.rate as usize, &mut some);
        let loudest = some.iter().map(|value| value.unsigned_abs()).max().unwrap();
        assert!(loudest > 8_000, "{ending}: {loudest}");
        let two_sided = some
            .as_chunks::<2>()
            .0
            .iter()
            .any(|frame| (frame[0] - frame[1]).abs() > 1_500);
        assert_eq!(two_sided, ending != "mono.wav", "{ending}");
        // What the file calls itself and who made it, where it says; else the file's name.
        if ending == "wav" {
            assert_eq!(
                (track.name.as_str(), track.artist.as_deref()),
                ("made", None)
            );
        } else {
            assert_eq!(
                (track.name.as_str(), track.artist.as_deref()),
                ("A Tune", Some("Someone")),
                "{ending}"
            );
        }
        read.push(ending);
    }
    assert!(read.contains(&"wav") && read.len() >= 3, "{read:?}");
    let _ = std::fs::remove_dir_all(&folder);
}
