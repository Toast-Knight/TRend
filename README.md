<a href="https://toast-knight.github.io/TRend/"><img src="docs/images/banner.webp" width="100%" alt="TRend's website opening: a skull drawn in characters glides out of hatched rings, then the name TRend drops in, in orange and yellow pixel letters, and a prompt types LOAD TREND, 0x0100"></a>

<p align="center">
  <code>LOAD TREND, 0x0100</code><br>
  <b>&gt;&gt; Pixels, 3D and interfaces in any terminal. In Rust.</b>
</p>

<p align="center">
  <a href="https://toast-knight.github.io/TRend/"><img alt="Live: toast-knight.github.io/TRend" src="https://img.shields.io/badge/LIVE-TOAST--KNIGHT.GITHUB.IO%2FTREND-ff005f?style=for-the-badge&labelColor=000000"></a>
  <a href="https://crates.io/crates/trend"><img alt="On crates.io as trend" src="https://img.shields.io/crates/v/trend?style=for-the-badge&label=CRATES.IO&labelColor=000000&color=ffd700"></a>
  <a href="https://docs.rs/trend"><img alt="API documentation on docs.rs" src="https://img.shields.io/badge/DOCS-DOCS.RS-5fd7ff?style=for-the-badge&labelColor=000000"></a>
  <img alt="Rust 1.88 or newer" src="https://img.shields.io/badge/RUST-1.88%2B-ff8700?style=for-the-badge&labelColor=000000&logo=rust&logoColor=white">
  <img alt="The core has no dependencies" src="https://img.shields.io/badge/CORE%20DEPENDENCIES-0-ffd700?style=for-the-badge&labelColor=000000">
  <a href="LICENSE"><img alt="Apache License 2.0" src="https://img.shields.io/badge/LICENSE-APACHE%202.0-e4e4e4?style=for-the-badge&labelColor=000000"></a>
</p>

<p align="center">
  <b><a href="#start-in-a-few-lines">/ START</a> &nbsp; <a href="#what-you-can-build-with-it">/ BUILD</a> &nbsp; <a href="#the-crates">/ CRATES</a> &nbsp; <a href="#cell-encoders">/ CELLS</a> &nbsp; <a href="#examples">/ EXAMPLES</a> &nbsp; <a href="#documentation">/ DOCS</a> &nbsp; <a href="https://toast-knight.github.io/TRend/">/ LIVE ↗</a></b>
</p>

# TRend

TRend draws pictures in a terminal.

You hand it pixels: something you drew, a photo you decoded, a frame from your own renderer. It
works out which characters and colours come closest in a grid of terminal cells, then sends only
the cells that changed since the last frame. That is the whole idea, and everything else here is
built on it.

The core is a small Rust library with **no dependencies**. A terminal session, 3D, text, an
interface kit, images and video each live in their own crate, so you only pull in what you use.

<img src="docs/images/showcase.webp" width="100%" alt="A golden ring turning in a terminal under a sky it reflects. It is dragged round with the mouse, the sky changes to a sunset, and the picture is redrawn in half blocks, quadrants and sextants before the sky turns to night">

*The `showcase` example, recorded in a 120 × 36 terminal. `trend-3d` draws the ring, `trend-text`
draws the title, and the core turns both into cells. Partway through it changes the sky, then
steps through three cell encoders.*

| | |
| --- | --- |
| **Runs in** | Windows Terminal and any modern Unix terminal. Truecolor looks best; 256 colours, 16 colours and monochrome all work. |
| **Draws with** | Half blocks, quadrants, sextants, Braille dots, or plain ASCII shading. |
| **Written in** | Rust 1.88 or newer. The core has zero dependencies, and there is a C ABI for other languages. |
| **Where it stands** | Version 1.1, on crates.io. It follows semantic versioning: 1.x releases add things and fix bugs without breaking code written for 1.0. |

<sub><code>[ 01 // START ]</code></sub>

## Start in a few lines

Clone the repository and run this:

```text
cargo run --release -p trend-term --example starter
```

<p align="center"><img src="docs/images/starter.webp" width="76%" alt="An animated colour pattern filling a terminal while a white square is moved around it with the arrow keys"></p>

The white square follows your arrow keys. The whole program is about sixty lines,
[`adapters/term/examples/starter.rs`](adapters/term/examples/starter.rs), and it does the things
every terminal program has to do: open the terminal, follow the window's size, read keys, draw,
and put everything back on the way out. This loop is its heart:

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

Change what happens inside `draw` and you are drawing your own thing, one pixel at a time or
with the built-in shapes.

To use it in your own project, add the crates you need from [crates.io](https://crates.io/crates/trend):

```text
cargo add trend trend-term
```

```toml
[dependencies]
trend = "1.0"
trend-term = "1.0"
```

<sub><code>[ 02 // BUILD ]</code></sub>

## What you can build with it

### Interfaces

<img src="docs/images/gallery.webp" width="100%" alt="An interface in a terminal: a tree of planets beside tabs. Choosing Jupiter and Saturn changes a planet drawn live; a Charts tab shows bar and line charts; a drawer bounces in from the right; a quit dialog bounces in over everything">

[`trend-ui`](adapters/ui/) is an interface kit: menus, trees, tables, text fields, charts and
dialogs, all working with the mouse and the keyboard. Widgets share the screen with live
pictures (that planet is rendered every frame), and anything can slide, fade or bounce into
place.

```text
cargo run --release -p trend-ui --example gallery
```

### Whole applications

Two full programs live in [`apps/`](apps/). Each is its own workspace, built against the library
sitting beside it. Run either with `cargo run --release` in its folder.

<table>
<tr>
<td width="50%" valign="top">
<a href="apps/exploreminal/"><img src="docs/images/exploreminal.webp" width="100%" alt="A file explorer in a terminal showing folders and picture thumbnails. A picture is opened in a viewer, then the whole interface switches to a Windows 98 look, then to a glossy blue one, then back to dark"></a>

**[ExploreMinal](apps/exploreminal/)** is a file explorer with thumbnails and built-in viewers
for pictures, video and 3D models. It comes in three looks: dark, Windows 98 and Frutiger Aero.
</td>
<td width="50%" valign="top">
<a href="apps/beat/"><img src="docs/images/beat.webp" width="100%" alt="A music visualizer in a terminal: orange bars with falling peaks, then mirrored bars, then two waves, then the colours change to green and a settings drawer slides in from the right"></a>

**[TRend Beat](apps/beat/)** is a music visualizer. The picture never stops moving, and the
menus, drawers and motion over it are all the interface kit.
</td>
</tr>
</table>

### Your own pixels

<p align="center"><img src="docs/images/hud.webp" width="68%" alt="A cube turning over a checkered floor in a terminal, with a text panel in one corner and a round radar in the other"></p>

*The `hud_3d` example uses the core and nothing else: a small software renderer draws the cube,
a see-through radar is blended over it, and the panel is ordinary terminal text in the same
cells.*

Create a `Surface` the size of the terminal and draw RGBA pixels into it. You can set them by
hand, use the built-in `fill_rect`, `line`, `fill_circle` and `draw_image`, draw with `trend-3d`
and `trend-text`, or hand over a finished frame from your own renderer or a GPU read-back. Then
write `surface.present_bytes()` to the terminal. The surface works out what changed and sends
only that. [docs/usage.md](docs/usage.md) and
[docs/readback-recipes.md](docs/readback-recipes.md) go further.

### Pictures and video

Decode with the media crates and draw with `Renderer`, which fits, scales and letterboxes a
frame into cells. The test viewer is a complete example:

```text
cargo run -p trend-first-render -- tests/fixtures/media/ColorTest.png
cargo run -p trend-test-viewer -- tests/fixtures/media/ColorTest.gif
```

TRend's video path does not play sound. Each frame carries a timestamp, so you can keep
pictures in step with whatever plays your audio.

### From C, C++ or Python

`include/trend.h` is a small C ABI ([docs/ffi.md](docs/ffi.md)). The Python examples drive a
helper process over pipes ([docs/bridge-protocol.md](docs/bridge-protocol.md)).

<sub><code>[ 03 // LIVE ]</code></sub>

## See it live

<a href="https://toast-knight.github.io/TRend/"><img src="docs/images/live-consoles.png" width="100%" alt="Four of the website's live consoles: shiny and rough spheres in 3D, a fire effect, the interface kit's form, and scaled text in three fonts"></a>

You don't have to install anything to try it. [toast-knight.github.io/TRend](https://toast-knight.github.io/TRend/) runs the
library in your browser, built for WebAssembly. Every console on that page is TRend itself:
click into one to drive it, switch it between 24-bit, 256, 16 and mono colour, change how many
cells it uses, and zoom in until you can see the characters.

<a href="https://toast-knight.github.io/TRend/#studio"><img src="docs/images/ascii-studio.webp" width="100%" alt="One picture of a city at dusk in the ASCII Studio's twelve looks: white ASCII, coloured text, half blocks, sextants, Braille, newsprint dots, green phosphor, amber, 16 colours, a cyan blueprint, pink bars and a torn signal"></a>

The site also has the [ASCII Studio](https://toast-knight.github.io/TRend/#studio), an
image editor anyone can use. Open a picture and it comes back as characters, blocks or Braille
dots, in colour or one ink, and you save it as a PNG, plain text, ANSI text or a web page. It
is the same library behind a page of controls, it opens inside the site without stopping the
music, and the picture never leaves your browser.

<sub><code>[ 04 // CRATES ]</code></sub>

## The crates

Start with `trend` and `trend-term`. Add the others when you need them. All of them are on crates.io under the names below, with API documentation on docs.rs.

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
| [`trend-video`](adapters/video/) | Video frames from the system's own decoders: MP4 on Windows through Media Foundation, WebM and MKV on Linux through libvpx and OpenH264, and MP4, MKV, WebM and MOV on Android (most behind features) | platform decoders |
| [`trend-media`](adapters/media/) | One way to open any of the above, with seeking and preview sessions | the three decoders |
| [`trend-gpu`](adapters/gpu/) | Optional: the encoders, picture fitting and 3D on the graphics card, giving the same results as the CPU (see [CPU and GPU](docs/gpu.md)) | `wgpu` |

Nothing in the core depends on any other crate here, and you never need an optional crate to
use the core.

Sound is kept out of the suite on purpose. [`trend-audio`](adapters/audio/) is a basic adapter
for programs that want it (WAV files and tones, a small mixer, the system's output behind a
feature). It is not a member of the workspace, nothing here depends on it, and it is not on
crates.io yet.

The graphics card is optional in the same way. [`trend-gpu`](adapters/gpu/) does TRend's work
on the GPU through `wgpu` (Vulkan, Metal, DirectX 12 or OpenGL): the cell encoders, fitting
pictures and video frames to the terminal, and (with its `3d` feature) trend-3d's renderer. The
cells come out exactly as the CPU makes them, and the 3D pictures match to within a step of
rounding. A program can move between the CPU and the card while it runs; ExploreMinal and TRend
Beat do. It sits outside the workspace too, so the rest of TRend builds without `wgpu`, and the
CPU stays the default everywhere.

<sub><code>[ 05 // CELLS ]</code></sub>

## Cell encoders

A terminal cell is one character with two colours. An encoder decides how many pixels each
cell shows and which characters it uses to show them. More pixels a cell means a sharper
picture, at the cost of needing a newer font.

![The same golden ring drawn three times in the same small terminal: blocky in half blocks, sharper in quadrants, sharpest in sextants](docs/images/encoders.png)

*The same scene in the same 60 × 20 terminal with three encoders.*

| Encoder | Pixels per cell | Characters | Good for |
| --- | --- | --- | --- |
| `HalfBlock` | 1 × 2 | `▀` `▄` | Everything. It works in every Unicode terminal |
| `Quadrant` | 2 × 2 | quadrant blocks | Sharper pictures, two colours per cell |
| `Sextant` | 2 × 3 | Unicode 13 sextants | The most detail. It needs a recent font |
| `Braille` | 2 × 4 | Braille dots | Line art, plots, wireframes |
| `Density` | 1 × 1 | ` .:-=+*#%@` or shades | ASCII-only and monochrome terminals |

If you are not sure, use `HalfBlock`.

<sub><code>[ 06 // CPU + GPU ]</code></sub>

## CPU or GPU

TRend runs on the CPU, and that is the default everywhere. It needs no drivers, so it works over
SSH, in a browser and on machines without a usable graphics card, and a terminal's few thousand
cells take it a few milliseconds.

The graphics card is an option, for the same work and the same pictures:

| Work | CPU (default) | Graphics card (optional) |
| --- | --- | --- |
| Pixels into cells | every encoder | `trend-gpu`: exactly the same cells |
| Pictures and video frames fitted to the terminal | `Surface::encode_image` | `trend-gpu`: exactly the same cells |
| 3D models | `trend-3d` | `trend-gpu` with `3d`: the same picture, within a step of rounding |

On an RTX 3080 against an 8-core Core i7, the card draws 3D models 5 to 7.5 times faster than
trend-3d on all eight cores, and encodes large terminals (sextants at 400 × 120) up to 3.6 times
faster than one CPU thread. Each frame is a round trip of about 0.7 ms, though, so small
terminals and half blocks stay quicker on the CPU, and so does fitting full-size video, where
the CPU's threads win. A program can switch between the two while it runs, and falls back to
the CPU by itself if the card reports an error. ExploreMinal (Settings, Pictures, Drawing: CPU,
Auto or GPU) and TRend Beat (the look drawer) have the switch, and so does every console on the
website.

[CPU and GPU](docs/gpu.md) shows how to turn the card on in your own program, and how to measure
whether it helps on your machine. On Windows, `scripts\gpu-compare.bat` writes a report.

<sub><code>[ 07 // EXAMPLES ]</code></sub>

## Examples

Run these from the repository's root.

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

<sub><code>[ 08 // NEEDS ]</code></sub>

## Requirements

- Rust 1.88 or newer.
- A terminal that understands ANSI escape sequences, such as Windows Terminal or any modern
  Unix terminal.
- For video on Windows: Windows 10 or newer. On Linux, the optional video features need
  `pkg-config` and libvpx development files (and an OpenH264 runtime for `linux-h264`).
- Python 3.10 or newer, only for the Python examples.
- A graphics card with Vulkan, Metal, DirectX 12 or OpenGL, only for the optional `trend-gpu`.

<sub><code>[ 09 // DOCS ]</code></sub>

## Documentation

- [Getting started](docs/getting-started.md) and [usage](docs/usage.md)
- [Rust API reference and feature flags](docs/api.md)
- [Architecture: what TRend owns and what your program owns](docs/architecture.md)
- [C ABI](docs/ffi.md) and the [Python bridge protocol](docs/bridge-protocol.md)
- [CPU and GPU: what runs where, and turning the graphics card on](docs/gpu.md)
- [Benchmarks](docs/benchmarks.md) and [testing](docs/testing.md)
- [Windows](docs/platforms/windows.md), [Linux](docs/platforms/linux.md) and
  [Android](docs/platforms/android.md) notes
- [Project status and next work](docs/development-status.md)

<details>
<summary><b>Where things are in the repository</b></summary>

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

</details>

<details>
<summary><b>Build and check it yourself</b></summary>

```text
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all -- --check
```

Windows entry points live under `scripts/` (`build-windows.bat`, `test-windows.bat`,
`validate-repository.ps1`); packages are generated under `dist/`.

</details>

<sub><code>[ 10 // STATUS ]</code></sub>

## Status

TRend is at version 1.0 and follows semantic versioning: 1.x releases add things and fix bugs
without breaking code written for 1.0, and changes that would break it wait for 2.0.

The core and the image, animation and Windows video paths are covered by tests and have been
run on Windows and Linux. On Android, pictures, video and terminal output have been checked
on a real phone.
[docs/development-status.md](docs/development-status.md) lists what has been verified and what
has not.

<sub><code>[ 11 // LICENSE ]</code></sub>

## Contributing and license

Changes are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) first, and use
[SECURITY.md](SECURITY.md) to report a vulnerability.

TRend is licensed under the [Apache License 2.0](LICENSE). Third-party obligations are recorded
in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

<a href="https://toast-knight.github.io/TRend/"><img src="docs/images/quote.webp" width="100%" alt="On the website's last screen, a quote rises out of a row of skulls drawn in characters: We live our days to wander, and our wandering builds the days we live. We can build a better today... or Tomorrow. Toast Dev"></a>

<p align="center">
  <b>T O A S T &nbsp;//&nbsp; K N I G H T</b><br>
  <sub>The skull in these pictures is <a href="https://sketchfab.com/3d-models/realistic-skull-with-animation-f18b6609047d4183a4d7c72abca9e553">Realistic Skull With Animation</a> by Miguel Adão, licensed under <a href="https://creativecommons.org/licenses/by/4.0/">CC BY 4.0</a>.</sub>
</p>
