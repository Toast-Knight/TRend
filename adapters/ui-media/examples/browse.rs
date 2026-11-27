//! A folder of pictures, clips and models: thumbnails on the left, the chosen one on the
//! right in a zone of its kind.
//!
//! ```text
//! cargo run --release -p trend-ui-media --example browse -- FOLDER
//! ```
//!
//! Click a thumbnail (or use the arrows). On the right: the wheel zooms an image and a drag
//! slides it; a drag turns a model; a click pauses a clip. Esc quits.

use std::path::{Path, PathBuf};

use trend::Sextant;
use trend_ui::prelude::*;
use trend_ui_media::{ImageView, MediaUi, MediaView, ModelView, ThumbState, Thumbnails};

/// What the right-hand side is showing.
enum Shown {
    Nothing(String),
    Image(trend_image::DecodedImage, ImageView),
    Clip(MediaView),
    Model(Box<ModelView>),
}

fn is_model(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["obj", "stl", "ply", "gltf", "glb"].contains(&extension.to_ascii_lowercase().as_str())
        })
}

fn open(path: &Path) -> Shown {
    if is_model(path) {
        return match ModelView::open(path) {
            Ok(mut model) => {
                model.spin = 0.6;
                Shown::Model(Box::new(model))
            }
            Err(error) => Shown::Nothing(format!("This model could not be read: {error:?}")),
        };
    }
    // A still picture is decoded once and looked around in; anything else is played.
    if let Ok(image) = trend_image::load(path) {
        return Shown::Image(image, ImageView::default());
    }
    match MediaView::open(path) {
        Ok(media) => Shown::Clip(media),
        Err(error) => Shown::Nothing(format!("This file could not be shown: {error:?}")),
    }
}

fn main() -> Result<(), AppError> {
    let folder = std::env::args().nth(1).unwrap_or_else(|| ".".to_owned());
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    let mut thumbs = Thumbnails::files(2);
    let mut grid = GridState::default();
    let mut side = 46;
    // The thumbnails have the keyboard from the start, so the arrows work at once.
    let mut started = false;
    let mut shown = match files.first() {
        Some(path) => open(path),
        None => Shown::Nothing(format!("No files in {folder}")),
    };
    App::new().title("TRend browse").encoder(Sextant).run(|ui| {
        let theme = *ui.theme();
        let mut area = ui.area();
        let status = area.take_bottom(1);
        let [left, right] = ui.splitter(area, "side", &mut side);

        // Thumbnails: each is asked for when it is first drawn, and loads in the background.
        let inside = ui.panel(left, &folder);
        if !std::mem::replace(&mut started, true) {
            ui.focus_next();
        }
        let picked = ui.grid(
            inside,
            "files",
            files.len(),
            (14, 6),
            &mut grid,
            |ui, index, spot, _| {
                let mut spot = spot;
                let name = spot.take_bottom(1);
                if !is_model(&files[index])
                    && ui.thumbnail(spot, &mut thumbs, &files[index], Fit::Cover)
                        == ThumbState::Loading
                {
                    ui.spinner(
                        Rect::new(spot.x + spot.width / 2, spot.y + spot.height / 2, 1, 1),
                        "",
                    );
                } else if is_model(&files[index]) {
                    ui.fill(spot, theme.hover);
                    ui.text_aligned(
                        Rect::new(spot.x, spot.y + spot.height / 2, spot.width, 1),
                        "3D",
                        trend::text::TextStyle::new(theme.muted),
                        Align::Center,
                    );
                }
                let label = files[index]
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                ui.hint(name, label);
            },
        );
        if picked.changed
            && let Some(path) = files.get(grid.selected)
        {
            shown = open(path);
        }

        // The chosen file, in a zone of its kind.
        let title = files
            .get(grid.selected)
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let zone = ui.panel(right, title);
        let hint = match &mut shown {
            Shown::Nothing(why) => {
                ui.paragraph(zone.inset(1), why);
                "Esc quits"
            }
            Shown::Image(image, view) => {
                ui.image_view(zone, "photo", image.as_view(), view);
                "Wheel to zoom, drag to slide, double click for the whole picture   Esc quits"
            }
            Shown::Clip(media) => {
                let response = ui.media_view(zone, "clip", media);
                if response.playing {
                    "Playing: click to pause   Esc quits"
                } else {
                    "Paused: click to play   Esc quits"
                }
            }
            Shown::Model(model) => {
                ui.model_view(zone, "model", model);
                "Drag to turn, wheel to move in and out, double click to reset   Esc quits"
            }
        };
        ui.fill(status, theme.panel);
        ui.hint(status.inset_by(1, 0), hint);
        if ui.pressed(Key::Esc) {
            Flow::Quit
        } else {
            Flow::Continue
        }
    })
}
