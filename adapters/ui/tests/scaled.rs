//! A larger interface, and the parts of the kit for programs that handle things themselves:
//! the mouse over an area of their own, Tab, exact text, other themes.

mod common;

use common::*;
use trend::text::TextStyle;
use trend::{Sextant, TerminalCapabilities, TerminalColorMode, Viewport};
use trend_term::{Event, Key, KeyState};
use trend_ui::prelude::*;
use trend_ui::readable_scale;

fn sextants(width: u16, height: u16) -> Surface<Sextant> {
    let capabilities = TerminalCapabilities {
        color: TerminalColorMode::TrueColor,
        unicode: true,
    };
    Surface::new(Sextant, Viewport { width, height }, capabilities).unwrap()
}

fn rgba(color: Color) -> [u8; 4] {
    [color.red, color.green, color.blue, 255]
}

/// How many pixels of one interface cell (6 × 9 at scale 3 with sextants) have `color`.
fn inked(surface: &mut Surface<Sextant>, cell: (i32, i32), color: Color) -> usize {
    let pixels = surface.pixels_mut();
    (0..9)
        .flat_map(|y| (0..6).map(move |x| (x, y)))
        .filter(|&(x, y)| pixels.get(cell.0 * 6 + x, cell.1 * 9 + y) == Some(rgba(color)))
        .count()
}

#[test]
fn a_scaled_interface_is_laid_out_in_larger_cells_and_drawn_as_pixels() {
    // 62 × 20 terminal cells at 3 to a cell: 20 × 6, with two columns and two rows left over.
    let mut surface = sextants(62, 20);
    assert_eq!(readable_scale(surface.spec()), 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    state.set_scale(3);
    let red = Color::rgb(200, 30, 30);
    let frame = |surface: &mut Surface<Sextant>, state: &mut UiState| -> bool {
        let mut ui = state.frame(surface, &theme);
        assert_eq!(ui.area(), Rect::new(0, 0, 20, 6));
        assert_eq!((ui.scale(), ui.cell_pixels()), (3, (6, 9)));
        ui.fill(Rect::new(0, 0, 20, 1), theme.panel);
        ui.label(Rect::new(1, 0, 10, 1), "Hi");
        let inside = ui.panel(Rect::new(0, 1, 10, 4), "Box");
        assert_eq!(inside, Rect::new(1, 2, 8, 2));
        // A picture, a fill made after it over its corner, and a button.
        let size = ui.picture(Rect::new(12, 2, 4, 2), |mut pixels| {
            pixels.clear(rgba(red));
            (pixels.width(), pixels.height())
        });
        assert_eq!(size, Some((24, 18)));
        ui.fill(Rect::new(15, 3, 2, 1), theme.accent);
        let clicked = ui.button(Rect::new(1, 5, 8, 1), "Go").clicked;
        ui.finish().unwrap();
        clicked
    };
    assert!(!frame(&mut surface, &mut state));
    // Fills are blocks of pixels; letters are drawn in them in the text colour.
    assert_eq!(inked(&mut surface, (5, 0), theme.panel), 54);
    let letter = inked(&mut surface, (1, 0), theme.text);
    assert!(letter > 8 && letter < 30, "{letter}");
    assert_eq!(inked(&mut surface, (1, 0), theme.panel), 54 - letter);
    // The panel's border: a line across the middle of a cell, a corner, and its title.
    assert_eq!(inked(&mut surface, (8, 1), theme.border), 6);
    assert_eq!(inked(&mut surface, (0, 1), theme.border), 4 + 5 - 1);
    assert!(inked(&mut surface, (3, 1), theme.muted) > 8);
    // Before the title and after it a space has wiped the line.
    assert_eq!(inked(&mut surface, (2, 1), theme.border), 0);
    // The picture is where it was put, whole; the background made before it has not covered
    // it, and the fill made after it has.
    assert_eq!(inked(&mut surface, (12, 2), red), 54);
    assert_eq!(inked(&mut surface, (14, 3), red), 54);
    assert_eq!(inked(&mut surface, (15, 3), theme.accent), 54);
    assert_eq!(inked(&mut surface, (16, 3), theme.accent), 54);
    assert_eq!(inked(&mut surface, (11, 2), theme.background), 54);
    // The terminal cells left over are background.
    let pixels = surface.pixels_mut();
    assert_eq!(pixels.get(61 * 2, 5), Some(rgba(theme.background)));
    assert_eq!(pixels.get(5, 19 * 3), Some(rgba(theme.background)));
    // It all reaches the cells: the red picture is 12 × 6 terminal cells of solid colour.
    let cell = surface.cells().view().row(8)[40];
    assert!(cell.foreground == red || cell.background == red);

    // The mouse is heard in the interface's cells: terminal cell (13, 16) is its (4, 5).
    click(&mut state, 13, 16);
    assert!(frame(&mut surface, &mut state));
    click(&mut state, 13, 12);
    assert!(!frame(&mut surface, &mut state));
}

#[test]
fn text_shown_reversed_and_characters_the_font_lacks_are_drawn_too() {
    let mut surface = sextants(30, 9);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    state.set_scale(3);
    let mut text = TextState::new("é");
    let mut ui = state.frame(&mut surface, &theme);
    ui.focus_next();
    ui.text_field(Rect::new(0, 0, 10, 1), "name", &mut text, "");
    ui.label(Rect::new(0, 2, 10, 1), "日本");
    ui.finish().unwrap();
    // The cursor, after the letter: a block in the text colour.
    assert_eq!(inked(&mut surface, (2, 0), theme.text), 54);
    // The accented letter is drawn without its accent rather than as a question mark.
    let plain = inked(&mut surface, (1, 0), theme.text);
    let mut again = sextants(30, 9);
    let mut other = UiState::new();
    other.set_scale(3);
    let mut ui = other.frame(&mut again, &theme);
    ui.label(Rect::new(1, 0, 4, 1), "e");
    ui.finish().unwrap();
    assert_eq!(plain, inked(&mut again, (1, 0), theme.text));
    // A wide character takes its two cells and shows as one mark in the first.
    assert!(inked(&mut surface, (0, 2), theme.text) > 5);
    assert_eq!(inked(&mut surface, (1, 2), theme.text), 0);
    assert!(inked(&mut surface, (2, 2), theme.text) > 5);
}

#[test]
fn a_scale_asked_for_in_a_frame_starts_with_the_next() {
    let mut surface = sextants(60, 18);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut ui = state.frame(&mut surface, &theme);
    assert_eq!(ui.area().width, 60);
    ui.set_scale(3);
    assert_eq!(ui.area().width, 60);
    ui.finish().unwrap();
    assert_eq!(state.scale(), 3);
    let ui = state.frame(&mut surface, &theme);
    assert_eq!(ui.area(), Rect::new(0, 0, 20, 6));
    ui.finish().unwrap();
}

#[test]
fn an_area_of_the_programs_own_hears_the_mouse_in_full() {
    let mut surface = surface(40, 10);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let area = Rect::new(10, 2, 20, 6);
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, cover: bool| {
        let mut ui = state.frame(surface, &theme);
        let heard = ui.mouse(area, "page");
        if cover {
            ui.overlay(Rect::new(10, 2, 5, 3), false, |_| ());
        }
        ui.finish().unwrap();
        heard
    };
    assert!(frame(&mut surface, &mut state, false).is_empty());
    // Outside it nothing is heard.
    click(&mut state, 2, 2);
    hover(&mut state, 35, 9);
    assert!(frame(&mut surface, &mut state, false).is_empty());
    // Inside: every event, in order, measured from its corner, at the middle of the cell.
    hover(&mut state, 12, 3);
    state.handle(&mouse(MouseAction::Down(MouseButton::Middle), 12, 3));
    state.handle(&mouse(MouseAction::Up(MouseButton::Middle), 12, 3));
    state.handle(&mouse(MouseAction::ScrollDown, 12, 3));
    let heard = frame(&mut surface, &mut state, false);
    let actions: Vec<MouseAction> = heard.iter().map(|event| event.action).collect();
    assert_eq!(
        actions,
        [
            MouseAction::Moved,
            MouseAction::Down(MouseButton::Middle),
            MouseAction::Up(MouseButton::Middle),
            MouseAction::ScrollDown
        ]
    );
    assert_eq!((heard[0].x, heard[0].y, heard[0].inside), (2.5, 1.5, true));
    // A drag that leaves it is still heard, to its end; after that, nothing more.
    press(&mut state, 12, 3);
    assert_eq!(frame(&mut surface, &mut state, false).len(), 1);
    state.handle(&mouse(MouseAction::Drag(MouseButton::Left), 2, 0));
    let heard = frame(&mut surface, &mut state, false);
    assert_eq!(
        (heard[0].x, heard[0].y, heard[0].inside),
        (-7.5, -1.5, false)
    );
    release(&mut state, 2, 0);
    let heard = frame(&mut surface, &mut state, false);
    assert_eq!(heard[0].action, MouseAction::Up(MouseButton::Left));
    hover(&mut state, 3, 0);
    assert!(frame(&mut surface, &mut state, false).is_empty());
    // What lies over part of it takes that part.
    frame(&mut surface, &mut state, true);
    click(&mut state, 11, 3);
    assert!(frame(&mut surface, &mut state, true).is_empty());
    click(&mut state, 20, 6);
    assert_eq!(frame(&mut surface, &mut state, true).len(), 2);
}

#[test]
fn the_middle_button_and_other_keys_can_be_asked_for() {
    let mut surface = surface(20, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    state.handle(&mouse(MouseAction::Down(MouseButton::Middle), 4, 1));
    state.handle(&Event::Key {
        key: Key::Left,
        modifiers: Modifiers {
            alt: true,
            ..Modifiers::default()
        },
        state: KeyState::Press,
    });
    let mut ui = state.frame(&mut surface, &theme);
    assert!(ui.middle_clicked(Rect::new(0, 1, 10, 1)));
    assert!(!ui.middle_clicked(Rect::new(0, 0, 10, 1)));
    // Alt+Left is not a plain Left.
    assert!(!ui.pressed(Key::Left));
    let taken = ui.take_key(|press| press.key == Key::Left && press.modifiers.alt);
    assert!(taken.is_some());
    assert!(ui.keys().is_empty());
    ui.finish().unwrap();
}

#[test]
fn tab_can_be_left_for_the_program() {
    let mut surface = surface(20, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState| -> (bool, bool) {
        let mut ui = state.frame(surface, &theme);
        let focused = ui.button(Rect::new(0, 0, 8, 1), "One").focused;
        let tab = ui.pressed(Key::Tab);
        ui.finish().unwrap();
        (focused, tab)
    };
    frame(&mut surface, &mut state);
    state.handle(&key(Key::Tab));
    assert_eq!(frame(&mut surface, &mut state), (true, false));
    state.clear_focus();
    state.set_tab_focus(false);
    state.handle(&key(Key::Tab));
    assert_eq!(frame(&mut surface, &mut state), (false, true));
}

#[test]
fn text_can_be_put_exactly_and_a_part_of_the_screen_themed() {
    let mut surface = surface(12, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let light = Theme::light();
    let mut ui = state.frame(&mut surface, &theme);
    // Starting off the left edge: only what is on the screen shows, with no ellipsis.
    ui.text_at(-3, 0, "abcdefgh", TextStyle::new(theme.text));
    ui.text_at(8, 1, "a long line", TextStyle::new(theme.text));
    ui.text_at(0, 7, "below", TextStyle::new(theme.text));
    ui.with_theme(&light, |ui| {
        assert_eq!(ui.theme().text, light.text);
        ui.label(Rect::new(0, 2, 5, 1), "light");
    });
    assert_eq!(ui.theme().text, theme.text);
    ui.finish().unwrap();
    assert_eq!(row(&surface, 0), "defgh       ");
    assert_eq!(row(&surface, 1), "        a lo");
    assert_eq!(cell(&surface, 0, 2).foreground, light.text);
}

#[test]
fn control_u_clears_back_to_the_start_of_the_line() {
    let mut surface = surface(20, 1);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut text = TextState::new("one two");
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, text: &mut TextState| {
        let mut ui = state.frame(surface, &theme);
        ui.focus_next();
        let response = ui.text_field(Rect::new(0, 0, 20, 1), "name", text, "");
        ui.finish().unwrap();
        response
    };
    frame(&mut surface, &mut state, &mut text);
    state.handle(&key(Key::Left));
    state.handle(&key(Key::Left));
    state.handle(&control(Key::Char('u')));
    assert!(frame(&mut surface, &mut state, &mut text).changed);
    assert_eq!((text.text.as_str(), text.cursor), ("wo", 0));
}

#[test]
fn a_backdrop_covers_the_whole_screen_and_widgets_go_on_top() {
    // 62 × 20 terminal cells at 3 to a cell: 20 × 6, with two columns and two rows left over.
    let mut surface = sextants(62, 20);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let sky = Color::rgb(40, 90, 200);
    for scale in [1, 3] {
        state.set_scale(scale);
        let mut ui = state.frame(&mut surface, &theme);
        let size = ui.backdrop(|mut pixels| {
            pixels.clear(rgba(sky));
            (pixels.width(), pixels.height())
        });
        // Every pixel of the screen: 62 × 2 across and 20 × 3 down.
        assert_eq!(size, (124, 60));
        ui.fill(Rect::new(1, 1, 4, 1), theme.panel);
        ui.finish().unwrap();
        let pixels = surface.pixels_mut();
        // The left-over cells at the right and the bottom are the backdrop's, not bare.
        assert_eq!(pixels.get(123, 59), Some(rgba(sky)));
        assert_eq!(pixels.get(0, 0), Some(rgba(sky)));
        // And they reach the terminal as that colour (a cell of one colour is drawn either as
        // a blank on that background or as a full block of it).
        let last = surface.cells().view().row(19)[61];
        assert!(last.background == sky || last.foreground == sky);
    }
    // What was made after it is on top: at scale 3 the panel is in the pixels.
    let pixels = surface.pixels_mut();
    assert_eq!(pixels.get(8, 12), Some(rgba(theme.panel)));
}
