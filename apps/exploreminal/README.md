# Exploreminal

> **A TRend showcase app.** ExploreMinal lives in the TRend repository as `apps/exploreminal` and builds against the TRend it sits in (`../..`). It is both a daily-use file explorer and the app that proves TRend's features: the selectable cell encoders, the opt-in output options, and the pixel host (press **P** in the media viewer). It keeps its own settings file (`%APPDATA%\ExploreMinal-TRend\settings.conf`), so it never alters the standalone ExploreMinal's preferences. See [TRend features in ExploreMinal](#trend-features-in-exploreminal).

Exploreminal is a desktop-style local filesystem browser rendered through TRend. The terminal is the display and input backend; filesystem, navigation, layout, icons, and application dispatch remain separate modules.

The default interface uses a layered dark-gray desktop palette (Windows 98 and Frutiger Aero looks are in Settings). Every icon is drawn in code (`iconset.rs`) and converted to terminal cells by TRend.

Grid cards prioritize a large contain-fit visual region above the filename. Visible supported images and backend-supported video entries are decoded asynchronously through the local TRend media adapters and replace their fallback icon with an actual representative frame. ExploreMinal now asks `trend-media` to detect media from bounded file content before MIME or extension hints, so correctly encoded PNG, JPEG, GIF, WebP, BMP, and TIFF files can be admitted even when the filename is misleading. Video thumbnails use a representative media frame without blocking Explorer scrolling or layout.

**Previews are cached at three levels.** Workers (2-6, by CPU count; 32 queued jobs) decode a preview once, shrink it to at most 384 px on its longest edge, and store it as a small PNG in a per-user disk cache (`%LOCALAPPDATA%\ExploreMinal-TRend\thumbnails` on Windows, `~/.cache/exploreminal-trend/thumbnails` elsewhere), keyed by the file's path, size and modification time; a changed file gets a new key and is decoded again. The cache is pruned to 192 MB, least recently used first, when it passes 256 MB. Downscaled previews also stay in memory (96 MB budget, least recently used out) across folder changes, and rendered cells are cached per card size and render settings (32 MB). On 24 camera-size (12 MP) photos: about 2.4 s to decode the first time, about 24 ms from the disk cache on a later run, and instant when returning to the folder. Changing folders drops queued work for the old folder, but finished previews are kept. The terminal loop polls briefly while idle so finished thumbnails appear without requiring another input event. `cargo run --release --example thumbnail_timing -- <folder>` measures a folder.

**Icons and previews scale with the terminal.** Above the reference size of 120x36 cells, the UI scale grows in quarter steps (up to 4x) with the terminal's size in cells, so a bigger window or a smaller font draws toolbar icons, navigation icons and grid cards across more cells: they keep their on-screen size and gain detail. Below it they never shrink: a narrower pane shows fewer columns of full-size cards (leftover width is shared between the columns), a pane narrower than one card squeezes it no lower than 7 rows, and a toolbar button too small for an 8x4-cell icon shows its glyph instead. Toolbar icons are 8x4 cells at 1.0x (twice as wide as tall, so square on screen) and navigation icons 6x3 (4x2 in the Compact layout), both growing with the scale.

**3D models.** glTF/GLB (with their PBR materials and textures), OBJ (with MTL materials and textures), STL and PLY files get the file type "3D model", a cube icon drawn by `trend-3d`, and grid thumbnails rendered by `trend-3d` (cropped to the model, cached like other previews). Opening one shows the model viewer: it loads in the background, frames the model by its bounding sphere and spins it slowly. Drag or the arrow keys turn it (Shift + arrows pan), the mouse wheel, + and - zoom, Space pauses or resumes spinning, M switches between shaded, shaded with edges and hidden-line wireframe, F between smooth and flat shading, U between Y-up and Z-up (STL opens Z-up), and 0 or Home resets the view; the same controls are buttons along the bottom, next to the format, triangle count and render time. The model is rendered straight into the selected cell encoder's pixels at their exact size and shape, so every cell encoder and dithering setting applies. Sample models are in `test-media/models`, including `pbr-showcase.glb` (a normal-mapped, glowing tiled ball with gold, chrome and plastic balls).

**Scaled text.** On big terminals (where the UI scale gives labels three or more rows), navigation names, section headings, card file names, the settings title, groups and row names are drawn as pixel text through the sextant encoder (with `trend-text`), so they grow with everything else instead of staying one cell tall. Larger labels use a system font (Segoe UI on Windows, DejaVu Sans or similar elsewhere); smaller ones a crisp built-in pixel font. The **Scaled text** setting chooses Auto, Pixel font or Off. It needs a Unicode terminal.

**Viewer look.** The model viewer's options panel (`O` shows or hides it) always has two groups of its own, under any options the model brings:

- **View:** the *Environment* that lights the model and shows in shiny surfaces (Studio, Sky, Sunset, Night, Neon, Overcast, your own pictures, or None); the *Background* (sky box, blurred sky, gradient or solid colour); the background *Colour* from a palette with a swatch, fine-tuned with *Hue*, *Saturation* and *Brightness*; *Reflections* (how strongly the environment lights and reflects, off to 300%); and *Sky turn* (rotates the environment).
- **Light:** the key light's *Colour* (palette with a swatch, or any *Hue* and *Saturation*), *Strength*, the direction it comes *From* (around the model) and its *Height*.

`Tab` / `Shift+Tab` select a row and `[` / `]` change it, or click the row or its ‹ › arrows. Choices are saved in `model-viewer.conf` next to the settings file. To add environments, put equirectangular (2:1) panoramas — `.hdr`, `.png`, `.jpg`, `.tga` or `.bmp` — in the `environments` folder there (`%APPDATA%\ExploreMinal-TRend\environments` on Windows, `~/.config/ExploreMinal-TRend/environments` elsewhere); they are listed the next time a model opens. Textures are decoded with the `image` crate (PNG, JPEG, TGA, BMP) and shrunk to 1024 px; environment pictures to 2048 px wide.

**Plug-ins.** Formats ExploreMinal does not know can come from plug-ins written against `plugins/api` (`exploreminal-plugin`): model formats, with a panel of their own options (skins, parts) in the model viewer, and archive formats that open like folders (unpacked once into a cache). ExploreMinal ships none; a program adds its own with `exploreminal::plugins::install` before it calls `exploreminal::app::run` (see `src/plugins.rs`).

In every model viewer, `l` and `L` change the exposure, which starts at an automatic level (the **Exposure** button steps it too).

**Grid shape settings.** *Cards per row* (Auto, 1-12) divides the pane width between that many cards; *Rows on screen* (Auto, 1-8) divides the pane height. With only one of them set, the other dimension follows the card size's proportions; with both set the grid is exact. Requests that would make cards smaller than 16x7 cells are capped. A preview cut off at the pane's edge is still rendered at full card size and clipped, so scrolling never re-renders it smaller.

Opening supported media uses the integrated viewer automatically. Static PNG, JPEG, WebP, BMP, and TIFF images open in a dedicated photo view with contain/fill/stretch framing, 25%-400% zoom, keyboard or pointer panning, source dimensions, and one-action reset. GIF and animated WebP playback follows the decoded animation timeline and loops; supported video uses the adapter's `PreviewSession` timing and seek behavior, adds exact timeline scrubbing, and can restart optional external `ffplay` audio at the current TRend media time after resume or seek. UTF-8 text and code files up to 2 MiB open in a scrollable integrated text viewer. Unsupported extensions, malformed media, oversized text, and non-UTF-8 text fail cleanly or continue through the system application instead of destabilizing the file manager.

Renderer quality uses the reference modes without approximation: **Fast** is nearest-neighbor sampling, **Balanced** is bilinear sampling, and **Quality** is area sampling. Maximum Quality and Full Color are the defaults. Icon colors remain RGB through TRend and the color-fidelity setting selects TRend's TrueColor, 256-color, or 16-color ANSI output. Dithering remains an independent TRend render option. Settings apply immediately; icon and thumbnail cache keys include quality and dithering so changes cannot reuse cells rendered under different options.

Rendering preferences persist between launches in `%APPDATA%\Exploreminal\settings.conf` on Windows (or the platform configuration directory elsewhere). This remains ExploreMinal-owned policy; TRend is unchanged. Failed saves are retried until a write succeeds, so a transient persistence failure cannot silently mark unsaved settings as current. Rendering quality controls scaling and terminal color output after decode, so it does not bypass media decoder memory/pixel limits. Media that exceeds those safety limits reports a nonfatal viewer error instead of terminating the file manager.

## The interface (trend-ui)

The interface is drawn with TRend's interface kit, `trend-ui`. ExploreMinal still encodes its own icons, previews, big labels and viewer pictures; the kit places those cells in its layers, so menus and windows lie over them properly.

- **Menu bar:** File (open, open in the system app, copy path, properties, settings, quit), View (grid or list, thumbnails, card size, motion), Go (back, forward, up, home, type a path, search, refresh) and Help (keys, about).
- **Address:** the path in a rounded box. Click a folder to go there; the › after a folder drops a list of the folders in it; … stands for the parts that did not fit and lists them. Click beside the path (or Ctrl+L) to type one, with a cursor, selection, copy and paste.
- **Logo:** a folder with a terminal prompt on it and the name, "Explore" in white and "Minal" from orange to yellow (`logo.rs`). It is drawn as pixels and encoded with sextants; small sizes use the built-in pixel font so every letter stays clear, large ones a bold system font. The name's font is picked at random each time ExploreMinal starts, from the folders in `assets/fonts/logo` (one folder per family; each family has the same chance, then one of its files): 256 Bytes, Chintzy CPU, Golden Girdle, Karma, Louis George Cafe and VT323 (each folder holds its licence). Drop in any `.ttf` or `.otf` to add one; set `EXPLOREMINAL_LOGO_FONT` to a font file to pin one; Help, About names today's. With the folder empty or missing it falls back to the system's bold font. Thin fonts are thickened by a pixel when shown small so their strokes survive, and very wide ones are set smaller. The prompt's cursor blinks, a light runs along the line under the toolbar every few seconds (both still when Motion is off), and clicking the logo shows About. Narrow windows show the folder alone.
- **Search box:** filters the folder as you type; Enter keeps the filter, Esc clears it.
- **Cards and rows:** highlight under the pointer; click selects, double click opens, right click opens a menu (open, open in the system app, copy path, properties).
- **Settings and viewers** open as windows over everything; nothing under them hears the mouse or keys until they close.
- **Icons:** a new set drawn in code (`iconset.rs`), one for every kind: folder, file, text, code, PDF, image, video, audio, archive, program, 3D model, unknown, drive, network and device, plus back, forward, up, refresh and settings for the toolbar. They share the logo's look. The toolbar's are drawn hard edged in sextants so they stay sharp when small.
- **Tips and messages:** toolbar buttons and places have tips; messages ("Viewing ...", errors) pass at the bottom of the screen.
- **Motion** (a setting, and in the View menu): *Bouncy* (the default) drops menus, bounces windows and messages into place and brings a new folder's cards up with a bounce; *Gentle* fades and slides; *Off* keeps everything still.
- **Media viewer:** the top row shows the kind, the picture's size and the file's, with ‹ › to step through the folder's pictures and videos (and where this one is among them). Photos sit on a dark stage with a bar below: fit, zoom, reset and the pixel view. A photo zoomed past the view is drawn whole once (`photo_canvas` in `media.rs`) and panning cuts the view out of it, so moving about is instant and never redraws the picture; while a new zoom is being drawn the last picture stays up. A small picture of the whole photo in the corner shows where the view is. Videos and animations get a timeline with the time so far and the length, play and skip buttons in the middle, and the volume slider when there is sound.
- **Themes** (Settings, Interface, *Theme*, and in the View menu; `skin.rs`): *Dark* is the original look. *Windows 98* is grey with raised and sunken edges, a navy title bar on windows, an etched line under the toolbar, square corners and plain icons with a navy highlight on the selected name. *Aero* has a glossy blue toolbar, a white-to-sky-blue page, an aqua-to-lime glint along the line and light title bars. The logo and toolbar icons take their ink from the theme.
- **Start music** (Settings, Interface, *Start music*, on by default; `startup.rs`, `tracker.rs`): on start, ExploreMinal plays the first `.mod` it finds in a `music` folder beside the program, then in `assets/music`. It plays at half the piece's own volume, starts 9 seconds in, rises from silence over the first 1.5 seconds and fades out from 25 seconds over 5 seconds. The ProTracker player is ExploreMinal's own; the sound goes out through `trend-audio` on a background thread, and nothing happens if no sound device opens. The bundled piece is `assets/music/rubbish.mod`.

## TRend features in ExploreMinal

**One imaging path.** Icons, thumbnails and the integrated viewer now go through TRend's staged pipeline instead of the legacy `Renderer` facade:

```text
ImageSource (fit, zoom/pan, sampling) -> [ordered dither] -> selected CellEncoder   (a TRend Surface)
```

- **Unchanged default.** With the default Half block encoder this produces exactly the cells `Renderer` did: a test compares both paths cell for cell across sampling, dithering, fit, zoom, pan and transparency.
- **Parallel viewer.** The viewer encodes with `Surface::encode_image_parallel`.

**New settings** (Ctrl+, opens the panel; rows scroll on short terminals):

| Setting | Values | TRend feature |
| --- | --- | --- |
| Cell encoder | Half block (default), Quadrant, Sextant, Braille, Density | `HalfBlock`, `Quadrant`, `Sextant`, `Braille`, `Density` encoders |
| Compact colors | Off (default) / On | `OutputOptions::compact_indexed_colors`: same screen, fewer bytes in 256/16 colors |
| Sync updates | Off (default) / On | `OutputOptions::synchronized_updates` (DEC mode 2026): whole frames, no tearing |

The encoder applies to icons, thumbnails and the viewer, and is part of every cache key.

**Pixel view (P in the media viewer).** The same encode that feeds the terminal also feeds a pixel host:

```text
                     ┌─ cells()  -> ExploreMinal's frame -> terminal          (unchanged)
media frame -> TRend ┤
                     └─ pixels() + source_mapping().content() -> pixel host -> 1600x960
```

- **First press.** The first P starts a local server (127.0.0.1, ephemeral port) and opens the pixel view in the default browser. The status bar shows the URL.
- **GPU reconstruction.** The page reconstructs TRend's subcell image on the GPU (WebGL2): footprint compensation, then Catmull-Rom, placed through `source_mapping().content()`.
- **CPU reference.** The CPU reconstruction is the reference and the fallback; press C on the page (G for the GPU).
- **What it follows.** The view follows playback, fit, zoom and pan.
- **Toggling.** Press P again to pause the view, or reopen any media and press P to resume.
- **Terminal untouched.** The terminal output is identical whether the pixel view is on or off.

Only TRend's public API is used; TRend itself is unchanged.

## Run

```powershell
cargo run --release
```

An optional starting directory may be supplied:

```powershell
cargo run --release -- "C:\Users\you\Pictures"
```

## Android Build

```powershell
.\build_android.bat
```

This packages an Android ARM64 terminal build at `dist\exploreminal-android-arm64.tar.gz`. Android support currently targets terminal hosts such as Termux and keeps video decoding disabled until TRend ships an Android video backend.

## Controls

| Input | Action |
| --- | --- |
| Arrow keys | Move selection |
| Enter / double click | Open selected item |
| Space / Enter in media viewer | Pause / play |
| Left / Right in media viewer | Seek backward / forward 5 seconds |
| Shift+Left / Shift+Right or Page Up / Page Down in media viewer | Seek backward / forward 30 seconds |
| Home / R in video viewer | Restart from the beginning |
| End in video viewer | Jump to the end |
| Click the video timeline | Seek to any point |
| T / Y in video viewer | Lower / raise external audio volume |
| F / Enter in photo viewer | Cycle contain, fill, and stretch |
| + / - or mouse wheel in photo viewer | Zoom in / out (the wheel zooms about the pointer) |
| Double-click in photo viewer | Zoom to 200 %, or back to fit |
| Arrow keys or pointer drag in photo viewer | Pan image (Shift with arrows moves four times as far) |
| 0 / Home in photo viewer | Back to fit |
| [ / ] in media viewer, Page Up / Page Down in photo viewer | Previous / next picture or video in the folder |
| Click the picture in video viewer | Pause / play |
| Home / 0 in photo viewer | Reset framing, zoom, and pan |
| Up / Down / Page Up / Page Down in text viewer | Scroll text |
| P in media viewer | Pixel view on / off (opens the browser on first use) |
| Escape in viewer | Close viewer |
| Backspace / Alt+Up | Parent directory |
| Alt+Left / Alt+Right | Back / forward |
| F5 | Refresh |
| Ctrl+L | Edit address, Enter to navigate |
| Ctrl+F | Search current directory |
| Ctrl+1 / Ctrl+2 | Grid / list view |
| Ctrl+, / toolbar gear | Open rendering settings |
| Home / End | First / last item |
| Mouse wheel | Move through items |
| Right click an entry | Open, open in the system app, copy path, properties |
| Ctrl+Q | Exit |

Everything on screen answers the mouse: the menu bar, toolbar buttons, the path's parts, the search box, places, view buttons, entries, the status bar's key hints, settings rows and their ‹ › arrows, and the viewers' buttons and timeline.

External video audio is optional and requires `ffplay` on `PATH`. TRend does not decode or play audio itself.

The settings window changes view mode, thumbnail loading, card size, cards per row, rows on screen, the exact Fast/Balanced/Quality renderer mode, icon color fidelity, dithering, the cell encoder, output options, scaled text and motion immediately. Use Up/Down to select an option, Left/Right or Enter to change it, and Escape to close the window. It is grouped (Grid, Rendering, Output, Interface); where there is room a details pane shows the selected setting's description and every choice to click. Each row's ‹ › arrows step its value. On short terminals the list scrolls to keep the selected row in view.

## Validation

```powershell
cargo test
cargo clippy --all-targets --all-features -- -D warnings
```

Tests also cover the imaging path matching the legacy renderer cell for cell, every cell encoder, settings persistence, the scrolling settings panel, pixel-host placement and reconstruction for every encoder grid, fit and zoom, and the media viewer feeding the pixel host over HTTP.

Tests cover filesystem classification and ordering, navigation history, filtered selection, normalized click/double-click/long-press behavior, all icon kinds through TRend, required responsive sizes, repeated resizing, explicit cell colors, hit testing, color modes, resize clearing, and no-op incremental presentation.