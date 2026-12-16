# Changelog

All notable changes to TRend are documented here.

## 1.1.0 - 2026-12-16

Android video, and a tidier Android build. Everything here adds to 1.0; nothing was removed or
changed in meaning.

### Android

- **Video on Android.** `trend-video` has an Android backend (feature `android`) that plays MP4,
  MKV, WebM and MOV with H.264, HEVC, VP8 or VP9 through the phone's own decoders, with nothing
  extra to install. It uses the hardware decoder, and drops to Android's software one by itself
  if the hardware hands back frames in a layout it can't read. The Media NDK is looked up when a
  video is first opened, so programs still start on phones without it. Tested on a MediaTek
  phone on Android 10, where every test video's colours matched a desktop decoder's. The Android
  package, ExploreMinal and the test viewer all have it switched on.
- `trend-video`'s new `peek` example prints a few frames' timings and colours as text, for
  checking a decoder on a machine you can only reach through a terminal.
- `scripts/build-android.sh` builds and packages TRend for Android on Linux, macOS and WSL, next
  to the Windows `build-android.bat`. The CI and release jobs use it, so there is one recipe.
- The Android package has its own short readme for Termux and two sample pictures to try.
- CI lints the whole workspace for Android on every push, so a change that breaks the Android
  build shows up straight away instead of at release time.
- `trend-audio` leaves sound output out on Android, where it could not build, so TRend Beat now
  builds for Termux and runs silently there.
- ExploreMinal's Android build no longer needs a package folder from someone's machine, and has
  a Linux and macOS script as well.
- The Android guide is rewritten: getting the package, Termux, using TRend from an app, and an
  honest list of what has run on a phone and what only builds.
- The UI lab only pulls in TRend on Windows, the one place it runs.

## 1.0.0 - 2026-12-13

The first stable release. From here TRend follows semantic versioning: 1.x releases only add
things and fix bugs, so code written for 1.0 keeps building, and anything that would break it
waits for 2.0.

Since 0.1.2 it can draw on the graphics card if you choose (`trend-gpu`), the C interface reads
older and newer headers safely, and it has had a security review.

### Added

- **`trend-gpu`**, a new optional crate that does TRend's work on the graphics card, through
  `wgpu`. Nothing else needs it, and the CPU stays the default.
  - The cell encoders (half block, quadrant, sextant, Braille and density) give exactly the
    cells the CPU encoders give, for every pixel layout.
  - `GpuEncoder::encode_image` fits a picture or video frame to the terminal on the card as well,
    so only the cells come back. Its cells are exactly those of `Surface::encode_image`.
  - `GpuRenderer` (the `3d` feature) is trend-3d's renderer on the card: the same call, lighting,
    materials, textures, surroundings, fog, edges and wireframe, matching trend-3d's pictures to
    within a step of rounding. `update_triangles` sends just the triangles that moved, for a
    mesh that changes a little every frame.
  - Everything falls back to the CPU by itself if the card reports an error, and `Switchable`
    moves a program between the CPU and the card while it runs. It sends a frame to the card
    only when the frame is large enough to gain, by measured crossovers
    (`GpuEncoding::worth_the_card_from`).
  - Frames already packed top row first go to the card without an extra copy.
- **CPU and GPU** ([docs/gpu.md](docs/gpu.md)): what runs where, how to turn the graphics card
  on, how to measure it, and timings from an RTX 3080. `scripts\gpu-compare.bat` times the CPU against the card on
  Windows and saves a report with the machine's details.
- `ImageSource` can be asked for its pixels, fit, sampling, transform and matte, and
  `SourceMapping` for its geometry, so another sampler can read the same source pixels.
- trend-3d: `Texture::level` hands out a texture's smaller copies.

### Fixed

- **The C interface no longer reads past a short options struct.** `trend_render_rgba8_ex` read
  the whole `TrendRenderOptions` before checking its `struct_size`, so a caller with a smaller
  struct (an older header, or a short buffer from Python's `ctypes`) had bytes read beyond it.
  It now reads only the size first and copies no more than the caller declared. Structs from
  older headers are accepted (missing fields count as zero), and so are structs from newer ones
  whose extra fields are zero. The layout and `trend.h` are unchanged; `trend_version()` is now
  ABI 1.1 so callers can tell.

### Security

- **Text in cells can no longer drive the terminal.** A cell whose character was a control
  character (escape, bell, the C1 controls, delete) was written to the terminal as it was, so
  text from a file or a network could have moved the cursor, changed the window title or
  injected other escape sequences. The presenter, `ansi_text`, `plain_text` and `shown_cell` now
  show such a character as `U+FFFD` (or `?` without Unicode).
- trend-term filters control characters out of window titles for the same reason.
- trend-text: a damaged TrueType font could make glyph lookup overflow and panic. A damaged
  glyph's bitmap is now capped at four ems a side, and the glyph cache is cleared before it
  grows past 48 MB, so a hostile font cannot use up memory or time.
- ExploreMinal's pixel view (a developer option) now hands frames only to the page it opened:
  every request needs a random key from that page's address, requests that name another host
  are refused, and requests are limited in size and number. Before, a web page that found the
  port could have used a DNS-rebinding trick to read the pictures being viewed.
- ExploreMinal passes file names to `ffplay` and the system's "open with" as absolute paths
  (with a `file:` prefix for `ffplay`), so a file named like an option cannot be read as one.
- Dependencies updated past a reported issue in `rustix` (RUSTSEC-2026-0486).
- The release workflow now runs with read-only access; only the step that publishes a release
  can write.
- Every GitHub Action the workflows use is pinned to an exact commit, so a changed or
  compromised action cannot alter a build. Dependabot opens a pull request when one has a new
  release.

### Website

- **ASCII Studio.** An image editor inside the site that works in characters, opened from
  its own section or from the top bar, or at
  [toast-knight.github.io/TRend/#studio](https://toast-knight.github.io/TRend/#studio). It
  takes the page's place behind a curtain that comes down and lifts again, so the music plays
  on, and "Back to TRend" (or Esc) returns to where the page was. It turns a picture into
  characters, half blocks, quadrants, sextants, Braille or one-colour dots, at 24-bit, 256, 16
  or no colours, in the picture's own colours or one ink, with twelve ready-made looks, six
  sets of characters and room for your own, tone controls, scan lines, tearing and a colour
  split. It saves a PNG, plain text, ANSI text or a web page. It is the library's own
  `paint_cells`, `shown_cells`, `plain_text` and `ansi_text` behind a page of controls, and the
  picture never leaves the browser. It opens on a painting by Toast Knight, in sextants with
  the colour split. The old `studio.html` address sends people to it.
- **Taller consoles, and more to do in them.** Every console is now close to square rather
  than a strip. The interface kit is a whole small app: settings that drive a live preview
  and an activity log, an accent chosen from a menu, a sortable table with the planets going
  round underneath, a tree of files with a preview, charts, notes, a pretend download, and a
  right-click menu. The motion lab shows one card, a list or a grid of tiles arriving one
  after another and leaving again, with the curve it follows drawn beside it. The type demo
  has a choice of typeface (or all three), fill, effect and cells. The 3D viewer adds a skull
  and a trefoil knot, and a choice of what they are made of.
- **More in the Effects console.** Three new effects (plasma, rings, and a rain of
  characters), an ASCII choice beside the block and Braille encoders, and a Signal setting that
  tears the picture, splits its colours, or prints it in green or amber.
- **Drawing on the graphics card, if you like.** Every console's bar and the studio have a
  CPU / GPU choice. With GPU on, TRend still picks every character and colour, and WebGL 2
  paints them: each character's shape is drawn once into a sheet, and one pass paints the
  whole screen from three small pictures of the cells. The studio's GPU picture matches its
  CPU picture pixel for pixel. The CPU stays the default, the choice is remembered, and where
  a browser has no WebGL 2 the GPU button is greyed out. The bar shows how long each frame
  takes to draw.

### Applications

- ExploreMinal no longer stops with an error when a card is larger than its picture caches
  can hold, as with one card per row on a large terminal; such a picture is kept aside and
  drawn. A card with a fixed number per row is also never taller than the pane, so one card
  to a row shows its whole picture.
- ExploreMinal's settings and menus are rebuilt. The settings window has five sections (Look,
  Folders, Pictures, System and Developer) down its left, and each setting shows all of its
  choices as buttons, so one click picks one. The menus are simpler (bigger or smaller cards,
  ticks on what is on) and open from the keyboard with F10. On a large terminal with scaled
  text on, the settings window, its words and the menu bar grow with the screen instead of
  staying a row tall. A new setting, Developer options, keeps the technical settings and the
  pixel view out of the way until it is turned on.
- ExploreMinal has a fourth look, TRend, after the project's website: black, greys and white
  with cyan and pink, square boxes with their corners picked out, a halftone edge to the page
  and headings written as tags. It has icons of its own: hard-edged plates in white and grey,
  each with one bright mark, and chevrons, a square loop and sliders in the toolbar.
- ExploreMinal and TRend Beat can draw on the graphics card. ExploreMinal has a Drawing setting
  under Pictures: CPU, Auto (the card for 3D and large frames, where it measured quicker) or
  GPU (photos and video on the card too). Beat has "Draw on the GPU" in its Look drawer. Both use `trend-gpu`, the picture is the same either
  way, the CPU stays the default, and with no card the CPU draws.

## 0.1.2 - 2026-12-13

A frame can now leave the terminal: as a picture, or as text a file can hold. Everything here
adds to 0.1.1; nothing was removed or changed in meaning.

### Added

- **Cells into pixels.** `trend::paint_cells` paints a frame of cells as a picture: blanks,
  half blocks, quadrants, sextants, Braille dots, eighth blocks and shades as shapes, edge to
  edge, with reverse, dim, underline and strikethrough honoured. Letters need a font, so they
  are handed to a function you give; `trend_text::paint_cells` is the same call with the
  letters drawn. `CellPaint` sets the cell size and what the terminal's default colours are.
  A picture encoded by `HalfBlock`, `Quadrant`, `Sextant` or `Braille` and painted back at one
  pixel a part is the same picture.
- `trend::block_shape` and `shade_quarters`: which parts of a block character are lit. They
  are the encoders' character tables read the other way.
- **Cells as text.** `trend::plain_text` gives a frame as lines with no escape sequences, and
  `trend::ansi_text` gives it with ANSI colour at the depth you name and no cursor movement:
  every line sets its own colours and ends by restoring the terminal's, so it can be saved to
  a file and shown with `cat`.
- `trend::shown_cell` and `shown_cells`: a cell as a terminal of a given colour depth shows
  it, which is the rule the presenter applies as it writes.
- `trend::color::ansi256_rgb` and `ansi16_rgb` turn a palette number back into its colour, and
  `trend::color::luminance` is public.

### Fixed

- In a browser (the `wasm32-unknown-unknown` target), `AnsiPresenter::render_at` and the
  `Surface` methods ending in `_parallel` stopped the program: the first asked for a clock and
  the others for threads, and a browser gives WebAssembly neither. `render_at` now reports
  zero for its two times there, and the parallel methods do their bands one after another.

## 0.1.1 - 2026-12-12

A documentation release. No code changed, so anything built on 0.1.0 works as it did.

### Changed

- Every public item in the ten published crates now has a description on docs.rs: 677 methods,
  struct fields, enum variants and constants that showed only a name and a type in 0.1.0. That
  covers each crate with all of its features on, and the Windows and Linux video decoders.
- `trend-audio`, which is not published, has descriptions for its last seven items too.

### Fixed

- ExploreMinal: closing the picture or video viewer while a frame was still being drawn could
  leave that frame showing in the pixel view. Closing now waits for the frame.
- Two application tests that depended on timing: one in ExploreMinal changed a file's time by
  less than Windows records, and one in TRend Beat played a file before it had been read.

## 0.1.0 - 2026-12-12

The first release on crates.io: `trend` and the optional crates `trend-term`, `trend-3d`,
`trend-text`, `trend-ui`, `trend-ui-media`, `trend-image`, `trend-animation`, `trend-video` and
`trend-media`.

### Added

- **The website** (`site/`), published on GitHub Pages by `.github/workflows/pages.yml`: live
  demos that are TRend itself built for WebAssembly (`trend-site`), drawing encoders side by
  side, a 3D viewer, the interface kit, its motion, scaled text and pixel effects into a page,
  each with the code that draws it taken from the demo's source when the site is built.
- **Two applications in `apps/`**: ExploreMinal, a file explorer, and TRend Beat, a music
  visualizer. Each is a workspace of its own; a CI job lints and tests both on Linux and
  Windows.
- `trend-term` has a `terminal` feature, on by default, for `Session` and `FrameClock`. Without
  it the crate is only its event and option types and does not need `crossterm`, so it builds
  for WebAssembly.
- `trend-ui` has a `terminal` feature, on by default, for `App`. Without it the kit draws into
  any `Surface` and takes events from its host. It reads no clock where there is none (in
  WebAssembly the host gives it the time with `UiState::set_clock`), and a double click is
  timed by the interface's clock.

- **`trend-ui`, a new optional crate under `adapters/ui`: an interface kit.** Every frame the
  program says what is on the screen, and each widget says at once what the person did with
  it. Layout is rectangles of cells (`Rect`, `Size`) that are split and cut. The widgets are
  methods on a per-frame `Ui`:
  - words and boxes: `label`, `hint`, `heading`, `paragraph`, `text_view`, `panel`,
    `separator`, `scroll_area`, `clipped`, `splitter`;
  - things to press and set: `button`, `checkbox`, `radio`, `toggle`, `slider`, `stepper`,
    `select`, `tabs`;
  - things to pick from: `list`, `table` (headings that record sorting), `tree` (branches that
    fold), `grid` (cells the program draws);
  - things to type in: `text_field` and `text_area`, with selection, copy, cut and paste;
  - things on top: `menu_bar`, `context_menu`, `popup`, `modal`, `dialog`, `tooltip`, `toast`;
  - pictures: `picture`, `canvas` and `image` put pixels in the same layout as everything else,
    and `sparkline`, `line_chart`, `bar_chart` and `big_text` are drawn the same way.

  Only the rectangles that hold pictures are encoded. Tab moves the keyboard between widgets,
  the mouse clicks, double-clicks, drags and scrolls, layers that lie over others take their
  input, and keys no widget used are left for the program. `App` runs the whole loop in one
  call; `UiState` and a `Surface` are enough for a loop of your own. For a terminal zoomed far
  out, `UiState::set_scale` lays the same interface out on a coarser grid and draws its text as
  pixels. A program with an area of its own (a page, a map) hears the mouse over it in full
  through `Ui::mouse`. A `Theme` has dark, light
  and ASCII forms. The `gallery` example shows all of it. The core is unchanged and depends on
  none of this.
- **`trend-ui` gained the smaller parts programs kept building themselves:** `seek_bar` (a
  thin bar drawn in pixels, with stretches under it for what is loaded), `cycler` (a value to
  step through between two arrows), `breadcrumbs`, `key_hints`, `disc`, and `text_in_font`
  (a line in any `trend-text` font, of which `big_text` is the built-in one).
- **What lies over what in `trend-ui`, fixed from a real program.** Every overlay now gets a
  layer of its own, stacked by kind (panels, then menus, drop-downs, pop-ups and tips, then
  dialogs, then toasts) and by the order made within a kind; each is known again from frame to
  frame. Before, overlays made side by side shared one layer: a drop-down opened over a panel
  made later was drawn under it and both heard the click, and a panel made before a dialog
  still heard keys and the mouse while the dialog was up. A press on nothing that takes the
  keyboard now takes it away from the widget that had it. `Ui::take_key_anywhere` takes a key
  whatever is open. `UiState::has_overlay` is no longer a `const fn`.
- **`trend-text` reads `.otf` fonts.** PostScript outlines from a `CFF ` table are read: Type 2
  charstrings with local and global subroutines, the flex operators, and CID-keyed fonts' per-glyph
  private dictionaries; hints are skipped. Their cubic curves are drawn by the same rasterizer.
  `Font::from_ttf` takes `.otf` files now; only variable fonts (`CFF2`) are refused, with
  `FontError::CffOutlines`.
- **`Ui::cells` in `trend-ui`: cells a program encoded itself, in the kit's layers.** A
  program that renders some of its pictures with an encoder of its own (icons, thumbnails, a
  video frame) places the cells with `Ui::cells`. They are cut, scrolled and faded like
  everything else, and a menu or dialog opened later lies over them. Cells left with the
  terminal's default colour, as an encoder leaves where a picture is see-through, take the
  colour behind them, row by row. In a scaled interface only their colours show.
- **Motion in `trend-ui`.** `Ui::animated` and `Ui::entering` make what is drawn inside them
  slide in from a side, fade up from what is behind, or both; `Motion::bounce` lands with an
  overshoot (past the end, back out short of it, past it once more by less, then onto it),
  and `Ease` has that curve and five plainer ones. `animated` also plays the way out.
  `Ui::animate` eases a number to its target, `Ui::presence` gives a motion's raw progress,
  and `Ui::moved` and `Ui::faded` are the two parts on their own. Drop-downs, menus, pop-ups,
  dialogs, tips and messages arrive with a motion when the theme has one
  (`Theme::with_motion`, `Motions::gentle`, `Motions::lively`); by default nothing moves.
  `UiState::is_animating` tells a loop that draws only on events to keep drawing, and
  `UiState::set_clock` sets the interface's time by hand for tests and recordings. `Theme`
  gains the public field `motion`.
- **`trend-ui` for programs with a picture behind everything and menus of their own:**
  `Ui::backdrop` hands over every pixel of the screen to draw behind the interface (a game's
  view), including the cells a scaled interface leaves over at the edges; `Ui::option_row`
  draws one row of a menu that the program moves through itself, with a game controller or
  its own keys, and says when the mouse presses it.
- **`trend-ui-media`, a new optional crate under `adapters/ui-media`.** `Thumbnails` loads
  pictures on background threads by a key of the program's choosing, keeps them within a
  memory limit, and has each ready at the size it is drawn; `MediaUi::thumbnail` draws one
  anywhere, a placeholder until it arrives. Three zones show one thing each and handle the
  mouse over it: `image_view` (wheel to zoom, drag to slide), `model_view` (a 3D model to
  turn) and `media_view` (an animation or a video playing, silently). It is a crate of its own
  so that `trend-ui` does not carry decoders.
- **`trend-audio`, a basic sound adapter under `adapters/audio`, kept outside the workspace.**
  WAV files and generated tones, a mixer with volumes, looping, fades and program-fed
  streams, and the system's output through `cpal` behind the `device` feature. Nothing in the
  suite depends on it, and the workspace's builds never see it.
- **Two-column characters in cell text.** `text::put_str` used to write CJK, Hangul, fullwidth
  forms and emoji as `?`. They now take two cells: the character, then a `Cell::wide_tail`
  (glyph `Cell::WIDE_TAIL`) for which `AnsiPresenter` writes nothing. The presenter places
  the cursor after every wide character, so a terminal that measures one differently cannot
  shift the rest of the row. Combining marks and joiners are left out instead of becoming `?`;
  controls are still `?`. `text::columns(char)` gives a character's width. `put_str`'s return
  value counts cells, so it is now 2 for a wide character and 0 for a combining mark.
- **`PixelViewMut::draw_image_smooth`**: scales a picture like `draw_image_scaled`, but when
  shrinking each pixel is the average of the area it covers, weighted by alpha.
- **trend-3d: `Material::translucent`**, for water and tinted glass. `alpha_blend` draws a
  see-through surface as a pattern of dots, which needs no sorting but shows as dots at
  terminal sizes. A translucent surface is instead mixed smoothly over what is behind it: the
  renderer keeps the nearest translucent surface of each pixel beside the nearest solid one
  and shades both. Only that nearest one is drawn (one behind another is hidden), and texels
  that are entirely solid are drawn solid. Over `Background::Transparent` the pixel's alpha is
  the surface's. Frames without a translucent material cost nothing extra. `Material` gains a
  public field, so code that builds one without `..Material::new(..)` needs it added.
- **trend-3d: light baked by the application.** `Mesh::vertex_lights` is linear RGB light per
  vertex from sources the renderer knows nothing about (lamps in a block world, light maps).
  It lights the surface's own colour on top of the key light and the environment, so it shows
  in the dark. `RenderStyle::baked_light` scales it without building the mesh again (a world
  with a day and a night turns its lamps down by day). `Mesh::weld` and `sanitize` keep it.
  `Mesh` and `RenderStyle` each gain a public field.
- **trend-3d: `Material::mipmaps`.** Far away, where many texels fall into one pixel, textures
  are read from smaller, averaged copies of themselves (made the first time they are needed),
  chosen per pixel from how far the texture coordinates move to the next pixel. A distant
  surface shows its average colour instead of a flicker of single texels; up close nothing
  changes, and cut-outs keep their exact shape. Off by default, so existing pictures are the
  same. `Texture::sample_level`, `Texture::levels`, `Material::sample_level`, and
  `Texture::with_smaller` for textures that bring their own copies (or should look different
  from afar than their plain average). Colour is averaged weighted by alpha, so see-through
  texels do not darken their neighbours. `Texture` no longer derives `PartialEq`: it compares
  the picture only.

### Fixed

- **256-colour output was too bright and never used the grey ramp.** `ansi256_index` treated the
  palette's 6 × 6 × 6 cube as evenly spaced (0, 51, 102, ...), but its levels are 0, 95, 135,
  175, 215 and 255, and it ignored the 24 greys at 232 to 255. Dark colours came out a step too
  bright (a dark grey background of 30, 32, 36 became the mid grey 95, 95, 95), and greys were
  coarser than the palette allows. It now takes the nearest of the cube's real colours and the
  grey ramp. 256-colour output changes; the recorded baselines for that mode were re-recorded.
  Found while recording the colour modes side by side.

- **Windows: no colour and no Unicode through `TerminalCapabilities::detect()`.** Detection
  read only `TERM` and `COLORTERM`, which the Windows console and Windows Terminal do not set,
  so every program that trusted it (anything using `trend_term::Session`, including the
  `starter`, `showcase` and `shapes` examples) drew in monochrome ASCII there. With `TERM`
  unset on Windows, detection now answers 24-bit colour and Unicode, which every console that
  understands escape sequences has (`NO_COLOR` still gives monochrome). The rule is
  `TerminalCapabilities::for_windows`. Found on a real Windows run.
- **Monochrome: text was replaced by shades.** In monochrome output every coloured cell became
  a brightness character, including text written with `text::put_str`, so labels were
  unreadable. Now only picture cells (blanks, half blocks, quadrants, sextants) are shaded;
  text and Braille are written as themselves. Output in colour modes is unchanged; the four
  monochrome entries of the partial-update baseline were recorded again.

### Easier to use

- Core: drawing methods on `PixelViewMut`, so a program can draw without writing pixel loops:
  `clear`, `get`, `set`, `fill_rect`, `stroke_rect`, `line`, `fill_circle`, `stroke_circle`,
  `fill_ellipse`, `stroke_ellipse`, `draw_image` and `draw_image_scaled`. Colours are straight
  RGBA and blend by their alpha; everything is clipped, nothing allocates. The core still has no
  dependencies.
- Core: `trend::prelude` with the names most programs need.
- `trend-term`: `Session::surface(encoder)` makes a `Surface` set up for the terminal (size,
  colours, cell shape, output options); `Session::present(&mut surface)` shows it;
  `Session::poll_now()` reads an event without waiting; `FrameClock` keeps a steady frame rate
  and gives each frame the seconds that have passed; `trend_term::prelude` includes the core's.
  The `starter` example uses them and a new `shapes` example shows the drawing methods.
- `trend-image`: `load(path)` and `decode(bytes, limits)` recognise PNG, JPEG, BMP, TIFF (and
  WebP with the feature) from the contents; `DecodedImage::as_view()` borrows the picture
  without a timestamp. `DecodeError` gains `UnknownFormat`.
- Every package declares `rust-version = "1.88"`.

### Tidied

- `trend-image`: the `webp-spike` feature alias, `decode_webp_spike` and the `webp_spike`
  example are gone; the `webp` feature and `decode_webp` are what they pointed to.
- `NOTICE` names the same copyright holder as `LICENSE`.

### Removed and changed before the first release (breaking)

- Core: removed the `experimental` module (`ExperimentalGlyphRenderer`, `ExperimentalGlyphSet`,
  `ExperimentalGlyphOptions`, `glyph_coverage`). The glyph matcher did not look good enough in
  real terminals and nothing used it; the quadrant, sextant and Braille encoders cover what it tried
  to do. Its `fidelity_baseline` example and `tools/fidelity-font-validation.ps1` went with it.
  The core is about 1,060 lines smaller.
- Core: removed `BoundedQueue` (the `queue` module). Nothing in the workspace used it, and
  queueing frames is the host's scheduling, which the core leaves to the host.
- `trend-3d`: the format-specific `parse_gltf`, `parse_obj`, `parse_obj_with`, `parse_ply` and
  `parse_stl` are no longer exported; `load`, `load_with`, `load_from_bytes` and
  `load_from_bytes_with` are the four ways in. `ModelFormat`, `EnvironmentPreset`, `RenderMode`,
  `Background`, `FrameStats` and `MeshStats` are `#[non_exhaustive]`, so later additions do not
  break programs.
- `trend-term`: `SessionOptions` is built with `SessionOptions::new()` and `with_mouse`,
  `with_title`, `with_key_releases`, `with_alternate_screen` and `with_hidden_cursor`, like the
  core's `OutputOptions`. It, `Event`, `Key`, `MouseAction`, `MouseButton`, `TerminalInfo` and
  `FrameTiming` are `#[non_exhaustive]`.
- Output is unchanged: every golden test passes without re-recording, and the C ABI is the same.

### Documentation

- The README is rewritten for people using the library: what each crate gives and what it
  depends on, the two ways through the core, the cell encoders, requirements and examples.
- Design proposals moved to `docs/design/`, and `docs/README.md` indexes everything. The architecture, usage,
  getting-started and API pages no longer describe removed or outdated behavior.
- The library crates carry `keywords` and `categories`, and each package holds only its
  source, examples, README and licence.

### Fixed

- Test viewer: a status line longer than the two rows under the picture no longer scrolls the
  screen by a line on every frame in narrow terminals. It is cut to fit, keeping the
  measurements.

### Added

- The test viewer now runs on `trend-term` on every platform. Its own Win32 console code
  (`unsafe` declarations for the console and `msvcrt`) and its direct crossterm use are gone,
  about 170 lines; behavior and controls are the same, a resize redraws at once, Ctrl+C quits,
  and the status line no longer leaves stray characters when it wraps. The Windows build of the
  viewer now includes crossterm (about 46 KB larger, measured with the GNU toolchain).
- `trend-term`: `Resize` is reported once per change with the size the terminal gives when
  asked, and the size is also checked a few times a second, so a resize is seen on terminals
  that do not announce it (the Windows console's own event describes its scroll-back buffer).
  Colours are reset when the session ends. On Windows, `Session::enter` fails cleanly on a
  console without escape-sequence support. The `showcase` example turns with a mouse drag and
  zooms with the wheel.
- Added three optional crates under `adapters/`; the core is unchanged and depends on none of
  them:
  - `trend-term`: a terminal session (raw mode, the alternate screen, restore on exit and
    panic, size and resize, keyboard with held-key state, mouse, timed frame writes) on a
    crossterm backend, with the `starter` and `showcase` examples.
  - `trend-3d`: dependency-free software 3D: glTF/GLB, OBJ, STL and PLY loading, physically
    based materials, image-based lighting and sky boxes, fog, orbit and first-person cameras.
  - `trend-text`: dependency-free scaled text drawn as pixels: a built-in pixel font and a
    TrueType rasterizer.
- Added a staged rendering pipeline alongside the existing renderer:
  `PixelBuffer`, `RasterSpec`/`SubcellGrid`/`CellAspect`, `ImageSource`, the
  `CellEncoder` trait with `HalfBlock` and `Quadrant` encoders, and
  `CellView`/`CellViewMut`. Existing APIs and output are unchanged.
- Added recorded golden tests for `Renderer` cells and `AnsiPresenter` bytes,
  a 2,880-case differential test proving the half-block pipeline matches
  `Renderer` cell for cell, and Quadrant geometry tests.
- Added the `procedural_source` and `render_benchmark` examples.
- Borrowed-frame layouts (`PixelLayout`, `PixelFormat::Bgra8`,
  `RowOrder`, `AlphaMode`) read through `PixelFrameView::rgba`; zero-copy
  encoding of exact-size frames (`RasterSpec::matches`); strided and
  sub-rectangle views (`PixelViewMut`, `PixelFrameView::sub`,
  `CellViewMut::sub`, row bands); `PixelRect`, `CellRect`, `RegionError`, and
  region mapping on `RasterSpec`. Existing output is unchanged.
- `PixelFormat`, `FrameError`, `GeometryError`, `RenderError`, and
  `EncodeError` are now `#[non_exhaustive]`.
- `Renderer` is now a facade over the pipeline's geometry, sampling,
  dither, and half-block rule, streamed row by row with no pixel buffer; its
  cells, bytes, cancellation, and allocation behavior are unchanged.
  `calculate_transformed` delegates to `calculate_for_spec`. Added
  `ImageSource::render_region` (regions and row bands),
  `CellViewMut::from_slice`, and `RenderError::Region`.
- `Density` encoder (`DensityRamp::{Ascii, Shades}`, optional color) and
  encoder metadata (`CellEncoder::requirements`, `EncoderRequirements`,
  `GlyphRepertoire`, `ColorUse`, `supported_by`). In monochrome mode, the
  presenter now writes colorless cells with their own glyph instead of a
  blank.
- `dither::ordered_4x4_region` dithers regions and row bands with global
  coordinates. Added `PixelViewMut::reborrow` and `CellViewMut::reborrow`.
- Performance, with byte-identical output: ANSI serialization 3.5–4.6×
  faster; unchanged-frame diffing about 20% faster; Nearest sampling about 2×
  faster; exact Bilinear axis math without `i128` division.
- Added `examples/workload_benchmark.rs` and `docs/benchmarks.md`.
- `Surface`, a convenience owner of encoder, spec, pixel buffer, cells,
  and presenter, with `draw`, `encode_from` (exact size, zero-copy),
  `encode_image`, damage-driven `encode_region`/`encode_image_region`, and
  `present`/`present_region` to any `io::Write`. It is allocation-free after
  warm-up and produces the same cells and bytes as the manual steps.
- Opt-in presenter output (`OutputOptions`: synchronized updates, combined
  color sequences), `PresentStats` via `last_stats`, `present_view_at`,
  `present_region_at`, and `invalidate`. Default output is byte-identical.
- Input and damage mapping: `RasterSpec::cell_at`/`cell_pixels`,
  `ImageSource::mapping` returning `SourceMapping` (`to_source`,
  `cell_to_source`, `content`, `source_damage`), and
  `Surface::cell_at_terminal`.
- `CellEncoder` is implemented for `&T` and `Box<T>`; added
  `RenderError::Encode`. `procedural_source` now uses `Surface` (same
  output); added `examples/surface_demo.rs`.
- `Quadrant` encodes 3–4× faster with identical cells (exact subset-sum
  fitting), and every block encoder reads straight RGBA rows directly.
- `Sextant` (2×3, Unicode 13 sextant mosaics) and `Braille` (2×4)
  encoders on a shared fast two-color fitter, with
  `GlyphRepertoire::{Sextants, Braille}` and
  `SubcellGrid::{SEXTANT, BRAILLE}`.
- Composition and text overlays. `compose::blend_over` does exactly
  rounded straight-alpha compositing from any layout. `text::put_str` with
  `TextStyle`/`TextBackground` draws text into cells. `CellViewMut::fill`,
  `Surface::cells_mut`, and `Surface::encode_from_region` round them out.
- The presenter writes `Cell::attributes` (`Cell::BOLD`, `DIM`, `ITALIC`,
  `UNDERLINE`, `BLINK`, `REVERSE`, `STRIKETHROUGH`), which it previously
  ignored; `PresentStats::attribute_sequences`. Output for cells without
  attributes is unchanged.
- `OutputOptions::compact_indexed_colors` skips color sequences that
  select the palette entry already set. The screen is identical, and 256-
  and 16-color output shrinks 3–5× on smooth images. Opt-in; the default
  bytes are unchanged.
- `examples/hud_3d.rs` (software 3D with a blended sprite and text
  panel), `docs/readback-recipes.md` (wgpu, OpenGL, CEF), and recorded
  encoder goldens (`tests/golden_encoders.rs`).
- Performance, with byte-identical output and no new allocations:
  Bilinear resampling computes the vertical axis once per row and blends
  opaque pixels directly (about 2.4× faster); encoders and `blend_over` read
  borrowed rows through per-layout decoders instead of per-pixel `rgba`
  (HalfBlock and Density encode about 5× faster; BGRA, bottom-up,
  premultiplied readbacks 25–61% faster per frame); unpremultiplying skips
  the division for opaque pixels. Video frames cost 33–67% less TRend time.
- `compact_indexed_colors` in 16-color mode writes sequences from the
  palette entry it already found and remembers the last lookup, so compact
  output is now cheaper to present than the default in every measured
  workload (previously up to 42% more). Output is unchanged. It stays
  opt-in and is planned to become the default at the next
  output-compatibility boundary (see `docs/api.md`).
- `examples/frame_budget.rs` measures whole frames against the 30-FPS
  budget per stage, with bytes, output rate, and allocations.
- `examples/external-renderer`, a two-crate end-to-end example: a
  standalone software 3D renderer (`tiny-raster`, no TRend dependency)
  producing BGRA, bottom-up, premultiplied, 256-byte-aligned frames, and a
  host that maps its frame description to a `PixelLayout` and encodes each
  frame in place.
- A strict C11 consumer of `include/trend.h`
  (`tests/c/consumer_smoke.c`, `scripts/c-consumer-smoke.sh`). The C ABI is
  unchanged.
- Documentation: `docs/design/ffi-v2-design.md` (a proposed C surface over
  `Surface`, not implemented), a framebuffer layout table in
  `docs/readback-recipes.md`, and the 30-FPS budget, `opt-level` comparison,
  and compact-color results in `docs/benchmarks.md`.
- Area and Bilinear resampling
  read whole source rows through the per-layout decoders and step their
  column positions without dividing, with identical pixels. At 400×120
  cells, resampling a 640×480 frame for Sextant went from 14.2 to 2.2 ms
  (Area) and from 6.7 to 2.2 ms (Bilinear).
- The Quadrant and Sextant/Braille fitters return single-color
  blocks immediately (same split as before), and color means use the tested
  exact reciprocal division: encoding is 25–35% faster on rendered scenes.
- `Surface::encode_image_parallel` and
  `Surface::encode_from_parallel` split resampling and encoding into bands
  of cell rows on scoped threads, with the same cells, pixels, and mapping
  as the single-threaded methods (`tests/parallel.rs`). They are opt-in and,
  unlike the rest of `Surface`, allocate per call.

### Repository groundwork (September 2026)

- Reorganized fixtures, examples, tools, scripts, documentation, and generated
  packages into conventional top-level directories.
- Added discoverable help and version output to the viewer and Python TUI bridge.
- Added a minimal first-render example and a positioned terminal overlay example.
- Documented the bridge protocol and added deterministic Windows/Linux packages.
- Recorded device validation for Android image, animation, and terminal rendering;
  Android video playback remains unimplemented.