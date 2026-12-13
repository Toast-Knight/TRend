//! The motion lab: pick how things arrive and leave, see one card, a list or a grid of tiles do
//! it, and watch the curve it follows.

use trend::Color;
use trend::text::TextStyle;
use trend_ui::{Align, Ease, Motion, Rect, Side, Ui};

use super::{Scene, palette};
use crate::Dyn;

const KINDS: [&str; 3] = ["Bounce", "Slide", "Fade"];
const SIDES: [&str; 4] = ["Left", "Right", "Top", "Bottom"];
const EASES: [&str; 6] = ["Overshoot", "Back", "Out", "In", "In and out", "Linear"];
const EASE_NAMES: [&str; 6] = ["Overshoot", "Back", "Out", "In", "InOut", "Linear"];
const TIMES: [u16; 4] = [300, 600, 900, 1500];
const TIME_LABELS: [&str; 4] = ["300 ms", "600 ms", "900 ms", "1500 ms"];
const SHOWS: [&str; 3] = ["One card", "A list", "A grid"];
const STAGGERS: [&str; 3] = ["None", "60 ms", "120 ms"];

/// What the list shows, as (who, what).
const MESSAGES: [(&str, &str); 6] = [
    ("build", "463 tests passed"),
    ("crates.io", "trend 0.1.2 published"),
    ("studio", "a picture became 3,740 cells"),
    ("3d", "a skull, lit by a sunset"),
    ("motion", "this row bounced in"),
    ("you", "something to try next"),
];

pub struct Lab {
    kind: usize,
    side: usize,
    ease: usize,
    time: usize,
    fade: bool,
    show: usize,
    stagger: usize,
    /// Whether the things on the stage are in, and when that last changed.
    shown: bool,
    flipped: f32,
    /// Counts replays: a new name makes everything start afresh.
    take: u32,
}

impl Default for Lab {
    fn default() -> Self {
        Self {
            kind: 0,
            side: 0,
            ease: 0,
            time: 1,
            fade: true,
            show: 1,
            stagger: 1,
            shown: true,
            flipped: 0.0,
            take: 0,
        }
    }
}

impl Lab {
    fn millis(&self) -> u16 {
        TIMES[self.time]
    }

    /// The curve the motion follows.
    fn curve(&self) -> Ease {
        match self.kind {
            0 => Ease::Overshoot,
            1 => [
                Ease::Overshoot,
                Ease::Back,
                Ease::Out,
                Ease::In,
                Ease::InOut,
                Ease::Linear,
            ][self.ease],
            _ => Ease::Out,
        }
    }

    fn motion(&self) -> Motion {
        let side = [Side::Left, Side::Right, Side::Top, Side::Bottom][self.side];
        // [snippet:motion]
        let motion = match self.kind {
            0 => Motion::bounce(side),
            1 => Motion::slide(side).with_ease(self.curve()),
            _ => Motion::fade(),
        };
        let motion = if self.fade {
            motion.with_fade()
        } else {
            motion
        };
        motion.lasting(self.millis())
        // [/snippet]
    }

    /// The line of code that makes this motion.
    fn code(&self) -> String {
        let side = SIDES[self.side];
        let mut code = match self.kind {
            0 => format!("Motion::bounce(Side::{side})"),
            1 => format!(
                "Motion::slide(Side::{side}).with_ease(Ease::{})",
                EASE_NAMES[self.ease]
            ),
            _ => "Motion::fade()".to_owned(),
        };
        if self.fade && self.kind != 2 {
            code.push_str(".with_fade()");
        }
        code.push_str(&format!(".lasting({})", self.millis()));
        code
    }

    /// The seconds between one thing starting and the next.
    fn gap(&self) -> f32 {
        [0.0, 0.06, 0.12][self.stagger]
    }

    /// Whether thing `index` of `count` is in at `seconds`: they go in one after another, and
    /// out in the other order.
    fn is_in(&self, index: usize, count: usize, seconds: f32) -> bool {
        let since = seconds - self.flipped;
        if self.shown {
            since >= index as f32 * self.gap()
        } else {
            since < (count - 1 - index) as f32 * self.gap()
        }
    }

    /// One tile or row of the stage, in or out.
    /// It slides in from beyond the stage, and the stage cuts it off at its edges.
    fn item(
        &self,
        ui: &mut Ui<'_, Dyn>,
        name: &str,
        stage: Rect,
        rect: Rect,
        shown: bool,
        body: impl FnOnce(&mut Ui<'_, Dyn>),
    ) {
        let motion = self.motion();
        ui.clipped(stage, |ui| ui.animated(name, shown, motion, rect, body));
    }
}

/// The curve from 0 to 1 over the motion's time, with a dot where the motion is now.
fn plot(pixels: &mut trend::PixelViewMut<'_>, ease: Ease, now: f32, accent: [u8; 3]) {
    pixels.clear([0, 0, 0, 255]);
    let (width, height) = (pixels.width() as i32, pixels.height() as i32);
    if width < 4 || height < 4 {
        return;
    }
    // From a little below 0 to a little above 1, so the overshoot shows.
    let (low, high) = (-0.15_f32, 1.25_f32);
    let y_of =
        |value: f32| ((1.0 - (value - low) / (high - low)) * (height - 1) as f32).round() as i32;
    for x in (0..width).step_by(3) {
        pixels.set(x, y_of(0.0), [60, 60, 60, 255]);
        pixels.set(x, y_of(1.0), [90, 90, 90, 255]);
    }
    let mut last = None;
    for x in 0..width {
        let y = y_of(ease.at(x as f32 / (width - 1) as f32));
        // Joined up, so steep parts have no gaps.
        let from = last.unwrap_or(y);
        for step in from.min(y)..=from.max(y) {
            pixels.set(x, step, [accent[0], accent[1], accent[2], 255]);
        }
        last = Some(y);
    }
    let t = now.clamp(0.0, 1.0);
    let (x, y) = ((t * (width - 1) as f32) as i32, y_of(ease.at(t)));
    pixels.fill_circle(x, y, 2, [255, 0, 95, 255]);
}

impl Scene for Lab {
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let theme = *ui.theme();
        let area = ui.area();
        ui.fill(area, theme.background);
        let controls_width = 30.min(area.width / 2);
        let mut controls = Rect::new(
            area.x + 1,
            area.y + 1,
            controls_width,
            area.height.saturating_sub(2),
        );
        let stage = Rect::new(
            controls.right() + 2,
            area.y + 1,
            area.width.saturating_sub(controls_width + 4),
            area.height.saturating_sub(5),
        );
        let mut changed = false;
        let mut row = |ui: &mut Ui<'_, Dyn>, label: &str, options: &[&str], value: &mut usize| {
            ui.text(controls.take_top(1), label, TextStyle::new(theme.muted));
            let response = ui.cycler(controls.take_top(1), label, options, value);
            response.changed
        };
        changed |= row(ui, "Motion", &KINDS, &mut self.kind);
        changed |= row(ui, "From", &SIDES, &mut self.side);
        changed |= row(ui, "Curve (slides)", &EASES, &mut self.ease);
        changed |= row(ui, "Time", &TIME_LABELS, &mut self.time);
        changed |= row(ui, "Show", &SHOWS, &mut self.show);
        changed |= row(ui, "One after another", &STAGGERS, &mut self.stagger);
        controls.take_top(1);
        changed |= ui
            .toggle(controls.take_top(1), "Fade in too", &mut self.fade)
            .changed;
        controls.take_top(1);
        let mut buttons = controls.take_top(1);
        let replay = ui.button(buttons.take_left(12), "Replay").clicked;
        buttons.take_left(1);
        let leave = ui
            .button(
                buttons.take_left(14),
                if self.shown { "Send out" } else { "Bring in" },
            )
            .clicked;

        // The curve, under the controls, while there is room for it.
        controls.take_top(1);
        let duration = f32::from(self.millis()) / 1000.0;
        let now = (seconds - self.flipped) / duration;
        if controls.height >= 5 {
            let label = controls.take_top(1);
            let ease = self.curve();
            let name = match ease {
                Ease::Overshoot => "Overshoot",
                Ease::Back => "Back",
                Ease::Out => "Out",
                Ease::In => "In",
                Ease::InOut => "In and out",
                Ease::Linear => "Linear",
            };
            ui.text(
                label,
                &format!("Curve: {name}"),
                TextStyle::new(theme.muted),
            );
            let graph = controls.take_top(controls.height.min(16));
            let accent = match theme.accent {
                color if color.kind != 0 => [color.red, color.green, color.blue],
                _ => [95, 215, 255],
            };
            ui.picture(graph, |mut pixels| plot(&mut pixels, ease, now, accent));
        }

        // In for a while, out for a moment, in again; any change starts it afresh.
        let count = [1, MESSAGES.len(), 12][self.show];
        let whole = duration + self.gap() * count as f32;
        let held = if self.shown { whole + 1.6 } else { whole + 0.3 };
        if changed || replay {
            self.take += 1;
            self.shown = true;
            self.flipped = seconds;
        } else if leave || seconds - self.flipped > held {
            self.shown = !self.shown;
            self.flipped = seconds;
        }

        ui.fill(stage, Color::rgb(10, 10, 10));
        let take = self.take;
        match self.show {
            0 => {
                let card = stage.centered(32.min(stage.width), 9.min(stage.height));
                let shown = self.is_in(0, 1, seconds);
                self.item(ui, &format!("card {take}"), stage, card, shown, |ui| {
                    ui.fill(card, theme.accent);
                    let mut inside = card.inset_by(2, 1);
                    let big = inside.take_top(inside.height.saturating_sub(1));
                    ui.big_text(big, "Hi!", theme.on_accent, Align::Center);
                    ui.text_aligned(
                        inside,
                        "arrived on its curve",
                        TextStyle::new(theme.on_accent),
                        Align::Center,
                    );
                });
            }
            1 => {
                let width = 46.min(stage.width.saturating_sub(4));
                let left = stage.x + (stage.width.saturating_sub(width)) / 2;
                // Spread down the stage, three rows apart at least.
                let spacing = (stage.height.saturating_sub(2) / MESSAGES.len() as u16).max(3);
                let top = stage.y
                    + (stage.height.saturating_sub(spacing * MESSAGES.len() as u16)) / 2
                    + 1;
                for (index, (who, what)) in MESSAGES.iter().enumerate() {
                    let y = top + index as u16 * spacing;
                    if y + 2 > stage.bottom() {
                        break;
                    }
                    let rect = Rect::new(left, y, width, 2);
                    let shown = self.is_in(index, MESSAGES.len(), seconds);
                    let tint = palette(index as f32 * 0.13);
                    self.item(
                        ui,
                        &format!("row {take} {index}"),
                        stage,
                        rect,
                        shown,
                        |ui| {
                            ui.fill(rect, Color::rgb(24, 24, 24));
                            let mark = Rect::new(rect.x, rect.y, 1, 2);
                            ui.fill(mark, Color::rgb(tint[0], tint[1], tint[2]));
                            let mut text = rect.inset_by(2, 0);
                            ui.text(
                                text.take_top(1),
                                who,
                                TextStyle::new(Color::rgb(tint[0], tint[1], tint[2])),
                            );
                            ui.text(text, what, TextStyle::new(theme.text));
                        },
                    );
                }
            }
            _ => {
                let (columns, rows) = (4_u16, 3_u16);
                let tile_width = (stage.width.saturating_sub(2) / columns)
                    .saturating_sub(1)
                    .max(4);
                let tile_height = (stage.height.saturating_sub(2) / rows)
                    .saturating_sub(1)
                    .max(2);
                let left = stage.x + (stage.width.saturating_sub(columns * (tile_width + 1))) / 2;
                let top = stage.y + 1;
                for index in 0..usize::from(columns * rows) {
                    let (column, row) = (index as u16 % columns, index as u16 / columns);
                    let rect = Rect::new(
                        left + column * (tile_width + 1),
                        top + row * (tile_height + 1),
                        tile_width,
                        tile_height,
                    );
                    // Diagonal by diagonal, from the top left.
                    let order = usize::from(column + row) * 2 + usize::from(row % 2);
                    let shown = self.is_in(order.min(11), 12, seconds);
                    let tint = palette(index as f32 * 0.07 + 0.5);
                    self.item(
                        ui,
                        &format!("tile {take} {index}"),
                        stage,
                        rect,
                        shown,
                        |ui| {
                            ui.fill(rect, Color::rgb(tint[0], tint[1], tint[2]));
                            ui.text_aligned(
                                rect.inset_by(0, rect.height / 2),
                                &format!("{:02}", index + 1),
                                TextStyle::new(Color::rgb(0, 0, 0)),
                                Align::Center,
                            );
                        },
                    );
                }
            }
        }

        // Under the stage: how far along the motion is, and the code that makes it.
        let mut under = Rect::new(stage.x, stage.bottom() + 1, stage.width, 3);
        let timeline = under.take_top(1);
        let mut bar = timeline;
        let label = bar.take_left(12);
        ui.text(
            label,
            if self.shown { "in   " } else { "out  " },
            TextStyle::new(theme.muted),
        );
        ui.progress(bar, now.clamp(0.0, 1.0));
        under.take_top(1);
        let code = self.code();
        ui.text(
            under.take_top(1),
            &code,
            TextStyle::new(Color::rgb(255, 214, 120)),
        );
    }
}
