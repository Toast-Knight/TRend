# The skull on the website

`skull.bin` is the skull used across the website (the top of the page, the intro, the background,
the falling skulls and the footer): **Realistic Skull With Animation** by Miguel Adão
(@theauditor), <https://sketchfab.com/3d-models/realistic-skull-with-animation-f18b6609047d4183a4d7c72abca9e553>,
licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).

Changes made here: the skull and its jaw were scaled and centred to the site's frame, simplified to
8,500 triangles for the skull and 2,000 for the jaw, given a hinge at the jaw's condyles, and given a
darkness per vertex (from ambient occlusion and from how far each point sits inside the skull's
outer shell), so that the eye sockets, the nose and the inside of the mouth come out black. The
textures are not used.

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
