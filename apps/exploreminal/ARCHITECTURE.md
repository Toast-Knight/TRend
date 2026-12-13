# How ExploreMinal is put together

ExploreMinal is a Rust program built on TRend. TRend turns pixels into terminal cells and
`trend-ui` draws the interface; ExploreMinal owns everything else: the filesystem, navigation,
what gets a thumbnail, and the viewers.

Two rules keep the parts apart: interface code never reads the filesystem directly, and
filesystem code never writes to the terminal.

## Modules

| Module | What it is responsible for |
| --- | --- |
| `app` | The program's loop: events in, actions applied to the state, a frame out |
| `filesystem` | Folders, entries, metadata, file kinds, drives, and the platform's details |
| `state` | The current folder, history, selection, search, the address being typed, and the view mode |
| `input`, `commands` | Device-neutral input events, and the mapping from keys to explorer commands |
| `layout` | Full, compact and minimal arrangements, and the scale that grows icons and cards with the terminal |
| `view` | What the grid and list show: card sizes with their minimums, and how metadata is written |
| `ui` | The interface, drawn with `trend-ui`: menu bar, toolbar, path, search, places, grid and list, status bar, settings and viewer windows. Each frame it answers with `Action`s for the loop |
| `skin` | The four looks (Dark, Windows 98, Frutiger Aero, TRend) as palettes |
| `iconset`, `icons`, `logo` | Every icon and the logo, drawn in code and cached as cells |
| `imaging` | The one path from RGBA pixels to cells: a TRend `ImageSource`, optional dithering, and the chosen `CellEncoder` on a `Surface` |
| `media` | Which program opens what, background thumbnails, playback sessions, and the in-memory preview caches |
| `thumbcache` | The disk cache of small previews |
| `model`, `viewer_settings`, `textures` | 3D models through `trend-3d`: thumbnails, the model viewer, its look, and texture decoding |
| `bigtext` | Labels and headings drawn as pixels by `trend-text` when the terminal is big enough |
| `pixel_host` | The pixel view, a developer option: serves the viewer's pixels on 127.0.0.1 and rebuilds the picture in a browser |
| `plugins`, `archives` | Model and archive formats added by plug-ins; archives opened as folders |
| `settings` | The settings file and where the program keeps its data |
| `startup`, `tracker` | The start music and the ProTracker player that plays it |
| `terminal` | Terminal capability detection, with the Windows overrides |

## How data moves

```text
LocalFilesystem -> ExplorerState -> FileViewModel -> ExplorerUi
                                              IconRegistry -> imaging (TRend Surface, selected encoder)
Visible supported media -> ThumbnailManager -> trend-media -> RGBA -> imaging
Opened supported media -> MediaViewer worker -> PreviewSession -> RGBA -> imaging -> cells() -> ExplorerUi
                                                                              \-> pixels() + content() -> pixel_host (P)
trend-term Session -> events -> trend-ui UiState
ExplorerUi::frame (kit widgets + ExploreMinal's own cells) -> Actions -> ExplorerState / viewers
Keys no widget used -> ExplorerCommand (command_for) or the settings and viewer handlers
trend-ui Surface (colour mode and OutputOptions from settings) -> trend-term Session -> terminal
```


## Things worth knowing

- **Thumbnails come from the file's content.** ExploreMinal asks `trend-media` what a file is
  from its first bytes, before trusting its extension. A real picture or frame is used when
  there is one; otherwise the kind's icon.
- **Previews are cached at three levels.** Two to six workers decode a preview once, shrink it
  to at most 384 px, and store it as a small PNG on disk. Shrunk previews also stay in memory
  (96 MB) across folder changes, and the encoded cells are kept per card size and render
  settings (32 MB). Changing the encoder, sampling or dithering changes the key, so new
  settings show at once. `cargo run --release --example thumbnail_timing -- FOLDER` measures
  a folder.
- **One worker plays media.** The viewer keeps only the latest frame. ExploreMinal decides when
  to open and close, the quality asked for, and a photo's fit, zoom and pan;
  `trend-media::PreviewSession` owns decoding and timing.
- **Video sound follows the picture.** With `ffplay` present, the media session is the clock:
  sound is restarted at the right time after a seek or a pause.
- **3D models load in the background.** `trend-3d` loads and renders into pixels; ExploreMinal
  owns the viewer: when to load, the camera, and the options panel.
- **The pixel view reads, never writes.** It takes the viewer's pixels after the terminal
  encode, so turning it on changes nothing in the terminal.
