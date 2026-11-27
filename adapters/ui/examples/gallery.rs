//! Every widget in one screen, beside a picture that is drawn live: the kit's own demo.
//!
//! ```text
//! cargo run --release -p trend-ui --example gallery
//! ```
//!
//! Tab moves between widgets, the mouse works everywhere, Esc or Ctrl+Q quits.

use trend_term::prelude::*;
use trend_ui::prelude::*;

const PLANETS: [(&str, [u8; 3], &str); 8] = [
    (
        "Mercury",
        [169, 160, 150],
        "The smallest planet and the nearest to the Sun. A year lasts 88 days, and a day lasts two of its years.",
    ),
    (
        "Venus",
        [226, 190, 120],
        "Wrapped in cloud and hotter than Mercury, because its thick air keeps the heat in. It turns backwards.",
    ),
    (
        "Earth",
        [80, 140, 220],
        "The only world known to have open water on its surface, and the only one known to have anyone on it.",
    ),
    (
        "Mars",
        [200, 100, 70],
        "A cold desert with the tallest volcano and the deepest canyon in the solar system. Its rust makes it red.",
    ),
    (
        "Jupiter",
        [214, 170, 130],
        "More than twice the mass of all the other planets together. Its red spot is a storm wider than the Earth.",
    ),
    (
        "Saturn",
        [220, 200, 150],
        "Known for rings of ice and rock that are hundreds of thousands of kilometres wide and mostly metres thick.",
    ),
    (
        "Uranus",
        [150, 215, 225],
        "Tipped on its side, so each pole has 42 years of daylight followed by 42 years of dark.",
    ),
    (
        "Neptune",
        [70, 110, 230],
        "The farthest planet, found by arithmetic before anyone saw it. Its winds are the fastest measured anywhere.",
    ),
];

struct Gallery {
    planets: ListState,
    tab: usize,
    spin: bool,
    stars: bool,
    speed: f32,
    turned: f32,
    note: TextState,
    notes: Vec<String>,
    scroll: usize,
    light_theme: bool,
}

/// A lit ball with bands and a few stars behind it, straight into the pixels.
fn planet(mut pixels: PixelViewMut<'_>, shape: f32, color: [u8; 3], turned: f32, stars: bool) {
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    // `shape` is how wide a pixel is next to its height, so the ball comes out round.
    let radius = (width * shape).min(height) * 0.42;
    for y in 0..pixels.height() {
        for (x, pixel) in pixels.row_mut(y).chunks_exact_mut(4).enumerate() {
            let (dx, dy) = (
                (x as f32 + 0.5 - width / 2.0) * shape / radius,
                (y as f32 + 0.5 - height / 2.0) / radius,
            );
            let distance = dx * dx + dy * dy;
            let rgb = if distance <= 1.0 {
                let dz = (1.0 - distance).sqrt();
                let light = (dx * -0.55 + dy * -0.45 + dz * 0.7).max(0.0) * 0.95 + 0.06;
                let around = dx.atan2(dz) + turned;
                let band = 0.86 + 0.14 * ((dy * 9.0).sin() * (around * 3.0).cos());
                color.map(|channel| (f32::from(channel) * light * band).min(255.0) as u8)
            } else {
                let spark = (x as u32).wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663);
                if stars && spark.is_multiple_of(97) {
                    [210, 215, 235]
                } else {
                    [8, 10, 18]
                }
            };
            pixel.copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let options = SessionOptions::new()
        .with_mouse(true)
        .with_title("trend-ui gallery");
    let mut session = Session::enter(options)?;
    let mut surface = session.surface(Sextant)?;
    let mut state = UiState::new();
    let mut clock = FrameClock::new(30);
    let mut app = Gallery {
        planets: ListState {
            selected: 2,
            offset: 0,
        },
        tab: 0,
        spin: true,
        stars: true,
        speed: 0.4,
        turned: 0.0,
        note: TextState::default(),
        notes: Vec::new(),
        scroll: 0,
        light_theme: false,
    };
    loop {
        while let Some(event) = session.poll_now()? {
            if let Event::Resize(viewport) = event {
                surface.resize(viewport)?;
            }
            state.handle(&event);
        }
        let seconds = clock.tick().as_secs_f32();
        if app.spin {
            app.turned += seconds * app.speed * 4.0;
        }
        let theme = if app.light_theme {
            Theme::light()
        } else {
            Theme::dark()
        };
        let mut ui = state.frame(&mut surface, &theme);
        let [top, body, status] = ui
            .area()
            .rows([Size::Cells(1), Size::Fill(1), Size::Cells(1)]);
        let [side, main] = body.columns([Size::Cells(22), Size::Fill(1)]);

        ui.fill(top, theme.panel);
        ui.heading(top.inset_by(1, 0), "trend-ui gallery");

        // The list on the left chooses what the rest shows.
        let inside = ui.panel(side, "Planets");
        let names: Vec<&str> = PLANETS.iter().map(|planet| planet.0).collect();
        if ui.list(inside, "planets", &names, &mut app.planets).changed {
            app.scroll = 0;
        }
        let (name, color, about) = PLANETS[app.planets.selected];

        let mut main = main.inset_by(1, 0);
        ui.tabs(main.take_top(1), &["Look", "Read", "Notes"], &mut app.tab);
        main.take_top(1);
        match app.tab {
            0 => {
                let mut controls = main.take_bottom(4);
                let shape = {
                    let aspect = ui.spec().pixel_aspect();
                    aspect.width as f32 / aspect.height.max(1) as f32
                };
                ui.picture(main, |pixels| {
                    planet(pixels, shape, color, app.turned, app.stars);
                });
                // Text can sit on a picture.
                ui.heading(main.inset_by(2, 1), name);
                controls.take_top(1);
                let [first, second] = controls
                    .take_top(1)
                    .columns([Size::Cells(14), Size::Fill(1)]);
                ui.checkbox(first, "Spin", &mut app.spin);
                ui.checkbox(second, "Stars", &mut app.stars);
                let [label, bar] = controls
                    .take_top(1)
                    .columns([Size::Cells(14), Size::Fill(1)]);
                ui.label(label, "Speed");
                ui.slider(bar, "speed", &mut app.speed);
            }
            1 => {
                let inside = ui.panel(main, name);
                ui.text_view(inside.inset_by(1, 0), "about", about, &mut app.scroll);
            }
            _ => {
                let mut area = main;
                let [field, add] = area.take_top(1).columns([Size::Fill(1), Size::Cells(9)]);
                let typed =
                    ui.text_field(field, "note", &mut app.note, "Write a note and press Enter");
                let add = ui.button(add.inset_by(1, 0), "Add").clicked;
                if (typed.submitted || add) && !app.note.text.trim().is_empty() {
                    app.notes.push(format!("{name}: {}", app.note.text.trim()));
                    app.note.clear();
                }
                area.take_top(1);
                if app.notes.is_empty() {
                    ui.hint(area, "No notes yet.");
                } else {
                    for (index, note) in app
                        .notes
                        .iter()
                        .rev()
                        .take(usize::from(area.height))
                        .enumerate()
                    {
                        ui.label(area.row(index as u16), note);
                    }
                }
            }
        }

        ui.fill(status, theme.panel);
        let mut status = status.inset_by(1, 0);
        let quit = ui.button(status.take_right(8), "Quit").clicked;
        status.take_right(1);
        if ui.button(status.take_right(9), "Theme").clicked {
            app.light_theme = !app.light_theme;
        }
        ui.progress(
            status.take_right(12).inset_by(1, 0),
            (app.turned / std::f32::consts::TAU) % 1.0,
        );
        ui.hint(status, "Tab: next   Enter: press   Esc: quit");
        let quit = quit
            || ui.pressed(Key::Esc)
            || ui
                .keys()
                .iter()
                .any(|press| press.modifiers.control && press.key == Key::Char('q'));
        ui.finish()?;
        session.present(&mut surface)?;
        if quit {
            return Ok(());
        }
    }
}
