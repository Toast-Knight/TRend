//! The interface kit: a small settings app made of `trend-ui` widgets, every one of them live.

use trend::Color;
use trend_ui::{ListState, Menu, Series, TextState, Ui};

use super::Scene;
use crate::Dyn;

const PLANETS: [&str; 8] = [
    "Mercury", "Venus", "Earth", "Mars", "Jupiter", "Saturn", "Uranus", "Neptune",
];

/// Each planet's name, colour and one fact. Enter or a double click in the list chooses.
const PLANET_FACTS: [(&str, [u8; 3], &str); 8] = [
    ("Mercury", [170, 160, 150], "A year of 88 days."),
    ("Venus", [230, 190, 120], "The hottest planet."),
    ("Earth", [70, 130, 220], "Home, mostly water."),
    ("Mars", [210, 100, 60], "Red with iron dust."),
    (
        "Jupiter",
        [210, 170, 130],
        "Bigger than all the rest together.",
    ),
    ("Saturn", [230, 210, 150], "Rings of ice and rock."),
    ("Uranus", [150, 220, 230], "Turns on its side."),
    ("Neptune", [70, 100, 230], "The windiest planet."),
];

/// A ball of `color` in the middle of `pixels`, lit from the upper left, with bands that
/// drift by.
fn planet(pixels: &mut trend::PixelViewMut<'_>, color: [u8; 3], seconds: f32) {
    pixels.clear([10, 12, 20, 255]);
    let (width, height) = (pixels.width() as f32, pixels.height() as f32);
    let radius = (width.min(height * 1.0) * 0.42).max(2.0);
    let (cx, cy) = (width / 2.0, height / 2.0);
    for y in 0..pixels.height() {
        for x in 0..pixels.width() {
            let (dx, dy) = ((x as f32 - cx) / radius, (y as f32 - cy) / radius);
            let d2 = dx * dx + dy * dy;
            if d2 > 1.0 {
                continue;
            }
            let dz = (1.0 - d2).sqrt();
            let light = (-0.5 * dx - 0.5 * dy + 0.7 * dz).max(0.0) * 0.9 + 0.1;
            let band = 0.9 + 0.1 * ((dy * 9.0 + seconds * 0.3 + dx * 0.5).sin());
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
    name: TextState,
    planets: ListState,
    dialog: bool,
}

impl Default for Kit {
    fn default() -> Self {
        Self {
            tab: 0,
            sound: true,
            sparkles: false,
            volume: 0.6,
            copies: 3,
            size: 1,
            name: TextState::new("Ada"),
            planets: ListState::default(),
            dialog: false,
        }
    }
}

impl Scene for Kit {
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let theme = *ui.theme();
        let mut area = ui.area();
        ui.fill(area, theme.background);
        // [snippet:kit]
        // A menu bar, tabs, and the page each tab shows. Every widget answers at once.
        let bar = area.take_top(1);
        let menus = [
            Menu {
                title: "File",
                items: &["New", "Open…", "Quit"],
            },
            Menu {
                title: "Help",
                items: &["About"],
            },
        ];
        if let Some((menu, item)) = ui.menu_bar(bar, &menus) {
            ui.toast(format!(
                "{} › {}",
                menus[menu].title, menus[menu].items[item]
            ));
        }
        let mut body = area.inset(1);
        ui.tabs(
            body.take_top(1),
            &["Controls", "List", "Charts"],
            &mut self.tab,
        );
        body.take_top(1);
        match self.tab {
            0 => {
                let mut left = body.take_left(body.width / 2);
                ui.checkbox(left.take_top(1), "Sound", &mut self.sound);
                ui.toggle(left.take_top(1), "Sparkles", &mut self.sparkles);
                left.take_top(1);
                ui.label(left.take_top(1), "Volume");
                ui.slider(left.take_top(1), "volume", &mut self.volume);
                left.take_top(1);
                ui.label(left.take_top(1), "Copies");
                ui.stepper(left.take_top(1), "copies", &mut self.copies, 1, 9);
                let mut right = body;
                ui.label(right.take_top(1), "Your name");
                ui.text_field(right.take_top(1), "name", &mut self.name, "Type here");
                right.take_top(1);
                ui.label(right.take_top(1), "Size");
                ui.select(
                    right.take_top(1),
                    "size",
                    &["Small", "Medium", "Large"],
                    &mut self.size,
                );
                right.take_top(1);
                if ui
                    .button(right.take_top(1).take_left(18), "Say hello")
                    .clicked
                {
                    self.dialog = true;
                }
            }
            1 => {
                let list = body.take_left(20.min(body.width / 3));
                let response = ui.list(list, "planets", &PLANETS, &mut self.planets);
                if let Some(chosen) = response.activated {
                    ui.toast(format!("Off to {}", PLANETS[chosen]));
                }
                body.take_left(2);
                let (name, color, fact) = PLANET_FACTS[self.planets.selected.min(7)];
                ui.heading(body.take_top(1), name);
                ui.hint(body.take_top(1), fact);
                // A picture beside the widgets: the planet, lit from the left.
                ui.picture(body, |mut pixels| planet(&mut pixels, color, seconds));
            }
            _ => {
                let wave: Vec<f32> = (0..48)
                    .map(|step| (seconds * 2.0 + step as f32 * 0.25).sin() * self.volume)
                    .collect();
                let half = body.take_top(body.height / 2);
                ui.line_chart(half, &[Series::new("wave", &wave, theme.accent)]);
                let bars: Vec<(&str, f32)> = PLANETS[..5]
                    .iter()
                    .enumerate()
                    .map(|(index, name)| (*name, 2.0 + (seconds + index as f32).sin()))
                    .collect();
                ui.bar_chart(body, &bars, Color::rgb(240, 170, 60));
            }
        }
        if self.dialog {
            let message = format!("Hello, {}!", self.name.text.trim());
            if ui.dialog("Hello", &message, &["Thanks", "Again"]).is_some() {
                self.dialog = false;
            }
        }
        // [/snippet]
    }
}
