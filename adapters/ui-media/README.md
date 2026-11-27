# trend-ui-media

Thumbnails and render zones for [`trend-ui`](../ui/). `trend-ui` draws the pixels it is handed;
this crate gets them, with TRend's other adapters: it decodes pictures off the main thread and
keeps them ready, and it gives a rectangle of the layout over to an image, a 3D model, an
animation or a video, mouse included.

It is a crate of its own so that a program with only buttons and lists does not carry image,
video and 3D code.

![Thumbnails of a folder on the left; on the right a 3D model being turned](../../docs/images/ui-media-browse.png)

*The `browse` example: `cargo run --release -p trend-ui-media --example browse -- FOLDER`.*

## Thumbnails

```rust
use std::path::PathBuf;
use trend_ui::prelude::*;
use trend_ui_media::{MediaUi, Thumbnails};

fn main() -> Result<(), AppError> {
    let files: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    let mut thumbs = Thumbnails::files(2); // two background threads
    let mut grid = GridState::default();
    App::new().title("Pictures").run(|ui| {
        let area = ui.area();
        ui.grid(area, "files", files.len(), (20, 6), &mut grid, |ui, index, spot, _| {
            ui.thumbnail(spot, &mut thumbs, &files[index], Fit::Cover);
        });
        if ui.pressed(Key::Esc) { Flow::Quit } else { Flow::Continue }
    })
}
```

`ui.thumbnail(rect, &mut thumbs, &key, fit)` asks for the picture the first time it is drawn,
shows a placeholder until it arrives, and then draws it. It works in a grid cell, a list row, or
anywhere else. It returns `ThumbState::Loading`, `Ready` or `Failed`.

- **The key** is whatever names a picture in your program: a path, an id, a URL.
- **The loader** turns a key into pixels on a background thread, so it may read files or wait
  on a network: `Thumbnails::new(workers, |key| ..)`. `Thumbnails::files(workers)` is ready
  made for paths: images, and the first frame of animations and videos.
- **Or hand pictures over yourself** with `put(key, pixels)` or `put_bytes(key, &png_or_jpeg)`,
  for a program that already fetches them its own way.
- **Memory** is bounded (`with_limit`, 96 MB unless set). Pictures are kept no larger than 512
  pixels on their longer side; each is scaled once for every size it is drawn at, and those
  copies are kept too. When the limit is passed, what was drawn longest ago goes, and loads
  again if it is drawn again.
- **Order:** what was asked for last loads first, and no more than 256 requests wait, so a
  long list scrolled quickly loads what is in view rather than what went past.
- **A program that only draws when something happens** should keep drawing while
  `thumbs.pending() > 0`; `thumbs.poll()` says whether anything arrived.

## Zones

Each is a rectangle that shows one thing and handles the mouse over it. Bring the trait into
scope with `use trend_ui_media::MediaUi;`.

| Zone | Shows | The mouse |
| --- | --- | --- |
| `ui.image_view(rect, name, pixels, &mut ImageView)` | A picture to look around | Wheel zooms about the pointer (up to 32 times), a drag slides it, a double click shows the whole of it |
| `ui.model_view(rect, name, &mut ModelView)` | A 3D model, rendered every frame | A drag turns it, a drag with the right or middle button slides it, the wheel moves in and out, a double click puts the camera back |
| `ui.media_view(rect, name, &mut MediaView)` | An animation or a video playing, or an image | A click pauses it and sets it going again |

`ModelView::open(path)` loads glTF, GLB, OBJ, STL and PLY with their textures; `model.style` is
the 3D adapter's `RenderStyle` (lights, environment, wireframe), and `model.spin` turns it by
itself. `MediaView::open(path)` opens whatever this build of `trend-media` reads and plays it
round; `pause`, `resume`, `toggle`, `seek` and `set_looping` control it.

## What it does not do

- **No sound.** A video plays silently; TRend's rendering crates have no audio in them.
  `trend-audio` is a separate, basic adapter for programs that want sound.
- **Video is what `trend-video` decodes:** MP4 on Windows through Media Foundation; WebM, MKV,
  AVI and MOV behind features, which this crate passes through (`webm`, `mkv`, `avi`, `mov`,
  `webp`, and the `linux-` ones).
- **Zones do not take the keyboard.** Add keys of your own with `ui.pressed` and change the
  view's fields (`ImageView::zoom`, `ModelView::camera`).
- **Thumbnails are not kept on disk.** They load again each run.
- **Not run on Windows yet**; tested on Linux, without a terminal and by driving the example
  in a pseudo-terminal.
