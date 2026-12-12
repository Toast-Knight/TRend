# trend-animation

Animation decoding for [TRend](https://github.com/Toast-Knight/TRend): GIF to straight RGBA
frames on a timeline, with animated WebP behind the `webp` feature.

```rust
use std::time::Duration;
use trend_animation::{DecodeLimits, decode_gif};

let bytes = std::fs::read("clip.gif")?;
let animation = decode_gif(&bytes, DecodeLimits::default(), Duration::ZERO)?;
println!("{} frames", animation.frame_count());
let first = animation.frame_at(0)?;
```

- `decode_gif` and `decode_webp` decode every frame up front.
- `decode_gif_streaming` and `decode_webp_streaming` decode frames as they are asked for, which
  suits long animations.
- Each animation carries a timeline: ask it which frame is due at a given moment on your own
  clock, and seek by frame.
- **Bounded.** `DecodeLimits` caps the size, the number of frames and the memory used, so a
  hostile or broken file fails with an error instead of exhausting memory.

For still pictures see `trend-image`; to open any picture, animation or video the same way see
`trend-media`.
