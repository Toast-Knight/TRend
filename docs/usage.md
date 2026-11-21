# Using TRend

TRend can be used as a Rust rendering library, a C ABI, a media viewer, or a
subprocess bridge. The renderer never owns an application event loop, terminal
layout, input, audio, or playback policy.

## Draw your own pixels

For anything you draw yourself (a game, a visualisation, a 3D view, another renderer's
output), use a `Surface`. It owns a pixel buffer sized for the terminal and the encoder you
chose, encodes only the cells whose pixels changed, and gives you the bytes to write:

```rust
let mut surface = Surface::new(HalfBlock, viewport, capabilities)?;
surface.draw(|mut pixels, spec| {
    // pixels: RGBA rows, spec.width() x spec.height(); spec.pixel_aspect() is a pixel's shape
})?;
stdout.write_all(surface.present_bytes())?;
```

Inside `draw` you can write the bytes of each row yourself (`pixels.row_mut(y)`), or use the
shapes the pixel view provides. Colours are straight RGBA; anything with alpha below 255 is
blended over what is there; coordinates may run off the edges and are clipped:

```rust
surface.draw(|mut pixels, _spec| {
    pixels.clear([16, 18, 24, 255]);
    pixels.fill_rect(4, 4, 30, 12, [200, 60, 60, 255]);
    pixels.stroke_rect(2, 2, 34, 16, [255, 255, 255, 255]);
    pixels.line((0, 40), (79, 0), [255, 255, 255, 128]);
    pixels.fill_circle(60, 24, 10, [240, 200, 40, 255]);
    pixels.draw_image(sprite.as_view(), 10, 20);            // blended by its alpha
    pixels.draw_image_scaled(sprite.as_view(), 40, 20, 32, 32);
})?;
```

| To | Call |
| --- | --- |
| Replace every pixel | `clear(color)` |
| Read or draw one pixel | `get(x, y)`, `set(x, y, color)` |
| Fill or outline a rectangle | `fill_rect(x, y, width, height, color)`, `stroke_rect(..)` |
| Draw a line | `line((x0, y0), (x1, y1), color)` |
| Fill or outline a circle or ellipse | `fill_circle(x, y, radius, color)`, `stroke_circle(..)`, `fill_ellipse(x, y, radius_x, radius_y, color)`, `stroke_ellipse(..)` |
| Place a picture, or stretch one | `draw_image(view, x, y)`, `draw_image_scaled(view, x, y, width, height)` |
| Shrink a photograph or a screenshot | `draw_image_smooth(view, x, y, width, height)` |
| Load a picture to place | `trend_image::load("sprite.png")?`, then `.as_view()` |
| Write text in pixels | `trend_text::draw_text(..)` |

Pixels are close to square with `HalfBlock` and taller than wide with `Quadrant` and
`Sextant`; where roundness matters, give `fill_ellipse` an upright radius scaled by
`spec.pixel_aspect()` (the `shapes` example does).

The optional [`trend-term`](../adapters/term/README.md) crate supplies the terminal's size,
resize, keys and mouse, a frame clock, and restores the terminal when your program ends; its
`starter` example is the complete loop, and `Session::surface(HalfBlock)` makes the surface
above in one call. [`trend-3d`](../adapters/3d/README.md) and
[`trend-text`](../adapters/text/README.md) draw into the same pixels. To show frames from wgpu,
OpenGL or another engine without copying them, see
[readback-recipes.md](readback-recipes.md) and `examples/external-renderer`.

## Render a static image

The smallest complete Rust example loads an image file (PNG, JPEG, BMP or TIFF),
borrows its RGBA frame, renders a 40x12 `CellFrame`, and writes TrueColor ANSI:

```powershell
cargo run -p trend-first-render -- tests/fixtures/media/ColorTest.png
```

Its source is [examples/first-render/src/main.rs](../examples/first-render/src/main.rs).
The core sequence is:

1. Construct or decode RGBA8 pixels (`trend_image::load(path)` for a file).
2. Borrow them as a `PixelFrameView` (`image.as_view()`).
3. Render into a reusable `CellFrame` with `Renderer` and `RenderRequest`.
4. Reuse an `AnsiPresenter` to emit full then incremental terminal updates.

Applications should retain the `CellFrame` and `AnsiPresenter` across frames to
reuse allocations and incremental state.

## View media

Build and inspect the exact CLI contract:

```powershell
cargo build -p trend-test-viewer --release --all-features
.\target\release\trend-test-viewer.exe --help
```

Common commands on Windows are:

```powershell
.\target\release\trend-test-viewer.exe tests\fixtures\media\ColorTest.png
.\target\release\trend-test-viewer.exe --quality quality tests\fixtures\media\ColorTest.gif
.\target\release\trend-test-viewer.exe --probe 80x24 10 tests\fixtures\media\ColorTest.mp4
.\target\release\trend-test-viewer.exe --supports webp
```

On Linux, use `./target/release/trend-test-viewer` and forward-slash paths.
Format availability follows compiled Cargo features and platform codecs; query
it with `--supports` rather than assuming a backend exists.

## Render a positioned overlay

The official Windows example hosts the bridge and renders a GIF into a 15x15
region at the top-right of the current terminal:

```powershell
cargo build -p trend-python-tui-bridge --release
.\examples\terminal-overlay\play-top-right.bat
```

Pass a GIF path as the first argument. The PowerShell client demonstrates exact
byte framing, zero-byte incremental frames, terminal positioning, and clean
shutdown. See [bridge-protocol.md](bridge-protocol.md) before implementing
another host.

## Embed in Rust

TRend is not on crates.io yet. Depend on it from the repository, or by path when developing
alongside a checkout:

```toml
[dependencies]
trend = { git = "https://github.com/Toast-Knight/TRend" }
trend-image = { git = "https://github.com/Toast-Knight/TRend" }
# or: trend = { path = "../TRend" }
```

Use `trend-image` for PNG/JPEG/BMP/TIFF, `trend-animation` for GIF and optional
WebP, `trend-video` for platform video backends, or `trend-media` for one
codec-neutral source API. Detailed types and features are in [api.md](api.md),
and lifecycle boundaries are in [architecture.md](architecture.md).

## Embed from C or C++

Include `include/trend.h`, link the platform library, allocate at least
`viewport_width * viewport_height` `TrendCell` values, then call
`trend_render_rgba8` or `trend_render_rgba8_ex`. See [ffi.md](ffi.md) for ABI
rules and a minimal call shape.

## Use packaged binaries

Create a validated Windows package with:

```powershell
.\scripts\build-windows.bat
```

The output is `dist/windows`. Commands in its README are relative to that
directory. Linux and package contents are documented in [packaging.md](packaging.md).