# TRend

TRend turns pixels into terminal output. You draw or decode an RGBA picture; TRend chooses the
characters and colours that show it best in a grid of terminal cells, and writes only the cells
that changed since the last frame.

The core is a small Rust library with **no dependencies**. Everything else (terminal handling,
3D, text, image and video decoding) is an optional crate you add only if you need it.

![A golden ring turning under a sky it reflects, with a title in scaled text, in a terminal](docs/images/showcase.gif)

*The `showcase` example in a 120 × 36 terminal: `trend-3d` draws the ring, `trend-text` the
title, `trend-term` runs the terminal, and the core turns the pixels into cells.*

**See it live:** [toast-knight.github.io/TRend](https://toast-knight.github.io/TRend/) runs
TRend in the browser, built for WebAssembly: encoders side by side, a 3D viewer, the interface
kit and its motion, with the code that draws each one.

## Start in a few lines

```text
cargo run --release -p trend-term --example starter
cargo run --release -p trend-term --example showcase
```

![An animated colour pattern filling a terminal while a white square moves around it](docs/images/starter.gif)

[`adapters/term/examples/starter.rs`](adapters/term/examples/starter.rs) is a complete program:
it opens the terminal, draws an animated picture that follows the window's size, moves a square
with the arrow keys, and exits cleanly. Its heart is this loop; change the `draw` closure to draw
anything, one pixel at a time or with the built-in shapes:

```rust
use trend_term::prelude::*;

let mut session = Session::enter(SessionOptions::new())?;
let mut surface = session.surface(HalfBlock)?;
let mut clock = FrameClock::new(60);
loop {
    while let Some(event) = session.poll_now()? {
        match event {
            Event::Resize(viewport) => surface.resize(viewport)?,
            Event::Key { key: Key::Esc, .. } => return Ok(()),
            _ => {}
        }
    }
    let seconds = clock.tick().as_secs_f32(); // waits for the next frame
    surface.draw(|mut pixels, _spec| {
        pixels.clear([16, 18, 24, 255]);
        pixels.fill_circle(40, 20, 8, [240, 200, 40, 255]);
    })?;
    session.present(&mut surface)?;
}
```

TRend is not on crates.io yet. Until it is, depend on it from this repository:

```toml
[dependencies]
trend = { git = "https://github.com/Toast-Knight/TRend" }
trend-term = { git = "https://github.com/Toast-Knight/TRend" }
```

## The crates

| Crate | What it gives you | Depends on |
| --- | --- | --- |
| `trend` (`src/`) | Pixels to cells to ANSI bytes: five cell encoders, a `Surface` that presents only what changed, shapes and images drawn into its pixels, layers and cell text, colour depths from truecolor to monochrome, and a C ABI | nothing |
| [`trend-term`](adapters/term/) | The terminal itself: raw mode, the alternate screen, size and resize, keyboard with held keys, mouse, a frame clock, restore on exit and on panic | `crossterm` |
| [`trend-3d`](adapters/3d/) | Software 3D: glTF/GLB, OBJ, STL and PLY loading, physically based materials, sky boxes, fog, orbit and first-person cameras | `trend` only |
| [`trend-text`](adapters/text/) | Scaled text drawn as pixels: a built-in pixel font and a TrueType rasterizer | `trend` only |
| [`trend-ui`](adapters/ui/) | An interface kit: layout, a theme, and widgets (lists, tables, trees, text fields, menus, dialogs, charts) that share the screen with live pictures, and a one-call program loop | `trend-term`, `trend-text` (works without a terminal, in WebAssembly too) |
| [`trend-ui-media`](adapters/ui-media/) | Thumbnails loaded in the background and kept ready, and zones of the interface that show an image, a 3D model, an animation or a video and handle their own mouse | `trend-ui`, `trend-media`, `trend-3d` |
| `trend-image` | Bounded PNG, JPEG, BMP and TIFF decoding (WebP behind a feature); `load(path)` reads any of them | `png`, `jpeg-decoder`, `image` |
| `trend-animation` | Bounded GIF decoding (animated WebP behind a feature) and timelines | `gif` |
| [`trend-video`](adapters/video/) | Video frames: MP4 on Windows through Media Foundation; WebM and MKV behind features | platform decoders |
| [`trend-media`](adapters/media/) | One way to open any of the above, with seeking and preview sessions | the three decoders |

Nothing in the core depends on any other crate here, and no optional crate is needed to use the
core.

Sound is kept out of the suite. [`trend-audio`](adapters/audio/) is a basic adapter for
programs that want it (WAV files and tones, a small mixer, the system's output behind a
feature); it is not a member of the workspace and nothing here depends on it.

## Ways to use it

**Draw your own pixels.** Create a `Surface` for the terminal's size, draw RGBA pixels into it
(by hand, with the pixel view's `fill_rect`, `line`, `fill_circle` and `draw_image`, with
`trend-3d` and `trend-text`, or by handing it a frame from your own renderer or a GPU
read-back), and write `surface.present_bytes()` to the terminal. The surface encodes and
sends only what changed. Start from the `starter` example; [docs/usage.md](docs/usage.md) and
[docs/readback-recipes.md](docs/readback-recipes.md) go further.

![A turning cube over a checkered floor, with a text panel and a round radar drawn on top](docs/images/hud.gif)

*The `hud_3d` example, using the core alone: a small software renderer draws the cube, a
translucent radar is blended over it, and the panel is ordinary terminal text in the same cells.*

**Show pictures and video.** Decode with the media crates and render with `Renderer`, which
fits, scales and letterboxes a frame into cells. The test viewer is a complete example:

```text
cargo run -p trend-first-render -- tests/fixtures/media/ColorTest.png
cargo run -p trend-test-viewer -- tests/fixtures/media/ColorTest.gif
```

![A colour test animation playing in a terminal above a status line](docs/images/viewer.gif)

*The test viewer playing a GIF, letterboxed to fit, with its status line underneath.*

**From C, C++ or Python.** `include/trend.h` is a small C ABI ([docs/ffi.md](docs/ffi.md)). The
Python examples drive a helper process over pipes ([docs/bridge-protocol.md](docs/bridge-protocol.md)).

TRend stays a renderer in every case: your program keeps its own layout, input, scheduling and
audio. TRend does not decode or play audio; video frames carry timestamps so you can follow your
own audio clock.

## Cell encoders

An encoder decides how many pixels each terminal cell shows and which characters it uses.

| Encoder | Pixels per cell | Characters | Good for |
| --- | --- | --- | --- |
| `HalfBlock` | 1 × 2 | `▀` `▄` | Everything; works in every Unicode terminal |
| `Quadrant` | 2 × 2 | quadrant blocks | Sharper pictures, two colours per cell |
| `Sextant` | 2 × 3 | Unicode 13 sextants | The most detail; needs a recent font |
| `Braille` | 2 × 4 | Braille dots | Line art, plots, wireframes |
| `Density` | 1 × 1 | ` .:-=+*#%@` or shades | ASCII-only and monochrome terminals |

![The same golden ring drawn three times, each sharper than the last](docs/images/encoders.png)

*The same scene in the same 64 × 20 terminal with three encoders.*

## Requirements

- Rust 1.88 or newer.
- A terminal that understands ANSI escape sequences, such as Windows Terminal or any modern
  Unix terminal. Truecolor looks best; 256, 16 and monochrome output are supported.
- For video on Windows: Windows 10 or newer. On Linux, the optional video features need
  `pkg-config` and libvpx development files (and an OpenH264 runtime for `linux-h264`).
- Python 3.10 or newer, only for the Python examples.

## Examples

| Run | Shows |
| --- | --- |
| `cargo run --release -p trend-term --example starter` | The smallest complete interactive program |
| `cargo run --release -p trend-term --example shapes` | Rectangles, lines, circles and stamped pictures without a pixel loop |
| `cargo run --release -p trend-term --example showcase` | 3D, scaled text, keyboard and mouse together |
| `cargo run --release -p trend-3d --example model_view -- model.glb` | A 3D model turning in the terminal |
| `cargo run --release -p trend-text --example text_view` | Scaled text at growing sizes |
| `cargo run --release -p trend-ui-media --example browse -- FOLDER` | A folder's pictures, clips and models: thumbnails beside a zone that shows the chosen one |
| `cargo run --release -p trend-ui --example gallery` | Every widget of the interface kit in one program: menus, a tree, a table, charts, dialogs, and a planet drawn live |
| `cargo run --release --example surface_demo` | `Surface` with the core alone: drawing, damage and placing an image |
| `cargo run --release --example hud_3d` | A text HUD over a software-rendered scene |
| `cargo run --release -p trend-external-renderer` | Borrowing another renderer's framebuffer without copying |
| `cargo run --release --example frame_budget` | Where a 30 FPS frame's time goes |

Two whole applications live in [`apps/`](apps/), each a workspace of its own built against the
library beside it: [ExploreMinal](apps/exploreminal/), a file explorer with picture, video and
3D viewers, and [TRend Beat](apps/beat/), a music visualizer built on the interface kit. Run
either with `cargo run --release` in its folder.

## Repository layout

| Path | Purpose |
| --- | --- |
| `src/` | The dependency-free core and its C ABI |
| `adapters/` | The optional crates in the table above |
| `examples/` | Core examples, a first render, an external renderer, and Python hosts |
| `apps/` | Two applications built on TRend: ExploreMinal and TRend Beat |
| `site/` | The website: live demos built for WebAssembly, published on GitHub Pages |
| `tools/` | The test viewer, the Python bridge, and a Windows GUI lab |
| `tests/` | Golden, differential and regression tests, with their media fixtures |
| `scripts/`, `packaging/` | Build, test, validation and packaging entry points |
| `docs/` | Guides and reference; see [docs/README.md](docs/README.md) |

## Documentation

- [Getting started](docs/getting-started.md) and [usage](docs/usage.md)
- [Rust API reference and feature flags](docs/api.md)
- [Architecture: what TRend owns and what your program owns](docs/architecture.md)
- [C ABI](docs/ffi.md) and the [Python bridge protocol](docs/bridge-protocol.md)
- [Benchmarks](docs/benchmarks.md) and [testing](docs/testing.md)
- [Windows](docs/platforms/windows.md), [Linux](docs/platforms/linux.md) and
  [Android](docs/platforms/android.md) notes
- [Project status and next work](docs/development-status.md)

## Build and verify

```text
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Windows entry points live under `scripts/` (`build-windows.bat`, `test-windows.bat`,
`validate-repository.ps1`); packages are generated under `dist/`.

## Status

TRend is at version 0.1 and its API can still change. The core and the image, animation and
Windows video paths are covered by tests and have been run on Windows and Linux; Android image
and terminal output have been checked on a device, Android video is not implemented. See
[docs/development-status.md](docs/development-status.md) for what has and has not been verified.

## Contributing and license

See [CONTRIBUTING.md](CONTRIBUTING.md) before submitting changes and
[SECURITY.md](SECURITY.md) to report a vulnerability. TRend is licensed under the
[Apache License 2.0](LICENSE). Third-party obligations are recorded in
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
