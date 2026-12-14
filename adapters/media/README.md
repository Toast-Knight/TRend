# trend-media

One way to open any picture, animation or video for
[TRend](https://github.com/Toast-Knight/TRend). It sits on top of `trend-image`,
`trend-animation` and `trend-video`, and adds nothing to the `trend` core.

```rust
use std::path::Path;
use std::time::Duration;
use trend_media::{MediaLimits, MediaSource};

let mut source = MediaSource::open(Path::new("holiday.gif"), MediaLimits::default())?;
let info = source.info();
println!("{:?}, {} x {}", info.kind, info.width, info.height);
if let Some(frame) = source.frame_at(Duration::from_secs(2))? {
    // an RGBA view, ready for a TRend renderer or surface
}
```

## What it does

- **Works out what a file is** from its first bytes, then from a MIME type if you have one,
  then from its extension. A wrongly named file still opens.
- **Gives every kind the same interface.** `MediaInfo` reports the kind, size, length, frame
  rate and whether there is sound. `representative_frame()` gives a frame to use as a
  thumbnail, and `frame_at(time)` gives the frame due at a moment.
- **Plays a range.** `PreviewSession` plays any part of a source, once or looping, with
  `start`, `pause`, `resume`, `seek`, `restart`, `stop` and `cancel`.
- **Follows your clock.** You pass in the time; nothing here starts a timer or a thread. To
  follow an audio player, give its position to `frame_at_with_timing` or
  `PreviewSession::frame_at_media_time`, which also report the frame's own timestamp.
- **Stays bounded.** Video and animations decode a few frames at a time within `MediaLimits`.

Sound is not decoded or played.

## Formats

| Format | Feature | Where it works |
| --- | --- | --- |
| PNG, JPEG, BMP, TIFF | on by default | Everywhere |
| GIF | on by default | Everywhere |
| WebP, still and animated | `webp` | Everywhere |
| MP4 (H.264) | on by default | Windows |
| WebM (VP8, VP9) | `webm`, or `linux-webm` | Windows; Linux with libvpx |
| MKV (H.264) | `mkv`, or `linux-h264` | Windows; Linux with OpenH264 |
| MKV (VP8, VP9) | `mkv`, or `linux-mkv` | Windows; Linux with libvpx |
| AVI (MJPEG) | `avi` | Windows |
| MOV (H.264, HEVC) | `mov` | Windows |

Everything behind a feature is experimental. A video format this build cannot play is reported
as an error, not guessed at. The [`trend-video`](../video/README.md) page has the details for
each platform.

## Good to know

- **Seeking in video** goes to a keyframe and decodes forward to the first frame at or after
  the time asked for. `seek_with_timing` tells you where it landed.
- **A decode already running is not interrupted.** `cancel()` stops a session from giving out
  more frames; if your program decodes on another thread, drop the stale result yourself.
- **The frame rate in `MediaInfo` is what the file says**, not a promise that frames are evenly
  spaced.
- **Android:** pictures, animations and video (MP4, MKV, WebM and MOV, through the phone's own
  decoders, with `android`).
