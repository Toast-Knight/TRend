//! The smaller parts: a seek bar, a cycler, breadcrumbs, key hints, a disc, text in a font, a
//! row of a menu the program moves through itself.

mod common;

use common::*;
use trend_term::Key;
use trend_ui::prelude::*;
use trend_ui::{Font, Stretch};

fn rgba(color: Color) -> [u8; 4] {
    [color.red, color.green, color.blue, 255]
}

#[test]
fn a_seek_bar_is_dragged_and_shows_its_stretches() {
    // Half blocks: a row is two pixels tall, a cell one pixel wide.
    let mut surface = surface(40, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let loaded = Color::rgb(90, 90, 200);
    let stretches: [Stretch; 1] = [(0.0, 0.75, loaded)];
    let mut position = 0.25_f32;
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, position: &mut f32| {
        let mut ui = state.frame(surface, &theme);
        let response = ui.seek_bar(Rect::new(0, 1, 40, 1), "time", position, &stretches);
        ui.finish().unwrap();
        response
    };
    frame(&mut surface, &mut state, &mut position);
    // Played, then loaded, then the bare track, along the middle of the row.
    let pixels = surface.pixels_mut();
    let line = |x: i32| [pixels.get(x, 2).unwrap(), pixels.get(x, 3).unwrap()];
    assert!(line(5).contains(&rgba(theme.accent)));
    assert!(line(20).contains(&rgba(loaded)));
    assert!(line(35).contains(&rgba(theme.border)));
    // A press moves it there; a drag follows, even off the end; letting go says so.
    press(&mut state, 30, 1);
    let response = frame(&mut surface, &mut state, &mut position);
    assert!(response.changed && !response.clicked);
    assert!((position - 30.5 / 40.0).abs() < 0.001);
    state.handle(&mouse(MouseAction::Drag(MouseButton::Left), 99, 0));
    frame(&mut surface, &mut state, &mut position);
    assert!((position - 39.5 / 40.0).abs() < 0.001);
    release(&mut state, 10, 1);
    assert!(!frame(&mut surface, &mut state, &mut position).changed);
    // The keys, once it has the keyboard (the press gave it that).
    state.handle(&key(Key::Home));
    state.handle(&key(Key::Right));
    frame(&mut surface, &mut state, &mut position);
    assert!((position - 0.02).abs() < 0.001);
    // A value that is not a number is treated as the start.
    position = f32::NAN;
    frame(&mut surface, &mut state, &mut position);
    assert_eq!(position, 0.0);
}

#[test]
fn a_cycler_steps_round_its_choices() {
    let mut surface = surface(24, 1);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let options = ["Low", "Medium", "High"];
    let mut chosen = 0usize;
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, chosen: &mut usize| {
        let mut ui = state.frame(surface, &theme);
        let response = ui.cycler(Rect::new(0, 0, 20, 1), "quality", &options, chosen);
        ui.finish().unwrap();
        response
    };
    frame(&mut surface, &mut state, &mut chosen);
    assert_eq!(row(&surface, 0).trim_end(), " ‹      Low       ›");
    // The arrow at the right goes on, the one at the left goes back, round the ends.
    click(&mut state, 18, 0);
    assert!(frame(&mut surface, &mut state, &mut chosen).changed);
    assert_eq!(chosen, 1);
    click(&mut state, 1, 0);
    click(&mut state, 1, 0);
    frame(&mut surface, &mut state, &mut chosen);
    assert_eq!(chosen, 0);
    click(&mut state, 1, 0);
    frame(&mut surface, &mut state, &mut chosen);
    assert_eq!(chosen, 2);
    // A press on the value itself goes on; so do Enter and Right.
    click(&mut state, 10, 0);
    frame(&mut surface, &mut state, &mut chosen);
    assert_eq!(chosen, 0);
    state.handle(&key(Key::Enter));
    state.handle(&key(Key::Right));
    state.handle(&key(Key::Left));
    frame(&mut surface, &mut state, &mut chosen);
    assert_eq!(chosen, 1);
    assert!(row(&surface, 0).contains("Medium"));
}

#[test]
fn breadcrumbs_are_pressed_and_drop_the_first_when_short_of_room() {
    let mut surface = surface(40, 2);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let parts = ["Home", "Pictures", "Holidays", "2024"];
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, wide: u16| {
        let mut ui = state.frame(surface, &theme);
        let pressed = ui.breadcrumbs(Rect::new(0, 0, wide, 1), &parts);
        ui.finish().unwrap();
        pressed
    };
    assert_eq!(frame(&mut surface, &mut state, 40), None);
    assert_eq!(
        row(&surface, 0).trim_end(),
        "Home › Pictures › Holidays › 2024"
    );
    click(&mut state, 9, 0);
    assert_eq!(frame(&mut surface, &mut state, 40), Some(1));
    click(&mut state, 5, 0);
    assert_eq!(
        frame(&mut surface, &mut state, 40),
        None,
        "the divider is not a part"
    );
    // With less room the first parts go, and a mark says so.
    frame(&mut surface, &mut state, 20);
    assert_eq!(row(&surface, 0).trim_end(), "… Holidays › 2024");
    click(&mut state, 3, 0);
    assert_eq!(frame(&mut surface, &mut state, 20), Some(2));
}

#[test]
fn key_hints_list_the_keys_and_can_be_pressed() {
    let mut surface = surface(30, 1);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let hints = [
        ("F1", "Keys"),
        ("F10", "Menu"),
        ("Ctrl+Q", "Quit"),
        ("Esc", "Back"),
    ];
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState| {
        let mut ui = state.frame(surface, &theme);
        let pressed = ui.key_hints(Rect::new(0, 0, 30, 1), &hints);
        ui.finish().unwrap();
        pressed
    };
    assert_eq!(frame(&mut surface, &mut state), None);
    // The last does not fit and is left out whole.
    assert_eq!(
        row(&surface, 0).trim_end(),
        "F1 Keys  F10 Menu  Ctrl+Q Quit"
    );
    assert_eq!(cell(&surface, 0, 0).attributes, trend::Cell::BOLD);
    assert_eq!(cell(&surface, 4, 0).foreground, theme.muted);
    click(&mut state, 12, 0);
    assert_eq!(frame(&mut surface, &mut state), Some(1));
}

#[test]
fn a_disc_is_round() {
    let mut surface = surface(8, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let red = Color::rgb(210, 40, 40);
    let mut ui = state.frame(&mut surface, &theme);
    ui.disc(Rect::new(0, 0, 8, 4), red);
    ui.finish().unwrap();
    let pixels = surface.pixels_mut();
    assert_eq!(pixels.get(4, 4), Some(rgba(red)));
    assert_eq!(pixels.get(0, 0), Some(rgba(theme.background)));
    assert_eq!(pixels.get(7, 7), Some(rgba(theme.background)));
}

#[test]
fn text_in_a_font_is_big_text_with_the_built_in_one() {
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let draw = |state: &mut UiState, with_font: bool| -> Vec<u8> {
        let mut surface = surface(80, 10);
        let mut ui = state.frame(&mut surface, &theme);
        let rect = Rect::new(0, 0, 80, 10);
        if with_font {
            ui.text_in_font(rect, "12:30", &Font::pixel(), theme.accent, Align::Center);
        } else {
            ui.big_text(rect, "12:30", theme.accent, Align::Center);
        }
        ui.finish().unwrap();
        let mut pixels = surface.pixels_mut();
        (0..20).flat_map(|y| pixels.row_mut(y).to_vec()).collect()
    };
    let (big, font) = (draw(&mut state, false), draw(&mut state, true));
    assert_eq!(big, font);
    assert!(big.chunks(4).any(|pixel| pixel == rgba(theme.accent)));
}

#[test]
fn an_option_row_shows_what_is_chosen_and_hears_the_mouse() {
    let mut surface = surface(30, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, chosen: usize| {
        let mut ui = state.frame(surface, &theme);
        let rows = [
            ("Sound", "On"),
            ("Render distance", "12 chunks"),
            ("Back", ""),
        ];
        let mut pressed = None;
        for (index, (label, value)) in rows.into_iter().enumerate() {
            let rect = Rect::new(0, index as u16, 30, 1);
            if ui.option_row(rect, label, value, index == chosen).clicked {
                pressed = Some(index);
            }
        }
        ui.finish().unwrap();
        pressed
    };
    assert_eq!(frame(&mut surface, &mut state, 1), None);
    // The name at the left, the value at the right, two columns in.
    assert_eq!(
        row(&surface, 0).trim_end(),
        format!("  Sound{}On", " ".repeat(19))
    );
    assert!(
        row(&surface, 1).starts_with("  Render distance")
            && row(&surface, 1).ends_with("12 chunks  ")
    );
    // The chosen row is picked out along its whole width; the others are left as they were.
    assert_eq!(cell(&surface, 29, 1).background, theme.accent);
    assert_eq!(cell(&surface, 3, 1).foreground, theme.on_accent);
    assert_eq!(cell(&surface, 29, 0).background, theme.background);
    // It never takes the keyboard: the program moves through the rows itself.
    assert!(!state.has_focus());
    // A press and release on a row is a click on it.
    press(&mut state, 10, 2);
    release(&mut state, 10, 2);
    assert_eq!(frame(&mut surface, &mut state, 1), Some(2));
    assert!(!state.has_focus());
    assert_eq!(frame(&mut surface, &mut state, 1), None);
}
