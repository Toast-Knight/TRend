# trend-video

Video frames for [TRend](https://github.com/Toast-Knight/TRend): timestamped RGBA frames from a
file, decoded by what the platform already has. It adds nothing to the `trend` core, and no
FFmpeg is involved.

```rust
use std::path::Path;
use std::time::Duration;
use trend_video::{DecodeLimits, VideoDecoder};

let mut video = VideoDecoder::open(Path::new("clip.mp4"), DecodeLimits::default())?;
println!("{} x {}", video.info().width, video.info().height);
if let Some(frame) = video.frame_for_time(Duration::from_millis(500))? {
    let pixels = frame.view()?; // hand this to a TRend renderer or surface
}
```

## What it plays

| Platform | Container | Codecs | Feature |
| --- | --- | --- | --- |
| Windows (Media Foundation) | MP4 | H.264, HEVC, VP9 | on by default |
| Windows (Media Foundation) | MKV | H.264, VP9 | `mkv` |
| Windows (Media Foundation) | WebM | VP8, VP9 | `webm` |
| Windows (Media Foundation) | AVI | MJPEG | `avi` |
| Windows (Media Foundation) | MOV | H.264, HEVC | `mov` |
| Linux (libvpx) | WebM | VP8, VP9 | `linux-webm` |
| Linux (libvpx) | MKV | VP8, VP9 | `linux-mkv` |
| Linux (OpenH264) | MKV | H.264 | `linux-h264` |
| Android (MediaCodec) | MP4, MOV | H.264, HEVC | `android` |
| Android (MediaCodec) | MKV | H.264, HEVC, VP8, VP9 | `android` |
| Android (MediaCodec) | WebM | VP8, VP9 | `android` |

MP4 on Windows is the stable path. Everything behind a feature is experimental. On Windows the
codecs are the ones installed in the system, so a route in this table still depends on Windows
having that codec, and on Android they are the phone's own decoders. macOS and other platforms have no backend: the crate builds, and
`VideoDecoder::open` returns `VideoError::UnsupportedPlatform`.

`VideoDecoder::capabilities()` reports what the current build supports, so a program can check
a container and codec before it opens a file.

## How it behaves

- **Frames** are top-down RGBA8 with a timestamp and a duration, borrowed as a
  `PixelFrameView`. Variable frame rates work, because timing comes from the file.
- **You drive it.** Calls are synchronous. The crate starts no thread, timer or async runtime;
  ask for the frame due at a time with `frame_for_time`. The core's `PlaybackClock` handles
  pause, resume and restart.
- **Seeking** goes to a keyframe and decodes forward to the first frame at or after the time you
  asked for. It is not promised to be frame-exact.
- **Sound is not decoded.** `VideoInfo::audio_present` tells you whether the file has any, so
  you can play it yourself and follow its clock.
- **Bounded.** By default it keeps at most two decoded frames and 128 MiB of frame storage,
  and refuses frames over 8192 pixels a side or 16 megapixels. Buffers are reused.

## What you need installed

- **Windows 10 or newer.** Nothing else: Media Foundation is part of Windows. Programs built
  with the MSVC toolchain need the Visual C++ runtime, as usual.
- **Linux, `linux-webm` or `linux-mkv`:** `pkg-config` and libvpx development files to build
  (`libvpx-dev` on Debian and Ubuntu), and the libvpx runtime to run.
- **Linux, `linux-h264`:** an OpenH264 shared library at run time (`libopenh264` on Debian and
  Ubuntu). No headers are needed. Set `TREND_OPENH264_LIBRARY` to its path if it has an unusual
  name.
- **Android, `android`:** nothing. It uses the Media NDK that every Android since 5.0 has, and
  looks it up when a video is first opened, so the program still starts where it is missing.
  It uses the phone's hardware decoder, and switches to Android's own software decoder by itself
  if the hardware one hands back frames in a layout it cannot read.
  `TREND_VIDEO_DEBUG=1` makes it say on stderr which decoder it picked and what the frames look
  like; `TREND_ANDROID_DECODER=software` skips the hardware decoder.

## What has been tested

| Platform | State |
| --- | --- |
| Windows x64 | MP4 tested; MKV, WebM, AVI and MOV experimental and tested |
| Windows x86 and ARM64 | Should work (the bindings support them); not tested |
| Linux x64 | WebM and MKV experimental; tested under WSL2 |
| Linux on other CPUs | Not tested |
| Android ARM64 | MP4, MKV, WebM and MOV tested on a MediaTek phone (Android 10), with both its hardware and the software decoder |

The tests use real files: several sizes and frame rates, files with sound, seeking, truncated
and corrupt input, and frames over the limits.

## Not supported

- AV1 anywhere.
- AVI on Android.
- On Linux: MP4, MOV, AVI and HEVC; and for H.264, 10-bit video, B-frames and anything that is
  not AVC in Matroska.
- On Windows: AVI codecs other than MJPEG, and VP9 in MOV.

## For scale

On a Windows x64 desktop, a 500 × 500 H.264 clip decoded at about 316 frames a second, and a
seek to its midpoint took 19 ms. Treat these as a rough guide, not a promise for other
machines. On a MediaTek Helio P35 phone, opening a file took about half a second (most of it
starting the decoder), and the 500 × 500 test clips then decoded at 25 to 30 frames a second
through the first frames.
