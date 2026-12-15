# Project status

TRend is at version **1.0.0**, its first stable release. It follows semantic versioning: 1.x
releases add things and fix bugs without breaking code written for 1.0, and anything that would
break it waits for 2.0. The core and the ten optional crates, `trend-gpu` among them, are on
[crates.io](https://crates.io/crates/trend); `trend-audio` is not yet.

## What works

| Area | State |
| --- | --- |
| Pixels to cells: half block, quadrant, sextant, Braille and density encoders | Tested |
| Colour: truecolor, 256 colours, 16 colours and monochrome | Tested |
| `Surface`: draw, encode what changed, present the difference | Tested |
| Nearest, bilinear and area sampling; contain, cover and stretch fitting | Tested |
| PNG, JPEG, GIF and WebP decoding | Tested |
| Terminal sessions (`trend-term`): raw mode, resize, keys, mouse, restore on exit and panic | Tested |
| Software 3D (`trend-3d`) and scaled text (`trend-text`) | Tested |
| Interface kit (`trend-ui`) and media zones (`trend-ui-media`) | Tested |
| Video on Windows: MP4, and MKV, AVI, MOV and WebM behind features | Tested where the platform page says so |
| Video on Linux: WebM and MKV (VP8, VP9), MKV with H.264, behind features | Tested under WSL2 |
| C ABI | Built, covered by Rust tests and a strict C11 consumer test |
| Python bridge and positioned rendering | Tested |
| Android: images, animation and terminal output | Checked on a device |
| Android video: MP4, MKV, WebM and MOV (feature `android`) | Checked on a device, with its hardware and the software decoder |
| GPU path (`trend-gpu`): encoders, picture fitting, 3D | Tested against the CPU on a software Vulkan driver, and timed on Windows with an RTX 3080 (see [CPU and GPU](gpu.md#measured)) |

## Where it has been tested

| Platform | State |
| --- | --- |
| Windows x64 | The automated checks run here on every change. The examples and both apps are also run by hand. |
| Linux x64 | The automated checks run here on every change. |
| Android ARM64 | Cross-built and packaged; images, animation, video and terminal output checked on a device. |
| macOS, ARM desktops | Not tested. |
| SSH, tmux, screen | Not tested. |

The [architecture page](architecture.md#media-adapters-and-platforms) has the same picture crate
by crate, and the platform pages ([Windows](platforms/windows.md), [Linux](platforms/linux.md),
[Android](platforms/android.md)) have the details.

## Known gaps

- **No feature probing.** `trend-term` reports the terminal's size, and the size of a cell in
  pixels where the terminal gives it, but it does not yet ask the terminal what it supports.
  Capabilities come from environment variables or from your program.
- **Real-terminal throughput is not measured.** The [benchmarks](benchmarks.md) time TRend's own
  work. How many bytes a second a given terminal can take is still an open question.
- **The GPU path has been timed on one machine.** An RTX 3080 on Windows: well ahead for 3D and
  large terminals, behind the CPU's threads for fitting full-size video. Other cards, drivers,
  Linux and macOS are untested; [`scripts/gpu-compare.bat`](gpu.md#is-it-faster-on-your-machine)
  measures a machine.
- **Video is silent**, and which containers play depends on the platform and the features you
  build with.
- **The C ABI covers the original half-block renderer only.** A wider C surface is
  [designed](design/ffi-v2-design.md) but not built.
- **`compact_indexed_colors` is opt-in.** It makes 256-colour and 16-colour output much smaller;
  see [api.md](api.md#ansi-presentation) for why it is not the default yet.

## Next

1. **A ratatui adapter** (`trend-ratatui`): a widget that puts TRend's pictures, video and 3D
   inside a [ratatui](https://ratatui.rs) layout, so the biggest Rust TUI framework can use them.
2. **Kitty graphics.** In terminals that speak it (Kitty, WezTerm, Ghostty, iTerm2), send real
   pixels instead of characters: a second presenter beside the ANSI one, picked by asking the
   terminal what it supports, with characters as the fallback.
3. **Sixel and iTerm2 images**, through the same presenter and detection, for the terminals
   that have those instead.
4. **Android video on more phones**, especially Qualcomm and Samsung ones, whose decoders hand
   back frames in their own layouts.
5. **Measuring real terminals:** how many frames a second each one keeps up with.

Recent changes are in the [changelog](../CHANGELOG.md).
