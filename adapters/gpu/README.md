# trend-gpu

Optional GPU encoders for TRend: pixels into cells on the graphics card, through
[`wgpu`](https://wgpu.rs) (Vulkan, Metal, DirectX 12, or OpenGL where those are missing).

TRend's encoders run on the CPU and are already quick. This crate runs the same encoders on the
GPU, for programs that want that work off the CPU or have very large frames. The cells are the
same either way: every rule (the colour-pair fitting, the transparency cases, every pixel layout)
is ported in the same integer arithmetic, and the tests check the two against each other cell
for cell.

- **`Gpu::new()`** finds the system's preferred graphics card. `Gpu::with_options(true)` accepts
  only a software adapter (Mesa's lavapipe, Windows' WARP), which is what tests use.
- **`GpuEncoder::new(gpu, GpuEncoding::Sextant)`** is a `trend::CellEncoder`, so it goes anywhere
  TRend's own encoders go. Half block, quadrant, sextant, Braille and density are all there. If
  the card stops answering it switches to the CPU encoder by itself and carries on.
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
cargo run --release --example compare
```

It times every encoder at three terminal sizes on both, and checks that the cells match.

## Notes

- This crate is not part of TRend's main workspace, so nothing else needs `wgpu` to build. Run its
  tests from this folder with `cargo test`. A machine with no adapter at all skips them with a
  note. On Linux, Mesa's software Vulkan driver (`mesa-vulkan-drivers`) is enough to run them.
- On Windows, if a build fails inside `wgpu-hal`'s DirectX 12 code with two different
  `ID3D12Device` types, another crate in the tree has pulled in an older `windows`. Run
  `cargo update -p gpu-allocator` and it will pick the matching one.
