//! Things that move: sliding in, fading, landing with a bounce, and numbers that ease.

mod common;

use common::*;
use trend_ui::prelude::*;
use trend_ui::{Ease, Motion, Motions, Side};

const PANEL: Color = Color::rgb(200, 40, 40);

/// The first column of `row` filled with the panel's colour, if any is.
fn left_edge(surface: &Surface<HalfBlock>, y: u16) -> Option<u16> {
    (0..surface.cells().width()).find(|&x| cell(surface, x, y).background == PANEL)
}

/// The first row of `column` filled with the panel's colour, if any is.
fn top_edge(surface: &Surface<HalfBlock>, x: u16) -> Option<u16> {
    (0..surface.cells().height()).find(|&y| cell(surface, x, y).background == PANEL)
}

/// The turning points of a run of places: where it stopped going one way and went the other.
fn turns(places: &[i32]) -> Vec<i32> {
    let mut turns = Vec::new();
    let mut heading = 0;
    for pair in places.windows(2) {
        let step = (pair[1] - pair[0]).signum();
        if step != 0 && step != heading {
            if heading != 0 {
                turns.push(pair[0]);
            }
            heading = step;
        }
    }
    turns
}

#[test]
fn every_ease_starts_at_nothing_and_ends_there() {
    for ease in [
        Ease::Linear,
        Ease::In,
        Ease::Out,
        Ease::InOut,
        Ease::Back,
        Ease::Overshoot,
    ] {
        assert!(ease.at(0.0).abs() < 1e-5, "{ease:?} starts at 0");
        assert!((ease.at(1.0) - 1.0).abs() < 1e-5, "{ease:?} ends at 1");
        // Time outside 0 to 1 is held at the ends.
        assert_eq!(ease.at(-3.0), ease.at(0.0));
        assert_eq!(ease.at(7.0), ease.at(1.0));
    }
    // The plain ones never pass the end; Back passes it once.
    let samples = |ease: Ease| (0..=200).map(move |step| ease.at(step as f32 / 200.0));
    for ease in [Ease::Linear, Ease::In, Ease::Out, Ease::InOut] {
        assert!(samples(ease).all(|value| (0.0..=1.0).contains(&value)));
    }
    assert!(samples(Ease::Back).any(|value| value > 1.05));
    assert!(samples(Ease::Back).all(|value| value > -0.001));
}

#[test]
fn the_overshoot_goes_past_comes_back_out_goes_past_once_more_and_lands() {
    let values: Vec<f32> = (0..=1000)
        .map(|step| Ease::Overshoot.at(step as f32 / 1000.0))
        .collect();
    // Which side of the end it is on, each time that changes.
    let mut sides = Vec::new();
    for value in &values {
        let side = if *value > 1.0005 {
            1
        } else if *value < 0.9995 {
            -1
        } else {
            0
        };
        if side != 0 && sides.last() != Some(&side) {
            sides.push(side);
        }
    }
    // Short of it (arriving), past it, short of it again, past it again; then it is there.
    assert_eq!(sides, [-1, 1, -1, 1]);
    assert!((values[1000] - 1.0).abs() < 1e-5);
    // Each swing is smaller than the one before.
    let furthest = |from: usize, to: usize| {
        values[from..to]
            .iter()
            .map(|value| (value - 1.0).abs())
            .fold(0.0_f32, f32::max)
    };
    let (first, back, second) = (furthest(300, 520), furthest(560, 700), furthest(760, 900));
    assert!(first > back && back > second && second > 0.01);
    assert!(first < 0.2, "it does not fly far past: {first}");
}

#[test]
fn a_panel_slides_in_from_the_left_and_lands_with_a_bounce() {
    let mut surface = surface(60, 6);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let spot = Rect::new(10, 1, 20, 3);
    let motion = Motion::bounce(Side::Left);
    let mut places = Vec::new();
    let mut moving = Vec::new();
    for step in 0..=80 {
        state.set_clock(step as f32 * 0.01);
        let mut ui = state.frame(&mut surface, &theme);
        ui.entering("panel", motion, spot, |ui| ui.fill(spot, PANEL));
        ui.finish().unwrap();
        moving.push(state.is_animating());
        // Where its left edge is; before any of it shows, off the left.
        places.push(left_edge(&surface, 2).map_or(-1, i32::from));
    }
    // It starts off the screen, and ends where it belongs and stays.
    assert_eq!(places[0], -1);
    assert_eq!(places[80], 10);
    assert!(places[63..].iter().all(|&place| place == 10));
    // Past where it belongs, back out short of it, in past it once more by less, then on it.
    let turns = turns(&places);
    assert_eq!(turns.len(), 3, "{places:?}");
    assert!(turns[0] >= 14, "past by four cells or more: {turns:?}");
    assert!(turns[1] <= 8, "back out by two or more: {turns:?}");
    assert!(
        turns[2] >= 11 && turns[2] < turns[0],
        "past again by less: {turns:?}"
    );
    // While it moves the kit says so, and stops saying so once it has landed.
    assert!(moving[10] && moving[40]);
    assert!(!moving[70] && !moving[80]);
}

#[test]
fn a_short_drop_still_shows_every_swing_of_the_bounce() {
    // Three rows to come down: each swing is a whole row at least, or it would not be seen.
    let mut surface = surface(20, 12);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let spot = Rect::new(2, 4, 10, 3);
    let motion = Motion::bounce(Side::Top).within();
    let mut places = Vec::new();
    for step in 0..=70 {
        state.set_clock(step as f32 * 0.01);
        let mut ui = state.frame(&mut surface, &theme);
        // Coming out of a slot at its own top edge: nothing shows outside its rectangle.
        ui.entering("drop", motion, spot, |ui| ui.fill(spot, PANEL));
        ui.finish().unwrap();
        for y in (0..4).chain(7..12) {
            assert_ne!(
                cell(&surface, 5, y).background,
                PANEL,
                "row {y} at step {step}"
            );
        }
        places.push(top_edge(&surface, 5).map_or(3, i32::from));
    }
    assert_eq!(places[70], 4);
    // Past rest it leaves a gap at the top of its rectangle; short of rest it fills from the
    // top. Two rows past, one row short, one row past, then home.
    assert_eq!(turns(&places), [6, 4, 5], "{places:?}");
}

#[test]
fn a_fade_brings_colours_up_from_what_is_behind() {
    let mut surface = surface(20, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let spot = Rect::new(2, 1, 10, 1);
    let ink = Color::rgb(255, 255, 255);
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, at: f32| {
        state.set_clock(at);
        let mut ui = state.frame(surface, &theme);
        ui.entering("note", Motion::fade().lasting(200), spot, |ui| {
            ui.fill(spot, PANEL);
            ui.text(spot, "Saved", trend::text::TextStyle::new(ink));
        });
        ui.finish().unwrap();
    };
    frame(&mut surface, &mut state, 0.0);
    // Not there yet: the row is still the background.
    assert_eq!(cell(&surface, 8, 1).background, theme.background);
    frame(&mut surface, &mut state, 0.06);
    // Half way to solid (it is solid at six tenths of its time): between the two colours.
    let half = cell(&surface, 8, 1).background;
    assert!(
        half.red > theme.background.red + 60 && half.red < PANEL.red - 60,
        "{half:?}"
    );
    // The letters too: between the faded panel and their own colour.
    let letter = cell(&surface, 2, 1).foreground;
    assert!(
        letter.green > half.green && letter.green < 250,
        "{letter:?}"
    );
    assert_eq!(row(&surface, 1).trim(), "Saved");
    frame(&mut surface, &mut state, 0.2);
    assert_eq!(cell(&surface, 8, 1).background, PANEL);
    assert_eq!(cell(&surface, 2, 1).foreground, ink);
    assert!(!state.is_animating());
}

#[test]
fn something_leaves_the_way_it_came_without_the_bounce_and_is_then_gone() {
    let mut surface = surface(40, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let spot = Rect::new(4, 1, 12, 2);
    let motion = Motion::bounce(Side::Left).lasting(400);
    let mut clock = 0.0_f32;
    let mut frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, shown: bool| {
        clock += 0.01;
        state.set_clock(clock);
        let mut ui = state.frame(surface, &theme);
        let drawn = ui
            .animated("side", shown, motion, spot, |ui| ui.fill(spot, PANEL))
            .is_some();
        ui.finish().unwrap();
        drawn
    };
    // Not shown and never seen: nothing is drawn and nothing moves.
    assert!(!frame(&mut surface, &mut state, false));
    assert!(!state.is_animating());
    for _ in 0..60 {
        assert!(frame(&mut surface, &mut state, true));
    }
    assert_eq!(left_edge(&surface, 1), Some(4));
    // Told to go: it is still drawn while it leaves, moving one way only.
    let mut places = Vec::new();
    let mut frames = 0;
    while frame(&mut surface, &mut state, false) {
        places.push(left_edge(&surface, 1).map_or(-1, i32::from));
        frames += 1;
        assert!(frames < 100, "it never left");
    }
    assert!(
        places.windows(2).all(|pair| pair[1] <= pair[0]),
        "{places:?}"
    );
    assert!(places.len() > 20 && *places.last().unwrap() < 4);
    assert_eq!(left_edge(&surface, 1), None);
    assert!(!state.is_animating());
    // Shown again part of the way out, it turns round from where it was.
    for _ in 0..60 {
        frame(&mut surface, &mut state, true);
    }
    for _ in 0..20 {
        frame(&mut surface, &mut state, false);
    }
    let part = left_edge(&surface, 1).map_or(-1, i32::from);
    frame(&mut surface, &mut state, true);
    frame(&mut surface, &mut state, true);
    assert!(left_edge(&surface, 1).map_or(-1, i32::from) >= part);
}

#[test]
fn what_is_no_longer_made_arrives_again_the_next_time() {
    let mut surface = surface(30, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let spot = Rect::new(5, 1, 10, 2);
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, at: f32, open: bool| {
        state.set_clock(at);
        let mut ui = state.frame(surface, &theme);
        if open {
            ui.entering("box", Motion::slide(Side::Right), spot, |ui| {
                ui.fill(spot, PANEL)
            });
        }
        ui.finish().unwrap();
    };
    frame(&mut surface, &mut state, 0.0, true);
    frame(&mut surface, &mut state, 1.0, true);
    assert_eq!(left_edge(&surface, 1), Some(5));
    // Closed for a frame, then opened: it comes in from the right again.
    frame(&mut surface, &mut state, 1.1, false);
    frame(&mut surface, &mut state, 1.2, true);
    frame(&mut surface, &mut state, 1.25, true);
    assert!(left_edge(&surface, 1).is_some_and(|x| x > 5));
    frame(&mut surface, &mut state, 2.0, true);
    assert_eq!(left_edge(&surface, 1), Some(5));
}

#[test]
fn a_moving_widget_is_pressed_where_it_is() {
    let mut surface = surface(40, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let spot = Rect::new(20, 1, 10, 1);
    let motion = Motion::slide(Side::Left)
        .with_ease(Ease::Linear)
        .lasting(1000);
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, at: f32| {
        state.set_clock(at);
        let mut ui = state.frame(surface, &theme);
        let clicked = ui.entering("go", motion, spot, |ui| ui.button(spot, "Go").clicked);
        ui.finish().unwrap();
        clicked
    };
    frame(&mut surface, &mut state, 0.0);
    // Half way: thirty cells to come, fifteen still to go, so it lies from 5 to 14.
    frame(&mut surface, &mut state, 0.5);
    assert_eq!(find(&surface, "Go").map(|(_, y)| y), Some(1));
    let (x, _) = find(&surface, "Go").unwrap();
    assert!((5..15).contains(&x), "{x}");
    // A click where it is now presses it; a click where it will be does not.
    click(&mut state, 25, 1);
    assert!(!frame(&mut surface, &mut state, 0.5));
    click(&mut state, x, 1);
    assert!(frame(&mut surface, &mut state, 0.5));
}

#[test]
fn a_number_eases_to_where_it_is_told_to_go() {
    let mut surface = surface(10, 2);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, at: f32, target: f32| {
        state.set_clock(at);
        let mut ui = state.frame(surface, &theme);
        let value = ui.animate("bar", target, 200, Ease::Linear);
        let moving = ui.is_animating();
        ui.finish().unwrap();
        (value, moving)
    };
    // The first value is simply where it is.
    assert_eq!(frame(&mut surface, &mut state, 0.0, 10.0), (10.0, false));
    // A new target: it starts from where it was and gets there in the time given.
    assert_eq!(frame(&mut surface, &mut state, 1.0, 20.0), (10.0, true));
    let (half, moving) = frame(&mut surface, &mut state, 1.1, 20.0);
    assert!((half - 15.0).abs() < 0.01 && moving);
    // Told to go elsewhere on the way: from where it has got to.
    let (turned, _) = frame(&mut surface, &mut state, 1.1, 0.0);
    assert!((turned - 15.0).abs() < 0.01);
    let (later, _) = frame(&mut surface, &mut state, 1.2, 0.0);
    assert!((later - 7.5).abs() < 0.01);
    assert_eq!(frame(&mut surface, &mut state, 1.4, 0.0), (0.0, false));
    assert!(!state.is_animating());
}

#[test]
fn presence_climbs_while_shown_and_falls_while_not() {
    let mut surface = surface(10, 2);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, at: f32, shown: bool| {
        state.set_clock(at);
        let mut ui = state.frame(surface, &theme);
        let along = ui.presence("light", shown, 100);
        ui.finish().unwrap();
        along
    };
    assert_eq!(frame(&mut surface, &mut state, 0.0, true), 0.0);
    assert!((frame(&mut surface, &mut state, 0.05, true) - 0.5).abs() < 0.001);
    assert_eq!(frame(&mut surface, &mut state, 0.3, true), 1.0);
    assert!((frame(&mut surface, &mut state, 0.325, false) - 0.75).abs() < 0.001);
    assert!((frame(&mut surface, &mut state, 0.35, true) - 1.0).abs() < 0.001);
    assert_eq!(frame(&mut surface, &mut state, 0.6, false), 0.0);
}

#[test]
fn menus_and_dialogs_arrive_only_when_the_theme_asks() {
    let options = ["Low", "Medium", "High", "Ultra"];
    let lines_shown = |theme: Theme, at: f32| {
        let mut surface = surface(30, 10);
        let mut state = UiState::new();
        let mut chosen = 0;
        let mut frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, at: f32| {
            state.set_clock(at);
            let mut ui = state.frame(surface, &theme);
            ui.select(Rect::new(1, 1, 16, 1), "quality", &options, &mut chosen);
            ui.finish().unwrap();
        };
        frame(&mut surface, &mut state, 0.0);
        click(&mut state, 3, 1);
        // The click opens it; the frame after that is the first it is drawn in.
        frame(&mut surface, &mut state, 0.0);
        frame(&mut surface, &mut state, 0.0);
        frame(&mut surface, &mut state, at);
        let shown = screen(&surface);
        options[1..]
            .iter()
            .filter(|option| shown.contains(**option))
            .count()
    };
    // Without motion the list is whole in its first frame, as it always was.
    assert_eq!(lines_shown(Theme::dark(), 0.0), 3);
    // With it the list comes down out of the box: part of it first, then all of it.
    let moving = Theme::dark().with_motion(Motions::gentle());
    assert!(lines_shown(moving, 0.04) < 3);
    assert_eq!(lines_shown(moving, 0.5), 3);
    let lively = Theme::dark().with_motion(Motions::lively());
    assert!(lines_shown(lively, 0.03) < 3);
    assert_eq!(lines_shown(lively, 0.6), 3);

    // A dialog with a bounce: it comes down from the top, and answers once it is there.
    let mut surface = surface(50, 16);
    let mut state = UiState::new();
    let mut tops = Vec::new();
    for step in 0..=80 {
        state.set_clock(step as f32 * 0.01);
        let mut ui = state.frame(&mut surface, &lively);
        ui.dialog("Quit", "Leave without saving?", &["Quit", "Cancel"]);
        ui.finish().unwrap();
        tops.push(find(&surface, "Leave without").map_or(-1, |(_, y)| i32::from(y)));
    }
    let rest = *tops.last().unwrap();
    assert!(rest > 3);
    assert!(tops[1] < rest, "{tops:?}");
    assert!(tops.iter().any(|&top| top > rest), "it goes past: {tops:?}");
    assert!(tops[66..].iter().all(|&top| top == rest));
}

#[test]
fn a_message_arrives_and_leaves_by_the_themes_motion() {
    let mut surface = surface(40, 6);
    let mut state = UiState::new();
    let theme = Theme::dark().with_motion(Motions::gentle());
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, at: f32| {
        state.set_clock(at);
        state.frame(surface, &theme).finish().unwrap();
        find(surface, "Copied").map(|(x, y)| (y, cell(surface, x, y).background))
    };
    state.set_clock(10.0);
    state.toast("Copied");
    // Just made: not yet there, and the kit says something is moving.
    assert_eq!(frame(&mut surface, &mut state, 10.0), None);
    assert!(state.is_animating());
    // On its way up from the bottom edge, its colour part of the way to full.
    let (row, colour) = frame(&mut surface, &mut state, 10.06).unwrap();
    assert!(row >= 4 && colour != theme.text, "{row} {colour:?}");
    // There, and still.
    assert_eq!(frame(&mut surface, &mut state, 10.5), Some((4, theme.text)));
    assert!(!state.is_animating());
    // In the last of its time it goes back the way it came, then it is gone.
    let (_, colour) = frame(&mut surface, &mut state, 12.52).unwrap();
    assert_ne!(colour, theme.text);
    assert!(state.is_animating());
    assert_eq!(frame(&mut surface, &mut state, 12.7), None);
    assert!(!state.has_toasts());
}

#[test]
fn a_picture_fades_with_the_rest() {
    let mut surface = surface(10, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let spot = Rect::new(2, 1, 4, 2);
    let white = [255, 255, 255, 255];
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState, at: f32| {
        state.set_clock(at);
        let mut ui = state.frame(surface, &theme);
        ui.entering("picture", Motion::fade().lasting(100), spot, |ui| {
            ui.picture(spot, |mut pixels| pixels.clear(white));
        });
        ui.finish().unwrap();
    };
    frame(&mut surface, &mut state, 0.0);
    frame(&mut surface, &mut state, 0.03);
    // Half way to solid: washed toward the background behind it.
    let pixel = surface.pixels_mut().get(3, 3).unwrap();
    assert!(
        pixel[0] > theme.background.red + 60 && pixel[0] < 200,
        "{pixel:?}"
    );
    frame(&mut surface, &mut state, 0.2);
    assert_eq!(surface.pixels_mut().get(3, 3), Some(white));
}
