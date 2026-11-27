//! Typing: selection, the clipboard, and text of more than one line.

mod common;

use common::*;
use trend_term::{Event, Key, KeyState, Modifiers};
use trend_ui::prelude::*;

fn with(key: Key, shift: bool, control: bool) -> Event {
    Event::Key {
        key,
        modifiers: Modifiers {
            shift,
            control,
            ..Modifiers::default()
        },
        state: KeyState::Press,
    }
}

/// One frame holding a single text field that already has the keyboard.
fn field(
    surface: &mut Surface<HalfBlock>,
    state: &mut UiState,
    text: &mut TextState,
) -> TextResponse {
    let theme = Theme::dark();
    let mut ui = state.frame(surface, &theme);
    let response = ui.text_field(Rect::new(0, 0, 20, 1), "name", text, "");
    ui.finish().unwrap();
    response
}

fn area(
    surface: &mut Surface<HalfBlock>,
    state: &mut UiState,
    text: &mut TextState,
) -> TextResponse {
    let theme = Theme::dark();
    let mut ui = state.frame(surface, &theme);
    let response = ui.text_area(Rect::new(0, 0, 14, 3), "notes", text);
    ui.finish().unwrap();
    response
}

#[test]
fn shift_and_the_arrows_select_and_typing_replaces() {
    let mut surface = surface(20, 1);
    let mut state = UiState::new();
    let mut text = TextState::new("hello world");
    // Nothing has the keyboard until Tab finds the field.
    field(&mut surface, &mut state, &mut text);
    state.handle(&key(Key::Tab));
    field(&mut surface, &mut state, &mut text);
    for _ in 0..5 {
        state.handle(&shift(Key::Left));
    }
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.selection(), Some((6, 11)));
    assert_eq!(text.selected_text(), "world");
    // The selection is picked out in the accent colour.
    let theme = Theme::dark();
    assert_eq!(cell(&surface, 7, 0).background, theme.accent);
    assert_ne!(cell(&surface, 6, 0).background, theme.accent);
    typed(&mut state, "you");
    assert!(field(&mut surface, &mut state, &mut text).changed);
    assert_eq!(text.text, "hello you");
    assert_eq!(text.selection(), None);
    // An arrow without Shift lets go of a selection without moving past it.
    state.handle(&shift(Key::Home));
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.selection(), Some((0, 9)));
    state.handle(&key(Key::Right));
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.selection(), None);
    // Backspace removes what is selected, all at once.
    state.handle(&with(Key::Char('a'), false, true));
    state.handle(&key(Key::Backspace));
    assert!(field(&mut surface, &mut state, &mut text).changed);
    assert_eq!(text.text, "");
}

#[test]
fn capitals_are_typed_with_shift() {
    let mut surface = surface(20, 1);
    let mut state = UiState::new();
    let mut text = TextState::default();
    field(&mut surface, &mut state, &mut text);
    state.handle(&key(Key::Tab));
    // The terminal reports "H" as a small "h" with Shift held.
    state.handle(&shift(Key::Char('h')));
    typed(&mut state, "i, Élan! OK");
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.text, "Hi, Élan! OK");
    assert_eq!(row(&surface, 0).trim_end(), " Hi, Élan! OK");
}

#[test]
fn copy_cut_and_paste_go_through_the_clipboard() {
    let mut surface = surface(20, 1);
    let mut state = UiState::new();
    let mut text = TextState::new("one two");
    // Nothing has the keyboard until Tab finds the field.
    field(&mut surface, &mut state, &mut text);
    state.handle(&key(Key::Tab));
    field(&mut surface, &mut state, &mut text);
    // Ctrl+Shift+Left selects back one word.
    state.handle(&with(Key::Left, true, true));
    state.handle(&with(Key::Char('c'), false, true));
    assert!(!field(&mut surface, &mut state, &mut text).changed);
    assert_eq!(text.selected_text(), "two");
    assert_eq!(state.clipboard(), "two");
    // What was copied is handed over once, for the system clipboard.
    assert_eq!(state.take_copied().as_deref(), Some("two"));
    assert_eq!(state.take_copied(), None);
    // Cut takes it out.
    state.handle(&with(Key::Char('x'), false, true));
    assert!(field(&mut surface, &mut state, &mut text).changed);
    assert_eq!(text.text, "one ");
    // Paste puts it back, twice.
    state.handle(&with(Key::Char('v'), false, true));
    state.handle(&with(Key::Char('v'), false, true));
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.text, "one twotwo");
    // Text from elsewhere can be pasted too; a one-line field flattens its line breaks.
    state.set_clipboard("a\nb");
    state.handle(&with(Key::Char('a'), false, true));
    state.handle(&with(Key::Char('v'), false, true));
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.text, "a b");
}

#[test]
fn control_c_with_nothing_selected_is_left_for_the_program() {
    let mut surface = surface(20, 1);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut text = TextState::new("abc");
    // Nothing has the keyboard until Tab finds the field.
    field(&mut surface, &mut state, &mut text);
    state.handle(&key(Key::Tab));
    field(&mut surface, &mut state, &mut text);
    state.handle(&with(Key::Char('c'), false, true));
    let mut ui = state.frame(&mut surface, &theme);
    ui.text_field(Rect::new(0, 0, 20, 1), "name", &mut text, "");
    assert!(ui.shortcut(Key::Char('c')));
    ui.finish().unwrap();
    assert_eq!(state.clipboard(), "");
}

#[test]
fn words_are_jumped_and_dragging_selects() {
    let mut surface = surface(20, 1);
    let mut state = UiState::new();
    let mut text = TextState::new("alpha beta gamma");
    // Nothing has the keyboard until Tab finds the field.
    field(&mut surface, &mut state, &mut text);
    state.handle(&key(Key::Tab));
    field(&mut surface, &mut state, &mut text);
    state.handle(&with(Key::Left, false, true));
    state.handle(&with(Key::Left, false, true));
    typed(&mut state, "X");
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.text, "alpha Xbeta gamma");
    // Forward, a jump lands at the start of the next word.
    state.handle(&key(Key::Home));
    state.handle(&with(Key::Right, false, true));
    typed(&mut state, "Y");
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.text, "alpha YXbeta gamma");
    // Press on the first letter and drag to the sixth: the first five are selected. The text
    // starts one column in.
    press(&mut state, 1, 0);
    field(&mut surface, &mut state, &mut text);
    state.handle(&mouse(
        trend_term::MouseAction::Drag(trend_term::MouseButton::Left),
        6,
        0,
    ));
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.selected_text(), "alpha");
    release(&mut state, 6, 0);
    field(&mut surface, &mut state, &mut text);
    assert_eq!(text.selected_text(), "alpha");
}

#[test]
fn a_text_area_holds_lines() {
    let mut surface = surface(14, 3);
    let mut state = UiState::new();
    let mut text = TextState::new("");
    // Nothing has the keyboard until Tab finds the field.
    area(&mut surface, &mut state, &mut text);
    state.handle(&key(Key::Tab));
    area(&mut surface, &mut state, &mut text);
    typed(&mut state, "first");
    state.handle(&key(Key::Enter));
    typed(&mut state, "second line");
    state.handle(&key(Key::Enter));
    typed(&mut state, "3");
    let response = area(&mut surface, &mut state, &mut text);
    assert!(response.changed && !response.submitted);
    assert_eq!(text.text, "first\nsecond line\n3");
    assert_eq!(row(&surface, 0).trim_end(), " first");
    assert_eq!(row(&surface, 1).trim_end(), " second line");
    assert_eq!(row(&surface, 2).trim_end(), " 3");
    // Up keeps to the column it can: from the end of "3" to after the "s" of "second".
    state.handle(&key(Key::Up));
    typed(&mut state, "|");
    area(&mut surface, &mut state, &mut text);
    assert_eq!(text.text, "first\ns|econd line\n3");
    // Home and End work on the line, and Shift+Down selects across lines.
    state.handle(&key(Key::Up));
    state.handle(&key(Key::Home));
    state.handle(&shift(Key::Down));
    area(&mut surface, &mut state, &mut text);
    assert_eq!(text.selected_text(), "first\n");
    state.handle(&key(Key::Delete));
    area(&mut surface, &mut state, &mut text);
    assert_eq!(text.text, "s|econd line\n3");
    // A fourth line scrolls the first out of view.
    state.handle(&with(Key::End, false, true));
    state.handle(&key(Key::Enter));
    typed(&mut state, "4");
    state.handle(&key(Key::Enter));
    typed(&mut state, "5");
    area(&mut surface, &mut state, &mut text);
    assert_eq!(text.text, "s|econd line\n3\n4\n5");
    assert_eq!(
        row(&surface, 0)
            .trim_end()
            .trim_end_matches(['█', '│'])
            .trim_end(),
        " 3"
    );
    assert_eq!(
        row(&surface, 2)
            .trim_end()
            .trim_end_matches(['█', '│'])
            .trim_end(),
        " 5"
    );
    // Pasting keeps line breaks here.
    state.set_clipboard("x\ny");
    state.handle(&with(Key::Char('a'), false, true));
    state.handle(&with(Key::Char('v'), false, true));
    area(&mut surface, &mut state, &mut text);
    assert_eq!(text.text, "x\ny");
}

#[test]
fn a_long_line_in_a_text_area_scrolls_sideways() {
    let mut surface = surface(14, 3);
    let mut state = UiState::new();
    let mut text = TextState::new("0123456789abcdefghij");
    // Nothing has the keyboard until Tab finds the field.
    area(&mut surface, &mut state, &mut text);
    state.handle(&key(Key::Tab));
    area(&mut surface, &mut state, &mut text);
    // Until the cursor moves the view stays put; then it follows.
    assert!(row(&surface, 0).contains("0123"));
    state.handle(&key(Key::End));
    area(&mut surface, &mut state, &mut text);
    assert!(row(&surface, 0).contains("ghij"), "{}", screen(&surface));
    assert!(!row(&surface, 0).contains("0123"));
    state.handle(&key(Key::Home));
    area(&mut surface, &mut state, &mut text);
    assert!(row(&surface, 0).contains("0123"));
    assert!(!row(&surface, 0).contains("ghij"));
}

#[test]
fn a_field_scrolls_back_when_its_text_gets_shorter() {
    let mut surface = surface(20, 1);
    let mut state = UiState::new();
    // Longer than the field, so its start is scrolled out of view.
    let mut text = TextState::new("a long address that does not fit");
    field(&mut surface, &mut state, &mut text);
    state.handle(&key(Key::Tab));
    field(&mut surface, &mut state, &mut text);
    assert_eq!(row(&surface, 0), " that does not fit  ");
    // Everything is replaced by a few letters: they are all shown, from the first.
    state.handle(&with(Key::Char('a'), false, true));
    typed(&mut state, "hi");
    field(&mut surface, &mut state, &mut text);
    assert_eq!(row(&surface, 0).trim_end(), " hi");
    // Deleting from the end brings what was hidden back in, as far as there is room.
    let mut text = TextState::new("a long address that does not fit");
    field(&mut surface, &mut state, &mut text);
    for _ in 0..8 {
        state.handle(&key(Key::Backspace));
    }
    field(&mut surface, &mut state, &mut text);
    assert_eq!(row(&surface, 0), " address that does  ");
    for _ in 0..10 {
        state.handle(&key(Key::Backspace));
    }
    field(&mut surface, &mut state, &mut text);
    assert_eq!(row(&surface, 0).trim_end(), " a long address");
}
