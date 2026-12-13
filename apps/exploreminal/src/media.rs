use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use trend::{
    CacheInsert, CellAspect, CellFrame, CellFrameCache, Color, FitMode, PixelFormat,
    PixelFrameView, RasterSpec, RenderError, RenderGeometry, RenderTransform, Viewport,
};
use trend_media::{
    AdapterCapabilities, MediaInfo, MediaKind, MediaLimits, MediaSource, PreviewRange,
    PreviewSession, SessionState,
};

use crate::filesystem::{FileEntry, FileType};
use crate::imaging::{CellImager, ImageJob};
use crate::pixel_host::{self, PixelSink};
use crate::settings::{CellStyle, DitherLevel, RenderSampling};
use crate::thumbcache::{self, ThumbnailStore};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ApplicationKind {
    ImageViewer,
    VideoPlayer,
    AudioPlayer,
    TextViewer,
    DocumentViewer,
    SystemDefault,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewerKind {
    Media,
    Text,
    /// A 3D model, shown by the `trend-3d` model viewer.
    Model,
}

pub fn integrated_viewer_kind(entry: &FileEntry) -> Option<ViewerKind> {
    if entry.kind == FileType::Model && crate::model::is_model(&entry.path) {
        Some(ViewerKind::Model)
    } else if media_capabilities(entry).is_some_and(|capabilities| capabilities.can_render) {
        Some(ViewerKind::Media)
    } else if matches!(entry.kind, FileType::Text | FileType::Code) {
        Some(ViewerKind::Text)
    } else {
        None
    }
}

fn media_capabilities(entry: &FileEntry) -> Option<AdapterCapabilities> {
    MediaSource::capabilities(&entry.path, None).ok()
}

pub trait ApplicationDispatcher {
    fn handler_for(&self, entry: &FileEntry) -> ApplicationKind;
    fn open(&mut self, entry: &FileEntry) -> io::Result<()>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SystemDispatcher;

impl ApplicationDispatcher for SystemDispatcher {
    fn handler_for(&self, entry: &FileEntry) -> ApplicationKind {
        match entry.kind {
            FileType::Image => ApplicationKind::ImageViewer,
            FileType::Video => ApplicationKind::VideoPlayer,
            FileType::Audio => ApplicationKind::AudioPlayer,
            FileType::Text | FileType::Code => ApplicationKind::TextViewer,
            FileType::Pdf => ApplicationKind::DocumentViewer,
            _ => ApplicationKind::SystemDefault,
        }
    }

    fn open(&mut self, entry: &FileEntry) -> io::Result<()> {
        open_with_system(&entry.path)
    }
}

#[cfg(windows)]
fn open_with_system(path: &Path) -> io::Result<()> {
    Command::new("explorer.exe")
        .arg(absolute(path))
        .spawn()
        .map(|_| ())
}

#[cfg(target_os = "macos")]
fn open_with_system(path: &Path) -> io::Result<()> {
    Command::new("open").arg(absolute(path)).spawn().map(|_| ())
}

#[cfg(target_os = "android")]
fn open_with_system(path: &Path) -> io::Result<()> {
    Command::new("termux-open")
        .arg(absolute(path))
        .spawn()
        .map(|_| ())
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
fn open_with_system(path: &Path) -> io::Result<()> {
    Command::new("xdg-open")
        .arg(absolute(path))
        .spawn()
        .map(|_| ())
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewFrame {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub stride: usize,
}

impl PreviewFrame {
    fn from_view(view: PixelFrameView<'_>) -> Self {
        Self {
            pixels: view.pixels().to_vec(),
            width: view.width(),
            height: view.height(),
            stride: view.stride(),
        }
    }
}

pub trait PreviewProvider {
    fn preview(
        &mut self,
        entry: &FileEntry,
        target_width: u16,
        target_height: u16,
    ) -> io::Result<Option<PreviewFrame>>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NoPreview;

impl PreviewProvider for NoPreview {
    fn preview(&mut self, _: &FileEntry, _: u16, _: u16) -> io::Result<Option<PreviewFrame>> {
        Ok(None)
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ThumbnailKey {
    path: PathBuf,
    size: u64,
    modified: Option<SystemTime>,
}

impl ThumbnailKey {
    fn from_entry(entry: &FileEntry) -> Self {
        Self {
            path: entry.path.clone(),
            size: entry.size,
            modified: entry.modified,
        }
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct RenderKey {
    source: ThumbnailKey,
    width: u16,
    height: u16,
    sampling: RenderSampling,
    dithering: DitherLevel,
    style: CellStyle,
}

#[derive(Debug)]
struct DecodeResult {
    key: ThumbnailKey,
    outcome: DecodeOutcome,
}

#[derive(Debug)]
enum DecodeOutcome {
    /// Read from the disk cache.
    Cached(PreviewFrame),
    /// Decoded from the file (and written to the disk cache).
    Decoded(PreviewFrame),
    /// The file has no preview.
    Unavailable,
    /// The folder changed before a worker got to the job; it was dropped undecoded.
    Skipped,
}

/// Counts of where previews came from, for timing and tests.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ThumbnailStats {
    pub disk_hits: u64,
    pub decoded: u64,
    pub unavailable: u64,
}

struct DecodedPreview {
    frame: Option<PreviewFrame>,
    last_used: u64,
}

impl DecodedPreview {
    fn bytes(&self) -> usize {
        self.frame
            .as_ref()
            .map_or(64, |frame| frame.pixels.len() + 64)
    }
}

impl std::fmt::Debug for DecodedPreview {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DecodedPreview")
            .field("available", &self.frame.is_some())
            .field("last_used", &self.last_used)
            .finish()
    }
}

#[derive(Debug)]
struct DecodeJob {
    epoch: u64,
    key: ThumbnailKey,
}

/// Grid previews.
///
/// Three cache levels keep folders fast to open:
/// 1. rendered cell frames, per preview and card size and render settings (`rendered`);
/// 2. downscaled preview pixels in memory, kept across folder changes within a byte budget
///    (`decoded`), so going back to a folder renders at once;
/// 3. the same downscaled pixels on disk ([`ThumbnailStore`]), so a folder opened in an earlier run
///    skips decoding.
///
/// Decoding and disk reads run on worker threads; the UI thread only renders cells from previews of
/// at most [`thumbcache::PREVIEW_MAX_EDGE`] pixels.
#[derive(Debug)]
pub struct ThumbnailManager {
    jobs: Option<SyncSender<DecodeJob>>,
    results: Receiver<DecodeResult>,
    workers: Vec<JoinHandle<()>>,
    pending: HashMap<ThumbnailKey, ()>,
    decoded: HashMap<ThumbnailKey, DecodedPreview>,
    decoded_bytes: usize,
    max_decoded_bytes: usize,
    use_clock: u64,
    capable: HashMap<ThumbnailKey, bool>,
    imager: CellImager,
    rendered: CellFrameCache<RenderKey>,
    /// The last thumbnail too large for the cache (a card filling a large terminal), kept
    /// here so it can still be drawn.
    oversized: Option<(RenderKey, CellFrame)>,
    generation: u64,
    context: Option<PathBuf>,
    epoch: u64,
    shared_epoch: Arc<AtomicU64>,
    stats: ThumbnailStats,
}

#[derive(Debug)]
struct ViewerJob {
    path: PathBuf,
    render: ViewerRenderIdentity,
    wall_now: Duration,
    paused: bool,
    volume: u8,
    seek_revision: u64,
    seek_target: Duration,
    generation: u64,
    /// Set while the pixel view is on: the worker also publishes TRend's subcell image there.
    pixel_sink: Option<PixelSink>,
}

#[derive(Debug)]
enum ViewerCommand {
    Update(ViewerJob),
    /// Stops playback. The sink, if any, is set idle by the worker once any frame it was still
    /// drawing is done, so that a late frame cannot land on the pixel view after the close.
    Close(Option<PixelSink>),
}

fn send_viewer_close(jobs: &SyncSender<ViewerCommand>, sink: Option<PixelSink>) {
    let _ = jobs.send(ViewerCommand::Close(sink));
}

const VIEWER_CLOSED_STATUS: &str =
    "The media viewer is closed. Open an image or video in ExploreMinal.";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ViewerRenderIdentity {
    width: u16,
    height: u16,
    fit: FitMode,
    zoom_percent: u16,
    pan_x_cells: i32,
    pan_y_cells: i32,
    sampling: RenderSampling,
    dithering: DitherLevel,
    style: CellStyle,
}

impl ViewerRenderIdentity {
    /// The same picture without the pan: what a photo canvas is drawn for.
    const fn unpanned(self) -> Self {
        Self {
            pan_x_cells: 0,
            pan_y_cells: 0,
            ..self
        }
    }
}

/// The most cells a photo canvas may hold; a bigger one is drawn view by view instead.
const MAX_CANVAS_CELLS: u32 = 1_000_000;

/// The size in cells of the whole photo at its fit and zoom, when that is larger than the view
/// on either side (so it can be panned). At least the view's size on both sides. `None` when the
/// photo fits in the view, or would need more than [`MAX_CANVAS_CELLS`].
fn photo_canvas(
    source_width: u32,
    source_height: u32,
    render: ViewerRenderIdentity,
) -> Option<Viewport> {
    let (across, down) = photo_extent(source_width, source_height, render)?;
    if across.saturating_mul(down) > MAX_CANVAS_CELLS {
        return None;
    }
    Some(Viewport {
        width: u16::try_from(across).ok()?,
        height: u16::try_from(down).ok()?,
    })
}

/// [`photo_canvas`]'s size before the limit on cells, as (across, down).
fn photo_extent(
    source_width: u32,
    source_height: u32,
    render: ViewerRenderIdentity,
) -> Option<(u32, u32)> {
    let viewport = Viewport {
        width: render.width,
        height: render.height,
    };
    let grid = render.style.encoder().grid();
    let spec = RasterSpec::new(viewport, grid, CellAspect::default()).ok()?;
    let geometry = RenderGeometry::calculate_for_spec(
        source_width,
        source_height,
        &spec,
        render.fit,
        RenderTransform {
            zoom_percent: render.zoom_percent,
            ..RenderTransform::default()
        },
    )
    .ok()?;
    let across = geometry
        .sample_width
        .div_ceil(u32::from(grid.columns.max(1)));
    let down = geometry.sample_height.div_ceil(u32::from(grid.rows.max(1)));
    if across <= u32::from(viewport.width) && down <= u32::from(viewport.height) {
        return None;
    }
    Some((
        across.max(u32::from(viewport.width)),
        down.max(u32::from(viewport.height)),
    ))
}

/// Copies the part of `source` that starts at (`left`, `top`) into `out`, sized `width` by
/// `height`. Where the view goes past the source's edges the cells are left empty.
fn crop_into(
    source: &CellFrame,
    left: i32,
    top: i32,
    width: u16,
    height: u16,
    out: &mut CellFrame,
) {
    if out.resize(width, height).is_err() {
        return;
    }
    out.clear();
    let (source_width, source_height) = (i32::from(source.width()), i32::from(source.height()));
    let first = left.clamp(0, source_width);
    let last = (left + i32::from(width)).clamp(0, source_width);
    if first >= last {
        return;
    }
    let span = (last - first) as usize;
    let into = (first - left) as usize;
    for row in 0..i32::from(height) {
        let from_row = top + row;
        if !(0..source_height).contains(&from_row) {
            continue;
        }
        let from = from_row as usize * source_width as usize + first as usize;
        let to = row as usize * usize::from(width) + into;
        out.cells_mut()[to..to + span].copy_from_slice(&source.cells()[from..from + span]);
    }
}

/// About the colour a cell shows in its upper (`lower` false) or lower half; `ground` for a
/// cell that shows what is under it.
fn cell_colour(cell: trend::Cell, lower: bool, ground: Color) -> Color {
    let pick = |colour: Color| {
        if colour == Color::DEFAULT {
            ground
        } else {
            colour
        }
    };
    let (foreground, background) = (pick(cell.foreground), pick(cell.background));
    match char::from_u32(cell.glyph) {
        Some('▀') => {
            if lower {
                background
            } else {
                foreground
            }
        }
        Some('▄') => {
            if lower {
                foreground
            } else {
                background
            }
        }
        Some(' ') | None => background,
        Some('█') => foreground,
        Some(_) => Color::rgb(
            ((u16::from(foreground.red) + u16::from(background.red)) / 2) as u8,
            ((u16::from(foreground.green) + u16::from(background.green)) / 2) as u8,
            ((u16::from(foreground.blue) + u16::from(background.blue)) / 2) as u8,
        ),
    }
}

/// A colour at about two fifths of its brightness: the part of the overview out of view.
const fn darken(colour: Color) -> Color {
    Color::rgb(
        (colour.red as u16 * 2 / 5) as u8,
        (colour.green as u16 * 2 / 5) as u8,
        (colour.blue as u16 * 2 / 5) as u8,
    )
}

/// Where the view sits on a photo canvas larger than it, for the overview in the corner.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PhotoWindow {
    /// The whole photo's size in cells.
    pub canvas: (u16, u16),
    /// The view's top-left corner on the photo, in cells.
    pub offset: (u16, u16),
    /// The view's size in cells.
    pub view: (u16, u16),
}

#[derive(Debug)]
struct ViewerResult {
    path: PathBuf,
    render: ViewerRenderIdentity,
    frame: Option<CellFrame>,
    /// Whether `frame` is the whole photo (a canvas to pan over) rather than the view.
    canvas: bool,
    info: Option<MediaInfo>,
    position: Duration,
    error: Option<String>,
}

pub struct MediaViewer {
    jobs: Option<SyncSender<ViewerCommand>>,
    results: Receiver<ViewerResult>,
    worker: Option<JoinHandle<()>>,
    started: Instant,
    path: Option<PathBuf>,
    /// The last picture the worker made, what it was made for, and whether it is a canvas.
    latest: Option<(CellFrame, ViewerRenderIdentity, bool)>,
    /// What [`Self::update`] hands out when it has to cut or centre `latest`.
    shown: CellFrame,
    window: Option<PhotoWindow>,
    info: Option<MediaInfo>,
    position: Duration,
    error: Option<String>,
    paused: bool,
    seek_revision: u64,
    seek_target: Duration,
    generation: u64,
    fit: FitMode,
    zoom_percent: u16,
    pan_x_cells: i32,
    pan_y_cells: i32,
    volume: u8,
    audio_available: bool,
    pixel_sink: Option<PixelSink>,
}

impl std::fmt::Debug for MediaViewer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MediaViewer")
            .field("path", &self.path)
            .field("info", &self.info)
            .field("position", &self.position)
            .field("error", &self.error)
            .field("paused", &self.paused)
            .finish_non_exhaustive()
    }
}

impl Default for MediaViewer {
    fn default() -> Self {
        let (job_sender, job_receiver) = mpsc::sync_channel(1);
        let (result_sender, result_receiver) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("exploreminal-media-viewer".into())
            .spawn(move || media_viewer_worker(job_receiver, result_sender))
            .expect("media viewer worker creation must succeed");
        Self {
            jobs: Some(job_sender),
            results: result_receiver,
            worker: Some(worker),
            started: Instant::now(),
            path: None,
            latest: None,
            shown: CellFrame::default(),
            window: None,
            info: None,
            position: Duration::ZERO,
            error: None,
            paused: false,
            seek_revision: 0,
            seek_target: Duration::ZERO,
            generation: 0,
            fit: FitMode::Contain,
            zoom_percent: 100,
            pan_x_cells: 0,
            pan_y_cells: 0,
            volume: 100,
            audio_available: ffplay_path().is_some(),
            pixel_sink: None,
        }
    }
}

impl MediaViewer {
    pub fn update(
        &mut self,
        path: &Path,
        width: u16,
        height: u16,
        sampling: RenderSampling,
        dithering: DitherLevel,
        style: CellStyle,
    ) -> Option<&CellFrame> {
        if self.path.as_deref() != Some(path) {
            self.path = Some(path.to_path_buf());
            self.latest = None;
            self.window = None;
            self.info = None;
            self.error = None;
            self.position = Duration::ZERO;
            self.paused = false;
            self.seek_revision = self.seek_revision.wrapping_add(1);
            self.seek_target = Duration::ZERO;
            self.reset_photo_view();
        }
        let render = ViewerRenderIdentity {
            width,
            height,
            fit: self.fit,
            zoom_percent: self.zoom_percent,
            pan_x_cells: self.pan_x_cells,
            pan_y_cells: self.pan_y_cells,
            sampling,
            dithering,
            style,
        };
        self.accept_results(path);
        // Keep a photo's pan inside the photo (none when it all fits), so that moving back
        // answers at once.
        if let Some(info) = self.info.filter(|info| info.kind == MediaKind::Image) {
            let (across, down) = photo_extent(info.width, info.height, render)
                .unwrap_or((u32::from(width), u32::from(height)));
            let room_x = across.saturating_sub(u32::from(width)).min(i32::MAX as u32) as i32;
            let room_y = down.saturating_sub(u32::from(height)).min(i32::MAX as u32) as i32;
            self.pan_x_cells = self.pan_x_cells.clamp(-(room_x / 2), room_x - room_x / 2);
            self.pan_y_cells = self.pan_y_cells.clamp(-(room_y / 2), room_y - room_y / 2);
        }
        let render = ViewerRenderIdentity {
            pan_x_cells: self.pan_x_cells,
            pan_y_cells: self.pan_y_cells,
            ..render
        };
        self.generation = self.generation.wrapping_add(1);
        if width > 0 && height > 0 {
            let _ = self.jobs.as_ref().map(|jobs| {
                jobs.try_send(ViewerCommand::Update(ViewerJob {
                    path: path.to_path_buf(),
                    render,
                    wall_now: self.started.elapsed(),
                    paused: self.paused,
                    volume: self.volume,
                    seek_revision: self.seek_revision,
                    seek_target: self.seek_target,
                    generation: self.generation,
                    pixel_sink: self.pixel_sink.clone(),
                }))
            });
        }
        self.picture(render)
    }

    /// The picture for `render`: the worker's own when it was made for exactly this, else the
    /// view cut from the photo canvas (panning needs no new render), else the last picture
    /// centred in the view until the new one comes (no blank flash on zoom or resize).
    fn picture(&mut self, render: ViewerRenderIdentity) -> Option<&CellFrame> {
        self.window = None;
        let (frame, made_for, canvas) = self.latest.as_ref()?;
        let (width, height) = (render.width, render.height);
        if !canvas && *made_for == render {
            return self.latest.as_ref().map(|(frame, _, _)| frame);
        }
        let centre_x = (i32::from(frame.width()) - i32::from(width)) / 2;
        let centre_y = (i32::from(frame.height()) - i32::from(height)) / 2;
        let (left, top) = if *canvas {
            let room_x = (i32::from(frame.width()) - i32::from(width)).max(0);
            let room_y = (i32::from(frame.height()) - i32::from(height)).max(0);
            let left = if room_x > 0 {
                (centre_x + render.pan_x_cells).clamp(0, room_x)
            } else {
                centre_x
            };
            let top = if room_y > 0 {
                (centre_y + render.pan_y_cells).clamp(0, room_y)
            } else {
                centre_y
            };
            if made_for.unpanned() == render.unpanned() {
                self.window = Some(PhotoWindow {
                    canvas: (frame.width(), frame.height()),
                    offset: (left.max(0) as u16, top.max(0) as u16),
                    view: (width.min(frame.width()), height.min(frame.height())),
                });
            }
            (left, top)
        } else {
            (centre_x, centre_y)
        };
        crop_into(frame, left, top, width, height, &mut self.shown);
        Some(&self.shown)
    }

    /// A small picture of the whole photo, `columns` by `rows` cells in half blocks, with the
    /// part outside the view darkened. `None` when the photo fits in the view.
    pub fn photo_overview(&self, columns: u16, rows: u16, ground: Color) -> Option<CellFrame> {
        let window = self.window?;
        let (canvas, _, true) = self.latest.as_ref()? else {
            return None;
        };
        let mut map = CellFrame::default();
        map.resize(columns, rows).ok()?;
        let (canvas_w, canvas_h) = (f32::from(canvas.width()), f32::from(canvas.height()));
        let inside = |x: f32, y: f32| {
            x >= f32::from(window.offset.0)
                && x < f32::from(window.offset.0 + window.view.0)
                && y >= f32::from(window.offset.1)
                && y < f32::from(window.offset.1 + window.view.1)
        };
        // The colour of the canvas at a point, and darkened when outside the view.
        let colour_at = |x: f32, y: f32| {
            let column = (x as u16).min(canvas.width() - 1);
            let row = (y as u16).min(canvas.height() - 1);
            let cell = canvas.cells()
                [usize::from(row) * usize::from(canvas.width()) + usize::from(column)];
            let lower = y.fract() >= 0.5;
            let colour = cell_colour(cell, lower, ground);
            if inside(x, y) { colour } else { darken(colour) }
        };
        for row in 0..rows {
            for column in 0..columns {
                let x = (f32::from(column) + 0.5) / f32::from(columns) * canvas_w;
                let top = (f32::from(row) + 0.25) / f32::from(rows) * canvas_h;
                let bottom = (f32::from(row) + 0.75) / f32::from(rows) * canvas_h;
                map.cells_mut()[usize::from(row) * usize::from(columns) + usize::from(column)] =
                    trend::Cell::half_block(colour_at(x, top), colour_at(x, bottom));
            }
        }
        Some(map)
    }

    /// Where the view sits on a photo that is larger than it; `None` when it all fits.
    pub const fn photo_window(&self) -> Option<PhotoWindow> {
        self.window
    }

    pub fn toggle_playback(&mut self) {
        self.paused = !self.paused;
    }

    pub fn seek_by(&mut self, seconds: i64) {
        let target = if seconds.is_negative() {
            self.position
                .saturating_sub(Duration::from_secs(seconds.unsigned_abs()))
        } else {
            self.position
                .saturating_add(Duration::from_secs(seconds as u64))
        };
        let maximum = self
            .info
            .and_then(|info| info.duration)
            .unwrap_or(target)
            .saturating_sub(Duration::from_millis(1));
        self.seek_target = target.min(maximum);
        self.seek_revision = self.seek_revision.wrapping_add(1);
    }

    pub fn seek_to(&mut self, target: Duration) {
        let maximum = self
            .info
            .and_then(|info| info.duration)
            .unwrap_or(target)
            .saturating_sub(Duration::from_millis(1));
        self.seek_target = target.min(maximum);
        self.seek_revision = self.seek_revision.wrapping_add(1);
    }

    pub fn seek_to_fraction(&mut self, numerator: u16, denominator: u16) {
        let Some(duration) = self.info.and_then(|info| info.duration) else {
            return;
        };
        if denominator == 0 {
            self.seek_to(Duration::ZERO);
            return;
        }
        self.seek_to(nanos_to_duration(
            duration.as_nanos().saturating_mul(u128::from(numerator)) / u128::from(denominator),
        ));
    }

    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    pub const fn info(&self) -> Option<MediaInfo> {
        self.info
    }

    pub const fn position(&self) -> Duration {
        self.position
    }

    pub const fn volume(&self) -> u8 {
        self.volume
    }

    pub fn has_external_audio(&self) -> bool {
        self.audio_available
            && self
                .info
                .is_some_and(|info| info.kind == MediaKind::Video && info.audio_present)
    }

    pub fn adjust_volume(&mut self, delta: i16) {
        let adjusted = i16::from(self.volume).saturating_add(delta).clamp(0, 100);
        self.volume = adjusted as u8;
    }

    pub fn is_static_image(&self) -> bool {
        self.info.is_some_and(|info| info.kind == MediaKind::Image)
    }

    pub const fn photo_fit(&self) -> FitMode {
        self.fit
    }

    pub const fn photo_zoom(&self) -> u16 {
        self.zoom_percent
    }

    pub fn cycle_photo_fit(&mut self) {
        self.fit = match self.fit {
            FitMode::Contain => FitMode::Cover,
            FitMode::Cover => FitMode::Stretch,
            FitMode::Stretch => FitMode::Contain,
        };
        self.pan_x_cells = 0;
        self.pan_y_cells = 0;
    }

    pub fn zoom_photo(&mut self, delta: i16) {
        self.zoom_percent = self
            .zoom_percent
            .saturating_add_signed(delta)
            .clamp(25, 400);
    }

    pub fn pan_photo(&mut self, delta_x: i32, delta_y: i32) {
        self.pan_x_cells = self.pan_x_cells.saturating_add(delta_x);
        self.pan_y_cells = self.pan_y_cells.saturating_add(delta_y);
    }

    /// Zooms by `delta` percent keeping the point `from_centre` cells from the view's centre
    /// where it is (zooming about the pointer).
    pub fn zoom_photo_about(&mut self, delta: i16, from_centre_x: f32, from_centre_y: f32) {
        let before = f32::from(self.zoom_percent);
        self.zoom_photo(delta);
        let scale = f32::from(self.zoom_percent) / before;
        let about = |pan: i32, from_centre: f32| {
            ((pan as f32 + from_centre) * scale - from_centre).round() as i32
        };
        self.pan_x_cells = about(self.pan_x_cells, from_centre_x);
        self.pan_y_cells = about(self.pan_y_cells, from_centre_y);
    }

    pub fn reset_photo_view(&mut self) {
        self.fit = FitMode::Contain;
        self.zoom_percent = 100;
        self.pan_x_cells = 0;
        self.pan_y_cells = 0;
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Starts (`Some`) or stops (`None`) sending frames to the pixel host.
    pub fn set_pixel_sink(&mut self, sink: Option<PixelSink>) {
        self.pixel_sink = sink;
    }

    pub const fn pixel_view_active(&self) -> bool {
        self.pixel_sink.is_some()
    }

    pub fn close(&mut self) {
        if let Some(jobs) = &self.jobs {
            send_viewer_close(jobs, self.pixel_sink.clone());
        }
        if let Some(sink) = &self.pixel_sink {
            sink.idle(VIEWER_CLOSED_STATUS);
        }
        self.path = None;
        self.latest = None;
        self.window = None;
        self.info = None;
        self.error = None;
        self.position = Duration::ZERO;
    }

    fn accept_results(&mut self, path: &Path) {
        while let Ok(result) = self.results.try_recv() {
            if result.path != path {
                continue;
            }
            if let Some(frame) = result.frame {
                self.latest = Some((frame, result.render, result.canvas));
            }
            self.info = result.info;
            self.position = result.position;
            self.error = result.error;
        }
    }
}

impl Drop for MediaViewer {
    fn drop(&mut self) {
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Default for ThumbnailManager {
    fn default() -> Self {
        Self::with_store(ThumbnailStore::open_default())
    }
}

/// Upper bound on cached capability answers; the map is simply cleared when it fills.
const MAX_CAPABILITY_ENTRIES: usize = 16_384;

impl ThumbnailManager {
    /// A manager with the default worker count and cache budgets, using `store` as the disk cache.
    pub fn with_store(store: ThumbnailStore) -> Self {
        let workers = thread::available_parallelism()
            .map_or(2, |count| count.get().saturating_sub(1))
            .clamp(2, 6);
        Self::new(workers, 32, 96 * 1024 * 1024, 32 * 1024 * 1024, store)
    }

    pub fn new(
        worker_count: usize,
        queue_capacity: usize,
        max_decoded_bytes: usize,
        max_rendered_bytes: usize,
        store: ThumbnailStore,
    ) -> Self {
        let (job_sender, job_receiver) = mpsc::sync_channel::<DecodeJob>(queue_capacity);
        let (result_sender, result_receiver) = mpsc::channel();
        let shared_jobs = Arc::new(Mutex::new(job_receiver));
        let shared_epoch = Arc::new(AtomicU64::new(0));
        let workers = (0..worker_count.max(1))
            .map(|index| {
                let jobs = Arc::clone(&shared_jobs);
                let results = result_sender.clone();
                let epoch = Arc::clone(&shared_epoch);
                let store = store.clone();
                thread::Builder::new()
                    .name(format!("exploreminal-thumbnail-{index}"))
                    .spawn(move || thumbnail_worker(jobs, results, epoch, store))
                    .expect("thumbnail worker creation must succeed")
            })
            .collect();
        Self {
            jobs: Some(job_sender),
            results: result_receiver,
            workers,
            pending: HashMap::new(),
            decoded: HashMap::new(),
            decoded_bytes: 0,
            max_decoded_bytes: max_decoded_bytes.max(1),
            use_clock: 0,
            capable: HashMap::new(),
            imager: CellImager::new(),
            rendered: CellFrameCache::new(1024, max_rendered_bytes),
            oversized: None,
            generation: 0,
            context: None,
            epoch: 0,
            shared_epoch,
            stats: ThumbnailStats::default(),
        }
    }

    /// Switches to another folder. Queued work for the previous folder is dropped, but previews
    /// already decoded stay cached, so going back is instant.
    pub fn set_context(&mut self, path: &Path) {
        if self.context.as_deref() == Some(path) {
            return;
        }
        self.context = Some(path.to_path_buf());
        self.epoch = self.epoch.wrapping_add(1);
        self.shared_epoch.store(self.epoch, Ordering::Relaxed);
        self.pending.clear();
    }

    pub const fn stats(&self) -> ThumbnailStats {
        self.stats
    }

    /// True while previews requested for the current folder are still being loaded.
    pub fn is_loading(&self) -> bool {
        !self.pending.is_empty()
    }

    pub fn thumbnail(
        &mut self,
        entry: &FileEntry,
        width: u16,
        height: u16,
        sampling: RenderSampling,
        dithering: DitherLevel,
        style: CellStyle,
    ) -> Result<Option<&CellFrame>, RenderError> {
        self.accept_results();
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let source_key = ThumbnailKey::from_entry(entry);
        if !self.capable(&source_key, entry) {
            return Ok(None);
        }
        let render_key = RenderKey {
            source: source_key.clone(),
            width,
            height,
            sampling,
            dithering,
            style,
        };
        if self
            .oversized
            .as_ref()
            .is_some_and(|(held, _)| *held == render_key)
        {
            self.touch(&source_key);
            return Ok(self.oversized.as_ref().map(|(_, frame)| frame));
        }
        if self.rendered.get(&render_key).is_some() {
            self.touch(&source_key);
            return Ok(self.rendered.get(&render_key));
        }
        if !self.decoded.contains_key(&source_key) && !self.pending.contains_key(&source_key) {
            self.request(source_key.clone());
        }
        self.touch(&source_key);
        let Some(DecodedPreview {
            frame: Some(decoded),
            ..
        }) = self.decoded.get(&source_key)
        else {
            return Ok(None);
        };
        let source = PixelFrameView::new(
            &decoded.pixels,
            decoded.width,
            decoded.height,
            decoded.stride,
            PixelFormat::Rgba8,
            Duration::ZERO,
        )
        .expect("decoded thumbnail frame remains valid");
        self.generation = self.generation.saturating_add(1);
        let mut frame = CellFrame::default();
        let job = ImageJob::contain(
            source,
            Viewport { width, height },
            sampling.filter(),
            dithering.strength(),
            style,
        );
        self.imager.render(&job, self.generation, &mut frame)?;
        // The cache refuses a frame larger than its whole budget; that one is kept aside.
        if self.rendered.insert(render_key.clone(), frame.clone()) == CacheInsert::RejectedTooLarge
        {
            self.oversized = Some((render_key, frame));
            return Ok(self.oversized.as_ref().map(|(_, frame)| frame));
        }
        Ok(self.rendered.get(&render_key))
    }

    /// Forgets everything in memory (the disk cache is kept; changed files get new keys anyway).
    pub fn refresh(&mut self) {
        self.pending.clear();
        self.decoded.clear();
        self.decoded_bytes = 0;
        self.capable.clear();
        self.rendered.clear();
        self.oversized = None;
    }

    /// Whether `entry` can have a preview. Answered once per file version: the check reads the
    /// file's header, which is too slow to repeat for every card on every frame.
    fn capable(&mut self, key: &ThumbnailKey, entry: &FileEntry) -> bool {
        if let Some(&capable) = self.capable.get(key) {
            return capable;
        }
        if self.capable.len() >= MAX_CAPABILITY_ENTRIES {
            self.capable.clear();
        }
        let capable = preview_capable(entry);
        self.capable.insert(key.clone(), capable);
        capable
    }

    fn touch(&mut self, key: &ThumbnailKey) {
        if let Some(preview) = self.decoded.get_mut(key) {
            self.use_clock = self.use_clock.wrapping_add(1);
            preview.last_used = self.use_clock;
        }
    }

    fn request(&mut self, key: ThumbnailKey) {
        let Some(jobs) = &self.jobs else {
            return;
        };
        match jobs.try_send(DecodeJob {
            epoch: self.epoch,
            key: key.clone(),
        }) {
            Ok(()) => {
                self.pending.insert(key, ());
            }
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {}
        }
    }

    fn accept_results(&mut self) {
        while let Ok(result) = self.results.try_recv() {
            self.pending.remove(&result.key);
            let frame = match result.outcome {
                DecodeOutcome::Skipped => continue,
                DecodeOutcome::Cached(frame) => {
                    self.stats.disk_hits += 1;
                    Some(frame)
                }
                DecodeOutcome::Decoded(frame) => {
                    self.stats.decoded += 1;
                    Some(frame)
                }
                DecodeOutcome::Unavailable => {
                    self.stats.unavailable += 1;
                    None
                }
            };
            // Results for an earlier folder are kept too: the work is done and the user may go back.
            self.insert_decoded(result.key, frame);
        }
    }

    fn insert_decoded(&mut self, key: ThumbnailKey, frame: Option<PreviewFrame>) {
        self.use_clock = self.use_clock.wrapping_add(1);
        let preview = DecodedPreview {
            frame,
            last_used: self.use_clock,
        };
        self.decoded_bytes += preview.bytes();
        if let Some(previous) = self.decoded.insert(key, preview) {
            self.decoded_bytes -= previous.bytes();
        }
        while self.decoded_bytes > self.max_decoded_bytes && self.decoded.len() > 1 {
            let Some(oldest) = self
                .decoded
                .iter()
                .min_by_key(|(_, preview)| preview.last_used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(removed) = self.decoded.remove(&oldest) {
                self.decoded_bytes -= removed.bytes();
            }
        }
    }
}

impl Drop for ThumbnailManager {
    fn drop(&mut self) {
        self.jobs.take();
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}

fn preview_capable(entry: &FileEntry) -> bool {
    if entry.kind == FileType::Model {
        return crate::model::is_model(&entry.path);
    }
    media_capabilities(entry).is_some_and(|capabilities| capabilities.can_thumbnail)
}

fn thumbnail_worker(
    jobs: Arc<Mutex<Receiver<DecodeJob>>>,
    results: Sender<DecodeResult>,
    epoch: Arc<AtomicU64>,
    store: ThumbnailStore,
) {
    loop {
        let job = {
            let receiver = jobs.lock().expect("thumbnail queue lock poisoned");
            receiver.recv()
        };
        let Ok(job) = job else {
            break;
        };
        let (outcome, store_key) = if job.epoch != epoch.load(Ordering::Relaxed) {
            (DecodeOutcome::Skipped, None)
        } else {
            load_preview(&job.key, &store)
        };
        // A new preview goes to the UI first and to the disk cache after, so writing the cache
        // never delays showing it.
        let to_store = match (&outcome, store_key) {
            (DecodeOutcome::Decoded(frame), Some(key)) => Some((key, frame.clone())),
            _ => None,
        };
        if results
            .send(DecodeResult {
                key: job.key,
                outcome,
            })
            .is_err()
        {
            break;
        }
        if let Some((key, frame)) = to_store {
            let _ = store.store(key, &frame);
        }
    }
}

/// The preview for one file version: from the disk cache when it has one, otherwise decoded and
/// downscaled, with the disk-cache key to store it under.
fn load_preview(key: &ThumbnailKey, store: &ThumbnailStore) -> (DecodeOutcome, Option<u64>) {
    let cache_key = ThumbnailStore::key(&key.path, key.size, key.modified);
    if let Some(frame) = store.load(cache_key) {
        return (DecodeOutcome::Cached(frame), None);
    }
    let decoded = if crate::model::is_model(&key.path) {
        // 3D models are rendered by trend-3d at the cached preview size.
        crate::model::thumbnail(&key.path, 256)
    } else {
        decode_representative(&key.path).ok().flatten()
    };
    let Some(frame) =
        decoded.and_then(|frame| thumbcache::downscale(&frame, thumbcache::PREVIEW_MAX_EDGE))
    else {
        return (DecodeOutcome::Unavailable, None);
    };
    (DecodeOutcome::Decoded(frame), Some(cache_key))
}

fn media_viewer_worker(jobs: Receiver<ViewerCommand>, results: Sender<ViewerResult>) {
    let mut active_path: Option<PathBuf> = None;
    let mut session: Option<PreviewSession> = None;
    let mut imager = CellImager::parallel();
    let mut frame = CellFrame::default();
    let mut paused = false;
    let mut seek_revision = 0;
    let mut last_position = Duration::ZERO;
    let mut audio = ExternalAudioPlayer::default();
    let mut force_audio_sync = false;
    // What the photo on screen was last drawn for: a still photo is drawn once, not every frame.
    let mut drawn: Option<ViewerRenderIdentity> = None;
    while let Ok(command) = jobs.recv() {
        let job = match command {
            ViewerCommand::Update(job) => job,
            ViewerCommand::Close(sink) => {
                if let Some(sink) = sink {
                    sink.idle(VIEWER_CLOSED_STATUS);
                }
                audio.stop();
                drawn = None;
                active_path = None;
                session = None;
                paused = false;
                seek_revision = 0;
                last_position = Duration::ZERO;
                force_audio_sync = false;
                continue;
            }
        };
        let opened = if active_path.as_ref() != Some(&job.path) {
            audio.stop();
            last_position = Duration::ZERO;
            force_audio_sync = true;
            drawn = None;
            active_path = Some(job.path.clone());
            session = None;
            open_viewer_session(&job.path, job.wall_now).map(|next| {
                session = Some(next);
                paused = false;
                seek_revision = job.seek_revision;
            })
        } else {
            Ok(())
        };
        let result = opened.map_err(|error| error.to_string()).and_then(|()| {
            let session = session.as_mut().expect("opened viewer session exists");
            let info = session.info();
            if paused != job.paused {
                if job.paused {
                    session.pause(job.wall_now);
                    audio.pause();
                } else {
                    session.resume(job.wall_now);
                    force_audio_sync = true;
                }
                paused = job.paused;
            }
            if seek_revision != job.seek_revision {
                if session.state() == SessionState::Completed {
                    session
                        .restart(job.wall_now)
                        .map_err(|error| error.to_string())?;
                }
                session
                    .seek(job.seek_target, job.wall_now)
                    .map_err(|error| error.to_string())?;
                audio.pause();
                force_audio_sync = true;
                seek_revision = job.seek_revision;
            }
            let view = if info.kind == MediaKind::Image {
                session
                    .representative_frame()
                    .map_err(|error| error.to_string())?
            } else {
                session
                    .frame_for_time(job.wall_now)
                    .map_err(|error| error.to_string())?
            };
            let position = view.map_or(info.duration.unwrap_or(job.seek_target), |view| {
                view.timestamp()
            });
            last_position = position;
            audio.sync(
                &job.path,
                info,
                position,
                !job.paused,
                job.volume,
                force_audio_sync,
            );
            force_audio_sync = false;
            let publishing = job
                .pixel_sink
                .as_ref()
                .is_some_and(|sink| sink.is_publishing());
            if let Some(view) = view {
                // A photo larger than the view is drawn whole, once, and panned by cutting.
                let canvas = (info.kind == MediaKind::Image && !publishing)
                    .then(|| photo_canvas(view.width(), view.height(), job.render))
                    .flatten();
                let made_for = if canvas.is_some() {
                    job.render.unpanned()
                } else {
                    job.render
                };
                if info.kind == MediaKind::Image && !publishing && drawn == Some(made_for) {
                    return Ok((None, false, made_for, info, position));
                }
                let (viewport, fit, pan) = match canvas {
                    Some(canvas) => (
                        canvas,
                        if job.render.fit == FitMode::Stretch {
                            FitMode::Stretch
                        } else {
                            FitMode::Contain
                        },
                        (0, 0),
                    ),
                    None => (
                        Viewport {
                            width: job.render.width,
                            height: job.render.height,
                        },
                        job.render.fit,
                        (job.render.pan_x_cells, job.render.pan_y_cells),
                    ),
                };
                let zoom = if canvas.is_some() {
                    100
                } else {
                    job.render.zoom_percent
                };
                let image_job = ImageJob {
                    source: view,
                    viewport,
                    fit,
                    sampling: job.render.sampling.filter(),
                    dither_strength: job.render.dithering.strength(),
                    transform: RenderTransform {
                        zoom_percent: zoom,
                        pan_x_cells: pan.0,
                        pan_y_cells: pan.1,
                        ..RenderTransform::default()
                    },
                    style: job.render.style,
                };
                let started = Instant::now();
                imager
                    .render(&image_job, job.generation, &mut frame)
                    .map_err(|error| error.to_string())?;
                let encode_ms = started.elapsed().as_secs_f64() * 1e3;
                // The same encode feeds the pixel host: pixels() + content() placement.
                if let Some(sink) = job.pixel_sink.as_ref().filter(|sink| sink.is_publishing())
                    && let Some(surface) = imager.surface()
                {
                    let label = job
                        .path
                        .file_name()
                        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
                    if let Some(capture) = pixel_host::capture(
                        surface,
                        &image_job,
                        &label,
                        job.render.style.label(),
                        encode_ms,
                    ) {
                        sink.publish(capture);
                    }
                }
                drawn = (info.kind == MediaKind::Image).then_some(made_for);
                Ok((
                    Some(frame.clone()),
                    canvas.is_some(),
                    made_for,
                    info,
                    position,
                ))
            } else {
                if session.state() == SessionState::Completed {
                    audio.pause();
                }
                Ok((None, false, job.render, info, position))
            }
        });
        let output = match result {
            Ok((frame, canvas, made_for, info, position)) => ViewerResult {
                path: job.path,
                render: made_for,
                frame,
                canvas,
                info: Some(info),
                position,
                error: None,
            },
            Err(error) => ViewerResult {
                path: job.path,
                render: job.render,
                frame: None,
                canvas: false,
                info: session.as_ref().map(PreviewSession::info),
                position: job.seek_target,
                error: Some(error),
            },
        };
        if output.error.is_some() {
            audio.stop();
        }
        let _ = results.send(output);
    }
}

#[derive(Debug)]
struct ExternalAudioPlayer {
    executable: Option<PathBuf>,
    child: Option<Child>,
    path: Option<PathBuf>,
    volume: u8,
}

impl Default for ExternalAudioPlayer {
    fn default() -> Self {
        Self {
            executable: ffplay_path(),
            child: None,
            path: None,
            volume: 100,
        }
    }
}

impl ExternalAudioPlayer {
    fn sync(
        &mut self,
        path: &Path,
        info: MediaInfo,
        position: Duration,
        playing: bool,
        volume: u8,
        force_restart: bool,
    ) {
        if info.kind != MediaKind::Video || !info.audio_present {
            self.stop();
            return;
        }
        if volume != self.volume {
            self.volume = volume;
            if playing {
                self.start(path, position);
            }
            return;
        }
        if !playing {
            self.pause();
        } else if audio_restart_needed(
            force_restart,
            self.path.as_deref() != Some(path),
            !self.is_running(),
        ) {
            self.start(path, position);
        }
    }

    fn pause(&mut self) {
        self.stop();
    }

    fn start(&mut self, path: &Path, position: Duration) {
        self.stop();
        let Some(executable) = self.executable.as_ref() else {
            return;
        };
        let mut command = Command::new(executable);
        command
            .args(ffplay_arguments(path, self.volume, position))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        if let Ok(child) = command.spawn() {
            self.child = Some(child);
            self.path = Some(path.to_path_buf());
        }
    }

    fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.path = None;
    }

    fn is_running(&mut self) -> bool {
        self.child
            .as_mut()
            .is_some_and(|child| child.try_wait().ok().flatten().is_none())
    }
}

impl Drop for ExternalAudioPlayer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn ffplay_path() -> Option<PathBuf> {
    let path = env::var_os("PATH")?;
    env::split_paths(&path)
        .flat_map(|directory| ffplay_names().iter().map(move |name| directory.join(name)))
        .find(|candidate| candidate.is_file())
}

fn ffplay_names() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &["ffplay.exe", "ffplay"]
    }
    #[cfg(not(windows))]
    {
        &["ffplay"]
    }
}

fn ffplay_arguments(path: &Path, volume: u8, position: Duration) -> Vec<OsString> {
    vec![
        OsString::from("-nodisp"),
        OsString::from("-autoexit"),
        OsString::from("-loglevel"),
        OsString::from("quiet"),
        OsString::from("-volume"),
        OsString::from(volume.to_string()),
        OsString::from("-ss"),
        OsString::from(format!("{:.6}", position.as_secs_f64())),
        OsString::from("-vn"),
        // `file:` makes the name a file whatever it looks like: never an option (a name starting
        // with `-`) and never another of ffmpeg's protocols (a name like `http:` or `concat:`).
        {
            let mut argument = OsString::from("file:");
            argument.push(absolute(path).as_os_str());
            argument
        },
    ]
}

/// `path` from the root, so that no program it is handed to can read it as an option.
fn absolute(path: &Path) -> std::path::PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| Path::new(".").join(path))
}

fn audio_restart_needed(force_restart: bool, path_changed: bool, not_running: bool) -> bool {
    force_restart || path_changed || not_running
}

fn nanos_to_duration(value: u128) -> Duration {
    Duration::new(
        u64::try_from(value / 1_000_000_000).unwrap_or(u64::MAX),
        (value % 1_000_000_000) as u32,
    )
}

fn open_viewer_session(
    path: &Path,
    wall_now: Duration,
) -> Result<PreviewSession, trend_media::MediaError> {
    let source = MediaSource::open(path, media_limits())?;
    let info = source.info();
    let mut session = PreviewSession::new(source, wall_now);
    if let Some(duration) = info.duration {
        session.start(
            PreviewRange {
                start: Duration::ZERO,
                duration,
                looping: info.kind == MediaKind::Animation,
            },
            wall_now,
        )?;
    }
    Ok(session)
}

fn decode_representative(path: &Path) -> Result<Option<PreviewFrame>, trend_media::MediaError> {
    let limits = media_limits();
    let mut source = MediaSource::open(path, limits)?;
    let timestamp = match source.info() {
        info if info.kind == MediaKind::Video => info.duration.unwrap_or_default() / 2,
        _ => Duration::ZERO,
    };
    Ok(source.frame_at(timestamp)?.map(PreviewFrame::from_view))
}

fn media_limits() -> MediaLimits {
    let mut limits = MediaLimits::default();
    limits.image.max_width = 4_096;
    limits.image.max_height = 4_096;
    limits.image.max_pixels = 16 * 1024 * 1024;
    limits.image.max_decoded_bytes = 64 * 1024 * 1024;
    limits.animation.max_width = 2_048;
    limits.animation.max_height = 2_048;
    limits.animation.max_pixels = 4 * 1024 * 1024;
    limits.animation.max_frames = 128;
    limits.animation.max_decoded_bytes = 64 * 1024 * 1024;
    limits.video.max_width = 4_096;
    limits.video.max_height = 4_096;
    limits.video.max_pixels = 16 * 1024 * 1024;
    limits.video.max_buffered_frames = 1;
    limits.video.max_decoded_bytes = 64 * 1024 * 1024;
    limits
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::Instant;

    use super::*;

    fn entry(path: &Path) -> FileEntry {
        let metadata = fs::metadata(path).unwrap();
        FileEntry {
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            path: path.to_path_buf(),
            kind: FileType::Image,
            size: metadata.len(),
            modified: metadata.modified().ok(),
            permissions: crate::filesystem::Permissions::default(),
            hidden: false,
            extension: path
                .extension()
                .map(|value| value.to_string_lossy().to_ascii_lowercase()),
            icon_kind: crate::filesystem::IconKind::Image,
        }
    }

    #[test]
    fn supported_material_images_decode_to_real_rgba() {
        for name in ["ColorTest.png", "ColorTest.jpg", "ColorTest.gif"] {
            let path = Path::new("test-media").join(name);
            let frame = decode_representative(&path).unwrap().unwrap();
            assert!(frame.width > 1 && frame.height > 1, "{name}");
            assert!(frame.pixels.iter().any(|&channel| channel != 0), "{name}");
        }
    }

    #[test]
    fn integrated_policy_accepts_images_and_backend_supported_video() {
        for name in [
            "ColorTest.png",
            "ColorTest.jpg",
            "ColorTest.gif",
            "ColorTest.webp",
        ] {
            assert_eq!(
                integrated_viewer_kind(&entry(&Path::new("test-media").join(name))),
                Some(ViewerKind::Media),
                "{name}"
            );
        }
        for name in ["ColorTest.mp4", "ColorTest.webm", "ColorTest.mkv"] {
            let file_entry = entry(&Path::new("test-media").join(name));
            assert_eq!(
                integrated_viewer_kind(&file_entry),
                media_capabilities(&file_entry)
                    .filter(|capabilities| capabilities.can_render)
                    .map(|_| ViewerKind::Media),
                "{name}"
            );
        }
    }

    #[test]
    fn content_detection_can_admit_media_without_a_matching_extension() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("mystery.asset");
        fs::copy("test-media/ColorTest.png", &path).unwrap();
        let metadata = fs::metadata(&path).unwrap();
        let media_entry = FileEntry {
            name: "mystery.asset".into(),
            path: path.clone(),
            kind: FileType::File,
            size: metadata.len(),
            modified: metadata.modified().ok(),
            permissions: crate::filesystem::Permissions::default(),
            hidden: false,
            extension: path
                .extension()
                .map(|value| value.to_string_lossy().to_ascii_lowercase()),
            icon_kind: crate::filesystem::IconKind::File,
        };
        assert_eq!(
            integrated_viewer_kind(&media_entry),
            Some(ViewerKind::Media)
        );
        assert!(preview_capable(&media_entry));
    }

    #[test]
    fn gif_viewer_session_uses_animation_timeline_and_loops() {
        let path = Path::new("test-media/ColorTest.gif");
        let mut session = open_viewer_session(path, Duration::ZERO).unwrap();
        let info = session.info();
        assert_eq!(info.kind, MediaKind::Animation);
        let duration = info.duration.unwrap();
        let first = session
            .frame_for_time(Duration::ZERO)
            .unwrap()
            .unwrap()
            .timestamp();
        let looped = session
            .frame_for_time(duration + Duration::from_millis(1))
            .unwrap()
            .unwrap()
            .timestamp();
        assert!(first < duration);
        assert!(looped < duration);
    }

    #[test]
    fn media_viewer_worker_renders_gif_through_trend() {
        let path = Path::new("test-media/ColorTest.gif");
        let mut viewer = MediaViewer::default();
        let started = Instant::now();
        loop {
            if let Some(frame) = viewer.update(
                path,
                40,
                12,
                RenderSampling::Quality,
                DitherLevel::Subtle,
                CellStyle::HalfBlock,
            ) {
                assert_eq!((frame.width(), frame.height()), (40, 12));
                assert_eq!(viewer.info().unwrap().kind, MediaKind::Animation);
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::yield_now();
        }
    }

    /// The pixel view end to end: the viewer's own encode publishes TRend's subcell image to the local
    /// pixel host, whose HTTP endpoints serve it and its CPU reconstruction.
    #[test]
    fn media_viewer_feeds_the_pixel_host_over_http() {
        use std::io::{Read, Write};
        let host = crate::pixel_host::PixelHost::start().unwrap();
        host.set_active(true);
        let path = Path::new("test-media/ColorTest.gif");
        let mut viewer = MediaViewer::default();
        viewer.set_pixel_sink(Some(host.sink()));
        let started = Instant::now();
        while viewer
            .update(
                path,
                64,
                20,
                RenderSampling::Quality,
                DitherLevel::Off,
                CellStyle::Sextant,
            )
            .is_none()
        {
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::yield_now();
        }
        let rest = host.url().trim_start_matches("http://");
        let (address, key) = rest.split_once("/?key=").unwrap();
        let (address, key) = (address.to_owned(), key.to_owned());
        let send = |target: &str, host_header: &str| {
            let mut stream = std::net::TcpStream::connect(&address).unwrap();
            write!(
                stream,
                "GET {target} HTTP/1.1\r\nHost: {host_header}\r\n\r\n"
            )
            .unwrap();
            let mut response = Vec::new();
            stream.read_to_end(&mut response).unwrap();
            let split = response.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            (
                String::from_utf8_lossy(&response[..split]).into_owned(),
                response[split + 4..].to_vec(),
            )
        };
        let get = |target: &str| {
            let joiner = if target.contains('?') { '&' } else { '?' };
            send(&format!("{target}{joiner}key={key}"), &address)
        };
        // Without the key, or from a page that names another host, the
        // pixel view hands nothing out.
        let (head, _) = send("/api/frame?after=0", &address);
        assert!(head.starts_with("HTTP/1.1 403"), "{head}");
        let (head, _) = send(&format!("/api/cpu?key={key}"), "attacker.example");
        assert!(head.starts_with("HTTP/1.1 403"), "{head}");
        let (head, body) = get("/api/frame?after=0");
        assert!(head.starts_with("HTTP/1.1 200"), "{head}");
        let n = u32::from_le_bytes(body[..4].try_into().unwrap()) as usize;
        let meta = String::from_utf8(body[4..4 + n].to_vec()).unwrap();
        assert!(
            meta.contains("\"encoder\":\"Sextant\"") && meta.contains("\"sub\":[128,60]"),
            "{meta}"
        );
        assert_eq!(body.len() - 4 - n, 128 * 60 * 4);
        let (head, image) = get("/api/cpu");
        assert!(head.contains("X-Cpu-Ms"), "{head}");
        assert_eq!(image.len(), 1600 * 960 * 4);
        assert!(
            image
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| p[0] > 0 || p[1] > 0 || p[2] > 0)
        );
        let (head, page) = get("/");
        assert!(
            head.starts_with("HTTP/1.1 200")
                && String::from_utf8_lossy(&page).contains("pixel_host.js")
        );
        viewer.close();
        drop(viewer);
        let (_, body) = get("/api/frame?after=0");
        let n = u32::from_le_bytes(body[..4].try_into().unwrap()) as usize;
        let meta = String::from_utf8_lossy(&body[4..4 + n]).into_owned();
        assert!(
            meta.contains("\"idle\""),
            "closing the viewer clears the pixel view: {meta}"
        );
    }

    #[test]
    fn a_resized_photo_is_always_handed_out_at_the_new_size() {
        let path = Path::new("test-media/ColorTest.png");
        let mut viewer = MediaViewer::default();
        let _ = viewer.update(
            path,
            60,
            18,
            RenderSampling::Quality,
            DitherLevel::Off,
            CellStyle::HalfBlock,
        );
        let started = Instant::now();
        loop {
            if let Some(frame) = viewer.update(
                path,
                24,
                8,
                RenderSampling::Quality,
                DitherLevel::Off,
                CellStyle::HalfBlock,
            ) {
                assert_eq!((frame.width(), frame.height()), (24, 8));
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::yield_now();
        }
    }

    #[test]
    fn cropping_copies_the_overlap_and_leaves_the_rest_empty() {
        let mut source = CellFrame::default();
        source.resize(4, 3).unwrap();
        for (index, cell) in source.cells_mut().iter_mut().enumerate() {
            cell.glyph = u32::from(b'a') + index as u32;
        }
        let mut out = CellFrame::default();
        crop_into(&source, 1, 1, 3, 2, &mut out);
        let glyphs = |frame: &CellFrame| {
            frame
                .cells()
                .iter()
                .map(|cell| char::from_u32(cell.glyph).unwrap())
                .collect::<String>()
        };
        assert_eq!(glyphs(&out), "fghjkl");
        // Past the edges: empty cells, not a panic.
        crop_into(&source, -2, 2, 4, 2, &mut out);
        assert_eq!(glyphs(&out), "  ij    ");
    }

    #[test]
    fn a_zoomed_photo_pans_at_once_from_its_canvas_and_stops_at_its_edges() {
        let path = Path::new("test-media/ColorTest.png");
        let mut viewer = MediaViewer::default();
        let size = (40, 12);
        let look = |viewer: &mut MediaViewer| {
            viewer
                .update(
                    path,
                    size.0,
                    size.1,
                    RenderSampling::Quality,
                    DitherLevel::Off,
                    CellStyle::HalfBlock,
                )
                .cloned()
        };
        // Opening a photo resets its view, so zoom once it is open.
        let _ = look(&mut viewer);
        viewer.zoom_photo(100);
        let started = Instant::now();
        while viewer.photo_window().is_none() {
            let _ = look(&mut viewer);
            assert!(
                started.elapsed() < Duration::from_secs(10),
                "no canvas came"
            );
            thread::sleep(Duration::from_millis(5));
        }
        let window = viewer.photo_window().unwrap();
        assert_eq!(window.view, size);
        // Twice the height that fitted, and wider than the view.
        assert_eq!(window.canvas.1, 2 * size.1, "{window:?}");
        assert!(window.canvas.0 > size.0, "{window:?}");
        let centred = look(&mut viewer).unwrap();
        // Panning hands out the moved view in the same call: nothing is drawn again.
        viewer.pan_photo(3, 2);
        let moved = look(&mut viewer).unwrap();
        let window_after = viewer.photo_window().unwrap();
        assert_eq!(
            (
                window_after.offset.0 - window.offset.0,
                window_after.offset.1 - window.offset.1
            ),
            (3, 2)
        );
        assert_ne!(centred, moved);
        let (canvas, _, _) = viewer.latest.as_ref().unwrap();
        let mut expected = CellFrame::default();
        crop_into(
            canvas,
            i32::from(window_after.offset.0),
            i32::from(window_after.offset.1),
            size.0,
            size.1,
            &mut expected,
        );
        assert_eq!(expected.cells(), moved.cells());
        // Far past the edge, the pan stops there, so coming back answers at once.
        viewer.pan_photo(10_000, 10_000);
        let _ = look(&mut viewer);
        let edge = viewer.photo_window().unwrap();
        assert_eq!(edge.offset.0 + edge.view.0, edge.canvas.0);
        assert_eq!(edge.offset.1 + edge.view.1, edge.canvas.1);
        viewer.pan_photo(-1, 0);
        let _ = look(&mut viewer);
        assert_eq!(viewer.photo_window().unwrap().offset.0 + 1, edge.offset.0);
    }

    #[test]
    fn static_photo_transform_is_bounded_and_resettable() {
        let mut viewer = MediaViewer::default();
        viewer.zoom_photo(10_000);
        assert_eq!(viewer.photo_zoom(), 400);
        viewer.zoom_photo(-10_000);
        assert_eq!(viewer.photo_zoom(), 25);
        viewer.pan_photo(4, -3);
        viewer.cycle_photo_fit();
        assert_eq!(viewer.photo_fit(), FitMode::Cover);
        viewer.reset_photo_view();
        assert_eq!(viewer.photo_fit(), FitMode::Contain);
        assert_eq!(viewer.photo_zoom(), 100);
        assert_eq!((viewer.pan_x_cells, viewer.pan_y_cells), (0, 0));
    }

    #[test]
    fn exact_seek_targets_requested_fraction_of_duration() {
        let mut viewer = MediaViewer::default();
        viewer.info = Some(MediaInfo {
            kind: MediaKind::Video,
            width: 320,
            height: 192,
            duration: Some(Duration::from_secs(120)),
            nominal_frame_rate: None,
            audio_present: true,
            seek_accuracy: None,
        });

        viewer.seek_to_fraction(1, 4);
        assert_eq!(viewer.seek_target, Duration::from_secs(30));

        viewer.seek_to_fraction(10, 10);
        assert_eq!(
            viewer.seek_target,
            Duration::from_secs(119) + Duration::from_millis(999)
        );
    }

    #[test]
    fn file_names_reach_ffplay_as_files() {
        // A file named like an option or a protocol stays a file.
        for name in ["-f", "http:evil", "concat:a|b"] {
            let arguments = ffplay_arguments(Path::new(name), 50, Duration::ZERO);
            let last = arguments.last().unwrap().to_string_lossy().into_owned();
            assert!(last.starts_with("file:"), "{last}");
            assert!(last.ends_with(name), "{last}");
            assert!(!last["file:".len()..].starts_with('-'), "{last}");
        }
    }

    #[test]
    fn ffplay_arguments_include_volume_and_exact_seek_position() {
        let arguments = ffplay_arguments(Path::new("video.mp4"), 65, Duration::from_millis(12_500));
        let rendered: Vec<_> = arguments
            .iter()
            .map(|value| value.to_string_lossy().into_owned())
            .collect();
        assert!(rendered.contains(&"-vn".into()));
        assert_eq!(
            rendered[rendered
                .iter()
                .position(|value| value == "-volume")
                .unwrap()
                + 1],
            "65"
        );
        assert_eq!(
            rendered[rendered.iter().position(|value| value == "-ss").unwrap() + 1],
            "12.500000"
        );
    }

    #[test]
    fn forced_audio_resync_restarts_even_if_path_and_process_match() {
        assert!(audio_restart_needed(true, false, false));
        assert!(audio_restart_needed(false, true, false));
        assert!(audio_restart_needed(false, false, true));
        assert!(!audio_restart_needed(false, false, false));
    }

    #[test]
    fn viewer_close_sends_explicit_worker_close_command() {
        let (sender, receiver) = mpsc::sync_channel(1);
        send_viewer_close(&sender, None);
        assert!(matches!(
            receiver.recv().unwrap(),
            ViewerCommand::Close(None)
        ));
    }

    #[test]
    fn thumbnail_policy_matches_backend_capabilities() {
        assert!(preview_capable(&entry(Path::new(
            "test-media/ColorTest.webp"
        ))));
        for name in ["ColorTest.webm", "ColorTest.mkv"] {
            let file_entry = entry(&Path::new("test-media").join(name));
            assert_eq!(
                preview_capable(&file_entry),
                media_capabilities(&file_entry)
                    .is_some_and(|capabilities| capabilities.can_thumbnail),
                "{name}"
            );
        }
    }

    #[test]
    fn asynchronous_manager_renders_real_png_through_trend() {
        let path = Path::new("test-media/ColorTest.png");
        let entry = entry(path);
        let cache = tempfile::tempdir().unwrap();
        let mut manager = ThumbnailManager::with_store(ThumbnailStore::at(cache.path()));
        let started = Instant::now();
        loop {
            if let Some(frame) = manager
                .thumbnail(
                    &entry,
                    20,
                    8,
                    RenderSampling::Balanced,
                    DitherLevel::Off,
                    CellStyle::HalfBlock,
                )
                .unwrap()
            {
                assert_eq!((frame.width(), frame.height()), (20, 8));
                assert!(frame.cells().iter().any(|cell| cell.foreground.kind != 0));
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::yield_now();
        }
    }

    fn wait_for_thumbnail(manager: &mut ThumbnailManager, entry: &FileEntry) -> (u16, u16) {
        let started = Instant::now();
        loop {
            if let Some(frame) = manager
                .thumbnail(
                    entry,
                    24,
                    10,
                    RenderSampling::Balanced,
                    DitherLevel::Off,
                    CellStyle::Sextant,
                )
                .unwrap()
            {
                return (frame.width(), frame.height());
            }
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn previews_come_from_the_disk_cache_on_the_next_run_and_survive_folder_changes() {
        let cache = tempfile::tempdir().unwrap();
        let store = ThumbnailStore::at(cache.path());
        let png = entry(Path::new("test-media/ColorTest.png"));
        let webp = entry(Path::new("test-media/ColorTest.webp"));

        let mut first = ThumbnailManager::with_store(store.clone());
        first.set_context(Path::new("test-media"));
        assert_eq!(wait_for_thumbnail(&mut first, &png), (24, 10));
        assert_eq!(first.stats().decoded, 1);
        assert_eq!(first.stats().disk_hits, 0);
        // The cached copy is downscaled, never the full-resolution decode.
        // The worker writes the disk cache just after handing the preview to the UI.
        let started = Instant::now();
        let cached = loop {
            if let Some(cached) = store.load(ThumbnailStore::key(&png.path, png.size, png.modified))
            {
                break cached;
            }
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "preview never reached the disk cache"
            );
            thread::sleep(Duration::from_millis(1));
        };
        assert!(cached.width.max(cached.height) <= thumbcache::PREVIEW_MAX_EDGE);

        // Another folder and back: the preview is still in memory, nothing is loaded again.
        first.set_context(Path::new("elsewhere"));
        first.set_context(Path::new("test-media"));
        assert_eq!(wait_for_thumbnail(&mut first, &png), (24, 10));
        assert_eq!(first.stats().decoded + first.stats().disk_hits, 1);
        drop(first);

        // A new run reads the disk cache instead of decoding.
        let mut second = ThumbnailManager::with_store(store.clone());
        second.set_context(Path::new("test-media"));
        assert_eq!(wait_for_thumbnail(&mut second, &png), (24, 10));
        assert_eq!(second.stats().disk_hits, 1);
        assert_eq!(second.stats().decoded, 0);

        // A changed file (new size or time) is decoded again, not served stale.
        let mut changed = png.clone();
        changed.size += 1;
        assert_eq!(wait_for_thumbnail(&mut second, &changed), (24, 10));
        assert_eq!(second.stats().decoded, 1);

        let _ = wait_for_thumbnail(&mut second, &webp);
        assert_eq!(second.stats().decoded, 2);
    }

    #[test]
    fn memory_cache_stays_within_its_byte_budget() {
        let cache = tempfile::tempdir().unwrap();
        let mut manager =
            ThumbnailManager::new(1, 4, 1024, 1024 * 1024, ThumbnailStore::at(cache.path()));
        let frame = |width: u32| PreviewFrame {
            pixels: vec![0; width as usize * 4],
            width,
            height: 1,
            stride: width as usize * 4,
        };
        let key = |name: &str| ThumbnailKey {
            path: PathBuf::from(name),
            size: 0,
            modified: None,
        };
        manager.insert_decoded(key("a"), Some(frame(100)));
        manager.insert_decoded(key("b"), Some(frame(100)));
        manager.touch(&key("a"));
        manager.insert_decoded(key("c"), Some(frame(100)));
        assert!(manager.decoded_bytes <= 1024);
        assert!(manager.decoded.contains_key(&key("a")));
        assert!(!manager.decoded.contains_key(&key("b")));
        assert!(manager.decoded.contains_key(&key("c")));
    }

    #[cfg(windows)]
    #[test]
    fn mp4_material_decodes_representative_frame_with_media_foundation() {
        let path = Path::new("test-media/ColorTest.mp4");
        let frame = decode_representative(path).unwrap().unwrap();
        assert!(frame.width > 1 && frame.height > 1);
        assert!(frame.pixels.iter().any(|&channel| channel != 0));
    }

    #[cfg(windows)]
    #[test]
    fn mp4_viewer_session_reports_timed_seekable_video() {
        let path = Path::new("test-media/ColorTest.mp4");
        let mut session = open_viewer_session(path, Duration::ZERO).unwrap();
        let info = session.info();
        assert_eq!(info.kind, MediaKind::Video);
        let target = info.duration.unwrap() / 2;
        session.seek(target, Duration::ZERO).unwrap();
        assert!(session.frame_for_time(Duration::ZERO).unwrap().is_some());
    }
}
