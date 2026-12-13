# trend-gpu

TRend's work on the graphics card, through [`wgpu`](https://wgpu.rs) (Vulkan, Metal, DirectX 12,
or OpenGL where those are missing): pixels into cells, pictures and video frames fitted to the
terminal, and trend-3d's renderer. It is optional. TRend runs on the CPU by default and is
already quick; this is for programs that want the work off the CPU, or have very large frames.

The cells are the same either way: every rule (the colour-pair fitting, the transparency cases,
every pixel layout, every resizing filter) is ported in the same integer arithmetic, and the
tests check the two against each other cell for cell.

- **`Gpu::new()`** finds the system's preferred graphics card. If the card ever reports an
  error, everything made from it goes back to the CPU, and `gpu.error()` says what happened. `Gpu::with_options(true)` accepts
  only a software adapter (Mesa's lavapipe, Windows' WARP), which is what tests use.
- **`GpuEncoder::new(gpu, GpuEncoding::Sextant)`** is a `trend::CellEncoder`, so it goes anywhere
  TRend's own encoders go. Half block, quadrant, sextant, Braille and density are all there. If
  the card stops answering it switches to the CPU encoder by itself and carries on.
- **`encoder.encode_image(&image, spec, cells)`** fits a picture or a video frame to the
  terminal on the card too, so the frame goes up once at its own size and only the cells come
  back. The cells are exactly those of `Surface::encode_image`. The rare sample the card can't
  give exactly (bilinear over see-through pixels) is made on the CPU for that frame.
- **`GpuRenderer`** (the `3d` feature) is trend-3d's renderer on the card, as a drop-in for
  `trend_3d::Renderer`: the same `render` call, lighting, materials and textures, surroundings,
  fog, edges and wireframe. Its pictures match trend-3d's to within a step of rounding on a few
  pixels; see-through surfaces are blended in drawing order, where trend-3d keeps the nearest.
  A mesh is sent once and kept while it stays the same; after editing one in place, call
  `forget_mesh`.
- **`Switchable::new(encoding, switch)`** follows an `Arc<AtomicBool>` the program keeps: on, the
  shared card; off, or with no card, the CPU. Nothing has to be rebuilt when it flips.
  `drawn_by()` says which is drawing, for a status line.

```rust
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use trend_gpu::{GpuEncoding, Switchable};

let on = Arc::new(AtomicBool::new(false));
let encoder = Switchable::new(GpuEncoding::Sextant, Arc::clone(&on));
// Hand `encoder` to a Surface or trend-ui's App, then flip it from a setting:
on.store(true, Ordering::Relaxed);
```

## Is it faster?

It depends on the card and on the frame. Each frame is a round trip: the pixels go to the card
and the cells come back, which costs a fraction of a millisecond on a real GPU. Choosing
characters for a few thousand cells takes about that long on the CPU too, so small frames gain
nothing and `Switchable` keeps frames under 2,000 cells on the CPU. The bigger the frame, the more
the card helps. To see the numbers on your own machine:

```text
cargo run --release --all-features --example compare
```

It times every encoder at three terminal sizes, a 1080p video frame with each resizing filter
and a 3D model at two sizes, on the CPU and on the card, and checks that the results match. On
Windows, `scripts\gpu-compare.bat` in the repository runs it and saves the report, with the
machine's processor, memory and graphics card, as `gpu-compare-report.txt`.

[CPU and GPU](../../docs/gpu.md) in the repository's docs has the whole picture: what runs where,
how to turn the card on, and what to expect.

## Notes

- This crate is not part of TRend's main workspace, so nothing else needs `wgpu` to build. Run its
  tests from this folder with `cargo test --all-features`. A machine with no adapter at all skips them with a
  note. On Linux, Mesa's software Vulkan driver (`mesa-vulkan-drivers`) is enough to run them.
- On Windows, if a build fails inside `wgpu-hal`'s DirectX 12 code with two different
  `ID3D12Device` types, another crate in the tree has pulled in an older `windows`. Run
  `cargo update -p gpu-allocator` and it will pick the matching one.
