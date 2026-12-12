//! What lies over what: clipping, scrolling, menus, dialogs, tips and passing messages.

mod common;

use common::*;
use trend_term::{Key, MouseAction, MouseButton};
use trend_ui::prelude::*;

#[test]
fn clipping_cuts_drawing_and_the_mouse() {
    let mut surface = surface(20, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState| -> bool {
        let mut ui = state.frame(surface, &theme);
        let clicked = ui.clipped(Rect::new(4, 0, 6, 2), |ui| {
            // A wide character straddling the left edge is dropped whole.
            ui.label(Rect::new(3, 1, 10, 1), "日本語");
            ui.button(Rect::new(0, 0, 20, 1), "A long button label")
                .clicked
        });
        ui.finish().unwrap();
        clicked
    };
    frame(&mut surface, &mut state);
    assert_eq!(row(&surface, 0), "    ong bu          ");
    assert_eq!(row(&surface, 1), "     本語           ");
    // The button is 20 wide, but only what shows can be clicked.
    click(&mut state, 12, 0);
    assert!(!frame(&mut surface, &mut state));
    click(&mut state, 5, 0);
    assert!(frame(&mut surface, &mut state));
}

#[test]
fn a_scroll_area_moves_what_is_inside_it() {
    let mut surface = surface(20, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut scroll = 0u16;
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, scroll: &mut u16| {
        let mut ui = state.frame(surface, &theme);
        let pressed = ui.scroll_area(Rect::new(0, 0, 20, 4), 10, scroll, |ui, inside| {
            assert_eq!(inside, Rect::new(0, 0, 19, 10));
            let mut pressed = None;
            for index in 0..10u16 {
                if ui
                    .button(inside.row(index), &format!("Row {index}"))
                    .clicked
                {
                    pressed = Some(index);
                }
            }
            pressed
        });
        ui.finish().unwrap();
        pressed
    };
    frame(&mut surface, &mut state, &mut scroll);
    assert!(row(&surface, 0).contains("Row 0") && row(&surface, 3).contains("Row 3"));
    assert_eq!(cell(&surface, 19, 0).glyph, u32::from('█'));
    // The wheel moves three rows at a time.
    hover(&mut state, 5, 1);
    state.handle(&mouse(MouseAction::ScrollDown, 5, 1));
    frame(&mut surface, &mut state, &mut scroll);
    assert_eq!(scroll, 3);
    frame(&mut surface, &mut state, &mut scroll);
    assert!(row(&surface, 0).contains("Row 3") && row(&surface, 3).contains("Row 6"));
    // A click lands on what is shown there now.
    click(&mut state, 5, 2);
    assert_eq!(frame(&mut surface, &mut state, &mut scroll), Some(5));
    // It stops at the end, and a value beyond the end is brought back.
    scroll = 99;
    frame(&mut surface, &mut state, &mut scroll);
    assert_eq!(scroll, 6);
    assert!(row(&surface, 3).contains("Row 9"));
    // Dragging the bar to the top goes back to the start.
    press(&mut state, 19, 3);
    frame(&mut surface, &mut state, &mut scroll);
    state.handle(&mouse(MouseAction::Drag(MouseButton::Left), 19, 0));
    frame(&mut surface, &mut state, &mut scroll);
    assert_eq!(scroll, 0);
    release(&mut state, 19, 0);
    // Tab reaches rows that are scrolled out of view, and the area moves to show where it
    // landed: three on from row 5, which was clicked.
    for _ in 0..3 {
        state.handle(&key(Key::Tab));
    }
    frame(&mut surface, &mut state, &mut scroll);
    assert_eq!(scroll, 5);
    frame(&mut surface, &mut state, &mut scroll);
    assert!(row(&surface, 3).contains("Row 8"));
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut surface, &mut state, &mut scroll), Some(8));
    // And back up: Shift+Tab to row 2.
    for _ in 0..6 {
        state.handle(&shift(Key::Tab));
    }
    frame(&mut surface, &mut state, &mut scroll);
    assert_eq!(scroll, 2);
}

#[test]
fn a_modal_stops_everything_under_it() {
    let mut surface = surface(40, 10);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut open = false;
    let mut under = 0;
    let frame = |surface: &mut Surface<HalfBlock>,
                 state: &mut UiState,
                 open: &mut bool,
                 under: &mut u32| {
        let mut ui = state.frame(surface, &theme);
        if ui.button(Rect::new(0, 0, 10, 1), "Under").clicked {
            *under += 1;
        }
        let escaped = ui.pressed(Key::Char('q'));
        if *open {
            let close = ui.modal("Sure?", (20, 5), |ui, inside| {
                ui.label(inside.row(0), "Really?");
                ui.button(inside.row(2), "Close").clicked
            });
            if close {
                *open = false;
            }
        }
        ui.finish().unwrap();
        escaped
    };
    frame(&mut surface, &mut state, &mut open, &mut under);
    click(&mut state, 3, 0);
    frame(&mut surface, &mut state, &mut open, &mut under);
    assert_eq!(under, 1);

    open = true;
    frame(&mut surface, &mut state, &mut open, &mut under);
    assert!(state.has_overlay());
    assert_eq!(
        find(&surface, "Sure?"),
        Some((13, 2)),
        "{}",
        screen(&surface)
    );
    assert!(find(&surface, "Really?").is_some());
    // Neither a click nor a key reaches what is under it, wherever the pointer is.
    click(&mut state, 3, 0);
    typed(&mut state, "q");
    assert!(!frame(&mut surface, &mut state, &mut open, &mut under));
    assert_eq!(under, 1);
    // Its first widget took the keyboard when it opened, so Enter presses Close.
    state.handle(&key(Key::Enter));
    frame(&mut surface, &mut state, &mut open, &mut under);
    assert!(!open);
    // With it gone, everything hears again from the next frame.
    frame(&mut surface, &mut state, &mut open, &mut under);
    assert!(!state.has_overlay());
    click(&mut state, 3, 0);
    typed(&mut state, "q");
    assert!(frame(&mut surface, &mut state, &mut open, &mut under));
    assert_eq!(under, 2);
}

#[test]
fn a_dialog_answers_with_a_button() {
    let mut surface = surface(50, 12);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState| -> Option<usize> {
        let mut ui = state.frame(surface, &theme);
        let answer = ui.dialog(
            "Delete",
            "Delete the file? This cannot be undone.",
            &["Delete", "Cancel"],
        );
        ui.finish().unwrap();
        answer
    };
    assert_eq!(frame(&mut surface, &mut state), None);
    let (x, y) = find(&surface, "Cancel").expect("the buttons are drawn");
    assert!(find(&surface, "Delete the file?").is_some());
    // The buttons sit in order, the last at the right.
    let (first, _) = find(&surface, " Delete ").unwrap();
    assert!(first < x, "{}", screen(&surface));
    click(&mut state, x + 1, y);
    assert_eq!(frame(&mut surface, &mut state), Some(1));
    // When it opens, the first button has the keyboard; Tab moves to the second, and Esc is
    // the last one.
    let mut state = UiState::new();
    assert_eq!(frame(&mut surface, &mut state), None);
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut surface, &mut state), Some(0));
    state.handle(&key(Key::Tab));
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut surface, &mut state), Some(1));
    state.handle(&key(Key::Esc));
    assert_eq!(frame(&mut surface, &mut state), Some(1));
}

#[test]
fn a_menu_bar_drops_its_menus() {
    let mut surface = surface(40, 8);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let menus = [
        Menu {
            title: "File",
            items: &["New", "Open", "-", "Quit"],
        },
        Menu {
            title: "Edit",
            items: &["Copy", "Paste"],
        },
    ];
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState| {
        let mut ui = state.frame(surface, &theme);
        let chosen = ui.menu_bar(Rect::new(0, 0, 40, 1), &menus);
        let under = ui.button(Rect::new(0, 2, 12, 1), "Under").clicked;
        ui.finish().unwrap();
        (chosen, under)
    };
    frame(&mut surface, &mut state);
    assert_eq!(row(&surface, 0).trim_end(), " File  Edit");
    assert!(find(&surface, "Open").is_none());
    // A press on a title drops its menu at once.
    press(&mut state, 2, 0);
    frame(&mut surface, &mut state);
    release(&mut state, 2, 0);
    frame(&mut surface, &mut state);
    assert_eq!(find(&surface, "Open"), Some((2, 3)), "{}", screen(&surface));
    assert!(row(&surface, 4).contains('─'), "the divider is a line");
    // Moving to another title swaps menus.
    hover(&mut state, 8, 0);
    frame(&mut surface, &mut state);
    assert!(find(&surface, "Open").is_none());
    assert!(find(&surface, "Paste").is_some());
    // A click on a line chooses it and closes the menu; the button under it hears nothing.
    let (x, y) = find(&surface, "Paste").unwrap();
    click(&mut state, x, y);
    assert_eq!(frame(&mut surface, &mut state), (Some((1, 1)), false));
    frame(&mut surface, &mut state);
    assert!(find(&surface, "Paste").is_none());
    assert!(!state.has_overlay());

    // By keyboard: the bar takes the keyboard, Down opens, Down skips the divider.
    state.clear_focus();
    state.handle(&key(Key::Tab));
    frame(&mut surface, &mut state);
    state.handle(&key(Key::Down));
    frame(&mut surface, &mut state);
    assert!(find(&surface, "Open").is_some());
    for pressed in [Key::Down, Key::Down, Key::Enter] {
        state.handle(&key(pressed));
    }
    assert_eq!(frame(&mut surface, &mut state).0, Some((0, 3)));
    // Right moves to the next menu; Esc closes.
    state.handle(&key(Key::Enter));
    frame(&mut surface, &mut state);
    state.handle(&key(Key::Right));
    frame(&mut surface, &mut state);
    assert!(find(&surface, "Paste").is_some());
    state.handle(&key(Key::Esc));
    assert_eq!(frame(&mut surface, &mut state).0, None);
    frame(&mut surface, &mut state);
    assert!(find(&surface, "Paste").is_none());
    // A press anywhere else closes an open menu.
    press(&mut state, 2, 0);
    frame(&mut surface, &mut state);
    release(&mut state, 2, 0);
    frame(&mut surface, &mut state);
    assert!(state.has_overlay());
    click(&mut state, 30, 7);
    frame(&mut surface, &mut state);
    assert!(!state.has_overlay());
}

#[test]
fn a_context_menu_opens_where_the_right_button_goes_down() {
    let mut surface = surface(30, 8);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let items = ["Rename", "Delete"];
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState| -> Option<usize> {
        let mut ui = state.frame(surface, &theme);
        let chosen = ui.context_menu(Rect::new(0, 0, 20, 8), "file", &items);
        ui.finish().unwrap();
        chosen
    };
    frame(&mut surface, &mut state);
    // Outside its rectangle nothing happens.
    right_click(&mut state, 25, 2);
    frame(&mut surface, &mut state);
    assert!(!state.has_overlay());
    right_click(&mut state, 4, 1);
    frame(&mut surface, &mut state);
    assert_eq!(
        find(&surface, "Rename"),
        Some((6, 2)),
        "{}",
        screen(&surface)
    );
    let (x, y) = find(&surface, "Delete").unwrap();
    click(&mut state, x, y);
    assert_eq!(frame(&mut surface, &mut state), Some(1));
    frame(&mut surface, &mut state);
    assert!(find(&surface, "Delete").is_none());
    // Again, and Esc closes it.
    right_click(&mut state, 4, 1);
    frame(&mut surface, &mut state);
    state.handle(&key(Key::Esc));
    assert_eq!(frame(&mut surface, &mut state), None);
    assert!(!state.has_overlay());
}

#[test]
fn a_popup_floats_and_shields_what_is_under_it() {
    let mut surface = surface(30, 8);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState| -> (bool, bool) {
        let mut ui = state.frame(surface, &theme);
        let under = ui.button(Rect::new(0, 2, 12, 1), "Under").clicked;
        let inside = ui.popup(Rect::new(0, 0, 6, 1), (14, 4), |ui, inside| {
            ui.button(inside.row(0), "Inside").clicked
        });
        ui.finish().unwrap();
        (under, inside)
    };
    frame(&mut surface, &mut state);
    assert!(row(&surface, 1).starts_with('╭'), "{}", screen(&surface));
    assert!(row(&surface, 2).contains("Inside") && !row(&surface, 2).contains("Under"));
    click(&mut state, 4, 2);
    assert_eq!(frame(&mut surface, &mut state), (false, true));
}

#[test]
fn a_tooltip_shows_while_the_pointer_rests_on_its_rectangle() {
    let mut surface = surface(30, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState| -> bool {
        let mut ui = state.frame(surface, &theme);
        let spot = Rect::new(0, 0, 8, 1);
        let clicked = ui.button(spot, "Save").clicked;
        ui.tooltip(spot, "Ctrl+S");
        ui.finish().unwrap();
        clicked
    };
    frame(&mut surface, &mut state);
    assert!(find(&surface, "Ctrl+S").is_none());
    hover(&mut state, 3, 0);
    frame(&mut surface, &mut state);
    assert!(find(&surface, "Ctrl+S").is_some(), "{}", screen(&surface));
    // A tip covers nothing: the button still hears the click.
    click(&mut state, 3, 0);
    assert!(frame(&mut surface, &mut state));
    hover(&mut state, 20, 3);
    frame(&mut surface, &mut state);
    assert!(find(&surface, "Ctrl+S").is_none());
}

#[test]
fn a_toast_shows_for_a_while_over_everything() {
    let mut surface = surface(30, 6);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    state.toast("Saved");
    let mut ui = state.frame(&mut surface, &theme);
    ui.fill(ui.area(), theme.panel);
    ui.toast("Twice");
    ui.finish().unwrap();
    // The newest is lowest.
    assert_eq!(
        find(&surface, "Twice").map(|(_, y)| y),
        Some(4),
        "{}",
        screen(&surface)
    );
    assert_eq!(find(&surface, "Saved").map(|(_, y)| y), Some(2));
    assert_eq!(cell(&surface, 14, 4).background, theme.text);
}

#[test]
fn switched_off_widgets_ignore_everything() {
    let mut surface = surface(30, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, off: bool| -> [bool; 2] {
        let mut ui = state.frame(surface, &theme);
        let inside = ui.disabled(off, |ui| ui.button(Rect::new(0, 0, 10, 1), "Off").clicked);
        let after = ui.button(Rect::new(0, 1, 10, 1), "On").clicked;
        ui.finish().unwrap();
        [inside, after]
    };
    frame(&mut surface, &mut state, true);
    assert_eq!(cell(&surface, 4, 0).foreground, theme.muted);
    click(&mut state, 3, 0);
    assert_eq!(frame(&mut surface, &mut state, true), [false, false]);
    // Tab passes it by: the first stop is the button that is on.
    state.handle(&key(Key::Tab));
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut surface, &mut state, true), [false, true]);
    // Switched back on, it works.
    click(&mut state, 3, 0);
    assert_eq!(frame(&mut surface, &mut state, false), [true, false]);
}

#[test]
fn a_splitter_is_dragged() {
    let mut surface = surface(30, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut left = 10u16;
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, left: &mut u16| {
        let mut ui = state.frame(surface, &theme);
        let parts = ui.splitter(Rect::new(0, 0, 30, 3), "side", left);
        ui.finish().unwrap();
        parts
    };
    let [first, second] = frame(&mut surface, &mut state, &mut left);
    assert_eq!(first, Rect::new(0, 0, 10, 3));
    assert_eq!(second, Rect::new(11, 0, 19, 3));
    assert_eq!(cell(&surface, 10, 1).glyph, u32::from('│'));
    press(&mut state, 10, 1);
    frame(&mut surface, &mut state, &mut left);
    state.handle(&mouse(MouseAction::Drag(MouseButton::Left), 16, 1));
    let [first, second] = frame(&mut surface, &mut state, &mut left);
    assert_eq!(left, 16);
    assert_eq!((first.width, second.x), (16, 17));
    // It cannot be dragged off either side.
    state.handle(&mouse(MouseAction::Drag(MouseButton::Left), 99, 1));
    frame(&mut surface, &mut state, &mut left);
    assert_eq!(left, 28);
    release(&mut state, 29, 1);
    // With the keyboard on it, the arrows move it.
    state.handle(&key(Key::Left));
    frame(&mut surface, &mut state, &mut left);
    assert_eq!(left, 27);
}

#[test]
fn the_keyboard_can_be_handed_to_a_widget() {
    let mut surface = surface(20, 2);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut text = TextState::default();
    let mut ui = state.frame(&mut surface, &theme);
    ui.button(Rect::new(0, 0, 8, 1), "First");
    ui.focus_next();
    assert!(
        ui.text_field(Rect::new(0, 1, 20, 1), "name", &mut text, "")
            .focused
    );
    ui.finish().unwrap();
    typed(&mut state, "hi");
    let mut ui = state.frame(&mut surface, &theme);
    ui.button(Rect::new(0, 0, 8, 1), "First");
    ui.text_field(Rect::new(0, 1, 20, 1), "name", &mut text, "");
    ui.finish().unwrap();
    assert_eq!(text.text, "hi");
}

#[test]
fn a_drop_down_lies_over_a_panel_made_after_it_and_takes_its_clicks() {
    let mut surface = surface(40, 12);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let options = ["Low", "Medium", "High"];
    let mut chosen = 0usize;
    // Says whether the button under the list was pressed.
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, chosen: &mut usize| {
        let mut ui = state.frame(surface, &theme);
        ui.select(Rect::new(1, 0, 14, 1), "quality", &options, chosen);
        // A panel made later, right where the list drops, with a button of its own there.
        let side = Rect::new(0, 1, 30, 10);
        let pressed = ui.overlay(side, false, |ui| {
            let inside = ui.panel(side, "Side");
            ui.button(inside.row(1), "Under the list").clicked
        });
        ui.finish().unwrap();
        pressed
    };
    frame(&mut surface, &mut state, &mut chosen);
    click(&mut state, 3, 0);
    frame(&mut surface, &mut state, &mut chosen);
    frame(&mut surface, &mut state, &mut chosen);
    // The list is drawn whole, over the panel.
    let (x, y) = find(&surface, "High").expect("the list shows");
    assert!(find(&surface, "Medium").is_some(), "{}", screen(&surface));
    // A click on its line chooses it, and the button under it hears nothing.
    click(&mut state, x, y);
    assert!(!frame(&mut surface, &mut state, &mut chosen));
    assert_eq!(chosen, 2);
    // With the list gone the button is reached again.
    frame(&mut surface, &mut state, &mut chosen);
    let (x, y) = find(&surface, "Under the list").unwrap();
    click(&mut state, x, y);
    assert!(frame(&mut surface, &mut state, &mut chosen));
}

#[test]
fn a_panel_made_before_a_dialog_hears_nothing_while_it_is_up() {
    let mut surface = surface(50, 14);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    // Says whether the panel heard anything, and how the dialog was answered.
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, asking: bool| {
        let mut ui = state.frame(surface, &theme);
        let side = Rect::new(0, 0, 50, 14);
        let heard = ui.overlay(side, false, |ui| {
            // A panel that listens for Enter and a click of its own, under the dialog.
            let pressed = ui.pressed(Key::Enter);
            ui.button(Rect::new(0, 7, 50, 1), "Panel").clicked || pressed
        });
        let answer = if asking {
            ui.dialog("Leave", "Really?", &["Yes", "No"])
        } else {
            None
        };
        ui.finish().unwrap();
        (heard, answer)
    };
    frame(&mut surface, &mut state, true);
    frame(&mut surface, &mut state, true);
    // A click where the panel's button lies, outside the dialog's box: nothing hears it.
    click(&mut state, 2, 7);
    assert_eq!(frame(&mut surface, &mut state, true), (false, None));
    // Enter goes to the dialog's first button, not to the panel.
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut surface, &mut state, true), (false, Some(0)));
    // Once it is answered the panel hears again.
    frame(&mut surface, &mut state, false);
    state.handle(&key(Key::Enter));
    assert_eq!(frame(&mut surface, &mut state, false), (true, None));
}

#[test]
fn a_press_on_nothing_takes_the_keyboard_away_and_some_keys_are_heard_anywhere() {
    let mut surface = surface(40, 8);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut value = 0.5_f32;
    // Says whether Ctrl+Q was heard.
    let frame =
        |surface: &mut Surface<HalfBlock>, state: &mut UiState, value: &mut f32, asking: bool| {
            let mut ui = state.frame(surface, &theme);
            ui.slider(Rect::new(0, 0, 20, 1), "volume", value);
            let anywhere = ui
                .take_key_anywhere(|press| press.key == Key::Char('q') && press.modifiers.control)
                .is_some();
            if asking {
                ui.dialog("Leave", "Really?", &["Yes", "No"]);
            }
            ui.finish().unwrap();
            anywhere
        };
    frame(&mut surface, &mut state, &mut value, false);
    // A press on the slider gives it the keyboard.
    click(&mut state, 10, 0);
    frame(&mut surface, &mut state, &mut value, false);
    assert!(state.has_focus());
    // A press on the empty space below does not keep it there.
    click(&mut state, 10, 5);
    frame(&mut surface, &mut state, &mut value, false);
    assert!(!state.has_focus());
    let before = value;
    state.handle(&key(Key::Right));
    frame(&mut surface, &mut state, &mut value, false);
    assert_eq!(value, before, "Right was left for the program");
    // Ctrl+Q is heard while a dialog is up, which nothing else under it is.
    frame(&mut surface, &mut state, &mut value, true);
    frame(&mut surface, &mut state, &mut value, true);
    state.handle(&control(Key::Char('q')));
    assert!(frame(&mut surface, &mut state, &mut value, true));
}

#[test]
fn cells_a_program_made_are_cut_and_lie_under_what_opens_later() {
    use trend::{Cell, CellFrame, Color};
    let mut surface = surface(10, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut made = CellFrame::default();
    made.resize(4, 2).unwrap();
    made.cells_mut().fill(Cell::with_glyph(
        '#',
        Color::rgb(255, 0, 0),
        Color::rgb(0, 0, 255),
    ));
    let mut ui = state.frame(&mut surface, &theme);
    // Hanging off the left: only the part that shows is placed.
    ui.cells(-2, 0, &made);
    // Cut by a clip.
    ui.clipped(Rect::new(5, 0, 2, 3), |ui| ui.cells(4, 1, &made));
    // A pop-up opened later covers them.
    ui.overlay(Rect::new(1, 0, 2, 1), false, |ui| {
        ui.label(Rect::new(1, 0, 2, 1), "ab")
    });
    ui.finish().unwrap();
    assert_eq!(row(&surface, 0), "#ab       ");
    assert_eq!(row(&surface, 1), "##   ##   ");
    assert_eq!(row(&surface, 2), "     ##   ");
    assert_eq!(cell(&surface, 0, 1).background, Color::rgb(0, 0, 255));

    // See-through cells take the colour behind them.
    made.cells_mut()
        .fill(Cell::with_glyph('▄', Color::rgb(255, 0, 0), Color::DEFAULT));
    let mut ui = state.frame(&mut surface, &theme);
    ui.fill(Rect::new(0, 0, 10, 3), Color::rgb(0, 90, 0));
    // A second row of another colour, as in a gradient.
    ui.fill(Rect::new(0, 1, 10, 1), Color::rgb(0, 0, 90));
    ui.cells(0, 0, &made);
    ui.finish().unwrap();
    assert_eq!(cell(&surface, 1, 0).background, Color::rgb(0, 90, 0));
    assert_eq!(cell(&surface, 1, 1).background, Color::rgb(0, 0, 90));
    assert_eq!(cell(&surface, 1, 1).foreground, Color::rgb(255, 0, 0));
}
