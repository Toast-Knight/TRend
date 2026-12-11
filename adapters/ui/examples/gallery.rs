//! Every widget in one program, beside a picture that is drawn live: the kit's own demo.
//!
//! ```text
//! cargo run --release -p trend-ui --example gallery
//! ```
//!
//! Tab moves between widgets and the mouse works everywhere. Esc asks to quit; Ctrl+Q and
//! Ctrl+C quit at once.

use trend::Sextant;
use trend_ui::prelude::*;
use trend_ui::{Ease, Motion, Motions, Side};

struct Planet {
    name: &'static str,
    color: [u8; 3],
    /// How wide it is, in km.
    across: f32,
    /// Hours to turn once.
    day: f32,
    /// Days to go round the Sun.
    year: f32,
    /// Millions of km from the Sun.
    away: f32,
    about: &'static str,
}

const PLANETS: [Planet; 8] = [
    Planet {
        name: "Mercury",
        color: [169, 160, 150],
        across: 4879.0,
        day: 1407.6,
        year: 88.0,
        away: 57.9,
        about: "The smallest planet and the nearest to the Sun. A year lasts 88 days, and a day lasts two of its years.",
    },
    Planet {
        name: "Venus",
        color: [226, 190, 120],
        across: 12104.0,
        day: 5832.5,
        year: 224.7,
        away: 108.2,
        about: "Wrapped in cloud and hotter than Mercury, because its thick air keeps the heat in. It turns backwards.",
    },
    Planet {
        name: "Earth",
        color: [80, 140, 220],
        across: 12756.0,
        day: 23.9,
        year: 365.2,
        away: 149.6,
        about: "The only world known to have open water on its surface, and the only one known to have anyone on it.",
    },
    Planet {
        name: "Mars",
        color: [200, 100, 70],
        across: 6792.0,
        day: 24.6,
        year: 687.0,
        away: 228.0,
        about: "A cold desert with the tallest volcano and the deepest canyon in the solar system. Its rust makes it red.",
    },
    Planet {
        name: "Jupiter",
        color: [214, 170, 130],
        across: 142_984.0,
        day: 9.9,
        year: 4331.0,
        away: 778.5,
        about: "More than twice the mass of all the other planets together. Its red spot is a storm wider than the Earth.",
    },
    Planet {
        name: "Saturn",
        color: [220, 200, 150],
        across: 120_536.0,
        day: 10.7,
        year: 10_747.0,
        away: 1432.0,
        about: "Known for rings of ice and rock that are hundreds of thousands of kilometres wide and mostly metres thick.",
    },
    Planet {
        name: "Uranus",
        color: [150, 215, 225],
        across: 51_118.0,
        day: 17.2,
        year: 30_589.0,
        away: 2867.0,
        about: "Tipped on its side, so each pole has 42 years of daylight followed by 42 years of dark.",
    },
    Planet {
        name: "Neptune",
        color: [70, 110, 230],
        across: 49_528.0,
        day: 16.1,
        year: 59_800.0,
        away: 4515.0,
        about: "The farthest planet, found by arithmetic before anyone saw it. Its winds are the fastest measured anywhere.",
    },
];

/// The tree on the left: two branches with four planets each.
const TREE: [TreeNode<'static>; 10] = [
    TreeNode::branch("Rocky", 0),
    TreeNode::leaf("Mercury", 1),
    TreeNode::leaf("Venus", 1),
    TreeNode::leaf("Earth", 1),
    TreeNode::leaf("Mars", 1),
    TreeNode::branch("Giants", 0),
    TreeNode::leaf("Jupiter", 1),
    TreeNode::leaf("Saturn", 1),
    TreeNode::leaf("Uranus", 1),
    TreeNode::leaf("Neptune", 1),
];

const MENUS: [Menu<'static>; 3] = [
    Menu {
        title: "File",
        items: &["New note", "-", "Quit"],
    },
    Menu {
        title: "View",
        items: &["Switch theme", "-", "Spin", "Stars", "-", "Details drawer"],
    },
    Menu {
        title: "Help",
        items: &["About"],
    },
];

const ACCENTS: [(u8, u8, u8); 8] = [
    (240, 181, 74),
    (236, 110, 90),
    (226, 106, 170),
    (160, 130, 240),
    (90, 160, 250),
    (70, 196, 190),
    (120, 200, 100),
    (200, 200, 205),
];

struct Gallery {
    planet: usize,
    tree: TreeState,
    side: u16,
    tab: usize,
    // Look
    spin: bool,
    stars: bool,
    speed: f32,
    bands: i64,
    light: usize,
    turned: f32,
    last: f32,
    // Facts
    table: TableState,
    order: Vec<usize>,
    about: usize,
    // Charts
    wave: Vec<f32>,
    other: Vec<f32>,
    // Notes
    title: TextState,
    body: TextState,
    notes: Vec<(String, String)>,
    notes_scroll: u16,
    deleting: Option<usize>,
    /// "New note" was chosen: the title field takes the keyboard.
    writing: bool,
    // Settings
    light_theme: usize,
    accent: GridState,
    locked: bool,
    volume: f32,
    /// 0 for an interface of ordinary size, 1 for one drawn larger.
    large: usize,
    /// How the floating parts arrive: 0 for at once, 1 for gently, 2 for with a bounce.
    motion: usize,
    // On top
    about_open: bool,
    quitting: bool,
    /// The drawer of details at the right is out.
    drawer: bool,
    /// It is still on the screen (it may be on its way back in).
    drawer_showing: bool,
}

/// A lit ball with bands and a few stars behind it, straight into the pixels.
fn planet(
    mut pixels: PixelViewMut<'_>,
    shape: f32,
    color: [u8; 3],
    look: (f32, f32, usize),
    stars: bool,
) {
    let (turned, bands, light) = look;
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    // `shape` is how wide a pixel is next to its height, so the ball comes out round.
    let radius = (width * shape).min(height) * 0.42;
    let (from_x, from_y) = [(-0.55, -0.45), (0.55, -0.45), (0.0, -0.75)][light.min(2)];
    for y in 0..pixels.height() {
        for (x, pixel) in pixels
            .row_mut(y)
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .enumerate()
        {
            let (dx, dy) = (
                (x as f32 + 0.5 - width / 2.0) * shape / radius,
                (y as f32 + 0.5 - height / 2.0) / radius,
            );
            let distance = dx * dx + dy * dy;
            let rgb = if distance <= 1.0 {
                let dz = (1.0 - distance).sqrt();
                let lit = (dx * from_x + dy * from_y + dz * 0.7).max(0.0) * 0.95 + 0.06;
                let around = dx.atan2(dz) + turned;
                let band = 0.86 + 0.14 * ((dy * bands).sin() * (around * 3.0).cos());
                color.map(|channel| (f32::from(channel) * lit * band).min(255.0) as u8)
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

/// A number with its thousands set apart: 142984 becomes "142,984".
fn grouped(value: f32) -> String {
    let (whole, part) = if value.fract().abs() > 0.05 {
        (value.trunc(), format!(".{:.0}", value.fract().abs() * 10.0))
    } else {
        (value.round(), String::new())
    };
    let digits = format!("{whole:.0}");
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out + &part
}

impl Gallery {
    fn new() -> Self {
        Self {
            planet: 2,
            tree: TreeState {
                selected: 3,
                ..TreeState::default()
            },
            side: 20,
            tab: 0,
            spin: true,
            stars: true,
            speed: 0.4,
            bands: 9,
            light: 0,
            turned: 0.0,
            last: 0.0,
            table: TableState {
                selected: 2,
                ..TableState::default()
            },
            order: (0..PLANETS.len()).collect(),
            about: 0,
            wave: vec![0.0; 120],
            other: vec![0.0; 120],
            title: TextState::default(),
            body: TextState::default(),
            notes: vec![(
                "Welcome".to_string(),
                "Notes you save are listed here.".to_string(),
            )],
            notes_scroll: 0,
            deleting: None,
            writing: false,
            light_theme: 0,
            accent: GridState::default(),
            locked: false,
            large: 0,
            volume: 0.6,
            motion: 2,
            about_open: false,
            quitting: false,
            drawer: false,
            drawer_showing: false,
        }
    }

    /// Makes `planet` the one everything shows, wherever it was chosen.
    fn choose(&mut self, planet: usize) {
        self.planet = planet % PLANETS.len();
        self.tree.selected = self.planet + if self.planet < 4 { 1 } else { 2 };
        self.table.selected = self
            .order
            .iter()
            .position(|&index| index == self.planet)
            .unwrap_or(0);
        self.about = 0;
    }

    fn theme(&self) -> Theme {
        let mut theme = if self.light_theme == 1 {
            Theme::light()
        } else {
            Theme::dark()
        };
        let (red, green, blue) = ACCENTS[self.accent.selected.min(ACCENTS.len() - 1)];
        // On the light theme the accent is darkened, so text on it stays readable.
        theme.accent = if self.light_theme == 1 {
            Color::rgb(red / 2, green / 2, blue / 2)
        } else {
            Color::rgb(red, green, blue)
        };
        theme.motion = [Motions::none(), Motions::gentle(), Motions::lively()][self.motion.min(2)];
        theme
    }

    fn frame<E: trend::CellEncoder>(&mut self, ui: &mut Ui<'_, E>) -> Flow {
        let theme = *ui.theme();
        let now = ui.time();
        let passed = (now - self.last).clamp(0.0, 0.25);
        self.last = now;
        if self.spin {
            self.turned += passed * self.speed * 4.0;
        }
        self.wave.remove(0);
        self.wave.push(self.turned.sin());
        self.other.remove(0);
        self.other.push((self.turned * 0.5).cos() * 0.6);

        let [top, body, status] = ui
            .area()
            .rows([Size::Cells(1), Size::Fill(1), Size::Cells(1)]);
        match ui.menu_bar(top, &MENUS) {
            Some((0, 0)) => {
                self.tab = 3;
                self.title.clear();
                self.body.clear();
                self.writing = true;
            }
            Some((0, 2)) => self.quitting = true,
            Some((1, 0)) => {
                self.light_theme = 1 - self.light_theme;
                ui.set_theme(self.theme());
            }
            Some((1, 2)) => self.spin = !self.spin,
            Some((1, 3)) => self.stars = !self.stars,
            Some((1, 5)) => self.drawer = !self.drawer,
            Some((2, 0)) => self.about_open = true,
            _ => {}
        }

        // The tree on the left chooses what the rest shows. Drag the line beside it.
        let [side, main] = ui.splitter(body, "side", &mut self.side);
        let inside = ui.panel(side, "Solar system");
        let picked = ui.tree(inside, "planets", &TREE, &mut self.tree);
        if picked.changed && !TREE[self.tree.selected].branch {
            let node = self.tree.selected;
            self.choose(if node < 5 { node - 1 } else { node - 2 });
        }
        let Planet {
            name,
            color,
            across,
            day,
            year,
            away,
            about,
        } = PLANETS[self.planet];

        let mut main = main.inset_by(1, 0);
        ui.tabs(
            main.take_top(1),
            &["Look", "Facts", "Charts", "Notes", "Settings"],
            &mut self.tab,
        );
        main.take_top(1);
        // Changing tabs fades the new page in, when things are set to move. Naming the motion
        // after the tab makes each change a new arrival.
        let page = if self.motion == 0 {
            Motion::none()
        } else {
            Motion::fade().lasting(160)
        };
        let tab = self.tab;
        ui.entering(&format!("page {tab}"), page, main, |ui| {
            match tab {
                0 => {
                    let mut controls = main.take_bottom(3);
                    ui.big_text(
                        main.take_top(4),
                        &name.to_uppercase(),
                        theme.accent,
                        Align::Left,
                    );
                    let shape = {
                        let aspect = ui.spec().pixel_aspect();
                        aspect.width as f32 / aspect.height.max(1) as f32
                    };
                    let look = (self.turned, self.bands as f32, self.light);
                    ui.picture(main, |pixels| {
                        planet(pixels, shape, color, look, self.stars);
                    });
                    ui.tooltip(main, "Right-click for more");
                    let spin = if self.spin { "Stop spinning" } else { "Spin" };
                    match ui.context_menu(
                        main,
                        "planet",
                        &["Next planet", "Previous planet", "-", spin],
                    ) {
                        Some(0) => self.choose(self.planet + 1),
                        Some(1) => self.choose(self.planet + PLANETS.len() - 1),
                        Some(3) => self.spin = !self.spin,
                        _ => {}
                    }
                    controls.take_top(1);
                    let [spin, stars, speed] = controls.take_top(1).columns([
                        Size::Cells(11),
                        Size::Cells(11),
                        Size::Fill(1),
                    ]);
                    ui.toggle(spin, "Spin", &mut self.spin);
                    ui.checkbox(stars, "Stars", &mut self.stars);
                    let [label, bar] = speed.columns([Size::Cells(6), Size::Fill(1)]);
                    ui.label(label, "Speed");
                    ui.slider(bar.inset_by(1, 0), "speed", &mut self.speed);
                    let [bands, light, _] = controls.take_top(1).columns([
                        Size::Cells(22),
                        Size::Cells(26),
                        Size::Fill(1),
                    ]);
                    let [label, steps] = bands.columns([Size::Cells(6), Size::Fill(1)]);
                    ui.label(label, "Bands");
                    ui.stepper(steps.inset_by(1, 0), "bands", &mut self.bands, 0, 20);
                    let [label, choice] = light.columns([Size::Cells(7), Size::Fill(1)]);
                    ui.label(label.inset_by(1, 0), "Light");
                    ui.select(
                        choice,
                        "light",
                        &["From left", "From right", "From above"],
                        &mut self.light,
                    );
                }
                1 => {
                    let rows = (PLANETS.len() as u16 + 1).min(main.height.saturating_sub(4));
                    let columns = [
                        Column::new("Planet", Size::Fill(1)),
                        Column::new("Across (km)", Size::Cells(14)).right(),
                        Column::new("Day (hours)", Size::Cells(14)).right(),
                        Column::new("Year (days)", Size::Cells(14)).right(),
                        Column::new("From Sun (Mkm)", Size::Cells(17)).right(),
                    ];
                    let order = &self.order;
                    let response = ui.table(
                        main.take_top(rows),
                        "facts",
                        &columns,
                        PLANETS.len(),
                        &mut self.table,
                        |row, column| {
                            let planet = &PLANETS[order[row]];
                            match column {
                                0 => planet.name.to_string(),
                                1 => grouped(planet.across),
                                2 => grouped(planet.day),
                                3 => grouped(planet.year),
                                _ => grouped(planet.away),
                            }
                        },
                    );
                    if response.sorted
                        && let Some((by, descending)) = self.table.sort
                    {
                        // The table only says what was asked for; putting the rows in order is
                        // done here.
                        let key = |index: usize| -> f32 {
                            let planet = &PLANETS[index];
                            [0.0, planet.across, planet.day, planet.year, planet.away][by.min(4)]
                        };
                        self.order.sort_by(|&a, &b| {
                            let order = if by == 0 {
                                PLANETS[a].name.cmp(PLANETS[b].name)
                            } else {
                                key(a).total_cmp(&key(b))
                            };
                            if descending { order.reverse() } else { order }
                        });
                        self.choose(self.planet);
                    } else if response.changed {
                        self.choose(self.order[self.table.selected]);
                    }
                    main.take_top(1);
                    let inside = ui.panel(main, name);
                    ui.text_view(inside.inset_by(1, 0), "about", about, &mut self.about);
                }
                2 => {
                    let [left, right] = main.columns([Size::Fill(1), Size::Fill(1)]);
                    let mut left = ui.panel(left, "How wide each planet is");
                    let note = left.take_bottom(1);
                    let bars: Vec<(&str, f32)> = PLANETS
                        .iter()
                        .map(|planet| (&planet.name[..3], planet.across))
                        .collect();
                    match ui.bar_chart(left, &bars, theme.accent) {
                        Some(over) => ui.label(
                            note,
                            &format!(
                                "{}: {} km",
                                PLANETS[over].name,
                                grouped(PLANETS[over].across)
                            ),
                        ),
                        None => ui.hint(note, "Point at a bar"),
                    }
                    let [upper, lower] = right.rows([Size::Fill(3), Size::Fill(2)]);
                    let inside = ui.panel(upper, "Two waves, drawn as they happen");
                    ui.line_chart(
                        inside,
                        &[
                            Series::new("the turn", &self.wave, theme.accent),
                            Series::new("half as fast", &self.other, theme.focus),
                        ],
                    );
                    let mut inside = ui.panel(lower, name);
                    let [first, second] =
                        inside.take_top(1).columns([Size::Fill(1), Size::Fill(1)]);
                    ui.hint(first, "A day lasts");
                    ui.hint(second, "The last few seconds");
                    let [first, second] = inside.columns([Size::Fill(1), Size::Fill(1)]);
                    ui.big_text(
                        first,
                        &format!("{}h", grouped(day)),
                        theme.text,
                        Align::Left,
                    );
                    let recent: Vec<f32> = self.wave.iter().map(|value| value + 1.0).collect();
                    ui.sparkline(second, &recent, theme.accent);
                }
                3 => self.notes(ui, main),
                _ => self.settings(ui, main),
            }
        });

        ui.fill(status, theme.panel);
        let mut status = status.inset_by(1, 0);
        if ui.button(status.take_right(8), "Quit").clicked {
            self.quitting = true;
        }
        status.take_right(1);
        ui.progress(
            status.take_right(12).inset_by(1, 0),
            (self.turned / std::f32::consts::TAU) % 1.0,
        );
        ui.hint(
            status,
            &format!(
                "{name}: {} km across, a year of {} days, {} million km out",
                grouped(across),
                grouped(year),
                grouped(away)
            ),
        );

        // A drawer of details that slides in from the right, lands with a bounce, and leaves
        // the same way. It is made for as long as any of it is on the screen.
        if self.drawer || self.drawer_showing {
            let mut spot = body;
            let spot = spot.take_right(36.min(body.width));
            let motion = match self.motion {
                0 => Motion::none(),
                1 => Motion::slide(Side::Right).with_fade(),
                _ => Motion::bounce(Side::Right).with_fade(),
            };
            let open = self.drawer;
            let shown = ui.overlay(spot, false, |ui| {
                ui.animated("drawer", open, motion, spot, |ui| {
                    let mut inside = ui.panel(spot, name).inset_by(1, 0);
                    let close = inside.take_bottom(1);
                    inside.take_bottom(1);
                    inside.take_top(1);
                    let used = ui.paragraph(inside, about);
                    inside.take_top(used + 1);
                    for (label, value) in [
                        ("Across", format!("{} km", grouped(across))),
                        ("Day", format!("{} hours", grouped(day))),
                        ("Year", format!("{} days", grouped(year))),
                        ("From the Sun", format!("{} million km", grouped(away))),
                    ] {
                        ui.option_row(inside.take_top(1), label, &value, false);
                    }
                    ui.button(close.centered(12, 1), "Close").clicked
                })
            });
            self.drawer_showing = shown.is_some();
            if shown == Some(true) {
                self.drawer = false;
            }
        }

        // Things on top of everything else.
        if self.about_open {
            let close = ui.modal("About", (46, 9), |ui, inside| {
                let mut inside = inside.inset_by(1, 0);
                let button = inside.take_bottom(1);
                inside.take_top(1);
                ui.paragraph(
                    inside,
                    "Every widget of trend-ui in one program. The planet is drawn straight \
                     into pixels, sixty to a second if you like, in the same layout as the rest.",
                );
                ui.button(button.centered(12, 1), "Close").clicked || ui.pressed(Key::Esc)
            });
            if close {
                self.about_open = false;
            }
        }
        if let Some(index) = self.deleting {
            let title = self.notes.get(index).map_or("", |note| note.0.as_str());
            let question = format!("Delete the note \"{title}\"?");
            match ui.dialog("Delete", &question, &["Delete", "Keep"]) {
                Some(0) => {
                    if index < self.notes.len() {
                        self.notes.remove(index);
                    }
                    self.deleting = None;
                    ui.toast("Note deleted");
                }
                Some(_) => self.deleting = None,
                None => {}
            }
        }
        if self.quitting {
            match ui.dialog("Quit", "Leave the gallery?", &["Quit", "Stay"]) {
                Some(0) => return Flow::Quit,
                Some(_) => self.quitting = false,
                None => {}
            }
        }
        if ui.shortcut(Key::Char('q')) {
            return Flow::Quit;
        }
        if ui.pressed(Key::Esc) {
            self.quitting = true;
        }
        Flow::Continue
    }

    fn notes<E: trend::CellEncoder>(&mut self, ui: &mut Ui<'_, E>, area: Rect) {
        let [mut write, saved] = area.columns([Size::Fill(1), Size::Fill(1)]);
        write.take_right(1);
        ui.hint(write.take_top(1), "Title");
        if std::mem::take(&mut self.writing) {
            ui.focus_next();
        }
        let title = ui.text_field(
            write.take_top(1),
            "title",
            &mut self.title,
            "What it is about",
        );
        write.take_top(1);
        ui.hint(write.take_top(1), "Note (Enter starts a new line)");
        let mut buttons = write.take_bottom(1);
        write.take_bottom(1);
        ui.text_area(write, "body", &mut self.body);
        let save = ui.button(buttons.take_left(10), "Save").clicked || title.submitted;
        buttons.take_left(1);
        if ui.button(buttons.take_left(10), "Clear").clicked {
            self.title.clear();
            self.body.clear();
        }
        if save {
            if self.title.text.trim().is_empty() {
                ui.toast("Give the note a title first");
            } else {
                self.notes.insert(
                    0,
                    (self.title.text.trim().to_string(), self.body.text.clone()),
                );
                self.title.clear();
                self.body.clear();
                ui.toast("Note saved");
            }
        }

        let inside = ui.panel(saved, "Saved");
        if self.notes.is_empty() {
            ui.hint(inside.inset_by(1, 0), "Nothing yet.");
            return;
        }
        // Three rows a note: its title with a button, its first line, and a gap.
        let tall = self.notes.len() as u16 * 3;
        let notes = &self.notes;
        let delete = ui.scroll_area(inside, tall, &mut self.notes_scroll, |ui, inside| {
            let mut delete = None;
            for (index, (title, body)) in notes.iter().enumerate() {
                let mut row = inside.row(index as u16 * 3).inset_by(1, 0);
                if ui.button(row.take_right(8), "Delete").clicked {
                    delete = Some(index);
                }
                ui.heading(row, title);
                ui.hint(
                    inside.row(index as u16 * 3 + 1).inset_by(1, 0),
                    body.lines().next().unwrap_or(""),
                );
            }
            delete
        });
        if delete.is_some() {
            self.deleting = delete;
        }
    }

    fn settings<E: trend::CellEncoder>(&mut self, ui: &mut Ui<'_, E>, area: Rect) {
        let [mut left, mut right] = area.columns([Size::Fill(1), Size::Fill(1)]);
        left.take_right(2);
        ui.heading(left.take_top(1), "Theme");
        let before = (self.light_theme, self.accent.selected);
        let [dark, light] = left.take_top(1).columns([Size::Cells(12), Size::Cells(12)]);
        ui.radio(dark, "Dark", &mut self.light_theme, 0);
        ui.radio(light, "Light", &mut self.light_theme, 1);
        left.take_top(1);
        ui.heading(left.take_top(1), "Accent");
        // A grid whose cells are drawn here: a swatch of colour each.
        ui.grid(
            left.take_top(4),
            "accent",
            ACCENTS.len(),
            (6, 2),
            &mut self.accent,
            |ui, index, spot, _| {
                let (red, green, blue) = ACCENTS[index];
                ui.fill(
                    Rect::new(spot.x, spot.y, spot.width, 1),
                    Color::rgb(red, green, blue),
                );
            },
        );
        if before != (self.light_theme, self.accent.selected) {
            ui.set_theme(self.theme());
        }
        left.take_top(1);
        // For a terminal zoomed far out: each cell of the interface takes several of the
        // terminal's, and its text is drawn as pixels.
        ui.heading(left.take_top(1), "Size");
        let before = self.large;
        let [normal, large] = left.take_top(1).columns([Size::Cells(12), Size::Cells(12)]);
        ui.radio(normal, "Normal", &mut self.large, 0);
        ui.radio(large, "Large", &mut self.large, 1);
        if before != self.large {
            let scale = if self.large == 1 {
                trend_ui::readable_scale(ui.spec())
            } else {
                1
            };
            ui.set_scale(scale);
        }
        left.take_top(1);
        // How menus, dialogs and messages arrive, and the drawer and the pages here.
        ui.heading(left.take_top(1), "Motion");
        let before = self.motion;
        let [off, gentle, lively] =
            left.take_top(1)
                .columns([Size::Cells(9), Size::Cells(12), Size::Cells(12)]);
        ui.radio(off, "Off", &mut self.motion, 0);
        ui.radio(gentle, "Gentle", &mut self.motion, 1);
        ui.radio(lively, "Bounce", &mut self.motion, 2);
        if before != self.motion {
            ui.set_theme(self.theme());
        }

        ui.heading(right.take_top(1), "Switching things off");
        ui.checkbox(right.take_top(1), "Lock what is below", &mut self.locked);
        right.take_top(1);
        ui.disabled(self.locked, |ui| {
            let [label, bar] = right.take_top(1).columns([Size::Cells(8), Size::Fill(1)]);
            ui.label(label, "Volume");
            ui.slider(bar, "volume", &mut self.volume);
            right.take_top(1);
            if ui
                .button(right.take_top(1).centered(18, 1), "Say hello")
                .clicked
            {
                ui.toast("Hello!");
            }
        });
        right.take_top(1);
        ui.heading(right.take_top(1), "Showing work");
        ui.spinner(right.take_top(1), "Still turning");
        let mut row = right.take_top(1);
        ui.label(row.take_left(8), "Volume");
        // The bar eases to the volume instead of jumping to it.
        let shown = ui.animate("volume shown", self.volume, 250, Ease::Out);
        ui.progress(row, shown);
        right.take_top(1);
        if ui
            .button(right.take_top(1).centered(18, 1), "Details drawer")
            .clicked
        {
            self.drawer = !self.drawer;
        }
    }
}

fn main() -> Result<(), AppError> {
    let mut gallery = Gallery::new();
    App::new()
        .title("trend-ui gallery")
        .theme(gallery.theme())
        .encoder(Sextant)
        .run(|ui| gallery.frame(ui))
}
