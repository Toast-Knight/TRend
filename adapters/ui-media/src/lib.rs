//! Thumbnails and render zones for `trend-ui`.
//!
//! `trend-ui` draws what it is handed. This crate does the handing, with the other adapters:
//!
//! - [`Thumbnails`] loads pictures on background threads, keeps them in memory up to a limit,
//!   and has each one ready at the size it is drawn. [`MediaUi::thumbnail`] draws one in a
//!   list row, a grid cell, anywhere: a placeholder at first, the picture when it is there.
//! - **Zones** are rectangles that show one thing and handle the mouse over it:
//!   [`MediaUi::image_view`] (wheel to zoom, drag to pan), [`MediaUi::model_view`] (drag to
//!   turn a 3D model, wheel to move in and out), and [`MediaUi::media_view`] (an animation or
//!   a video playing; a click pauses it).
//!
//! ```no_run
//! use std::path::PathBuf;
//! use trend_ui::prelude::*;
//! use trend_ui_media::{MediaUi, Thumbnails};
//!
//! fn main() -> Result<(), AppError> {
//!     let files: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
//!     let mut thumbs = Thumbnails::files(2);
//!     let mut grid = GridState::default();
//!     App::new().title("Pictures").run(|ui| {
//!         let area = ui.area();
//!         ui.grid(area, "files", files.len(), (20, 6), &mut grid, |ui, index, spot, _| {
//!             ui.thumbnail(spot, &mut thumbs, &files[index], Fit::Cover);
//!         });
//!         if ui.pressed(Key::Esc) { Flow::Quit } else { Flow::Continue }
//!     })
//! }
//! ```
//!
//! It is a crate of its own so that a program with only buttons and lists does not carry
//! image, video and 3D code. Sound is not part of it: a video here plays silently.

mod thumbs;
mod zones;

use trend::{CellEncoder, PixelFrameView};
use trend_ui::{Fit, Rect, Ui};

pub use thumbs::{ThumbState, Thumbnails};
pub use zones::{ImageView, MediaResponse, MediaView, ModelView};

fn rgba(color: trend::Color) -> [u8; 4] {
    [color.red, color.green, color.blue, 255]
}

/// The widgets this crate adds to [`Ui`]. Bring it into scope to use them:
/// `use trend_ui_media::MediaUi;`.
pub trait MediaUi {
    /// Draws `key`'s thumbnail in `rect`, asking for it if it has not been asked for: the
    /// placeholder colour until it arrives, then the picture, fitted as `fit` says.
    fn thumbnail<K: Clone + Eq + std::hash::Hash + Send + 'static>(
        &mut self,
        rect: Rect,
        thumbs: &mut Thumbnails<K>,
        key: &K,
        fit: Fit,
    ) -> ThumbState;

    /// An image to look around: the wheel zooms in and out about the pointer, a drag slides
    /// it, and a double click shows the whole of it again. `name` tells this zone from any
    /// other. Returns whether the view changed.
    fn image_view(
        &mut self,
        rect: Rect,
        name: &str,
        image: PixelFrameView<'_>,
        view: &mut ImageView,
    ) -> bool;

    /// A 3D model to turn: a drag with the left button turns it, a drag with the right or
    /// middle button slides it, the wheel moves in and out, and a double click puts the
    /// camera back. It is rendered afresh every frame. Returns whether the camera moved.
    fn model_view(&mut self, rect: Rect, name: &str, model: &mut ModelView) -> bool;

    /// An animation or a video playing (or an image, shown): a click pauses it and sets it
    /// going again. The picture is fitted whole, with the colour behind it around.
    fn media_view(&mut self, rect: Rect, name: &str, media: &mut MediaView) -> MediaResponse;
}

/// How wide a pixel is next to its height.
fn shape<E: CellEncoder>(ui: &Ui<'_, E>) -> f32 {
    let aspect = ui.spec().pixel_aspect();
    aspect.width as f32 / aspect.height.max(1) as f32
}

impl<E: CellEncoder> MediaUi for Ui<'_, E> {
    fn thumbnail<K: Clone + Eq + std::hash::Hash + Send + 'static>(
        &mut self,
        rect: Rect,
        thumbs: &mut Thumbnails<K>,
        key: &K,
        fit: Fit,
    ) -> ThumbState {
        thumbs.poll();
        thumbs.request(key);
        let state = thumbs.state(key).unwrap_or(ThumbState::Loading);
        if rect.is_empty() {
            return state;
        }
        let (across, down) = self.cell_pixels();
        let size = (
            u32::from(rect.width) * across,
            u32::from(rect.height) * down,
        );
        let shape = shape(self);
        let behind = rgba(self.behind(rect));
        match thumbs.sized(key, size.0, size.1, fit, shape) {
            Some(picture) => {
                let picture = picture.view();
                self.canvas(rect, |mut pixels, whole| {
                    pixels.clear(behind);
                    pixels.draw_image(picture, whole.x, whole.y);
                });
            }
            None => {
                let theme = *self.theme();
                self.fill(rect, theme.hover);
                if state == ThumbState::Failed && rect.width >= 3 {
                    self.text_aligned(
                        Rect::new(rect.x, rect.y + rect.height / 2, rect.width, 1),
                        "?",
                        trend::text::TextStyle::new(theme.muted),
                        trend_ui::Align::Center,
                    );
                }
            }
        }
        state
    }

    fn image_view(
        &mut self,
        rect: Rect,
        name: &str,
        image: PixelFrameView<'_>,
        view: &mut ImageView,
    ) -> bool {
        let before = *view;
        let size = (f32::from(rect.width), f32::from(rect.height));
        let events = self.mouse(rect, name);
        let gesture = zones::gesture(&events, size, &mut view.drag);
        if gesture.wheel != 0 {
            view.zoom_at(1.25_f32.powi(gesture.wheel), gesture.at);
        }
        if gesture.drag != (0.0, 0.0) || gesture.slide != (0.0, 0.0) {
            view.pan((
                gesture.drag.0 + gesture.slide.0,
                gesture.drag.1 + gesture.slide.1,
            ));
        }
        if self.double_clicked(rect) {
            view.reset();
        }
        view.settle();
        let shape = shape(self);
        let behind = rgba(self.behind(rect));
        let (zoom, center) = (view.zoom, view.center);
        self.canvas(rect, |mut pixels, whole| {
            pixels.clear(behind);
            if image.width() == 0 || image.height() == 0 {
                return;
            }
            let room = (whole.width, whole.height);
            let (_, _, wide, tall) =
                thumbs::placed((image.width(), image.height()), room, Fit::Contain, shape);
            // The fitted size, grown by the zoom, with the looked-at point in the middle.
            let (wide, tall) = (wide as f32 * zoom, tall as f32 * zoom);
            let x = room.0 as f32 / 2.0 - center.0 * wide;
            let y = room.1 as f32 / 2.0 - center.1 * tall;
            pixels.draw_image_smooth(
                image,
                whole.x + x.round() as i32,
                whole.y + y.round() as i32,
                wide.round().max(1.0) as u32,
                tall.round().max(1.0) as u32,
            );
        });
        *view != before
    }

    fn model_view(&mut self, rect: Rect, name: &str, model: &mut ModelView) -> bool {
        let size = (f32::from(rect.width), f32::from(rect.height));
        let events = self.mouse(rect, name);
        let gesture = zones::gesture(&events, size, &mut model.drag);
        let mut moved = false;
        if gesture.drag != (0.0, 0.0) {
            // A drag across the whole zone is most of a turn.
            model
                .camera
                .orbit(-gesture.drag.0 * 5.0, gesture.drag.1 * 3.0);
            moved = true;
        }
        if gesture.slide != (0.0, 0.0) {
            model.camera.pan(-gesture.slide.0, gesture.slide.1);
            moved = true;
        }
        if gesture.wheel != 0 {
            model.camera.zoom(0.85_f32.powi(gesture.wheel));
            moved = true;
        }
        if self.double_clicked(rect) {
            model.reframe();
            moved = true;
        }
        // Turning by itself, by the time that has really passed, unless it is being held.
        let now = std::time::Instant::now();
        let passed = model
            .last
            .map_or(0.0, |last| now.duration_since(last).as_secs_f32().min(0.25));
        model.last = Some(now);
        if model.spin != 0.0 && model.drag.is_none() {
            model.camera.orbit(model.spin * passed, 0.0);
        }
        let aspect = self.spec().pixel_aspect();
        let ModelView {
            mesh,
            camera,
            style,
            renderer,
            ..
        } = model;
        self.canvas(rect, |pixels, _| {
            renderer.render(mesh, camera, style, pixels, aspect);
        });
        moved
    }

    fn media_view(&mut self, rect: Rect, name: &str, media: &mut MediaView) -> MediaResponse {
        let _ = name;
        let clicked = self.clicked(rect);
        if clicked {
            media.toggle();
        }
        let has_picture = media.advance();
        let shape = shape(self);
        let behind = rgba(self.behind(rect));
        if has_picture && let Some(picture) = media.shown.as_ref() {
            let picture = picture.view();
            self.canvas(rect, |mut pixels, whole| {
                pixels.clear(behind);
                let (x, y, wide, tall) = thumbs::placed(
                    (picture.width(), picture.height()),
                    (whole.width, whole.height),
                    Fit::Contain,
                    shape,
                );
                pixels.draw_image_smooth(picture, whole.x + x, whole.y + y, wide, tall);
            });
        } else {
            let theme = *self.theme();
            self.fill(rect, theme.hover);
        }
        MediaResponse {
            playing: media.is_playing(),
            ended: media.ended(),
            clicked,
            hovered: self.hovered(rect),
        }
    }
}
