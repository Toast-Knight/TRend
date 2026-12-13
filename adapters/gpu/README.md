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
  `forget_mesh`, or `update_triangles` to send just the triangles that moved.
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

On an RTX 3080 against an 8-core Core i7 (all of it in [CPU and GPU](../../docs/gpu.md#measured)):

- **3D:** 5.2 to 7.5 times faster than trend-3d on eight threads.
- **Encoding:** about 0.7 ms a frame, whatever the size, so the card wins once a frame has
  enough cells: sextants at 400 × 120 are 2.7 times faster than one CPU thread, Braille 3.6
  times. Half blocks never gain, and `Switchable` keeps small frames on the CPU by itself (see
  `GpuEncoding::worth_the_card_from`).
- **Fitting full-size video:** slower than the CPU's threads (3.3 to 3.8 ms against 1.1 to
  1.9 ms for a 1080p frame), because the whole frame has to go to the card.

To see the numbers on your own machine:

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
