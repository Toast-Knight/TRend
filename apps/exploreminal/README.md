# ExploreMinal

A file explorer that runs in your terminal, with thumbnails and built-in viewers for pictures,
video, 3D models and text. It is built on [TRend](../../README.md) and its interface kit, and
it doubles as the place where TRend's features get used for real.

<img src="../../docs/images/exploreminal.webp" width="100%" alt="ExploreMinal in a terminal: folders and picture thumbnails, a picture opened in the viewer, then the interface switching between its dark, Windows 98 and Frutiger Aero looks">

## Run it

```text
cargo run --release                          (or Run.bat on Windows)
cargo run --release -- "C:\Users\you\Pictures"
```

The optional argument is the folder to start in. ExploreMinal builds against the TRend it sits
beside, so there is nothing else to install.

## What it does

- **Browses folders** as a grid of cards or a list, with a search box that filters as you type
  and a path bar whose parts you can click.
- **Shows real thumbnails.** Pictures and videos are decoded in the background and replace
  their icons. 3D models get a rendered thumbnail too.
- **Opens things itself.** Photos (PNG, JPEG, WebP, BMP, TIFF) open in a viewer you can zoom and
  pan. GIFs and animated WebP play and loop. Video plays with a timeline you can click. Text
  files scroll. Anything else opens in the system's own program.
- **Views 3D models.** glTF/GLB, OBJ, STL and PLY files open in a viewer you can turn with the
  mouse, with lighting and surroundings you can change.
- **Comes in four looks:** Dark, Windows 98, Frutiger Aero and TRend, which follows the project's website: black and grey with cyan and pink (Settings, or the View menu).
- **Moves.** Menus, windows and a new folder's cards can bounce or slide into place. *Motion*
  in the View menu sets it to Bouncy, Gentle or Off.
- **Works with the mouse everywhere:** the menu bar, toolbar, path, search box, places, cards,
  settings rows and the viewers' buttons and timeline.

## Keys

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
| P in media viewer | Pixel view on / off, with developer options on (opens the browser on first use) |
| Escape in viewer | Close viewer |
| Backspace / Alt+Up | Parent directory |
| Alt+Left / Alt+Right | Back / forward |
| F5 | Refresh |
| Ctrl+L | Edit address, Enter to navigate |
| Ctrl+F | Search current directory |
| Ctrl+1 / Ctrl+2 | Grid / list view |
| Ctrl+, / toolbar gear | Open the settings |
| F10 | Open the menu bar (arrows move, Enter chooses, Esc closes) |
| Home / End | First / last item |
| Mouse wheel | Move through items |
| Right click an entry | Open, open in the system app, copy path, properties |
| Ctrl+Q | Exit |

## Settings

`Ctrl+,` or the toolbar's gear opens the settings window. Its sections are down the left;
each setting shows all of its choices, and a click picks one. From the keyboard, Up and Down
choose a setting, Left and Right (or Enter) change it, Tab and Page Down go to the next
section, Page Up to the one before, and Esc closes the window. Changes apply at once and are
saved. On a large terminal with scaled text on, the window, its words and the menu bar grow
with the screen.

| Section | What you can change |
| --- | --- |
| Look | Theme, motion, grid or list, scaled text |
| Folders | Thumbnails on or off, card size, cards per row, rows on screen |
| Pictures | The cell encoder (half block, quadrant, sextant, Braille or density), colour depth, and Drawing: CPU; Auto, the graphics card for 3D models and large frames, where it is quicker; or GPU, the card for photos and video too (the same picture either way; with no card, the CPU draws) |
| System | Start music, developer options |
| Developer | Only with developer options on: Fast, Balanced or Quality scaling, dithering, compact colours (fewer bytes in 256 and 16 colours) and synchronized updates (whole frames, no tearing). Developer options also turn on the pixel view. |

The quality names are TRend's sampling filters: **Fast** is nearest-neighbour, **Balanced** is
bilinear and **Quality** is area sampling.

## Good to know

- **Sound in videos** is optional and needs `ffplay` on your `PATH`. TRend does not decode or
  play audio itself.
- **Start music.** On start, ExploreMinal plays about twenty seconds of the first `.mod` file it
  finds in a `music` folder beside the program, then in `assets/music`. Turn it off under
  Settings, System.
- **The logo's font** is picked at random on each start from the folders in
  `assets/fonts/logo`. Add a folder with a `.ttf` or `.otf` to join the draw, or set
  `EXPLOREMINAL_LOGO_FONT` to a font file to pin one. Help, About names the one in use.
- **Bigger terminals show more detail.** Above 120 × 36 cells the icons, cards and labels grow
  with the window, so zooming the terminal out sharpens everything.
- **The pixel view** is a developer option (Settings, System). With it on, in the media viewer `P` opens a larger, smoother copy of the picture in
  your browser, rebuilt from the same pixels the terminal encode used. It follows playback,
  zoom and pan, and the terminal's output does not change.
- **3D viewer look.** `O` shows the viewer's options: the surroundings that light the model,
  the background, reflections and the key light. To add surroundings of your own, put 2:1
  panoramas (`.hdr`, `.png`, `.jpg`, `.tga` or `.bmp`) in the `environments` folder beside the
  settings file.

## Where it keeps things

| What | Windows | Elsewhere |
| --- | --- | --- |
| Settings | `%APPDATA%\ExploreMinal-TRend\` | `~/.config/ExploreMinal-TRend/` |
| Thumbnail cache | `%LOCALAPPDATA%\ExploreMinal-TRend\thumbnails` | `~/.cache/exploreminal-trend/thumbnails` |

Thumbnails are small PNGs keyed by each file's path, size and modification time, so a changed
file gets a fresh one. When the cache passes 256 MB, the least recently used are removed until
it is back to 192 MB.

## Plug-ins

Formats ExploreMinal does not know can come from plug-ins written against
[`plugins/api`](plugins/api/) (`exploreminal-plugin`): model formats, with a panel of their own
options in the model viewer, and archive formats that open like folders. ExploreMinal ships
none. A program adds its own with `exploreminal::plugins::install` before it calls
`exploreminal::app::run`.

## Android

```text
build_android.bat          on Windows
./build_android.sh         on Linux, macOS or WSL
```

Either one builds ExploreMinal for 64-bit ARM Android and packages it for Termux as
`dist/exploreminal-android-arm64.tar.gz`, with a short readme on running it. They need an
Android NDK: set `ANDROID_NDK_HOME`, or unpack one in the TRend folder as `android-ndk-*`.
Pictures, animations, 3D models and text all work there; video waits for TRend to get an
Android video decoder, and the start-up music is left out.

## Working on it

```text
cargo test
cargo clippy --all-targets --all-features -- -D warnings
```

[ARCHITECTURE.md](ARCHITECTURE.md) describes how the code is laid out.
