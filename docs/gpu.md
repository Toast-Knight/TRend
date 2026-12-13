# CPU and GPU

TRend does all of its work on the CPU, and that is the default everywhere. The graphics card is
an option you can turn on, for the same work and the same pictures. This page says what runs
where, how to turn the card on, and how to tell whether it helps on your machine.

## What runs where

| Work | On the CPU (default) | On the graphics card (optional) |
| --- | --- | --- |
| Pixels into cells (every encoder) | `trend`'s encoders | `trend_gpu::GpuEncoder`: exactly the same cells |
| Fitting a picture or video frame to the terminal | `Surface::encode_image` | `GpuEncoder::encode_image`: exactly the same cells |
| 3D models | `trend_3d::Renderer` | `trend_gpu::GpuRenderer` (the `3d` feature): the same picture, within a step of rounding |
| Text, shapes, painting cells into pixels | `trend`, `trend-text` | CPU only |
| Decoding pictures and video | `trend-image`, `trend-video` | CPU, or the system's own decoders |
| Writing to the terminal | `trend-term` | CPU only |

On the CPU, the encoders and the 3D renderer can use several cores: the `Surface` methods
ending in `_parallel`, and `trend_3d::Renderer::with_threads`.

## Why the CPU is the default

- **It works everywhere:** over SSH, on machines with no usable graphics card, in a browser, with
  no drivers to install.
- **It is already quick:** a terminal holds a few thousand cells, and choosing characters for
  them takes a few milliseconds.
- **The card has a toll:** each frame is a round trip. The pixels go to the card and the cells
  come back, which costs a fraction of a millisecond whatever the frame. For small frames that
  toll is most of the work.

The card helps most with 3D, and with encoding large frames. Measured numbers are below.

## Turning the card on

The card lives in its own crate, [`trend-gpu`](../adapters/gpu/README.md), so nothing else in
TRend needs `wgpu` to build. It is not on crates.io yet; use it from the repository.

```toml
[dependencies]
trend-gpu = { git = "https://github.com/Toast-Knight/TRend", features = ["3d"] }
```

### An encoder on the card

`GpuEncoder` is a `trend::CellEncoder`, so it goes anywhere TRend's own encoders go.

```rust
use trend_gpu::{Gpu, GpuEncoder, GpuEncoding};

let gpu = Gpu::new()?;                                   // the system's preferred card
let encoder = GpuEncoder::new(gpu, GpuEncoding::Sextant);
let mut surface = trend::Surface::new(encoder, viewport, capabilities)?;
```

### A switch the program keeps

`Switchable` follows an `Arc<AtomicBool>`: on, the card; off, or with no card, the CPU. Flip it
from a setting while the program runs. Nothing has to be rebuilt, because the cells are the same
either way.

```rust
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use trend_gpu::{GpuEncoding, Switchable};

let on = Arc::new(AtomicBool::new(false));               // the CPU to start with
let encoder = Switchable::new(GpuEncoding::Sextant, Arc::clone(&on));
// Later, from a setting:
on.store(true, Ordering::Relaxed);
println!("{}", encoder.drawn_by());                      // "GPU: <the card's name>"
```

### Pictures and video

`encode_image` sends a frame up once, at its own size, and brings back only the cells, so the CPU
never resizes it.

```rust
let image = trend::ImageSource::new(frame).with_sampling(trend::SamplingFilter::Area);
encoder.encode_image(&image, surface.spec(), surface.cells_mut())?;
```

### 3D

`GpuRenderer` takes the same call as `trend_3d::Renderer`.

```rust
let mut renderer = trend_gpu::GpuRenderer::new(gpu);
surface.draw(|pixels, spec| {
    renderer.render(&mesh, &camera, &style, pixels, spec.pixel_aspect());
})?;
```

A mesh is sent to the card once and kept while it stays the same mesh. After changing a mesh's
contents in place, call `renderer.forget_mesh()`. If only some triangles move or change colour
(figures walking about a world, say) and the mesh keeps its size and materials,
`renderer.update_triangles(&mesh, range)` sends just those.

## The same pictures

- **Encoders and fitting:** every rule is ported in the same integer arithmetic, so the cells
  are identical. The tests compare the two cell for cell: every encoder, every pixel layout,
  every resizing filter, fits, zooms, mattes and see-through pictures. The one sample the card
  can't give exactly (bilinear over see-through pixels) is made on the CPU for that frame.
- **3D:** the card rasterizes and rounds in its own way, so a few pixels can differ by a step or
  two. In the tests at most 0.01% of pixels differ by more than 12 levels. Where several
  see-through surfaces overlap, the card blends them in drawing order, where trend-3d shows the
  nearest one.

## When the card fails

If the card reports an error, everything made from it goes back to the CPU and carries on.
`gpu.has_failed()` says whether that happened and `gpu.error()` says what the card reported.
With no card at all, `Gpu::new()` returns an error and `Switchable` simply stays on the CPU.

## In the apps and on the website

- **ExploreMinal:** Settings, Pictures, Drawing. **CPU** draws everything on the CPU. **Auto**
  puts the 3D model viewer and large frames on the card, where it measured quicker, and keeps
  photos and video on the CPU's threads. **GPU** puts photos and video on the card too. Folder
  thumbnails stay on the CPU.
- **TRend Beat:** "Draw on the GPU" in the look drawer, for windows of about 10,000 cells and
  more.
- **The website:** every console's bar, and the ASCII Studio, have a CPU / GPU choice. There
  TRend still picks every character on the CPU, in WebAssembly, and WebGL 2 paints them.

## Measured

On Windows 11 with an 11th-generation Core i7 (8 cores, 16 threads) and an NVIDIA GeForce RTX
3080, through Vulkan. Each time is the median of several runs; every result matched the CPU's.

**3D models.** A textured model with reflections, 45,120 triangles, against trend-3d on 8 threads:

| Pixels | CPU, 8 threads | GPU | |
| --- | --- | --- | --- |
| 480 × 268 | 4.98 ms | 0.96 ms | GPU 5.2× faster |
| 960 × 540 | 10.36 ms | 1.38 ms | GPU 7.5× faster |

**Pixels into cells.** Against one CPU thread. A trip to the card costs about 0.7 ms whatever the
frame, so the card wins once a frame has enough cells:

| Encoder | 120 × 34 (4,080 cells) | 240 × 67 (16,080) | 400 × 120 (48,000) |
| --- | --- | --- | --- |
| Half block | CPU 0.01 ms, GPU 0.86 ms | CPU 0.02, GPU 0.74 | CPU 0.06, GPU 0.94 |
| Quadrant | CPU 0.18, GPU 0.72 | CPU 0.77, GPU 0.92 | CPU 1.98, GPU 1.07 |
| Sextant | CPU 0.28, GPU 0.66 | CPU 1.11, GPU 0.79 | CPU 3.22, GPU 1.21 |
| Braille | CPU 0.38, GPU 0.73 | CPU 1.43, GPU 0.87 | CPU 4.41, GPU 1.24 |

Half blocks are so quick on the CPU that the card never catches up. `Switchable` uses these
crossovers: it sends a frame to the card only from about 20,000 cells for quadrants, 10,000 for
sextants and 9,000 for Braille, and never for half blocks or density.
`GpuEncoding::worth_the_card_from` gives the numbers, and `with_cpu_below` sets your own.

**Video.** A 1920 × 1080 frame fitted to 240 × 67 sextant cells:

| Filter | CPU, 1 thread | CPU, 8 threads | GPU |
| --- | --- | --- | --- |
| Nearest | 1.68 ms | 1.12 ms | 3.56 ms |
| Bilinear | 1.94 ms | 1.14 ms | 3.77 ms |
| Area | 6.05 ms | 1.91 ms | 3.32 ms |

Sending a full-size frame to the card costs more than the CPU's threads take to fit it, so for
video the threaded CPU path is the quicker one on this machine. That is why ExploreMinal's
**Auto** keeps photos and video on the CPU. These numbers were taken before packed frames went
up without an extra copy, so the GPU column should now be somewhat lower.

## Is it faster on your machine?

That depends on the card, the driver and the frame, so measure it. From the repository's root:

```text
cd adapters/gpu
cargo run --release --all-features --example compare
```

On Windows, `scripts\gpu-compare.bat` builds and runs the same comparison and saves it, with the
machine's processor, memory and graphics card, as `gpu-compare-report.txt` in the repository's
root folder. The report times every encoder at three terminal sizes, a 1080p video frame with
each resizing filter, and a 3D model at two sizes, each on the CPU and on the card, and checks
that the results match.

A software adapter (Mesa's lavapipe, Windows' WARP) runs on the CPU, so it is always slower than
the CPU path. The report says when the adapter is a software one.
