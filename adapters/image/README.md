# trend-image

Image decoding for [TRend](https://github.com/Toast-Knight/TRend): PNG, JPEG, BMP and TIFF to
straight RGBA pixels, with WebP behind the `webp` feature.

```rust
let image = trend_image::load("picture.png")?;
println!("{} x {}", image.width(), image.height());
let view = image.as_view(); // draw it into a surface, or fit it with `trend::ImageSource`
```

- `load(path)` and `decode(bytes, limits)` recognise the format from the file's first bytes.
- `decode_png`, `decode_jpeg`, `decode_bmp`, `decode_tiff` and `decode_webp` decode one known
  format.
- **Bounded.** `DecodeLimits` caps the width, height, pixel count and decoded bytes, and the
  limits are checked before anything large is allocated, so a hostile or broken file fails with
  an error instead of exhausting memory.

For animated GIF and WebP see `trend-animation`; to open any picture, animation or video the
same way see `trend-media`.
