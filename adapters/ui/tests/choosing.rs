//! Things to set and to pick from: radios, toggles, steppers, drop-downs, tables, trees, grids.

mod common;

use common::*;
use trend_term::Key;
use trend_ui::prelude::*;

#[test]
fn radios_pick_one_of_several() {
    let mut surface = surface(40, 2);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut picked = 0;
    let frame = |surface: &mut Surface<HalfBlock>,
                 state: &mut UiState,
                 picked: &mut usize|
     -> [Response; 2] {
        let mut ui = state.frame(surface, &theme);
        let a = ui.radio(Rect::new(0, 0, 12, 1), "Small", picked, 0);
        let b = ui.radio(Rect::new(14, 0, 12, 1), "Large", picked, 1);
        ui.finish().unwrap();
        [a, b]
    };
    frame(&mut surface, &mut state, &mut picked);
    click(&mut state, 16, 0);
    let [a, b] = frame(&mut surface, &mut state, &mut picked);
    assert!(b.changed && !a.changed);
    assert_eq!(picked, 1);
    // Picking what is already picked changes nothing.
    click(&mut state, 16, 0);
    assert!(!frame(&mut surface, &mut state, &mut picked)[1].changed);
    // The keyboard: back to the first one, and Space.
    state.handle(&shift(Key::Tab));
    state.handle(&key(Key::Char(' ')));
    assert!(frame(&mut surface, &mut state, &mut picked)[0].changed);
    assert_eq!(picked, 0);
    assert_eq!(row(&surface, 0).trim_end(), "(●) Small     ( ) Large");
}

#[test]
fn a_toggle_flips_and_moves_its_knob() {
    let mut surface = surface(20, 1);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut on = false;
    let frame =
        |surface: &mut Surface<HalfBlock>, state: &mut UiState, on: &mut bool| -> Response {
            let mut ui = state.frame(surface, &theme);
            let response = ui.toggle(Rect::new(0, 0, 20, 1), "Sound", on);
            ui.finish().unwrap();
            response
        };
    frame(&mut surface, &mut state, &mut on);
    click(&mut state, 8, 0);
    assert!(frame(&mut surface, &mut state, &mut on).changed);
    assert!(on);
    state.handle(&key(Key::Enter));
    assert!(frame(&mut surface, &mut state, &mut on).changed);
    assert!(!on);
    let off = row(&surface, 0);
    on = true;
    frame(&mut surface, &mut state, &mut on);
    assert_eq!(off.trim_end(), " ●   Sound");
    assert_eq!(row(&surface, 0).trim_end(), "  ●  Sound");
    assert_eq!(cell(&surface, 0, 0).background, theme.accent);
}

#[test]
fn a_stepper_counts_within_its_limits() {
    let mut surface = surface(20, 1);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut value = 2i64;
    let frame =
        |surface: &mut Surface<HalfBlock>, state: &mut UiState, value: &mut i64| -> Response {
            let mut ui = state.frame(surface, &theme);
            let response = ui.stepper(Rect::new(0, 0, 13, 1), "lives", value, 0, 3);
            ui.finish().unwrap();
            response
        };
    frame(&mut surface, &mut state, &mut value);
    assert_eq!(row(&surface, 0).trim_end(), " -    2    +");
    click(&mut state, 11, 0);
    assert!(frame(&mut surface, &mut state, &mut value).changed);
    assert_eq!(value, 3);
    // It stops at the most.
    click(&mut state, 11, 0);
    assert!(!frame(&mut surface, &mut state, &mut value).changed);
    assert_eq!(value, 3);
    click(&mut state, 1, 0);
    frame(&mut surface, &mut state, &mut value);
    assert_eq!(value, 2);
    for key_pressed in [Key::Left, Key::Left, Key::Left, Key::Left] {
        state.handle(&key(key_pressed));
    }
    frame(&mut surface, &mut state, &mut value);
    assert_eq!(value, 0);
    state.handle(&key(Key::End));
    frame(&mut surface, &mut state, &mut value);
    assert_eq!(value, 3);
    // A value out of range is brought into it.
    value = 99;
    frame(&mut surface, &mut state, &mut value);
    assert_eq!(value, 3);
}

#[test]
fn a_drop_down_opens_over_what_is_under_it() {
    let mut surface = surface(30, 8);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let options = ["Low", "Medium", "High"];
    let mut chosen = 0usize;
    let mut under = 0;
    let frame = |surface: &mut Surface<HalfBlock>,
                 state: &mut UiState,
                 chosen: &mut usize,
                 under: &mut u32|
     -> Response {
        let mut ui = state.frame(surface, &theme);
        let response = ui.select(Rect::new(2, 0, 14, 1), "quality", &options, chosen);
        // A button right where the list will drop.
        if ui.button(Rect::new(2, 2, 14, 1), "Under").clicked {
            *under += 1;
        }
        ui.finish().unwrap();
        response
    };
    frame(&mut surface, &mut state, &mut chosen, &mut under);
    assert!(row(&surface, 0).contains("Low"));
    assert!(!state.has_overlay());
    click(&mut state, 5, 0);
    frame(&mut surface, &mut state, &mut chosen, &mut under);
    assert!(state.has_overlay());
    frame(&mut surface, &mut state, &mut chosen, &mut under);
    // The list hangs under the box, in a frame.
    assert_eq!(find(&surface, "Medium"), Some((4, 3)));
    assert!(row(&surface, 1).contains('╭'));
    // A click on "Medium" chooses it, and does not reach the button under the list.
    click(&mut state, 5, 3);
    let response = frame(&mut surface, &mut state, &mut chosen, &mut under);
    assert!(response.changed);
    assert_eq!((chosen, under), (1, 0));
    assert!(!state.has_overlay());
    frame(&mut surface, &mut state, &mut chosen, &mut under);
    assert!(row(&surface, 0).contains("Medium"));
    assert!(row(&surface, 2).contains("Under"));

    // By keyboard: Enter opens, Down moves, Enter chooses.
    state.handle(&key(Key::Enter));
    frame(&mut surface, &mut state, &mut chosen, &mut under);
    state.handle(&key(Key::Down));
    state.handle(&key(Key::Enter));
    assert!(frame(&mut surface, &mut state, &mut chosen, &mut under).changed);
    assert_eq!(chosen, 2);
    // Esc closes without choosing; so does a press somewhere else.
    state.handle(&key(Key::Enter));
    frame(&mut surface, &mut state, &mut chosen, &mut under);
    state.handle(&key(Key::Up));
    state.handle(&key(Key::Esc));
    assert!(!frame(&mut surface, &mut state, &mut chosen, &mut under).changed);
    assert!(!state.has_overlay());
    state.handle(&key(Key::Enter));
    frame(&mut surface, &mut state, &mut chosen, &mut under);
    frame(&mut surface, &mut state, &mut chosen, &mut under);
    click(&mut state, 25, 7);
    frame(&mut surface, &mut state, &mut chosen, &mut under);
    assert!(!state.has_overlay());
    assert_eq!(chosen, 2);
}

#[test]
fn a_drop_down_near_the_bottom_opens_upward() {
    let mut surface = surface(20, 6);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut chosen = 0usize;
    for step in 0..3 {
        if step == 1 {
            click(&mut state, 3, 5);
        }
        let mut ui = state.frame(&mut surface, &theme);
        ui.select(Rect::new(0, 5, 12, 1), "s", &["One", "Two"], &mut chosen);
        ui.finish().unwrap();
    }
    assert_eq!(find(&surface, "Two"), Some((2, 3)), "{}", screen(&surface));
}

#[test]
fn a_table_selects_rows_and_records_sorting() {
    let mut surface = surface(30, 6);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let columns = [
        Column::new("Name", Size::Fill(1)),
        Column::new("Size", Size::Cells(8)).right(),
    ];
    let rows = [("alpha", 12), ("beta", 7), ("gamma", 300), ("delta", 4)];
    let mut table = TableState::default();
    let mut asked = Vec::new();
    let frame = |surface: &mut Surface<HalfBlock>,
                 state: &mut UiState,
                 table: &mut TableState,
                 asked: &mut Vec<usize>| {
        let mut ui = state.frame(surface, &theme);
        let response = ui.table(
            Rect::new(0, 0, 30, 4),
            "files",
            &columns,
            rows.len(),
            table,
            |row, column| {
                asked.push(row);
                if column == 0 {
                    rows[row].0.to_string()
                } else {
                    rows[row].1.to_string()
                }
            },
        );
        ui.finish().unwrap();
        response
    };
    frame(&mut surface, &mut state, &mut table, &mut asked);
    assert_eq!(row(&surface, 0).trim_end(), " Name                   Size");
    assert_eq!(
        row(&surface, 1).trim_end(),
        " alpha                    12 █"
    );
    assert_eq!(
        row(&surface, 3).trim_end(),
        " gamma                   300 │"
    );
    // Only the rows in view are asked for.
    assert!(asked.iter().all(|&row| row < 3));
    // A press on a row selects it; a second click soon after chooses it.
    click(&mut state, 3, 2);
    let response = frame(&mut surface, &mut state, &mut table, &mut asked);
    assert!(response.changed && response.activated.is_none());
    assert_eq!(table.selected, 1);
    click(&mut state, 3, 2);
    assert_eq!(
        frame(&mut surface, &mut state, &mut table, &mut asked).activated,
        Some(1)
    );
    // The keyboard moves on and scrolls to keep the selection in view.
    state.handle(&key(Key::End));
    state.handle(&key(Key::Enter));
    let response = frame(&mut surface, &mut state, &mut table, &mut asked);
    assert_eq!((table.selected, table.offset), (3, 1));
    assert_eq!(response.activated, Some(3));
    assert_eq!(
        row(&surface, 3).trim_end(),
        " delta                     4 █"
    );
    // A heading sorts by its column, then the other way, and shows which.
    click(&mut state, 25, 0);
    let response = frame(&mut surface, &mut state, &mut table, &mut asked);
    assert!(response.sorted && !response.changed);
    assert_eq!(table.sort, Some((1, false)));
    assert!(row(&surface, 0).contains("Size ▲"));
    click(&mut state, 25, 0);
    frame(&mut surface, &mut state, &mut table, &mut asked);
    assert_eq!(table.sort, Some((1, true)));
    assert!(row(&surface, 0).contains("Size ▼"));
    click(&mut state, 3, 0);
    frame(&mut surface, &mut state, &mut table, &mut asked);
    assert_eq!(table.sort, Some((0, false)));
    assert!(row(&surface, 0).contains("Name ▲"));
}

#[test]
fn a_narrow_heading_keeps_its_arrow() {
    let mut surface = surface(12, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let columns = [Column::new("Kilobytes", Size::Cells(8))];
    let mut table = TableState {
        sort: Some((0, true)),
        ..TableState::default()
    };
    let mut ui = state.frame(&mut surface, &theme);
    ui.table(
        Rect::new(0, 0, 12, 3),
        "t",
        &columns,
        1,
        &mut table,
        |_, _| String::new(),
    );
    ui.finish().unwrap();
    assert_eq!(row(&surface, 0).trim_end(), " Kil… ▼");
}

#[test]
fn a_tree_folds_and_unfolds() {
    let mut surface = surface(24, 6);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let nodes = [
        TreeNode::branch("src", 0),
        TreeNode::leaf("lib.rs", 1),
        TreeNode::branch("bin", 1),
        TreeNode::leaf("main.rs", 2),
        TreeNode::leaf("README", 0),
    ];
    let mut tree = TreeState::default();
    let frame = |surface: &mut Surface<HalfBlock>,
                 state: &mut UiState,
                 tree: &mut TreeState|
     -> TreeResponse {
        let mut ui = state.frame(surface, &theme);
        let response = ui.tree(Rect::new(0, 0, 24, 6), "files", &nodes, tree);
        ui.finish().unwrap();
        response
    };
    frame(&mut surface, &mut state, &mut tree);
    assert_eq!(row(&surface, 0).trim_end(), " ▾ src");
    assert_eq!(row(&surface, 2).trim_end(), "   ▾ bin");
    assert_eq!(row(&surface, 3).trim_end(), "       main.rs");
    assert_eq!(row(&surface, 4).trim_end(), "   README");
    // A press on a branch's mark closes it, and what is under it goes.
    click(&mut state, 3, 2);
    let response = frame(&mut surface, &mut state, &mut tree);
    assert_eq!(response.toggled, Some(2));
    assert_eq!(tree.selected, 2);
    assert_eq!(row(&surface, 2).trim_end(), "   ▸ bin");
    assert_eq!(row(&surface, 3).trim_end(), "   README");
    // A press on its name only selects it.
    click(&mut state, 8, 2);
    assert_eq!(frame(&mut surface, &mut state, &mut tree).toggled, None);
    // Right opens it again, and Right once more steps inside.
    state.handle(&key(Key::Right));
    assert_eq!(frame(&mut surface, &mut state, &mut tree).toggled, Some(2));
    state.handle(&key(Key::Right));
    let response = frame(&mut surface, &mut state, &mut tree);
    assert!(response.changed);
    assert_eq!(tree.selected, 3);
    // Enter on a leaf chooses it.
    state.handle(&key(Key::Enter));
    assert_eq!(
        frame(&mut surface, &mut state, &mut tree).activated,
        Some(3)
    );
    // Left goes to the branch it is in, and Left again closes that.
    state.handle(&key(Key::Left));
    frame(&mut surface, &mut state, &mut tree);
    assert_eq!(tree.selected, 2);
    state.handle(&key(Key::Left));
    assert_eq!(frame(&mut surface, &mut state, &mut tree).toggled, Some(2));
    // Closing the top branch while something inside is selected moves the selection up to it.
    tree.closed.clear();
    tree.selected = 3;
    tree.closed.insert(0);
    frame(&mut surface, &mut state, &mut tree);
    assert_eq!(tree.selected, 0);
    assert_eq!(row(&surface, 0).trim_end(), " ▸ src");
    assert_eq!(row(&surface, 1).trim_end(), "   README");
    // Enter on a branch opens it instead of choosing it.
    state.handle(&key(Key::Enter));
    let response = frame(&mut surface, &mut state, &mut tree);
    assert_eq!((response.toggled, response.activated), (Some(0), None));
    assert!(tree.closed.is_empty());
}

#[test]
fn a_grid_moves_in_two_directions() {
    let mut surface = surface(20, 6);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut grid = GridState::default();
    let frame = |surface: &mut Surface<HalfBlock>,
                 state: &mut UiState,
                 grid: &mut GridState|
     -> ListResponse {
        let mut ui = state.frame(surface, &theme);
        let response = ui.grid(
            Rect::new(0, 0, 20, 4),
            "tiles",
            10,
            (6, 2),
            grid,
            |ui, index, spot, selected| {
                let mark = if selected { '>' } else { ' ' };
                ui.label(spot, &format!("{mark}{index}"));
            },
        );
        ui.finish().unwrap();
        response
    };
    frame(&mut surface, &mut state, &mut grid);
    // Three across (a column is kept for the scroll bar), two rows of cells in view.
    assert_eq!(row(&surface, 0).trim_end(), " >0     1     2    █");
    assert_eq!(row(&surface, 2).trim_end(), "  3     4     5    │");
    click(&mut state, 8, 2);
    assert!(frame(&mut surface, &mut state, &mut grid).changed);
    assert_eq!(grid.selected, 4);
    state.handle(&key(Key::Right));
    state.handle(&key(Key::Down));
    frame(&mut surface, &mut state, &mut grid);
    // Down from 5 lands on 8, and the grid scrolls to show it.
    assert_eq!((grid.selected, grid.offset), (8, 1));
    assert_eq!(row(&surface, 2).trim_end(), "  6     7    >8    █");
    state.handle(&key(Key::Down));
    frame(&mut surface, &mut state, &mut grid);
    // There is no cell under 8 in the last row: it goes to the last one.
    assert_eq!(grid.selected, 9);
    state.handle(&key(Key::Enter));
    assert_eq!(
        frame(&mut surface, &mut state, &mut grid).activated,
        Some(9)
    );
    state.handle(&key(Key::Home));
    frame(&mut surface, &mut state, &mut grid);
    assert_eq!((grid.selected, grid.offset), (0, 0));
}

#[test]
fn a_double_click_chooses_from_a_list() {
    let mut surface = surface(20, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let items = ["one", "two", "three"];
    let mut list = ListState::default();
    let frame = |surface: &mut Surface<HalfBlock>,
                 state: &mut UiState,
                 list: &mut ListState|
     -> ListResponse {
        let mut ui = state.frame(surface, &theme);
        let response = ui.list(Rect::new(0, 0, 20, 4), "l", &items, list);
        ui.finish().unwrap();
        response
    };
    click(&mut state, 2, 1);
    let response = frame(&mut surface, &mut state, &mut list);
    assert!(response.changed && response.activated.is_none());
    click(&mut state, 2, 1);
    assert_eq!(
        frame(&mut surface, &mut state, &mut list).activated,
        Some(1)
    );
    // A third click straight after is a single click again.
    click(&mut state, 2, 1);
    assert_eq!(frame(&mut surface, &mut state, &mut list).activated, None);
    // Two clicks on different rows are two single clicks.
    click(&mut state, 2, 0);
    frame(&mut surface, &mut state, &mut list);
    click(&mut state, 2, 2);
    assert_eq!(frame(&mut surface, &mut state, &mut list).activated, None);
    assert_eq!(list.selected, 2);
}
