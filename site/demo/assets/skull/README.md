# The skull on the website

`skull.bin` is the skull at the top of the website: the *Human Skull – Range of Motion of the
Jaw bone* model, as prepared by Toast Knight's glyph skull project (the front-facing skull, with
its jaw hinged), simplified to 7,000 triangles for the skull and 1,800 for the jaw. Each vertex
also carries how dark it is, so that the eye sockets, the nose and the inside of the mouth come
out black.

Source and licence of the original model: **to be confirmed before this is published.**

## Format

Little endian. `TSK1`, then the skull and then the jaw, each as:

| Bytes | What |
|---|---|
| 4 | vertex count, `u32` |
| 4 | triangle count, `u32` |
| 12 | the smallest corner of the box around it, three `f32` |
| 12 | the box's size, three `f32` |
| 6 a vertex | its position, three `i16`: `smallest + (value + 32768) / 65535 * size` |
| 1 a vertex | how dark it is, 0 bone to 255 black |
| 6 a triangle | its corners, three `u16` |

Then the jaw's hinge, three `f32`. `site/demo/src/scenes/skull.rs` reads it.
