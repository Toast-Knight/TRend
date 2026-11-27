//! Thumbnails and zones, driven without a terminal.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use trend::{HalfBlock, PixelBuffer, Surface, TerminalCapabilities, TerminalColorMode, Viewport};
use trend_3d::Mesh;
use trend_term::{Event, Modifiers};
use trend_ui::prelude::*;
use trend_ui_media::{ImageView, MediaUi, MediaView, ModelView, ThumbState, Thumbnails};

fn surface(width: u16, height: u16) -> Surface<HalfBlock> {
    let capabilities = TerminalCapabilities {
        color: TerminalColorMode::TrueColor,
        unicode: true,
    };
    Surface::new(HalfBlock, Viewport { width, height }, capabilities).unwrap()
}

fn mouse(state: &mut UiState, action: MouseAction, column: u16, row: u16) {
    state.handle(&Event::Mouse {
        action,
        column,
        row,
        modifiers: Modifiers::default(),
    });
}

fn solid(width: u32, height: u32, color: [u8; 4]) -> PixelBuffer {
    let mut picture = PixelBuffer::new(width, height).unwrap();
    picture.view_mut().clear(color);
    picture
}

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/media")
        .join(name)
}

/// Polls until `done`, for at most five seconds.
fn wait<K: Clone + Eq + std::hash::Hash + Send + 'static>(
    thumbs: &mut Thumbnails<K>,
    done: impl Fn(&Thumbnails<K>) -> bool,
) {
    let started = Instant::now();
    while !done(thumbs) {
        thumbs.poll();
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "nothing arrived"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

const RED: [u8; 4] = [200, 30, 30, 255];
const BLUE: [u8; 4] = [30, 60, 200, 255];

#[test]
fn a_thumbnail_is_a_placeholder_until_its_picture_arrives() {
    let (go, gate) = channel::<()>();
    let gate = Mutex::new(gate);
    let loads = Arc::new(AtomicUsize::new(0));
    let counted = loads.clone();
    let mut thumbs = Thumbnails::new(1, move |key: &String| {
        counted.fetch_add(1, Ordering::SeqCst);
        // Held until the test lets it go, so the placeholder can be looked at.
        let _ = gate.lock().unwrap().recv_timeout(Duration::from_secs(5));
        match key.as_str() {
            "red" => Some(solid(2000, 1000, RED)),
            _ => None,
        }
    });
    let mut surface = surface(20, 6);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let draw = |surface: &mut Surface<HalfBlock>,
                state: &mut UiState,
                thumbs: &mut Thumbnails<String>,
                key: &str| {
        let mut ui = state.frame(surface, &theme);
        let seen = ui.thumbnail(Rect::new(2, 1, 10, 4), thumbs, &key.to_owned(), Fit::Cover);
        ui.finish().unwrap();
        seen
    };
    assert_eq!(thumbs.state(&"red".to_owned()), None);
    assert_eq!(
        draw(&mut surface, &mut state, &mut thumbs, "red"),
        ThumbState::Loading
    );
    assert_eq!(thumbs.pending(), 1);
    let cell = surface.cells().view().row(2)[5];
    assert_eq!(cell.background, theme.hover);
    // Drawing it again does not ask again.
    draw(&mut surface, &mut state, &mut thumbs, "red");
    go.send(()).unwrap();
    wait(&mut thumbs, |thumbs| thumbs.pending() == 0);
    assert_eq!(loads.load(Ordering::SeqCst), 1);
    assert_eq!(
        draw(&mut surface, &mut state, &mut thumbs, "red"),
        ThumbState::Ready
    );
    let red = Color::rgb(RED[0], RED[1], RED[2]);
    let cell = surface.cells().view().row(2)[5];
    assert!(cell.foreground == red || cell.background == red);
    // Outside its rectangle nothing changed.
    assert_eq!(
        surface.cells().view().row(0)[5].background,
        theme.background
    );
    // It is kept small, however large it came, and scaled once for the size it is drawn at.
    let kept = thumbs.get(&"red".to_owned()).unwrap();
    assert_eq!((kept.width(), kept.height()), (512, 256));
    let before = thumbs.bytes();
    draw(&mut surface, &mut state, &mut thumbs, "red");
    assert_eq!(thumbs.bytes(), before);

    // One that cannot be loaded says so, and is not tried again until it is forgotten.
    go.send(()).unwrap();
    assert_eq!(
        draw(&mut surface, &mut state, &mut thumbs, "missing"),
        ThumbState::Loading
    );
    wait(&mut thumbs, |thumbs| thumbs.pending() == 0);
    assert_eq!(
        draw(&mut surface, &mut state, &mut thumbs, "missing"),
        ThumbState::Failed
    );
    assert_eq!(loads.load(Ordering::SeqCst), 2);
    draw(&mut surface, &mut state, &mut thumbs, "missing");
    assert_eq!(loads.load(Ordering::SeqCst), 2);
    thumbs.forget(&"missing".to_owned());
    go.send(()).unwrap();
    draw(&mut surface, &mut state, &mut thumbs, "missing");
    wait(&mut thumbs, |thumbs| thumbs.pending() == 0);
    assert_eq!(loads.load(Ordering::SeqCst), 3);
}

#[test]
fn pictures_can_be_given_directly_and_the_oldest_go_when_memory_is_short() {
    // No loader worth the name: everything is put in by hand.
    let mut thumbs: Thumbnails<u32> = Thumbnails::new(1, |_| None).with_limit(1 << 20);
    thumbs.put(1, solid(100, 100, RED).view());
    assert_eq!(thumbs.state(&1), Some(ThumbState::Ready));
    assert_eq!(thumbs.bytes(), 100 * 100 * 4);
    // Bytes that are not a picture.
    assert!(!thumbs.put_bytes(2, b"not a picture"));
    assert_eq!(thumbs.state(&2), Some(ThumbState::Failed));
    let png = std::fs::read(fixture("ColorTest.png")).unwrap();
    assert!(thumbs.put_bytes(3, &png));
    assert_eq!(thumbs.state(&3), Some(ThumbState::Ready));
    // Scaled copies count too, and the same size is made once.
    let scaled = thumbs.sized(&1, 40, 20, Fit::Stretch, 1.0).unwrap();
    assert_eq!((scaled.width(), scaled.height()), (40, 20));
    assert_eq!(scaled.view().rgba(39, 19), Some(RED));
    let with_copy = thumbs.bytes();
    thumbs.sized(&1, 40, 20, Fit::Stretch, 1.0).unwrap();
    assert_eq!(thumbs.bytes(), with_copy);
    // Contain leaves what the picture does not cover clear.
    let fitted = thumbs.sized(&1, 40, 20, Fit::Contain, 1.0).unwrap();
    assert_eq!(fitted.view().rgba(0, 10).unwrap()[3], 0);
    assert_eq!(fitted.view().rgba(20, 10), Some(RED));
    // More than a megabyte in all: the ones used longest ago are let go.
    thumbs.get(&3);
    for key in 10..14 {
        thumbs.put(key, solid(300, 300, BLUE).view());
    }
    assert!(thumbs.bytes() <= 1 << 20);
    assert_eq!(thumbs.state(&1), None, "the oldest went");
    assert_eq!(
        thumbs.state(&13),
        Some(ThumbState::Ready),
        "the newest stayed"
    );
    thumbs.clear();
    assert_eq!((thumbs.bytes(), thumbs.state(&13)), (0, None));
}

#[test]
fn files_give_thumbnails_of_images_and_of_the_first_frame_of_what_moves() {
    let mut thumbs = Thumbnails::files(2);
    let (png, gif, none) = (
        fixture("ColorTest.png"),
        fixture("ColorTest.gif"),
        fixture("no-such-file.png"),
    );
    for path in [&png, &gif, &none] {
        thumbs.request(path);
    }
    wait(&mut thumbs, |thumbs| thumbs.pending() == 0);
    assert_eq!(thumbs.state(&png), Some(ThumbState::Ready));
    assert_eq!(thumbs.state(&gif), Some(ThumbState::Ready));
    assert_eq!(thumbs.state(&none), Some(ThumbState::Failed));
    let picture = thumbs.get(&png).unwrap();
    assert!(picture.width() > 1 && picture.width() <= 512);
}

#[test]
fn an_image_zone_zooms_with_the_wheel_and_slides_with_a_drag() {
    let mut surface = surface(40, 10);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    // Left half red, right half blue.
    let mut picture = solid(80, 40, RED);
    picture.view_mut().fill_rect(40, 0, 40, 40, BLUE);
    let mut view = ImageView::default();
    let zone = Rect::new(0, 0, 40, 10);
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, view: &mut ImageView| {
        let mut ui = state.frame(surface, &theme);
        let changed = ui.image_view(zone, "photo", picture.view(), view);
        ui.finish().unwrap();
        changed
    };
    let (red, blue) = (
        Color::rgb(RED[0], RED[1], RED[2]),
        Color::rgb(BLUE[0], BLUE[1], BLUE[2]),
    );
    let colour =
        |surface: &Surface<HalfBlock>, x: usize| surface.cells().view().row(5)[x].background;
    assert!(!frame(&mut surface, &mut state, &mut view));
    assert_eq!((colour(&surface, 10), colour(&surface, 30)), (red, blue));
    // Two turns of the wheel over the far left: the left end stays put and fills the zone.
    mouse(&mut state, MouseAction::ScrollUp, 0, 5);
    mouse(&mut state, MouseAction::ScrollUp, 0, 5);
    assert!(frame(&mut surface, &mut state, &mut view));
    assert!((view.zoom - 1.5625).abs() < 0.001);
    assert_eq!(colour(&surface, 30), red);
    // A drag to the left brings the right of the picture in.
    mouse(&mut state, MouseAction::Down(MouseButton::Left), 30, 5);
    mouse(&mut state, MouseAction::Drag(MouseButton::Left), 5, 5);
    mouse(&mut state, MouseAction::Up(MouseButton::Left), 5, 5);
    assert!(frame(&mut surface, &mut state, &mut view));
    assert_eq!(colour(&surface, 30), blue);
    // Out past the whole picture is the whole picture.
    for _ in 0..5 {
        mouse(&mut state, MouseAction::ScrollDown, 20, 5);
    }
    frame(&mut surface, &mut state, &mut view);
    assert_eq!(view, ImageView::default());
}

/// A pyramid: enough of a model to see and to turn.
fn pyramid() -> Mesh {
    Mesh {
        positions: vec![
            [-1.0, 0.0, -1.0],
            [1.0, 0.0, -1.0],
            [1.0, 0.0, 1.0],
            [-1.0, 0.0, 1.0],
            [0.0, 1.5, 0.0],
        ],
        triangles: vec![
            [0, 1, 4],
            [1, 2, 4],
            [2, 3, 4],
            [3, 0, 4],
            [0, 2, 1],
            [0, 3, 2],
        ],
        ..Mesh::default()
    }
}

#[test]
fn a_model_zone_draws_the_model_and_turns_it_with_a_drag() {
    let mut surface = surface(40, 16);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut model = ModelView::new(pyramid()).expect("the pyramid has a size");
    assert!(ModelView::new(Mesh::default()).is_none());
    let zone = Rect::new(0, 0, 40, 16);
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, model: &mut ModelView| {
        let mut ui = state.frame(surface, &theme);
        let moved = ui.model_view(zone, "model", model);
        ui.finish().unwrap();
        moved
    };
    assert!(!frame(&mut surface, &mut state, &mut model));
    // Something other than one flat colour is on the screen.
    let cells = surface.cells().view();
    let middle = cells.row(8)[20];
    let corner = cells.row(0)[0];
    assert_ne!(
        (middle.foreground, middle.background),
        (corner.foreground, corner.background)
    );
    let (yaw, distance) = (model.camera.yaw, model.camera.distance);
    mouse(&mut state, MouseAction::Down(MouseButton::Left), 10, 8);
    mouse(&mut state, MouseAction::Drag(MouseButton::Left), 20, 8);
    mouse(&mut state, MouseAction::Up(MouseButton::Left), 20, 8);
    assert!(frame(&mut surface, &mut state, &mut model));
    assert!((model.camera.yaw - yaw).abs() > 0.5);
    // The wheel moves in; a double click puts the camera back.
    mouse(&mut state, MouseAction::ScrollUp, 20, 8);
    frame(&mut surface, &mut state, &mut model);
    assert!(model.camera.distance < distance);
    model.reframe();
    assert_eq!((model.camera.yaw, model.camera.distance), (yaw, distance));
}

#[test]
fn a_media_zone_plays_an_animation_and_a_click_pauses_it() {
    let mut surface = surface(40, 12);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut media = MediaView::open(&fixture("ColorTest.gif")).unwrap();
    assert!(media.is_playing());
    let zone = Rect::new(0, 0, 40, 12);
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, media: &mut MediaView| {
        let mut ui = state.frame(surface, &theme);
        let response = ui.media_view(zone, "clip", media);
        ui.finish().unwrap();
        response
    };
    let response = frame(&mut surface, &mut state, &mut media);
    assert!(response.playing && !response.ended);
    // Its picture is on the screen: not all one colour.
    let cells = surface.cells().view();
    let mut seen = Vec::new();
    for y in 0..12 {
        for cell in cells.row(y) {
            let pair = (cell.foreground, cell.background);
            if !seen.contains(&pair) {
                seen.push(pair);
            }
        }
    }
    assert!(seen.len() > 2, "{} colours", seen.len());
    mouse(&mut state, MouseAction::Down(MouseButton::Left), 20, 6);
    mouse(&mut state, MouseAction::Up(MouseButton::Left), 20, 6);
    let response = frame(&mut surface, &mut state, &mut media);
    assert!(response.clicked && !response.playing);
    media.toggle();
    assert!(media.is_playing());
    // A still image is shown and does not play.
    let mut still = MediaView::open(&fixture("ColorTest.png")).unwrap();
    assert!(!frame(&mut surface, &mut state, &mut still).playing);
    assert!(MediaView::open(&fixture("no-such-file.gif")).is_err());
}
