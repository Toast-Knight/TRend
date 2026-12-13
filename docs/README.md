# TRend documentation

## Using TRend

- [Getting started](getting-started.md): install, first program, first picture.
- [Usage](usage.md): drawing your own pixels, showing media, embedding from Rust, C and Python.
- [Rust API reference](api.md): every public type and feature flag.
- [Architecture](architecture.md): what TRend owns and what your program owns.
- [CPU and GPU](gpu.md): what runs where, turning the graphics card on, and measuring it.
- [Read-back recipes](readback-recipes.md): handing frames from wgpu, OpenGL and CEF to TRend.
- [C ABI](ffi.md) and the [bridge protocol](bridge-protocol.md) used by the Python examples.
- Platform notes: [Windows](platforms/windows.md), [Linux](platforms/linux.md),
  [Android](platforms/android.md).

Each optional crate has its own README: [`trend-term`](../adapters/term/README.md),
[`trend-3d`](../adapters/3d/README.md), [`trend-text`](../adapters/text/README.md),
[`trend-ui`](../adapters/ui/README.md),
[`trend-video`](../adapters/video/README.md), [`trend-media`](../adapters/media/README.md),
[`trend-gpu`](../adapters/gpu/README.md).

## Working on TRend

- [Project status](development-status.md): what works, where it has been tested, and what
  comes next.
- [Testing](testing.md), [benchmarks](benchmarks.md), [packaging](packaging.md) and
  [releasing](releasing.md).
- [Changelog](../CHANGELOG.md).

## Design notes

- [C ABI version 2](design/ffi-v2-design.md): a proposal that is not built yet.
