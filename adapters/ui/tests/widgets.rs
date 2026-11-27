//! The widgets, driven without a terminal: events go in, and the cells are read back.

use trend::{
    Cell, Color, HalfBlock, PixelFormat, PixelFrameView, Surface, TerminalCapabilities,
    TerminalColorMode, Viewport,
};
use trend_term::{Event, Key, KeyState, Modifiers, MouseAction, MouseButton};
use trend_ui::prelude::*;

fn surface(width: u16, height: u16) -> Surface<HalfBlock> {
    let capabilities = TerminalCapabilities {
        color: TerminalColorMode::TrueColor,
        unicode: true,
    };
    Surface::new(HalfBlock, Viewport { width, height }, capabilities).unwrap()
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        modifiers: Modifiers::default(),
        state: KeyState::Press,
    }
}

fn shift(key: Key) -> Event {
    Event::Key {
        key,
        modifiers: Modifiers {
            shift: true,
            ..Modifiers::default()
        },
        state: KeyState::Press,
    }
}

fn mouse(action: MouseAction, column: u16, row: u16) -> Event {
    Event::Mouse {
        action,
        column,
        row,
        modifiers: Modifiers::default(),
    }
}

fn click(state: &mut UiState, column: u16, row: u16) {
    state.handle(&mouse(MouseAction::Down(MouseButton::Left), column, row));
    state.handle(&mouse(MouseAction::Up(MouseButton::Left), column, row));
}

fn typed(state: &mut UiState, text: &str) {
    for letter in text.chars() {
        state.handle(&key(Key::Char(letter)));
    }
}

/// The characters of one row of cells.
fn row(surface: &Surface<HalfBlock>, y: u16) -> String {
    surface
        .cells()
        .view()
        .row(y)
        .iter()
        .filter(|cell| cell.glyph != Cell::WIDE_TAIL)
        .map(|cell| char::from_u32(cell.glyph).unwrap_or('?'))
        .collect()
}

fn cell(surface: &Surface<HalfBlock>, x: u16, y: u16) -> Cell {
    surface.cells().view().row(y)[usize::from(x)]
}

#[test]
fn text_lands_where_its_rectangle_is_and_is_cut_to_fit() {
    let mut surface = surface(20, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut ui = state.frame(&mut surface, &theme);
    assert_eq!(ui.area(), Rect::new(0, 0, 20, 4));
    ui.label(Rect::new(2, 1, 10, 1), "Hello");
    ui.heading(Rect::new(0, 0, 8, 1), "A long heading");
    assert_eq!(
        ui.paragraph(Rect::new(12, 1, 8, 2), "one two three four"),
        3
    );
    ui.finish().unwrap();
    assert_eq!(row(&surface, 0), "A long …            ");
    assert_eq!(row(&surface, 1), "  Hello     one two ");
    assert_eq!(row(&surface, 2), "            three   ");
    // Everything else is the theme's background, and text keeps it behind itself.
    assert_eq!(cell(&surface, 19, 3).background, theme.background);
    assert_eq!(cell(&surface, 2, 1).background, theme.background);
    assert_eq!(cell(&surface, 2, 1).foreground, theme.text);
    assert_eq!(cell(&surface, 0, 0).attributes, Cell::BOLD);
}

#[test]
fn a_button_is_clicked_by_a_press_and_release_inside_it() {
    let mut surface = surface(30, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let spot = Rect::new(2, 1, 10, 1);
    let mut frame = |state: &mut UiState| -> Response {
        let mut ui = state.frame(&mut surface, &theme);
        let response = ui.button(spot, "Save");
        ui.finish().unwrap();
        response
    };
    assert!(!frame(&mut state).clicked);
    click(&mut state, 5, 1);
    let response = frame(&mut state);
    assert!(response.clicked && response.hovered && response.focused);
    // Once only.
    assert!(!frame(&mut state).clicked);
    // Let go somewhere else: no click.
    state.handle(&mouse(MouseAction::Down(MouseButton::Left), 5, 1));
    state.handle(&mouse(MouseAction::Up(MouseButton::Left), 20, 1));
    assert!(!frame(&mut state).clicked);
    // Pressed somewhere else and let go on it: no click either.
    state.handle(&mouse(MouseAction::Down(MouseButton::Left), 20, 1));
    state.handle(&mouse(MouseAction::Up(MouseButton::Left), 5, 1));
    assert!(!frame(&mut state).clicked);
    assert_eq!(row(&surface, 1), "     Save                     ");
}

#[test]
fn tab_moves_the_keyboard_and_enter_presses() {
    let mut surface = surface(30, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    // Two buttons with the same label are still two buttons.
    let mut frame = |state: &mut UiState, third: bool| -> [bool; 3] {
        let mut ui = state.frame(&mut surface, &theme);
        let a = ui.button(Rect::new(0, 0, 8, 1), "Go").clicked;
        let b = ui.button(Rect::new(0, 1, 8, 1), "Go").clicked;
        let c = third && ui.button(Rect::new(0, 2, 8, 1), "Stop").clicked;
        ui.finish().unwrap();
        [a, b, c]
    };
    frame(&mut state, true);
    assert!(!state.has_focus());
    state.handle(&key(Key::Tab));
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut state, true), [true, false, false]);
    state.handle(&key(Key::Tab));
    state.handle(&key(Key::Char(' ')));
    assert_eq!(frame(&mut state, true), [false, true, false]);
    state.handle(&key(Key::Tab));
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut state, true), [false, false, true]);
    // Round to the start, and back again with Shift.
    state.handle(&key(Key::Tab));
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut state, true), [true, false, false]);
    state.handle(&shift(Key::Tab));
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut state, true), [false, false, true]);
    // The widget with the keyboard goes away: nothing has it, and Enter presses nothing.
    frame(&mut state, false);
    assert!(!state.has_focus());
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut state, false), [false, false, false]);
}

#[test]
fn keys_no_widget_used_are_left_for_the_program() {
    let mut surface = surface(30, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    state.handle(&key(Key::Esc));
    state.handle(&key(Key::Char('q')));
    state.handle(&Event::Key {
        key: Key::Char('s'),
        modifiers: Modifiers {
            control: true,
            ..Modifiers::default()
        },
        state: KeyState::Press,
    });
    // A key going up is not a press.
    state.handle(&Event::Key {
        key: Key::Enter,
        modifiers: Modifiers::default(),
        state: KeyState::Release,
    });
    let mut ui = state.frame(&mut surface, &theme);
    ui.button(Rect::new(0, 0, 8, 1), "Go");
    assert!(ui.pressed(Key::Esc));
    assert!(!ui.pressed(Key::Esc), "asking uses it up");
    assert!(!ui.pressed(Key::Enter));
    assert!(!ui.pressed(Key::Char('s')), "Control+S is not a plain S");
    assert_eq!(ui.keys().len(), 2);
    assert!(ui.keys().iter().any(|press| press.modifiers.control));
    ui.finish().unwrap();
    // The next frame starts with none of them.
    let ui = state.frame(&mut surface, &theme);
    assert!(ui.keys().is_empty());
}

#[test]
fn a_checkbox_flips_and_shows_its_mark() {
    let mut surface = surface(20, 2);
    let (mut state, theme) = (UiState::new(), Theme::dark().ascii());
    let mut on = false;
    for (frame, expected) in [false, true, false].into_iter().enumerate() {
        let mut ui = state.frame(&mut surface, &theme);
        let response = ui.checkbox(Rect::new(0, 0, 12, 1), "Sound", &mut on);
        ui.finish().unwrap();
        assert_eq!(on, expected);
        assert_eq!(response.changed, frame > 0, "flipped by each click");
        assert_eq!(
            row(&surface, 0).trim_end(),
            if on { "[x] Sound" } else { "[ ] Sound" }
        );
        click(&mut state, 1, 0);
    }
}

#[test]
fn a_list_selects_scrolls_and_chooses() {
    let mut surface = surface(20, 5);
    let (mut state, theme) = (UiState::new(), Theme::dark().ascii());
    let items: Vec<String> = (0..12).map(|index| format!("Item {index}")).collect();
    let mut list = ListState::default();
    let spot = Rect::new(0, 0, 12, 4);
    let mut frame = |state: &mut UiState, list: &mut ListState| -> ListResponse {
        let mut ui = state.frame(&mut surface, &theme);
        let response = ui.list(spot, "items", &items, list);
        ui.finish().unwrap();
        response
    };
    frame(&mut state, &mut list);
    // The keyboard: down three times scrolls to keep the selection in view.
    state.handle(&key(Key::Tab));
    for _ in 0..5 {
        state.handle(&key(Key::Down));
    }
    let response = frame(&mut state, &mut list);
    assert!(response.changed && response.focused && response.activated.is_none());
    assert_eq!(
        list,
        ListState {
            selected: 5,
            offset: 2
        }
    );
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut state, &mut list).activated, Some(5));
    state.handle(&key(Key::End));
    frame(&mut state, &mut list);
    assert_eq!(
        list,
        ListState {
            selected: 11,
            offset: 8
        }
    );
    state.handle(&key(Key::PageUp));
    state.handle(&key(Key::Home));
    frame(&mut state, &mut list);
    assert_eq!(
        list,
        ListState {
            selected: 0,
            offset: 0
        }
    );
    // The wheel scrolls without changing the selection, and stops at the end.
    state.handle(&mouse(MouseAction::ScrollDown, 3, 2));
    let response = frame(&mut state, &mut list);
    assert!(!response.changed);
    assert_eq!(
        list,
        ListState {
            selected: 0,
            offset: 3
        }
    );
    for _ in 0..9 {
        state.handle(&mouse(MouseAction::ScrollDown, 3, 2));
    }
    frame(&mut state, &mut list);
    assert_eq!(list.offset, 8);
    // The wheel somewhere else does nothing to it.
    state.handle(&mouse(MouseAction::ScrollUp, 18, 2));
    frame(&mut state, &mut list);
    assert_eq!(list.offset, 8);
    // A click selects the row under it; a second click on it chooses it.
    click(&mut state, 3, 1);
    let response = frame(&mut state, &mut list);
    assert!(response.changed && response.activated.is_none());
    assert_eq!(list.selected, 9);
    click(&mut state, 3, 1);
    assert_eq!(frame(&mut state, &mut list).activated, Some(9));
    // Four rows are shown, with a scroll bar in the last column, its thumb at the bottom.
    assert_eq!(row(&surface, 0), " Item 8    |        ");
    assert_eq!(row(&surface, 1), " Item 9    |        ");
    assert_eq!(row(&surface, 3), " Item 11   #        ");
    assert_eq!(row(&surface, 4).trim(), "");
    assert_eq!(
        cell(&surface, 0, 1).background,
        theme.accent,
        "the selected row"
    );
    assert_eq!(cell(&surface, 0, 0).background, theme.background);
}

#[test]
fn a_short_or_empty_list_is_harmless() {
    let mut surface = surface(20, 5);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut list = ListState {
        selected: 40,
        offset: 40,
    };
    state.handle(&key(Key::Tab));
    state.handle(&key(Key::Down));
    click(&mut state, 2, 3);
    let mut ui = state.frame(&mut surface, &theme);
    let response = ui.list(Rect::new(0, 0, 10, 4), "few", &["a", "b"], &mut list);
    let none: [&str; 0] = [];
    let mut other = ListState::default();
    ui.list(Rect::new(10, 0, 10, 4), "none", &none, &mut other);
    ui.list(Rect::new(0, 0, 0, 0), "nowhere", &["a"], &mut other);
    ui.finish().unwrap();
    assert_eq!(
        list,
        ListState {
            selected: 1,
            offset: 0
        }
    );
    assert!(response.activated.is_none());
    assert_eq!(row(&surface, 1).trim(), "b");
}

#[test]
fn a_text_field_edits_and_leaves_other_keys_alone() {
    let mut surface = surface(24, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut field = TextState::default();
    let spot = Rect::new(0, 1, 12, 1);
    let mut frame = |state: &mut UiState, field: &mut TextState| -> (TextResponse, bool) {
        let mut ui = state.frame(&mut surface, &theme);
        let response = ui.text_field(spot, "name", field, "Type here");
        let escaped = ui.pressed(Key::Esc);
        ui.finish().unwrap();
        (response, escaped)
    };
    // Typing does nothing until the field has the keyboard, and the keys stay unused.
    typed(&mut state, "x");
    let (response, _) = frame(&mut state, &mut field);
    assert!(!response.changed && field.text.is_empty());
    click(&mut state, 3, 1);
    typed(&mut state, "helo");
    state.handle(&key(Key::Left));
    typed(&mut state, "l");
    state.handle(&key(Key::Esc));
    let (response, escaped) = frame(&mut state, &mut field);
    assert!(response.changed && response.focused && !response.submitted);
    assert!(escaped, "Esc is not the field's");
    assert_eq!((field.text.as_str(), field.cursor), ("hello", 4));
    state.handle(&key(Key::End));
    state.handle(&key(Key::Backspace));
    state.handle(&key(Key::Home));
    state.handle(&key(Key::Delete));
    state.handle(&shift(Key::Char('J')));
    state.handle(&key(Key::Enter));
    let (response, _) = frame(&mut state, &mut field);
    assert!(response.submitted && response.changed);
    assert_eq!((field.text.as_str(), field.cursor), ("Jell", 1));
    // Backspace at the start and Delete at the end change nothing.
    state.handle(&key(Key::Home));
    state.handle(&key(Key::Backspace));
    state.handle(&key(Key::End));
    state.handle(&key(Key::Delete));
    let (response, _) = frame(&mut state, &mut field);
    assert!(!response.changed);
    // Longer than the field: it scrolls so the cursor stays in view.
    typed(&mut state, " and a good deal more");
    frame(&mut state, &mut field);
    assert_eq!(field.text, "Jell and a good deal more");
    assert_eq!(row(&surface, 1), " deal more              ");
    assert_eq!(
        cell(&surface, 10, 1).attributes,
        Cell::REVERSE,
        "the cursor"
    );
    // A click puts the cursor on the letter under it ("deal more" starts at column 1).
    click(&mut state, 3, 1);
    let mut ui = state.frame(&mut surface, &theme);
    ui.text_field(spot, "name", &mut field, "Type here");
    ui.finish().unwrap();
    assert_eq!(field.text.chars().nth(field.cursor), Some('a'));
    assert_eq!(TextState::new("abc").cursor, 3);
}

#[test]
fn an_empty_field_shows_its_hint_until_it_has_the_keyboard() {
    let mut surface = surface(24, 1);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut field = TextState::default();
    let mut ui = state.frame(&mut surface, &theme);
    ui.text_field(Rect::new(0, 0, 14, 1), "search", &mut field, "Search");
    ui.finish().unwrap();
    assert_eq!(row(&surface, 0).trim(), "Search");
    assert_eq!(cell(&surface, 1, 0).foreground, theme.muted);
    click(&mut state, 2, 0);
    let mut ui = state.frame(&mut surface, &theme);
    ui.text_field(Rect::new(0, 0, 14, 1), "search", &mut field, "Search");
    ui.finish().unwrap();
    assert_eq!(row(&surface, 0).trim(), "");
}

#[test]
fn a_slider_follows_the_pointer_and_the_arrows() {
    let mut surface = surface(21, 1);
    let (mut state, theme) = (UiState::new(), Theme::dark().ascii());
    let mut value = 0.0_f32;
    let spot = Rect::new(0, 0, 21, 1);
    let mut frame = |state: &mut UiState, value: &mut f32| -> Response {
        let mut ui = state.frame(&mut surface, &theme);
        let response = ui.slider(spot, "volume", value);
        ui.finish().unwrap();
        response
    };
    state.handle(&mouse(MouseAction::Down(MouseButton::Left), 10, 0));
    assert!(frame(&mut state, &mut value).changed);
    assert!((value - 0.5).abs() < 1e-6);
    // Dragging, even off the end, while the button is down.
    state.handle(&mouse(MouseAction::Drag(MouseButton::Left), 20, 0));
    frame(&mut state, &mut value);
    assert!((value - 1.0).abs() < 1e-6);
    state.handle(&mouse(MouseAction::Up(MouseButton::Left), 20, 0));
    // Once let go, the pointer moving over it changes nothing.
    state.handle(&mouse(MouseAction::Moved, 2, 0));
    assert!(!frame(&mut state, &mut value).changed);
    state.handle(&key(Key::Left));
    state.handle(&key(Key::Left));
    frame(&mut state, &mut value);
    assert!((value - 0.9).abs() < 1e-6);
    state.handle(&key(Key::Home));
    frame(&mut state, &mut value);
    assert_eq!(value, 0.0);
    assert_eq!(row(&surface, 0), "O--------------------");

    let mut ui = state.frame(&mut surface, &theme);
    ui.progress(Rect::new(0, 0, 20, 1), 0.25);
    ui.finish().unwrap();
    assert_eq!(row(&surface, 0), "=====--------------- ");
}

#[test]
fn tabs_are_picked_by_click_and_by_arrow() {
    let mut surface = surface(30, 1);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut selected = 0;
    let mut frame = |state: &mut UiState, selected: &mut usize| -> Response {
        let mut ui = state.frame(&mut surface, &theme);
        let response = ui.tabs(
            Rect::new(0, 0, 30, 1),
            &["Home", "Files", "About"],
            selected,
        );
        ui.finish().unwrap();
        response
    };
    frame(&mut state, &mut selected);
    // " Home " is columns 0 to 5, a gap, then " Files " from column 7.
    click(&mut state, 9, 0);
    assert!(frame(&mut state, &mut selected).changed);
    assert_eq!(selected, 1);
    state.handle(&key(Key::Right));
    state.handle(&key(Key::Right));
    frame(&mut state, &mut selected);
    assert_eq!(selected, 2, "stops at the last");
    state.handle(&key(Key::Left));
    frame(&mut state, &mut selected);
    assert_eq!(selected, 1);
    assert_eq!(row(&surface, 0).trim_end(), " Home   Files   About");
    assert_eq!(cell(&surface, 8, 0).background, theme.focus);
    assert_eq!(cell(&surface, 1, 0).background, theme.hover);
}

#[test]
fn long_text_scrolls() {
    let mut surface = surface(20, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark().ascii());
    let text = (1..=10)
        .map(|line| format!("Line {line}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut scroll = 0;
    let mut frame = |state: &mut UiState, scroll: &mut usize| -> Response {
        let mut ui = state.frame(&mut surface, &theme);
        let response = ui.text_view(Rect::new(0, 0, 12, 4), "notes", &text, scroll);
        ui.finish().unwrap();
        response
    };
    frame(&mut state, &mut scroll);
    state.handle(&mouse(MouseAction::ScrollDown, 2, 2));
    assert!(frame(&mut state, &mut scroll).changed);
    assert_eq!(scroll, 3);
    state.handle(&key(Key::Tab));
    state.handle(&key(Key::PageDown));
    state.handle(&key(Key::PageDown));
    frame(&mut state, &mut scroll);
    assert_eq!(scroll, 6, "stops with the last line at the bottom");
    state.handle(&key(Key::Up));
    frame(&mut state, &mut scroll);
    assert_eq!(scroll, 5);
    assert_eq!(row(&surface, 0), "Line 6     |        ");
    assert_eq!(row(&surface, 3), "Line 9     #        ");
}

#[test]
fn a_panel_frames_its_inside() {
    let mut surface = surface(16, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark().ascii());
    let mut ui = state.frame(&mut surface, &theme);
    let inside = ui.panel(Rect::new(0, 0, 16, 4), "Box");
    assert_eq!(inside, Rect::new(1, 1, 14, 2));
    ui.label(inside, "in");
    assert!(ui.panel(Rect::new(0, 0, 1, 1), "").is_empty());
    ui.finish().unwrap();
    assert_eq!(row(&surface, 0), "+- Box --------+");
    assert_eq!(row(&surface, 1), "|in            |");
    assert_eq!(row(&surface, 3), "+--------------+");
    assert_eq!(cell(&surface, 5, 2).background, theme.panel);
}

#[test]
fn pictures_share_the_screen_with_everything_else() {
    let mut surface = surface(20, 6);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let red = Color::rgb(200, 30, 30);
    let spot = Rect::new(4, 1, 8, 3);
    let mut ui = state.frame(&mut surface, &theme);
    // A panel first: its fill must not wipe out the picture inside it.
    let inside = ui.panel(Rect::new(3, 0, 10, 5), "");
    assert_eq!(inside, spot);
    let size = ui
        .picture(spot, |mut pixels| {
            pixels.clear([200, 30, 30, 255]);
            (pixels.width(), pixels.height())
        })
        .unwrap();
    // Half blocks: one pixel across and two down for every cell.
    assert_eq!(size, (8, 6));
    // Text made afterwards goes on top and keeps the picture behind it.
    ui.label(Rect::new(5, 2, 5, 1), "Hi");
    assert!(!ui.clicked(spot) && !ui.hovered(spot));
    // Off the screen there is nothing to draw on.
    assert!(ui.picture(Rect::new(40, 40, 4, 4), |_| ()).is_none());
    ui.finish().unwrap();
    for (x, y) in [(4, 1), (11, 3), (8, 2)] {
        let cell = cell(&surface, x, y);
        assert!(
            cell.background == red || cell.foreground == red,
            "the picture at {x},{y}: {cell:?}"
        );
    }
    assert_eq!(
        row(&surface, 2).chars().skip(5).take(2).collect::<String>(),
        "Hi"
    );
    assert_eq!(cell(&surface, 5, 2).background, red);
    assert_eq!(cell(&surface, 5, 2).foreground, theme.text);
    // Beside the picture the panel and the background are untouched.
    assert_eq!(cell(&surface, 15, 2).background, theme.background);

    // The next frame has no picture: the cells go back to the background.
    let ui = state.frame(&mut surface, &theme);
    ui.finish().unwrap();
    assert_eq!(cell(&surface, 8, 2).background, theme.background);
    assert_eq!(row(&surface, 2).trim(), "");
}

#[test]
fn an_image_keeps_its_shape() {
    let mut surface = surface(20, 10);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    // A wide white picture, 8 by 2.
    let white = vec![255_u8; 8 * 2 * 4];
    let image = PixelFrameView::new(
        &white,
        8,
        2,
        8 * 4,
        PixelFormat::Rgba8,
        std::time::Duration::ZERO,
    )
    .unwrap();
    let is_white = |surface: &Surface<HalfBlock>, x: u16, y: u16| {
        let cell = cell(surface, x, y);
        cell.background == Color::rgb(255, 255, 255) || cell.foreground == Color::rgb(255, 255, 255)
    };
    let mut ui = state.frame(&mut surface, &theme);
    ui.image(ui.area(), image, Fit::Contain);
    ui.finish().unwrap();
    // All of its width, a band across the middle, bars above and below.
    assert!(is_white(&surface, 0, 5) && is_white(&surface, 19, 4));
    assert!(!is_white(&surface, 10, 0) && !is_white(&surface, 10, 9));

    let mut ui = state.frame(&mut surface, &theme);
    ui.image(ui.area(), image, Fit::Cover);
    ui.finish().unwrap();
    assert!(is_white(&surface, 10, 0) && is_white(&surface, 0, 9));

    let mut ui = state.frame(&mut surface, &theme);
    ui.image(Rect::new(0, 0, 10, 10), image, Fit::Stretch);
    ui.finish().unwrap();
    assert!(is_white(&surface, 0, 0) && is_white(&surface, 9, 9));
    assert!(!is_white(&surface, 10, 5));
}
