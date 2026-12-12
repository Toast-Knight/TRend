//! Areas of the screen that show one thing and handle their own mouse: an image to zoom and
//! pan, a 3D model to turn, an animation or a video to play.

use std::path::Path;
use std::time::{Duration, Instant};

use trend::{PixelBuffer, PixelFrameView};
use trend_3d::{
    Mesh, ModelError, ModelLimits, OrbitCamera, RenderStyle, Renderer, Texture, UpAxis,
};
use trend_media::{
    MediaError, MediaInfo, MediaKind, MediaLimits, MediaSource, PreviewRange, PreviewSession,
    SessionState,
};
use trend_ui::prelude::{MouseAction, MouseButton};

/// Where an image zone is looking: how far in, and at which part of the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ImageView {
    /// 1 shows the whole picture; 2 shows it twice as large; and so on, up to 32.
    pub zoom: f32,
    /// The part of the picture in the middle of the zone, each way from 0 to 1.
    pub center: (f32, f32),
    pub(crate) drag: Option<(f32, f32)>,
}

impl Default for ImageView {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center: (0.5, 0.5),
            drag: None,
        }
    }
}

impl ImageView {
    /// The whole picture, as at the start.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Zooms by `factor`, keeping in place the point of the picture that is at `at`: a place
    /// in the zone, each way from 0 to 1. `shown` is the part of the picture, each way, that
    /// fills the zone at zoom 1.
    pub(crate) fn zoom_at(&mut self, factor: f32, at: (f32, f32)) {
        let before = self.zoom;
        self.zoom = (self.zoom * factor).clamp(1.0, 32.0);
        // The point under the pointer: centre + (at - half) / zoom, before and after.
        let (dx, dy) = (at.0 - 0.5, at.1 - 0.5);
        self.center.0 += dx / before - dx / self.zoom;
        self.center.1 += dy / before - dy / self.zoom;
        self.settle();
    }

    /// Keeps the view inside the picture.
    pub(crate) fn settle(&mut self) {
        let half = 0.5 / self.zoom.max(1.0);
        self.center.0 = self.center.0.clamp(half, 1.0 - half);
        self.center.1 = self.center.1.clamp(half, 1.0 - half);
    }

    /// Slides the view by `by`, in parts of the zone.
    pub(crate) fn pan(&mut self, by: (f32, f32)) {
        self.center.0 -= by.0 / self.zoom;
        self.center.1 -= by.1 / self.zoom;
        self.settle();
    }
}

/// A 3D model with the camera looking at it, for a model zone.
pub struct ModelView {
    /// The model's triangles.
    pub mesh: Mesh,
    /// Where the model is viewed from. Dragging the zone turns it.
    pub camera: OrbitCamera,
    /// How it is lit and drawn; change any of it.
    pub style: RenderStyle,
    /// Turns by itself this many radians a second while it is not being dragged (0 for
    /// still).
    pub spin: f32,
    pub(crate) renderer: Renderer,
    pub(crate) drag: Option<(f32, f32)>,
    pub(crate) last: Option<Instant>,
}

impl ModelView {
    /// A view of `mesh` with the camera placed to take all of it in. `None` if the mesh is
    /// empty.
    pub fn new(mesh: Mesh) -> Option<Self> {
        Self::with_up(mesh, UpAxis::Y)
    }

    /// The same, for a model whose up is the Z axis.
    pub fn with_up(mesh: Mesh, up: UpAxis) -> Option<Self> {
        let camera = OrbitCamera::framing_mesh(&mesh, up)?;
        let threads = std::thread::available_parallelism().map_or(2, |count| count.get().min(8));
        Some(Self {
            mesh,
            camera,
            style: RenderStyle::default(),
            spin: 0.0,
            renderer: Renderer::with_threads(threads),
            drag: None,
            last: None,
        })
    }

    /// Loads a glTF, GLB, OBJ, STL or PLY file, with its textures where it has them (PNG,
    /// JPEG, BMP or TIFF).
    pub fn open(path: &Path) -> Result<Self, ModelError> {
        let decode = |bytes: &[u8]| -> Option<Texture> {
            let image = trend_image::decode(bytes, trend_image::DecodeLimits::default()).ok()?;
            let view = image.as_view();
            Texture::new(view.width(), view.height(), image.pixels().to_vec())
        };
        let mesh = trend_3d::load_with(path, ModelLimits::default(), &decode)?;
        Self::new(mesh).ok_or(ModelError::UnknownFormat)
    }

    /// Puts the camera back where it takes the whole model in.
    pub fn reframe(&mut self) {
        if let Some(camera) = OrbitCamera::framing_mesh(&self.mesh, self.camera.up) {
            self.camera = camera;
        }
    }
}

/// An image, an animation or a video, for a media zone. Sound is not played.
pub struct MediaView {
    session: PreviewSession,
    started: Instant,
    /// The picture last shown, kept so there is something to draw between frames.
    pub(crate) shown: Option<PixelBuffer>,
    length: Option<Duration>,
    /// Play again from the start on reaching the end.
    looping: bool,
}

/// How a media zone stands after a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaResponse {
    /// Whether it is playing.
    pub playing: bool,
    /// The run has reached its end (and is not set to go round).
    pub ended: bool,
    /// It was clicked this frame, which pauses it or sets it going again.
    pub clicked: bool,
    /// Whether the pointer is over it.
    pub hovered: bool,
}

impl MediaView {
    /// Opens a file and, if it moves, sets it playing from the start, going round at the
    /// end. An image is simply shown.
    pub fn open(path: &Path) -> Result<Self, MediaError> {
        Self::from_source(MediaSource::open(path, MediaLimits::default())?)
    }

    /// The same, for a source opened with limits or settings of your own.
    pub fn from_source(source: MediaSource) -> Result<Self, MediaError> {
        let started = Instant::now();
        let info = source.info();
        let mut view = Self {
            session: PreviewSession::new(source, Duration::ZERO),
            started,
            shown: None,
            length: info.duration,
            looping: true,
        };
        if info.kind != MediaKind::Image {
            view.start(Duration::ZERO)?;
        }
        Ok(view)
    }

    fn now(&self) -> Duration {
        self.started.elapsed()
    }

    fn start(&mut self, from: Duration) -> Result<(), MediaError> {
        // Something whose length is not known plays on for as long as it has frames.
        let whole = self.length.unwrap_or(Duration::from_secs(24 * 3600));
        let range = PreviewRange {
            start: from.min(whole),
            duration: whole.saturating_sub(from).max(Duration::from_millis(1)),
            looping: self.looping && from.is_zero() && self.length.is_some(),
        };
        let now = self.now();
        self.session.start(range, now)
    }

    /// Its kind, size, length and frame rate.
    pub fn info(&self) -> MediaInfo {
        self.session.info()
    }

    /// Whether it is playing.
    pub fn is_playing(&self) -> bool {
        self.session.state() == SessionState::Playing
    }

    /// Whether it goes round at the end (it does unless this is turned off).
    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    /// Pauses it where it is.
    pub fn pause(&mut self) {
        let now = self.now();
        self.session.pause(now);
    }

    /// Sets it going again from where it was paused.
    pub fn resume(&mut self) {
        let now = self.now();
        self.session.resume(now);
    }

    /// Pauses if it is playing, and otherwise sets it going: from where it was, or from the
    /// start if it had reached the end.
    pub fn toggle(&mut self) {
        match self.session.state() {
            SessionState::Playing => self.pause(),
            SessionState::Paused => self.resume(),
            _ => {
                if self.info().kind != MediaKind::Image {
                    let _ = self.start(Duration::ZERO);
                }
            }
        }
    }

    /// Plays on from `time` into it.
    pub fn seek(&mut self, time: Duration) -> Result<(), MediaError> {
        self.start(time)
    }

    /// The picture for this moment, kept until the next one. Returns whether there is one.
    pub(crate) fn advance(&mut self) -> bool {
        let now = self.now();
        let fresh = if self.info().kind == MediaKind::Image
            || self.session.state() == SessionState::Stopped
        {
            if self.shown.is_some() {
                return true;
            }
            self.session.representative_frame()
        } else {
            self.session.frame_for_time(now)
        };
        if let Ok(Some(frame)) = fresh {
            copy_into(&mut self.shown, frame);
        }
        self.shown.is_some()
    }

    pub(crate) fn ended(&self) -> bool {
        self.session.state() == SessionState::Completed
    }
}

/// Copies `frame` into `kept`, reusing its memory when the size has not changed.
fn copy_into(kept: &mut Option<PixelBuffer>, frame: PixelFrameView<'_>) {
    let (width, height) = (frame.width(), frame.height());
    if width == 0 || height == 0 {
        return;
    }
    let fits = kept
        .as_ref()
        .is_some_and(|buffer| (buffer.width(), buffer.height()) == (width, height));
    if !fits {
        *kept = PixelBuffer::new(width, height).ok();
    }
    if let Some(buffer) = kept {
        let mut pixels = buffer.view_mut();
        pixels.clear([0, 0, 0, 0]);
        pixels.draw_image(frame, 0, 0);
    }
}

/// What a zone made of the mouse over it this frame.
pub(crate) struct Gesture {
    /// How far a drag with the left button moved, in parts of the zone.
    pub drag: (f32, f32),
    /// The same for the right or middle button.
    pub slide: (f32, f32),
    /// Wheel turns, away from the person positive, and where the pointer was (0 to 1).
    pub wheel: i32,
    pub at: (f32, f32),
}

/// Reads a zone's mouse events into drags and wheel turns. `held` remembers where the
/// pointer was while a button is down.
pub(crate) fn gesture(
    events: &[trend_ui::MouseInput],
    size: (f32, f32),
    held: &mut Option<(f32, f32)>,
) -> Gesture {
    let mut out = Gesture {
        drag: (0.0, 0.0),
        slide: (0.0, 0.0),
        wheel: 0,
        at: (0.5, 0.5),
    };
    for event in events {
        let here = (event.x / size.0.max(1.0), event.y / size.1.max(1.0));
        out.at = here;
        match event.action {
            MouseAction::Down(_) => *held = Some(here),
            MouseAction::Up(_) => *held = None,
            MouseAction::Drag(button) => {
                if let Some(from) = *held {
                    let by = (here.0 - from.0, here.1 - from.1);
                    if button == MouseButton::Left {
                        out.drag = (out.drag.0 + by.0, out.drag.1 + by.1);
                    } else {
                        out.slide = (out.slide.0 + by.0, out.slide.1 + by.1);
                    }
                }
                *held = Some(here);
            }
            MouseAction::ScrollUp => out.wheel += 1,
            MouseAction::ScrollDown => out.wheel -= 1,
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zooming_keeps_the_point_under_the_pointer_and_stays_inside_the_picture() {
        let mut view = ImageView::default();
        // In on the middle: nothing moves.
        view.zoom_at(2.0, (0.5, 0.5));
        assert_eq!((view.zoom, view.center), (2.0, (0.5, 0.5)));
        // In on the top left corner: that corner stays in the corner.
        let mut view = ImageView::default();
        view.zoom_at(2.0, (0.0, 0.0));
        assert_eq!(view.center, (0.25, 0.25));
        // Out again to the whole picture, which has only one place to be.
        view.zoom_at(0.1, (1.0, 1.0));
        assert_eq!((view.zoom, view.center), (1.0, (0.5, 0.5)));
        // Sliding cannot leave the picture.
        view.zoom_at(4.0, (0.5, 0.5));
        view.pan((-9.0, 0.5));
        assert_eq!(view.center, (0.875, 0.375));
        view.reset();
        assert_eq!(view, ImageView::default());
    }
}
