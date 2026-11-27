//! Pixels in the layout: drawings that scroll, charts and big text.

mod common;

use common::*;
use trend::Color;
use trend_ui::prelude::*;

const RED: [u8; 4] = [255, 0, 0, 255];

#[test]
fn a_canvas_says_where_the_whole_drawing_lies() {
    let mut surface = surface(10, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut scroll = 3u16;
    let mut ui = state.frame(&mut surface, &theme);
    // Half blocks: one pixel across and two down for every cell.
    let seen = ui.scroll_area(Rect::new(0, 0, 10, 4), 8, &mut scroll, |ui, inside| {
        // Rows 2 to 5 of the content; rows 3 to 5 show, at the top of the screen.
        ui.canvas(
            Rect::new(inside.x, inside.y + 2, 4, 4),
            |mut pixels, whole| {
                // One red line along the very bottom of the drawing.
                pixels.fill_rect(
                    whole.x,
                    whole.y + whole.height as i32 - 1,
                    whole.width,
                    1,
                    RED,
                );
                (pixels.width(), pixels.height(), whole)
            },
        )
    });
    ui.finish().unwrap();
    let (width, height, whole) = seen.expect("part of it shows");
    assert_eq!((width, height), (4, 6));
    assert_eq!((whole.x, whole.y, whole.width, whole.height), (0, -2, 4, 8));
    // The line is in the third row on the screen, and nowhere else.
    let red = |x: u16, y: u16| {
        let cell = cell(&surface, x, y);
        [cell.foreground, cell.background].contains(&Color::rgb(255, 0, 0))
    };
    assert!(red(0, 2) && red(3, 2));
    assert!(!red(0, 1) && !red(4, 2) && !red(0, 3));

    // Scrolled right out of view, there is nothing to draw on.
    let mut scroll = 0u16;
    let mut ui = state.frame(&mut surface, &theme);
    let seen = ui.scroll_area(Rect::new(0, 0, 10, 2), 8, &mut scroll, |ui, inside| {
        ui.picture(Rect::new(inside.x, inside.y + 5, 4, 2), |_| ())
    });
    ui.finish().unwrap();
    assert_eq!(seen, None);
}

#[test]
fn a_sparkline_rises_with_its_values() {
    let mut surface = surface(4, 2);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let ink = Color::rgb(10, 200, 30);
    let mut ui = state.frame(&mut surface, &theme);
    ui.sparkline(Rect::new(0, 0, 4, 2), &[0.0, 1.0, 2.0, 4.0], ink);
    ui.finish().unwrap();
    // Four pixels tall. Heights: 1 (the least still shows), 1, 2, 4.
    let lit = |x: u16| -> usize {
        (0..2)
            .flat_map(|y| {
                let cell = cell(&surface, x, y);
                [cell.foreground, cell.background]
            })
            .filter(|&color| color == ink)
            .count()
    };
    assert_eq!([lit(0), lit(1), lit(2), lit(3)], [1, 1, 2, 4]);
    // The top of the tallest column is lit; the top of the shortest is the panel.
    assert_eq!(cell(&surface, 3, 0).foreground, ink);
    assert_eq!(cell(&surface, 0, 0).foreground, theme.background);
}

#[test]
fn a_chart_takes_the_colour_of_what_it_sits_on() {
    let mut surface = surface(12, 5);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut ui = state.frame(&mut surface, &theme);
    let inside = ui.panel(Rect::new(0, 0, 12, 5), "");
    assert_eq!(ui.behind(inside), theme.panel);
    assert_eq!(ui.behind(Rect::new(0, 0, 0, 0)), theme.background);
    ui.sparkline(inside, &[0.0, 5.0], theme.accent);
    ui.finish().unwrap();
    assert_eq!(cell(&surface, 1, 1).foreground, theme.panel);
}

#[test]
fn a_line_chart_has_a_scale_and_a_legend() {
    let mut surface = surface(30, 8);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let (hot, cold) = (Color::rgb(250, 80, 60), Color::rgb(60, 140, 250));
    let series = [
        Series::new("out", &[0.0, 1500.0], hot),
        Series::new("in", &[1500.0, 0.0], cold),
    ];
    let mut ui = state.frame(&mut surface, &theme);
    ui.line_chart(Rect::new(0, 0, 30, 8), &series);
    ui.finish().unwrap();
    // The scale: the most at the top, the least beside the last row of the plot.
    assert!(
        row(&surface, 0).starts_with("1.5k "),
        "{}",
        screen(&surface)
    );
    assert!(
        row(&surface, 6).starts_with("   0 "),
        "{}",
        screen(&surface)
    );
    assert_eq!(row(&surface, 7).trim_end(), "■ out  ■ in");
    assert_eq!(cell(&surface, 0, 7).foreground, hot);
    assert_eq!(cell(&surface, 7, 7).foreground, cold);
    // One line starts low and ends high, the other the reverse.
    let has = |x: u16, y: u16, color: Color| {
        let cell = cell(&surface, x, y);
        cell.foreground == color || cell.background == color
    };
    assert!(has(5, 6, hot) && has(29, 0, hot));
    assert!(has(5, 0, cold) && has(29, 6, cold));
    assert!(!has(5, 6, cold) && !has(29, 0, cold));
}

#[test]
fn a_bar_chart_names_its_bars_and_knows_which_is_pointed_at() {
    let mut surface = surface(24, 6);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let ink = Color::rgb(10, 200, 30);
    let bars = [("Mon", 1.0), ("Tue", 4.0), ("Wed", 2.0)];
    let frame = |surface: &mut Surface<HalfBlock>, state: &mut UiState| -> Option<usize> {
        let mut ui = state.frame(surface, &theme);
        let over = ui.bar_chart(Rect::new(0, 0, 24, 6), &bars, ink);
        ui.finish().unwrap();
        over
    };
    assert_eq!(frame(&mut surface, &mut state), None);
    assert_eq!(row(&surface, 5).trim_end(), "  Mon     Tue     Wed");
    // The tallest bar reaches the top; the others do not.
    assert_eq!(cell(&surface, 10, 0).foreground, ink);
    assert_eq!(cell(&surface, 2, 0).foreground, theme.background);
    assert_eq!(cell(&surface, 2, 4).background, ink);
    // Between bars there is a gap.
    assert_eq!(cell(&surface, 7, 4).background, theme.background);
    // Pointing at a bar, or at its name, lights it.
    hover(&mut state, 10, 2);
    assert_eq!(frame(&mut surface, &mut state), Some(1));
    assert_eq!(cell(&surface, 10, 2).background, theme.text);
    assert_eq!(cell(&surface, 2, 4).background, ink);
    hover(&mut state, 18, 5);
    assert_eq!(frame(&mut surface, &mut state), Some(2));
}

#[test]
fn bars_below_zero_hang_from_the_line() {
    let mut surface = surface(8, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let ink = Color::rgb(10, 200, 30);
    let mut ui = state.frame(&mut surface, &theme);
    ui.bar_chart(Rect::new(0, 0, 8, 4), &[("", 2.0), ("", -2.0)], ink);
    ui.finish().unwrap();
    // Eight pixels tall with zero in the middle: the first bar fills the top half, the
    // second the bottom half.
    assert_eq!(cell(&surface, 0, 0).foreground, ink);
    assert_eq!(cell(&surface, 0, 3).background, theme.background);
    assert_eq!(cell(&surface, 4, 0).foreground, theme.background);
    assert_eq!(cell(&surface, 4, 3).background, ink);
}

#[cfg(feature = "big-text")]
#[test]
fn big_text_is_drawn_in_pixels_as_large_as_fits() {
    // Eighty pixels by twenty.
    let mut surface = surface(80, 10);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let ink = Color::rgb(250, 220, 40);
    let lit = |surface: &Surface<HalfBlock>, from: u16, to: u16| -> usize {
        (0..10)
            .flat_map(|y| (from..to).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                let cell = cell(surface, x, y);
                cell.foreground == ink || cell.background == ink
            })
            .count()
    };
    let lit_row = |surface: &Surface<HalfBlock>, y: u16| -> bool {
        (0..80).any(|x| {
            let cell = cell(surface, x, y);
            cell.foreground == ink || cell.background == ink
        })
    };
    let mut ui = state.frame(&mut surface, &theme);
    ui.big_text(Rect::new(0, 0, 80, 10), "12:30", ink, Align::Center);
    ui.finish().unwrap();
    let centred = (lit(&surface, 0, 40), lit(&surface, 40, 80));
    assert!(centred.0 > 10 && centred.1 > 10, "{centred:?}");
    // Twenty pixels tall takes the font's 9-pixel line twice over. Digits are seven of those
    // nine pixels: fourteen here, seven rows of cells.
    let rows_used = (0..10).filter(|&y| lit_row(&surface, y)).count();
    assert_eq!(rows_used, 7);
    // Set left, the right side stays empty.
    let mut ui = state.frame(&mut surface, &theme);
    ui.big_text(Rect::new(0, 0, 80, 10), "1", ink, Align::Left);
    ui.finish().unwrap();
    assert!(lit(&surface, 0, 12) > 0);
    assert_eq!(lit(&surface, 12, 80), 0);
}

#[cfg(feature = "big-text")]
#[test]
fn big_text_too_big_for_its_room_is_written_plainly() {
    let mut surface = surface(12, 3);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut ui = state.frame(&mut surface, &theme);
    // Twelve pixels across: not enough for five letters of the pixel font.
    ui.big_text(Rect::new(0, 0, 12, 3), "12:30", theme.accent, Align::Center);
    ui.finish().unwrap();
    assert_eq!(row(&surface, 1), "   12:30    ");
    assert_eq!(cell(&surface, 3, 1).foreground, theme.accent);
}

#[test]
fn names_under_narrow_bars_are_cut_short() {
    let mut surface = surface(8, 4);
    let (mut state, theme) = (UiState::new(), Theme::dark());
    let mut ui = state.frame(&mut surface, &theme);
    ui.bar_chart(
        Rect::new(0, 0, 8, 4),
        &[
            ("Mercury", 1.0),
            ("Venus", 2.0),
            ("Earth", 2.0),
            ("Mars", 1.0),
        ],
        theme.accent,
    );
    ui.finish().unwrap();
    assert_eq!(row(&surface, 3), "MeVeEaMa");
}
