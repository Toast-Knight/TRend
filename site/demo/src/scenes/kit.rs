//! The interface kit: a small app made of `trend-ui` widgets, every one of them live, with a
//! preview that shows what the controls do.

use trend::Color;
use trend::text::TextStyle;
use trend_ui::{
    Align, Column, ListState, Menu, Rect, Series, Size, TableState, TextState, TreeNode, TreeState,
    Ui,
};

use super::{Scene, chance};
use crate::Dyn;

const TABS: [&str; 6] = ["Controls", "Planets", "Table", "Files", "Charts", "Notes"];

/// The accents the whole app can be switched to, and their names.
const ACCENTS: [(&str, Color); 5] = [
    ("Cyan", Color::rgb(95, 215, 255)),
    ("Pink", Color::rgb(255, 0, 95)),
    ("Amber", Color::rgb(255, 175, 0)),
    ("Green", Color::rgb(95, 255, 135)),
    ("Violet", Color::rgb(175, 135, 255)),
];

const MODES: [&str; 3] = ["Calm", "Busy", "Wild"];
const SIZES: [&str; 3] = ["Small", "Medium", "Large"];

/// Each planet: name, colour, one fact, distance from the sun (AU), length of a day (hours),
/// moons, and whether it has rings.
struct Planet {
    name: &'static str,
    color: [u8; 3],
    fact: &'static str,
    distance: f32,
    day: f32,
    moons: u32,
    rings: bool,
}

const PLANETS: [Planet; 8] = [
    Planet {
        name: "Mercury",
        color: [170, 160, 150],
        fact: "A year of 88 days.",
        distance: 0.39,
        day: 4222.6,
        moons: 0,
        rings: false,
    },
    Planet {
        name: "Venus",
        color: [230, 190, 120],
        fact: "The hottest planet.",
        distance: 0.72,
        day: 2802.0,
        moons: 0,
        rings: false,
    },
    Planet {
        name: "Earth",
        color: [70, 130, 220],
        fact: "Home, mostly water.",
        distance: 1.0,
        day: 24.0,
        moons: 1,
        rings: false,
    },
    Planet {
        name: "Mars",
        color: [210, 100, 60],
        fact: "Red with iron dust.",
        distance: 1.52,
        day: 24.7,
        moons: 2,
        rings: false,
    },
    Planet {
        name: "Jupiter",
        color: [210, 170, 130],
        fact: "Bigger than all the rest together.",
        distance: 5.2,
        day: 9.9,
        moons: 95,
        rings: true,
    },
    Planet {
        name: "Saturn",
        color: [230, 210, 150],
        fact: "Rings of ice and rock.",
        distance: 9.54,
        day: 10.7,
        moons: 146,
        rings: true,
    },
    Planet {
        name: "Uranus",
        color: [150, 220, 230],
        fact: "Turns on its side.",
        distance: 19.2,
        day: 17.2,
        moons: 28,
        rings: true,
    },
    Planet {
        name: "Neptune",
        color: [70, 100, 230],
        fact: "The windiest planet.",
        distance: 30.1,
        day: 16.1,
        moons: 16,
        rings: true,
    },
];

/// A pretend project, as (name, depth, folder, what it is).
const FILES: [(&str, u16, bool, &str); 14] = [
    ("trend", 0, true, "The library: pixels into terminal cells."),
    (
        "src",
        1,
        true,
        "The core: frames, encoders, presenters and painting cells back into pixels.",
    ),
    (
        "lib.rs",
        2,
        false,
        "Where everything the crate offers is gathered and named.",
    ),
    (
        "terminal.rs",
        2,
        false,
        "Writes only the cells that changed, in as few bytes as it can.",
    ),
    (
        "paint.rs",
        2,
        false,
        "Turns cells back into a picture: blocks as shapes, letters by a font.",
    ),
    (
        "adapters",
        1,
        true,
        "The optional crates, each its own package on crates.io.",
    ),
    (
        "ui",
        2,
        true,
        "This interface kit: widgets drawn in cells, made anew every frame.",
    ),
    (
        "motion.rs",
        3,
        false,
        "Slides, fades and bounces, remembered by name between frames.",
    ),
    (
        "text",
        2,
        true,
        "Text in pixels: a pixel font, and any TrueType or OpenType font.",
    ),
    (
        "3d",
        2,
        true,
        "A software renderer with physically based light.",
    ),
    (
        "site",
        1,
        true,
        "The page you are on, built for WebAssembly.",
    ),
    ("studio.js", 2, false, "The ASCII Studio's controls."),
    ("README.md", 1, false, "Where to start."),
    (
        "Cargo.toml",
        1,
        false,
        "The crates and how they fit together.",
    ),
];

/// A ball of `color` in the middle of `pixels`, lit from the upper left, with bands that
/// drift by, and rings round it if it has them.
fn planet(pixels: &mut trend::PixelViewMut<'_>, color: [u8; 3], rings: bool, seconds: f32) {
    pixels.clear([0, 0, 0, 255]);
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    let radius = (width.min(height) * if rings { 0.3 } else { 0.42 }).max(2.0);
    let (cx, cy) = (width / 2.0, height / 2.0);
    // A few stars behind it.
    for star in 0..60_u32 {
        let (x, y) = (chance(star, 1) * width, chance(star, 2) * height);
        let glow = (120.0 + 120.0 * (seconds * 1.5 + star as f32).sin().abs()) as u8;
        pixels.set(x as i32, y as i32, [glow, glow, glow, 255]);
    }
    for y in 0..pixels.height() {
        for x in 0..pixels.width() {
            let (dx, dy) = ((x as f32 - cx) / radius, (y as f32 - cy) / radius);
            // The rings: a tilted flat ellipse, behind the ball at the top and in front below.
            let (rx, ry) = (dx / 2.2, (dy - dx * 0.18) / 0.55);
            let ring = (rx * rx + ry * ry).sqrt();
            let on_ring = rings && (0.62..0.98).contains(&ring) && ((ring * 30.0).sin() > -0.4);
            let d2 = dx * dx + dy * dy;
            let ball = d2 <= 1.0;
            let ring_in_front = on_ring && (!ball || dy - dx * 0.18 > 0.0);
            if ring_in_front {
                let shade = 0.55 + 0.35 * (ring * 17.0).cos();
                let tint = |channel: u8| (f32::from(channel) * shade + 30.0).min(255.0) as u8;
                pixels.set(
                    x as i32,
                    y as i32,
                    [tint(color[0]), tint(color[1]), tint(color[2]), 255],
                );
                continue;
            }
            if !ball {
                continue;
            }
            let dz = (1.0 - d2).sqrt();
            let light = (-0.5 * dx - 0.5 * dy + 0.7 * dz).max(0.0) * 0.9 + 0.1;
            let band = 0.88 + 0.12 * ((dy * 9.0 + seconds * 0.3 + dx * 0.5).sin());
            let shade = |channel: u8| (f32::from(channel) * light * band).min(255.0) as u8;
            pixels.set(
                x as i32,
                y as i32,
                [shade(color[0]), shade(color[1]), shade(color[2]), 255],
            );
        }
    }
}

pub struct Kit {
    tab: usize,
    sound: bool,
    sparkles: bool,
    volume: f32,
    copies: i64,
    size: usize,
    accent: usize,
    mode: usize,
    name: TextState,
    notes: TextState,
    planets: ListState,
    table: TableState,
    files: TreeState,
    dialog: bool,
    /// When a pretend download began, while it runs.
    download: Option<f32>,
    /// The volume over the last few seconds, for its chart.
    history: Vec<f32>,
    last_sample: f32,
    /// What was done, newest last, and what the settings were last frame to notice changes.
    log: Vec<String>,
    last: Option<String>,
}

impl Default for Kit {
    fn default() -> Self {
        Self {
            tab: 0,
            sound: true,
            sparkles: true,
            volume: 0.6,
            copies: 3,
            size: 1,
            accent: 0,
            mode: 1,
            name: TextState::new("Ada"),
            notes: TextState::new(
                "Notes are a text area: type, select with Shift and the arrows,\ncopy and paste, and it wraps and scrolls.\n\nEverything in this app is drawn in cells by trend-ui,\nmade anew every frame.",
            ),
            planets: ListState::default(),
            table: TableState::default(),
            files: TreeState::default(),
            dialog: false,
            download: None,
            history: vec![0.6; 80],
            last_sample: 0.0,
            log: vec!["Opened the app".to_owned()],
            last: None,
        }
    }
}

impl Kit {
    /// How fast the moving parts go, from the mode.
    fn speed(&self) -> f32 {
        [0.5, 1.0, 2.2][self.mode]
    }

    /// Notes what changed since the last frame in the activity log.
    fn notice(&mut self) {
        let now = [
            format!("Sound {}", if self.sound { "on" } else { "off" }),
            format!("Sparkles {}", if self.sparkles { "on" } else { "off" }),
            format!("Volume {}%", (self.volume * 100.0).round()),
            format!("Copies: {}", self.copies),
            format!("Mode: {}", MODES[self.mode]),
            format!("Name: {}", self.name.text.trim()),
            format!("Accent: {}", ACCENTS[self.accent].0),
            format!("Size: {}", SIZES[self.size]),
            format!("Tab: {}", TABS[self.tab]),
        ]
        .join("\n");
        if let Some(last) = &self.last {
            for (before, after) in last.lines().zip(now.lines()) {
                if before != after {
                    // A slider being dragged changes every frame: one line for the drag.
                    let kind = after.split([' ', ':']).next().unwrap_or("");
                    if self.log.last().is_some_and(|line| line.starts_with(kind)) {
                        self.log.pop();
                    }
                    self.log.push(after.to_owned());
                }
            }
            if self.log.len() > 40 {
                self.log.drain(..self.log.len() - 40);
            }
        }
        self.last = Some(now);
    }

    fn controls(&mut self, ui: &mut Ui<'_, Dyn>, mut body: Rect, seconds: f32) {
        let theme = *ui.theme();
        // On a narrow screen, the settings and the fields only: no preview, nothing underneath.
        let narrow = body.width < 90;
        let upper = if narrow {
            body.take_top(body.height)
        } else {
            body.take_top(22.min(body.height * 3 / 5))
        };
        body.take_top(1);
        let [mut settings, mut you, preview] = if narrow {
            let [settings, you] = upper.columns([Size::Fill(1), Size::Fill(1)]);
            [settings, you, Rect::new(upper.x, upper.y, 0, 0)]
        } else {
            upper.columns([Size::Fill(1), Size::Fill(1), Size::Fill(1)])
        };
        settings.take_right(2);
        you.take_right(2);

        // [snippet:kit]
        // Each widget draws itself and says at once what was done with it.
        ui.heading(settings.take_top(1), "Settings");
        settings.take_top(1);
        ui.checkbox(settings.take_top(1), "Sound", &mut self.sound);
        ui.toggle(settings.take_top(1), "Sparkles", &mut self.sparkles);
        settings.take_top(1);
        ui.label(settings.take_top(1), "Volume");
        ui.slider(settings.take_top(1), "volume", &mut self.volume);
        settings.take_top(1);
        ui.label(settings.take_top(1), "Copies");
        ui.stepper(settings.take_top(1), "copies", &mut self.copies, 1, 9);
        settings.take_top(1);
        ui.label(settings.take_top(1), "Mode");
        for (option, mode) in MODES.iter().enumerate() {
            ui.radio(settings.take_top(1), mode, &mut self.mode, option);
        }
        // [/snippet]

        ui.heading(you.take_top(1), "You");
        you.take_top(1);
        ui.label(you.take_top(1), "Your name");
        ui.text_field(you.take_top(1), "name", &mut self.name, "Type here");
        you.take_top(1);
        ui.label(you.take_top(1), "Accent");
        let accents: Vec<&str> = ACCENTS.iter().map(|(name, _)| *name).collect();
        if ui
            .select(you.take_top(1), "accent", &accents, &mut self.accent)
            .changed
        {
            ui.toast(format!("Accent: {}", ACCENTS[self.accent].0));
        }
        you.take_top(1);
        ui.label(you.take_top(1), "Size");
        ui.select(you.take_top(1), "size", &SIZES, &mut self.size);
        you.take_top(1);
        let mut buttons = you.take_top(1);
        let hello = buttons.take_left(15);
        buttons.take_left(1);
        let fetch = buttons.take_left(15);
        if ui.button(hello, "Say hello").clicked {
            self.dialog = true;
        }
        ui.tooltip(hello, "Opens a dialog");
        let running = self.download.is_some();
        if ui
            .button(fetch, if running { "Cancel" } else { "Download" })
            .clicked
        {
            self.download = if running { None } else { Some(seconds) };
        }
        ui.tooltip(fetch, "A pretend download, with a progress bar");
        you.take_top(1);
        if let Some(started) = self.download {
            let done = ((seconds - started) * 0.25 * self.speed()).min(1.0);
            let mut line = you.take_top(1);
            ui.spinner(line.take_left(14), "Fetching");
            ui.hint(line, &format!("{:>3}%", (done * 100.0) as u32));
            ui.progress(you.take_top(1), done);
            if done >= 1.0 {
                self.download = None;
                ui.toast("Downloaded trend-0.1.2.crate");
            }
        } else {
            ui.hint(you.take_top(1), "Download shows a spinner");
            ui.hint(you.take_top(1), "and a progress bar.");
        }

        // The preview: everything set on the left, shown.
        if narrow {
            return;
        }
        let inner = ui.panel(preview, " Preview ");
        let name = self.name.text.trim();
        let name = if name.is_empty() { "?" } else { name };
        let tall = [3, 5, 7][self.size].min(inner.height.saturating_sub(4));
        let mut room = inner;
        let big = room.take_top(tall);
        if self.sparkles {
            let tick = (seconds * 6.0 * self.speed()) as u32;
            for row in 0..inner.height {
                for column in 0..inner.width {
                    let roll = chance(
                        u32::from(column) * 977 + u32::from(row),
                        tick / 3 + u32::from(column),
                    );
                    if roll > 0.035 {
                        continue;
                    }
                    let glyph = ["*", "+", "·", "✦"][(roll * 114.0) as usize % 4];
                    let ink = if roll < 0.012 {
                        Color::rgb(255, 215, 0)
                    } else {
                        theme.accent
                    };
                    ui.text(
                        Rect::new(inner.x + column, inner.y + row, 1, 1),
                        glyph,
                        TextStyle::new(ink),
                    );
                }
            }
        }
        ui.big_text(big, name, theme.accent, Align::Center);
        room.take_top(1);
        let hearts = "♥ ".repeat(self.copies.clamp(1, 9) as usize);
        ui.text_aligned(
            room.take_top(1),
            hearts.trim_end(),
            TextStyle::new(Color::rgb(255, 0, 95)),
            Align::Center,
        );
        room.take_top(1);
        let mut level = room.take_top(1).inset_by(1, 0);
        if self.sound {
            ui.text(level.take_left(4), "♪", TextStyle::new(theme.muted));
            let wobble = 0.85 + 0.15 * (seconds * 5.0 * self.speed()).sin();
            ui.progress(level, self.volume * wobble);
        } else {
            ui.hint(level, "Sound is off");
        }
        let foot = room.take_bottom(1);
        ui.text_aligned(
            foot,
            &format!(
                "{} // {} // {}",
                MODES[self.mode], SIZES[self.size], ACCENTS[self.accent].0
            ),
            TextStyle::new(theme.muted),
            Align::Center,
        );

        // Underneath: what has been done, and the volume over the last few seconds.
        if body.height < 4 {
            return;
        }
        let [activity, signal] = body.columns([Size::Fill(1), Size::Fill(2)]);
        let mut lines = ui.panel(activity, " Activity ");
        let shown = usize::from(lines.height);
        for (age, line) in self.log.iter().rev().take(shown).enumerate() {
            let ink = if age == 0 { theme.accent } else { theme.muted };
            ui.text(lines.take_top(1), &format!("> {line}"), TextStyle::new(ink));
        }
        let chart = ui.panel(signal, " Volume, last eight seconds ");
        let pace = seconds * 2.0 * self.speed();
        let wave: Vec<f32> = (0..80)
            .map(|step| 0.5 + 0.5 * (pace + step as f32 * 0.2).sin() * self.volume)
            .collect();
        ui.line_chart(
            chart,
            &[
                Series::new("volume", &self.history, theme.accent),
                Series::new("wave", &wave, Color::rgb(255, 0, 95)),
            ],
        );
    }

    fn planets(&mut self, ui: &mut Ui<'_, Dyn>, mut body: Rect, seconds: f32) {
        let names: Vec<&str> = PLANETS.iter().map(|planet| planet.name).collect();
        let list = body.take_left(18.min(body.width / 3));
        let response = ui.list(list, "planets", &names, &mut self.planets);
        if let Some(chosen) = response.activated {
            ui.toast(format!("Off to {}", names[chosen]));
        }
        body.take_left(2);
        let planet = &PLANETS[self.planets.selected.min(7)];
        ui.heading(body.take_top(1), planet.name);
        ui.hint(body.take_top(1), planet.fact);
        ui.label(
            body.take_top(1),
            &format!(
                "{:.2} AU from the sun // a day of {} h // {} moon{}",
                planet.distance,
                planet.day,
                planet.moons,
                if planet.moons == 1 { "" } else { "s" },
            ),
        );
        body.take_top(1);
        // A picture beside the widgets: the planet, lit from the left.
        let (color, rings) = (planet.color, planet.rings);
        ui.picture(body, |mut pixels| {
            planet_picture(&mut pixels, color, rings, seconds)
        });
    }

    fn table(&mut self, ui: &mut Ui<'_, Dyn>, mut body: Rect, seconds: f32) {
        ui.hint(
            body.take_top(1),
            "Click a heading to sort by it, again to turn the order round. Enter opens a planet.",
        );
        body.take_top(1);
        let columns = [
            Column::new("Planet", Size::Fill(2)),
            Column::new("From the sun (AU)", Size::Fill(2)).right(),
            Column::new("Day (h)", Size::Fill(1)).right(),
            Column::new("Moons", Size::Fill(1)).right(),
            Column::new("Rings", Size::Fill(1)).centered(),
        ];
        // The table only shows which heading was clicked; the order is ours to make.
        let mut order: Vec<usize> = (0..PLANETS.len()).collect();
        if let Some((column, largest_first)) = self.table.sort {
            order.sort_by(|&a, &b| {
                let (a, b) = (&PLANETS[a], &PLANETS[b]);
                let ordering = match column {
                    0 => a.name.cmp(b.name),
                    1 => a.distance.total_cmp(&b.distance),
                    2 => a.day.total_cmp(&b.day),
                    3 => a.moons.cmp(&b.moons),
                    _ => a.rings.cmp(&b.rings),
                };
                if largest_first {
                    ordering.reverse()
                } else {
                    ordering
                }
            });
        }
        // The table as tall as its rows, and the planets going round underneath.
        let rows = body.take_top((PLANETS.len() as u16 + 2).min(body.height));
        let response = ui.table(
            rows,
            "planets-table",
            &columns,
            order.len(),
            &mut self.table,
            |row, column| {
                let planet = &PLANETS[order[row]];
                match column {
                    0 => planet.name.to_owned(),
                    1 => format!("{:.2}", planet.distance),
                    2 => format!("{:.1}", planet.day),
                    3 => planet.moons.to_string(),
                    _ => if planet.rings { "yes" } else { "·" }.to_owned(),
                }
            },
        );
        if let Some(row) = response.activated {
            self.planets.selected = order[row];
            self.tab = 1;
        }
        let picked = order[self.table.selected.min(order.len() - 1)];
        body.take_top(1);
        if body.height >= 4 {
            let label = body.take_top(1);
            ui.hint(
                label,
                &format!(
                    "{} goes round the sun once every {:.1} years (orbits drawn to scale by the square root of distance)",
                    PLANETS[picked].name,
                    PLANETS[picked].distance.powf(1.5)
                ),
            );
            ui.picture(body, |mut pixels| orbits(&mut pixels, picked, seconds));
        }
    }

    fn files(&mut self, ui: &mut Ui<'_, Dyn>, mut body: Rect) {
        let nodes: Vec<TreeNode<'_>> = FILES
            .iter()
            .map(|&(name, depth, folder, _)| {
                if folder {
                    TreeNode::branch(name, depth)
                } else {
                    TreeNode::leaf(name, depth)
                }
            })
            .collect();
        // Where the selected file is: its folders, walking back up.
        let chosen = self.files.selected.min(FILES.len() - 1);
        let mut path = vec![FILES[chosen].0];
        let mut depth = FILES[chosen].1;
        for &(name, above, _, _) in FILES[..chosen].iter().rev() {
            if above < depth {
                path.push(name);
                depth = above;
            }
        }
        path.reverse();
        ui.breadcrumbs(body.take_top(1), &path);
        body.take_top(1);
        let tree = body.take_left(26.min(body.width / 2));
        let response = ui.tree(tree, "files", &nodes, &mut self.files);
        if let Some(opened) = response.activated {
            ui.toast(format!("Opened {}", FILES[opened].0));
        }
        body.take_left(2);
        let (name, _, folder, about) = FILES[chosen];
        ui.heading(body.take_top(1), name);
        ui.hint(body.take_top(1), if folder { "Folder" } else { "File" });
        body.take_top(1);
        let used = ui.paragraph(body, about);
        body.take_top(used + 1);
        // What is inside: the files in a folder, or the start of a file.
        if body.height < 3 {
            return;
        }
        let inside = ui.panel(body, if folder { " Inside " } else { " Preview " });
        let lines: Vec<String> = if folder {
            let depth = FILES[chosen].1;
            FILES[chosen + 1..]
                .iter()
                .take_while(|entry| entry.1 > depth)
                .filter(|entry| entry.1 == depth + 1)
                .map(|&(name, _, folder, _)| {
                    if folder {
                        format!("▸ {name}/")
                    } else {
                        format!("  {name}")
                    }
                })
                .collect()
        } else {
            preview(name).lines().map(str::to_owned).collect()
        };
        for (index, line) in lines.iter().take(usize::from(inside.height)).enumerate() {
            let ink = if line.trim_start().starts_with("//") || line.trim_start().starts_with('#') {
                Color::rgb(110, 116, 126)
            } else if folder {
                ui.theme().text
            } else {
                Color::rgb(255, 214, 120)
            };
            ui.text(inside.row(index as u16), line, TextStyle::new(ink));
        }
    }

    fn charts(&mut self, ui: &mut Ui<'_, Dyn>, mut body: Rect, seconds: f32) {
        let theme = *ui.theme();
        let pace = seconds * 2.0 * self.speed();
        let wave: Vec<f32> = (0..64)
            .map(|step| (pace + step as f32 * 0.22).sin() * self.volume)
            .collect();
        let echo: Vec<f32> = (0..64)
            .map(|step| (pace * 0.7 + step as f32 * 0.13).cos() * 0.5 * self.volume)
            .collect();
        let top = body.take_top(body.height / 2);
        ui.line_chart(
            top,
            &[
                Series::new("wave", &wave, theme.accent),
                Series::new("echo", &echo, Color::rgb(255, 0, 95)),
            ],
        );
        body.take_top(1);
        ui.hint(body.take_top(1), "Moons per planet (click a bar)");
        let bars: Vec<(&str, f32)> = PLANETS
            .iter()
            .map(|planet| (planet.name, (planet.moons as f32 + 1.0).ln()))
            .collect();
        if let Some(bar) = ui.bar_chart(body, &bars, Color::rgb(255, 175, 0)) {
            ui.toast(format!(
                "{}: {} moons",
                PLANETS[bar].name, PLANETS[bar].moons
            ));
        }
    }
}

/// The start of a pretend file, for the files page.
fn preview(name: &str) -> &'static str {
    match name {
        "lib.rs" => {
            "//! TRend: pixels into terminal cells.\npub mod paint;\npub use encode::{Braille, HalfBlock, Quadrant, Sextant};\npub use terminal::{AnsiPresenter, ansi_text, plain_text};"
        }
        "terminal.rs" => {
            "/// Writes only the cells that changed since the last frame.\npub fn render(&mut self, cells: CellView<'_>) -> io::Result<()> {\n    let changed = self.diff(cells);\n    self.write_runs(changed)\n}"
        }
        "paint.rs" => {
            "/// Paints cells back into pixels.\npub fn paint_cells(cells: CellView<'_>, paint: &CellPaint,\n                   target: &mut PixelViewMut<'_>, letter: impl FnMut(..))"
        }
        "motion.rs" => {
            "/// Past the end, back out, in once more by less, then onto it.\npub const fn bounce(from: Side) -> Self {\n    Self { slide: Some(from), ease: Ease::Overshoot, .. }\n}"
        }
        "studio.js" => {
            "// The ASCII studio: an image editor inside TRend's page.\nasync function swap(opening) {\n  curtain.className = 'shift in';\n  ..."
        }
        "README.md" => {
            "# TRend\n\nPixels, 3D and interfaces in any terminal.\n\n    cargo add trend trend-term"
        }
        _ => {
            "[workspace]\nmembers = [\"adapters/*\", \"site/demo\"]\n\n[package]\nname = \"trend\"\nversion = \"0.1.2\""
        }
    }
}

/// The planets going round the sun, drawn from above, `picked` ringed.
fn orbits(pixels: &mut trend::PixelViewMut<'_>, picked: usize, seconds: f32) {
    pixels.clear([0, 0, 0, 255]);
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    let (cx, cy) = (width / 2.0, height / 2.0);
    // Wider than tall: the orbits are seen at a slant.
    let reach = (width / 2.0 - 4.0).min((height / 2.0 - 3.0) * 2.4);
    let largest = PLANETS[7].distance.sqrt();
    pixels.fill_circle(
        cx as i32,
        cy as i32,
        (reach * 0.035).max(2.0) as u32,
        [255, 200, 60, 255],
    );
    for (index, planet) in PLANETS.iter().enumerate() {
        let radius = planet.distance.sqrt() / largest * reach;
        let ring = if index == picked {
            [95, 215, 255, 255]
        } else {
            [40, 40, 40, 255]
        };
        let steps = (radius * 4.0).max(24.0) as u32;
        for step in 0..steps {
            let angle = step as f32 / steps as f32 * std::f32::consts::TAU;
            pixels.set(
                (cx + angle.cos() * radius) as i32,
                (cy + angle.sin() * radius / 2.4) as i32,
                ring,
            );
        }
        // Inner planets go round faster: a year is distance to the power 1.5.
        let angle = seconds * 0.6 / planet.distance.powf(1.5) + index as f32 * 1.3;
        let (x, y) = (cx + angle.cos() * radius, cy + angle.sin() * radius / 2.4);
        let size = if index == picked { 3 } else { 2 };
        let [red, green, blue] = planet.color;
        pixels.fill_circle(x as i32, y as i32, size, [red, green, blue, 255]);
    }
}

/// The planet picture, kept apart so the closure borrows nothing of the app.
fn planet_picture(pixels: &mut trend::PixelViewMut<'_>, color: [u8; 3], rings: bool, seconds: f32) {
    planet(pixels, color, rings, seconds);
}

impl Scene for Kit {
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        // The accent chosen in the app recolours the whole app.
        let mut theme = *ui.theme();
        theme.accent = ACCENTS[self.accent].1;
        if seconds - self.last_sample > 0.1 {
            self.last_sample = seconds;
            self.history.remove(0);
            let jitter = 0.12 * (seconds * 7.0 * self.speed()).sin()
                + 0.08 * (seconds * 2.3 * self.speed()).cos();
            self.history.push((self.volume + jitter).clamp(0.0, 1.0));
        }
        self.notice();
        ui.with_theme(&theme, |ui| {
            let mut area = ui.area();
            ui.fill(area, theme.background);
            let bar = area.take_top(1);
            let status = area.take_bottom(1);
            let menus = [
                Menu {
                    title: "File",
                    items: &["New", "Open…", "Save", "Quit"],
                },
                Menu {
                    title: "View",
                    items: &["Cyan", "Pink", "Amber", "Green", "Violet"],
                },
                Menu {
                    title: "Help",
                    items: &["About"],
                },
            ];
            if let Some((menu, item)) = ui.menu_bar(bar, &menus) {
                if menu == 1 {
                    self.accent = item;
                }
                ui.toast(format!(
                    "{} › {}",
                    menus[menu].title, menus[menu].items[item]
                ));
            }
            let mut body = area.inset(1);
            ui.tabs(body.take_top(1), &TABS, &mut self.tab);
            body.take_top(1);
            if let Some(item) = ui.context_menu(body, "app", &["Next tab", "Say hello", "Reset"]) {
                match item {
                    0 => self.tab = (self.tab + 1) % TABS.len(),
                    1 => self.dialog = true,
                    _ => *self = Self::default(),
                }
            }
            match self.tab {
                0 => self.controls(ui, body, seconds),
                1 => self.planets(ui, body, seconds),
                2 => self.table(ui, body, seconds),
                3 => self.files(ui, body),
                4 => self.charts(ui, body, seconds),
                _ => {
                    ui.hint(body.take_top(1), "A text area. Click in it and type.");
                    body.take_top(1);
                    ui.text_area(body, "notes", &mut self.notes);
                }
            }
            ui.fill(status, theme.panel);
            let mut status = status.inset_by(1, 0);
            let clock = status.take_right(22);
            ui.key_hints(
                status,
                &[
                    ("Tab", "next"),
                    ("Enter", "choose"),
                    ("Right-click", "menu"),
                    ("Esc", "close"),
                ],
            );
            ui.text_aligned(
                clock,
                &format!("{} // {}", TABS[self.tab], MODES[self.mode]),
                TextStyle::new(theme.muted),
                Align::Right,
            );
            if self.dialog {
                let name = self.name.text.trim();
                let message = format!("Hello, {}!", if name.is_empty() { "you" } else { name });
                if let Some(button) = ui.dialog("Hello", &message, &["Thanks", "Again"]) {
                    self.dialog = false;
                    if button == 1 {
                        ui.toast("Hello again!");
                    }
                }
            }
        });
    }
}
