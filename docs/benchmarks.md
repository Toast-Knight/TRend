# Benchmarks

How TRend's speed is measured, what the numbers are, and what they showed.

## Running them

| Example | Measures |
| --- | --- |
| `examples/frame_budget.rs` | Whole frames against a 30 FPS budget, stage by stage, for every encoder, with bytes, output rate and allocations counted. |
| `examples/workload_benchmark.rs` | Realistic workloads, timed stage by stage (see the table below). |
| `examples/render_benchmark.rs` | `Renderer` against the staged pipeline on one 1920×1080 image. |
| `adapters/gpu/examples/compare.rs` | The CPU against the graphics card: every encoder, a 1080p video frame, a 3D model. See [CPU and GPU](gpu.md). |

```text
cargo run --release --example frame_budget -- [frames] [--colors truecolor|256|16] [--compact]
cargo run --release --example workload_benchmark -- [frames]
cargo run --release --example render_benchmark -- [iterations]
```

`workload_benchmark` scenes:

| Scene | What it models |
| --- | --- |
| `photo` | A static 1920×1080 photograph with grain, resampled every frame (Nearest, Bilinear, Area) |
| `pan` | The same photo zoomed and panned, like video: most cells change every frame |
| `plasma` | A procedural effect drawn natively at the encoder's resolution: every cell changes |
| `ui` | A mostly static interface with one small moving sprite |
| `readback` | A BGRA, bottom-up, premultiplied, 256-byte-aligned frame: zero-copy encode vs resampling at 1:1 |
| `bands` | Area resampling whole, in 8-row bands, and in four host-thread bands |
| `output` | Output options on frames where everything changes (truecolor and 256 colors) |
| `surface` | `Surface` against the same steps by hand, and a mostly static UI presented as full frames or as damage regions |

Its stages are `source` (resampling, or the program's own drawing), `encode`, `diff` (presenting
an unchanged frame: the scan alone) and `present` (the scan plus writing ANSI). Each row also
reports bytes per frame. Terminal sizes are 80×24, 120×40, 200×60 and 320×90 cells.

## How these numbers were taken

- A Linux x64 machine with 2 vCPUs (Xeon, 2.1 GHz), release builds at the repository's
  `opt-level = "s"` unless a table says otherwise.
- Medians, best of two runs of 30 frames for `frame_budget`.
- Single rows move by 10 to 15% between runs on that machine. Byte counts are exact and
  repeatable.
- The numbers cover TRend's own work. The time a terminal takes to draw the bytes is not
  included (see [What is not measured](#what-is-not-measured)).

Absolute numbers will differ on your machine. Which stage dominates should not.

## The 30 FPS budget

`frame_budget` runs these workloads at 200×60 and 320×90 cells with every encoder, and compares
each frame with 33.3 ms:

| Workload | What it models | Stages |
| --- | --- | --- |
| `video` | A 1920×1080 frame, `Cover`, Bilinear, zoomed 115% and panned every frame | resample, encode, present |
| `photo 1st` | A static 1920×1080 photo, Area filter: the first frame | resample, encode, present |
| `photo` | The same photo on later frames: nothing changes | present (diff only) |
| `scene3d` | The application draws a 3D-like scene into `Surface` pixels | app, encode, present |
| `readback` | The same scene as a BGRA, bottom-up, premultiplied, 256-byte-aligned GPU readback, read in place by `encode_from` | app, encode, present |

"TRend" is resample + encode + present: the part the library owns. The program's own drawing
and the terminal's write are left out.

| Workload | Cells | Encoder | Resample | Encode | Present | TRend | Of 33.3 ms | Bytes/frame | At 30 fps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| video | 200×60 | HalfBlock | 517 | 22 | 484 | 1024 | 3.1% | 433,202 | 13.0 MB/s |
| video | 200×60 | Quadrant | 1017 | 1516 | 496 | 3030 | 9.1% | 440,508 | 13.2 MB/s |
| video | 200×60 | Sextant | 1541 | 2183 | 528 | 4255 | 12.8% | 453,692 | 13.6 MB/s |
| video | 200×60 | Braille | 2056 | 3193 | 517 | 5766 | 17.3% | 439,169 | 13.2 MB/s |
| video | 200×60 | Density | 254 | 26 | 99 | 379 | 1.1% | 12,762 | 0.4 MB/s |
| video | 320×90 | HalfBlock | 1244 | 53 | 1176 | 2472 | 7.4% | 1,036,524 | 31.1 MB/s |
| video | 320×90 | Quadrant | 2465 | 3669 | 1193 | 7327 | 22.0% | 1,051,128 | 31.5 MB/s |
| video | 320×90 | Sextant | 3711 | 5208 | 1225 | 10144 | 30.4% | 1,082,238 | 32.5 MB/s |
| video | 320×90 | Braille | 4993 | 7715 | 1259 | 14059 | 42.2% | 1,050,216 | 31.5 MB/s |
| video | 320×90 | Density | 616 | 62 | 248 | 927 | 2.8% | 30,966 | 0.9 MB/s |
| scene3d | 200×60 | HalfBlock | — | 22 | 139 | 161 | 0.5% | 68,428 | 2.1 MB/s |
| scene3d | 200×60 | Braille | — | 1988 | 193 | 2181 | 6.5% | 107,805 | 3.2 MB/s |
| scene3d | 320×90 | Braille | — | 4677 | 453 | 5132 | 15.4% | 242,058 | 7.3 MB/s |
| readback | 200×60 | HalfBlock | — | 54 | 137 | 191 | 0.6% | 68,428 | 2.1 MB/s |
| readback | 200×60 | Braille | — | 2070 | 198 | 2269 | 6.8% | 107,805 | 3.2 MB/s |
| readback | 320×90 | Braille | — | 4926 | 445 | 5387 | 16.2% | 242,058 | 7.3 MB/s |
| photo 1st | 200×60 | HalfBlock | 4567 | — | 490 | 5058 | 15.2% | 345,816 | once |
| photo 1st | 320×90 | Braille | 18405 | — | 1199 | 19820 | 59.5% | 1,010,212 | once |
| photo, later frames | any | any | — | — | 37–91 | 37–91 | 0.1–0.3% | 0 | — |

Times are in microseconds per frame, in truecolor. No workload allocates per frame.

- **Every encoder fits the budget at both sizes**, with at least 57% of the frame left for the
  program and the terminal. The most expensive steady case is Braille video at 320×90, at
  14.1 ms.
- **Resampling and block fitting dominate video.** With Quadrant, Sextant and Braille, encoding
  is 40 to 55% of TRend's time and resampling 30 to 40%. HalfBlock and Density spend almost
  nothing encoding.
- **For full-motion truecolor video the limit is likely to be bytes, not CPU:** 13 MB/s at
  200×60 and 31 to 33 MB/s at 320×90. Whether a terminal keeps up with that depends on the
  terminal. Flat-shaded 3D scenes write 2 to 7 MB/s.
- **Reading another renderer's layout in place is cheap.** `readback` (BGRA, bottom-up,
  premultiplied, padded) costs 30 to 255 µs more per frame than `scene3d`.
- **Area sampling on a large still image costs one frame, once:** up to 18 ms at 320×90 Braille,
  then 0.1 to 0.3% per unchanged frame. A program showing a still image should encode it once.

### Faster resampling since that table

Resampling was reworked after the table above was taken (rows are read once and column
positions are stepped without dividing). The output is identical. The same benchmark, before
and after, in TRend µs per frame:

| Workload | Cells | Encoder | Resample | TRend | Change |
| --- | --- | --- | --- | --- | --- |
| video | 200×60 | HalfBlock | 520 → 234 | 1026 → 752 | −27% |
| video | 200×60 | Sextant | 1544 → 684 | 4230 → 3408 | −19% |
| video | 320×90 | Quadrant | 2449 → 1053 | 7296 → 5748 | −21% |
| video | 320×90 | Braille | 4970 → 2210 | 13894 → 11147 | −20% |
| video | 320×90 | Density | 617 → 268 | 927 → 574 | −38% |
| photo 1st | 320×90 | Sextant | 14345 → 11143 | 15534 → 12338 | −21% |
| readback | 320×90 | Sextant | — | 4125 → 3719 | −10% |
| readback | 200×60 | HalfBlock | — | 192 → 193 | +1% (noise) |

Every other row is within −38% to +5%; the positive ones are noise on paths that did not
change.

## Large terminals and real renderer frames

Frames captured from a WebGL renderer (640×480, RGBA8, bottom-up; a dark 3D scene) and fed to
`Surface`, before and after the same resampling work. Medians in milliseconds, built at
`opt-level = 3`:

| Size | Encoder | Filter | Resample | Encode | Present | Total |
| --- | --- | --- | --- | --- | --- | --- |
| 200×60 | HalfBlock | Area | 2.15 → 0.72 | 0.02 | 0.23 | 2.40 → 0.96 |
| 200×60 | Quadrant | Area | 2.65 → 1.00 | 0.57 → 0.38 | 0.24 | 3.46 → 1.62 |
| 200×60 | Sextant | Area | 3.83 → 1.61 | 0.95 → 0.73 | 0.25 | 5.03 → 2.62 |
| 400×120 | HalfBlock | Area | 3.62 → 1.38 | 0.07 | 0.89 → 0.84 | 4.58 → 2.29 |
| 400×120 | Quadrant | Area | 8.30 → 1.51 | 2.32 → 1.53 | 0.89 | 11.51 → 3.96 |
| 400×120 | Quadrant | Bilinear | 4.34 → 1.38 | 2.34 → 1.51 | 0.88 | 7.56 → 3.77 |
| 400×120 | Sextant | Area | 12.37 → 2.01 | 3.66 → 2.61 | 0.90 → 0.87 | 16.93 → 5.49 |
| 400×120 | Sextant | Bilinear | 6.87 → 2.02 | 3.70 → 2.63 | 0.89 | 11.46 → 5.53 |

Area sampling now costs the same as Bilinear at these sizes, so the higher-quality filter stays
the default.

`Surface::encode_image_parallel` splits resampling and encoding into bands on scoped threads,
with identical output. On the 2-vCPU machine the whole path at 400×120 went from 5.68 to
3.72 ms for Sextant, from 3.83 to 2.72 for Quadrant, and from 2.35 to 1.83 for HalfBlock.
Resampling and encoding scale with cores; presentation (about 0.9 ms at 400×120) does not.

A program can go further by overlapping the stages: read back the next frame while TRend
encodes this one, and write the previous frame's bytes on another thread. The frame time is then
the slowest stage, not the sum.

## `opt-level = "s"` or `opt-level = 3`

The same code built both ways, best of two:

| Workload | Cells | Encoder | Encode s → 3 | TRend s → 3 | Change |
| --- | --- | --- | --- | --- | --- |
| video | 200×60 | HalfBlock | 22 → 18 | 1024 → 1034 | +1% (noise) |
| video | 200×60 | Quadrant | 1516 → 924 | 3030 → 2432 | −20% |
| video | 200×60 | Sextant | 2183 → 1666 | 4255 → 3668 | −14% |
| video | 200×60 | Braille | 3193 → 2511 | 5766 → 5007 | −13% |
| scene3d | 200×60 | Quadrant | 1323 → 685 | 1485 → 853 | −43% |
| readback | 200×60 | Sextant | 1527 → 1038 | 1718 → 1237 | −28% |
| readback | 200×60 | Braille | 2070 → 1406 | 2269 → 1612 | −29% |
| video | 320×90 | Braille | 7715 → 6030 | 14059 → 12001 | −15% |
| readback | 320×90 | Braille | 4926 → 3374 | 5387 → 3845 | −29% |
| scene3d | 320×90 | Density | 61 → 91 | 191 → 223 | +17% |

| Artifact | `"s"` | `3` | Change |
| --- | --- | --- | --- |
| `libtrend.so` (C ABI) | 319,520 B | 320,872 B | +0.4% |
| `trend-ui-lab` | 317,560 B | 331,504 B | +4% |
| `trend-test-viewer` | 1,236,488 B | 1,463,160 B | +18% |

Level 3 makes the block encoders 13 to 43% faster per frame, leaves HalfBlock and resampling
unchanged, and makes Density's tiny encode a little slower. The size cost is negligible for the
library and 18% for the media viewer, which links codecs. The repository's profile stays at
`"s"`; `opt-level = 3` is a good choice for anything that leans on the block encoders. Programs
that depend on TRend as a crate use their own profile anyway.

## Compact indexed colours

`OutputOptions::compact_indexed_colors` skips colour sequences that would not change what is on
screen. Present time in µs and bytes per frame, default → compact:

| Workload | Cells | Encoder | 256: bytes | 256: CPU | 16: bytes | 16: CPU |
| --- | --- | --- | --- | --- | --- | --- |
| video | 200×60 | HalfBlock | 280,382 → 73,805 (3.8×) | 419 → 259 | 156,398 → 57,366 (2.7×) | 960 → 843 |
| video | 200×60 | Braille | 283,746 → 73,285 (3.9×) | 442 → 249 | 158,094 → 56,462 (2.8×) | 943 → 855 |
| scene3d | 200×60 | Sextant | 69,103 → 33,308 (2.1×) | 175 → 147 | 43,484 → 25,052 (1.7×) | 282 → 266 |
| readback | 200×60 | Braille | 74,834 → 34,915 (2.1×) | 184 → 154 | 45,380 → 25,301 (1.8×) | 312 → 297 |
| video | 320×90 | Sextant | 708,729 → 203,516 (3.5×) | 1056 → 626 | 406,606 → 163,727 (2.5×) | 2358 → 2066 |
| scene3d | 320×90 | Braille | 168,632 → 76,757 (2.2×) | 421 → 350 | 103,040 → 58,429 (1.8×) | 693 → 665 |

Across all block-encoder workloads, 256 colours come out 2.1 to 5.4 times smaller with 9 to 57%
less CPU, and 16 colours 1.7 to 3.4 times smaller with 3 to 15% less CPU. Density output has no
colour changes to skip and is unchanged. [api.md](api.md#ansi-presentation) explains why this
is opt-in.

The default 16-colour path costs about twice the 256-colour one (960 against 419 µs for 200×60
video), because it searches for the nearest of 16 colours. At 7% of the budget in the worst
case, and with 16-colour terminals rare, it has been left alone.

## What the measurements showed

- **Presentation used to be dominated by formatting, not comparing.** `write!` and `core::fmt`
  were about 60% of the instructions when presenting a frame where everything changed.
  Hand-assembled escape sequences with identical bytes cut that CPU by 3.5 to 4.6 times.
- **Bytes, not CPU, are the real-time limit.** In a truecolor frame where everything changes,
  92% of the bytes are colour sequences and cursor moves are 0.1%. 256-colour output is 37%
  smaller than truecolor. Bigger savings need lossy choices, such as a colour tolerance.
- **Area sampling is bound by memory, not arithmetic.** It reads every source pixel once. For
  still images the remedy is to render once and reuse the cells.
- **Nearest and Bilinear were bound by division.** Exact shortcuts removed it, and property
  tests prove the shortcuts give the same pixels.
- **Extra threads help a little on two cores.** With a memory-bound filter, four-thread Area
  bands gain about 25% there.

## What is not measured

- **The terminal.** These runs write to a pipe. The `external-renderer` example times
  `write_all` + `flush` per frame (0.04 ms for 9 KB on a pipe); run it in real terminals at
  200×60 and 320×90 to find the limit the output-rate figures point at.
- **Other CPUs.** Everything here is from 2 vCPUs of a 2.1 GHz Xeon.
