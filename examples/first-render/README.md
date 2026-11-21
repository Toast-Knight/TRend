# First render

This is the smallest complete image-to-terminal pipeline in the repository. It takes a PNG,
JPEG, BMP or TIFF file:

```text
file -> trend_image::load -> PixelFrameView -> Renderer -> CellFrame -> AnsiPresenter -> stdout
```

From the repository root:

```powershell
cargo run -p trend-first-render -- "tests\fixtures\media\ColorTest.png"
```

The example uses a fixed 40x12 terminal viewport and TrueColor output so the
data flow remains visible without application-level terminal management.