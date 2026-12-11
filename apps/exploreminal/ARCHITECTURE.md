# Exploreminal Architecture

## Assessment

Exploreminal began as a small Rust filesystem/state library. TRend-Clean already provides the correct rendering primitives: RGBA input, half-block `CellFrame` output, color degradation, bounded frame caching, resize-aware geometry, and incremental ANSI presentation. Those responsibilities remain unchanged in TRend.

Music Terminal demonstrates useful lifecycle and interaction patterns through Textual: normalized widget events, keyboard and pointer actions sharing state transitions, bounded/debounced media work, resize rejection for stale frames, and explicit worker cleanup. Exploreminal adapts those patterns natively rather than depending on its Python runtime. See [MUSIC_TERMINAL_REFERENCE.md](MUSIC_TERMINAL_REFERENCE.md).

## Module Boundaries

| Module | Responsibility |
| --- | --- |
| `filesystem` | Local filesystem provider, entries, metadata, classification, volumes, platform details |
| `input` | Device-neutral key, pointer, touch-source, gesture, scroll, drag, and resize events |
| `terminal` | Terminal capability detection (with the Windows overrides); the older crossterm session and input adapter, which the app no longer uses |
| `state` | Current directory, history, selection, search, address editing, and view mode |
| `commands` | Input-event to Explorer-command mapping |
| `layout` | Deterministic full, compact, and minimal rectangles, and the `UiScale` that grows icons and cards with the terminal's cell count |
| `view` | Borrowed grid/list presentation models, card metrics with minimum sizes, and metadata formatting |
| `icons` | Provided PNG registry, bounded one-time RGBA source decode, and bounded TRend `CellFrame` cache |
| `ui` | The interface, drawn with `trend-ui`: menu bar, toolbar, path, search, places, grid and list, status bar, settings and viewer windows, menus and messages. It answers each frame with `Action`s for the event loop |
| `imaging` | The single RGBA -> cells path: TRend `ImageSource` -> optional ordered dither -> selected `CellEncoder` through a TRend `Surface` (replaces the legacy `Renderer` facade) |
| `pixel_host` | Optional second output for the media viewer: captures `Surface::pixels()` and `source_mapping().content()` placement, serves them on 127.0.0.1, and reconstructs them (WebGL2 page; CPU reference in `pixel_host::recon`) |
| `media` | File-handler dispatch, bounded asynchronous thumbnail policy, integrated playback sessions, stale generations, and the memory preview caches |
| `model` | 3D models through `trend-3d`: detection, thumbnails, the model-file icon, and the interactive model viewer (background load, orbit camera, render modes) |
| `viewer_settings` | The model viewer's look (environment, background, key light), its option rows, `model-viewer.conf`, and the environment library (presets and user panoramas) |
| `bigtext` | Scaled labels and headings: text drawn as pixels by `trend-text` through the sextant encoder, cached per label; falls back to cell text when a label has fewer than 3 rows |
| `textures` | Picture decoding for `trend-3d` (PNG, JPEG, TGA, BMP through `image`), handed to its loaders as an `ImageDecoder` |
| `plugins` | The plug-ins a program installs at start (`exploreminal-plugin` traits): model formats and archive formats |
| `archives` | Archives as folders: background unpacking into the cache, progress, cache pruning |
| `thumbcache` | Persistent disk cache of downscaled previews (PNG, keyed by path, size and mtime; LRU pruning) |
| TRend | RGBA sampling, terminal cells, color modes, and incremental ANSI output |

The executable owns the event loop and applies commands to state. UI code never reads the filesystem directly, and filesystem code never emits terminal output.

## Current Data Flow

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

As a TRend showcase app (`apps/exploreminal`), ExploreMinal builds against the TRend repository it sits in. The pixel host only reads the viewer's surface after the terminal encode: TRend still decodes and exposes; the pixel host owns the pixel experience (placement through `source_mapping().content()`, footprint compensation, Catmull-Rom, GPU or CPU).

3D models follow the same split. `trend-3d` is an optional crate next to the adapters, with no dependencies besides `trend`; the TRend core is unchanged. It loads and renders models into pixels; ExploreMinal owns the viewer: when to load, camera input, render modes and where the cells go. `trend-3d` has no image codecs: the app passes `textures::decode_texture` to `load_with`, so model textures (glTF images, OBJ `map_Kd` and friends) are decoded by the `image` crate the app already uses, and the 3D crate keeps no dependencies besides `trend`. The viewer's own options (`viewer_settings`) are appended after the document's options, so plug-in documents and plain files share one panel and one set of controls. The viewer draws through `CellImager::draw_native`, which hands the selected encoder's pixel buffer and `RasterSpec` to the renderer, so the projection uses the encoder's real pixel aspect.

Thumbnail priority is actual media content first, then the supplied category icon. Production preview support follows `trend-media` plus the active TRend backend capability matrix. ExploreMinal asks `MediaSource::capabilities(path, None)` for content-first admission, so detection and decode support come from TRend's bounded magic-byte and format-capability logic rather than a second Explorer-maintained extension table. Unsupported extensions and decode failures are nonfatal and retain the icon fallback. Exploreminal owns visibility, scheduling, cache policy (disk cache, memory budgets, preview downscaling), and dropping queued work for a folder the user has left; TRend and its adapters own detection contracts, decode bounds, RGBA scaling, cell generation, and ANSI presentation.

The integrated viewer uses one latest-frame worker. ExploreMinal owns open/close policy, modal controls, text limits, requested quality, static-photo fit/zoom/pan state, and the optional external audio process; `trend-media::PreviewSession` owns media timing, looping, pause/resume, and seeking; TRend owns transforms, sampling, dithering, and cell generation. Animated-image sessions loop over the adapter duration, video sessions complete at duration and can restart for a later seek, and static images reuse their decoded source. Every viewer result carries its complete path, viewport, fit, zoom, pan, sampling, and dithering identity, so a stale frame cannot overwrite resized or newly transformed content.

For video with audio, ExploreMinal treats the TRend media session as the master clock. External audio is restarted at the requested media time after open, resume, exact seek, relative seek, or volume changes, and is stopped immediately on pause, decode failure, viewer close, or end-of-media.

Quality names match the renderer reference exactly: Fast maps to `SamplingFilter::Nearest`, Balanced to `SamplingFilter::Bilinear`, and Quality to `SamplingFilter::Area`. Sampling and dithering are part of rendered thumbnail/icon cache identity and are passed on every viewer frame, so changing settings immediately affects new rendering without coupling TRend to Explorer state.

ExploreMinal now uses `TerminalCapabilities::detect()` as its default environment probe, keeping Windows-specific capability overrides local while inheriting TRend's Android and Termux detection behavior.

## Compatibility Position

The code is designed behind cross-platform interfaces and contains Windows, macOS, and Unix system-open implementations. Only the current Windows environment has been executed. Pointer handling is unit-tested through the normalized adapter but has not been live-tested with a mouse or touchscreen. Explicit touch identity depends on terminal protocol support; the application reports `PointerSource::Unknown` when a terminal cannot distinguish mouse from touch.