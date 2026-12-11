//! The motion lab: pick how a card arrives, and see it arrive.

use trend::Color;
use trend::text::TextStyle;
use trend_ui::{Align, Ease, Motion, Rect, Side, Ui};

use super::Scene;
use crate::Dyn;

const KINDS: [&str; 3] = ["Bounce", "Slide", "Fade"];
const SIDES: [&str; 4] = ["Left", "Right", "Top", "Bottom"];
const EASES: [&str; 6] = ["Overshoot", "Back", "Out", "In", "In and out", "Linear"];
const TIMES: [&str; 4] = ["300 ms", "600 ms", "900 ms", "1500 ms"];

pub struct Lab {
    kind: usize,
    side: usize,
    ease: usize,
    time: usize,
    fade: bool,
    /// Counts replays: a new name makes the card arrive again.
    take: u32,
    /// When the card last arrived, to replay it a little after it has settled.
    arrived: f32,
}

impl Default for Lab {
    fn default() -> Self {
        Self {
            kind: 0,
            side: 0,
            ease: 0,
            time: 1,
            fade: true,
            take: 0,
            arrived: 0.0,
        }
    }
}

impl Lab {
    fn motion(&self) -> Motion {
        let side = [Side::Left, Side::Right, Side::Top, Side::Bottom][self.side];
        let ease = [
            Ease::Overshoot,
            Ease::Back,
            Ease::Out,
            Ease::In,
            Ease::InOut,
            Ease::Linear,
        ][self.ease];
        let millis = [300, 600, 900, 1500][self.time];
        // [snippet:motion]
        let motion = match self.kind {
            0 => Motion::bounce(side),
            1 => Motion::slide(side).with_ease(ease),
            _ => Motion::fade(),
        };
        let motion = if self.fade {
            motion.with_fade()
        } else {
            motion
        };
        motion.lasting(millis)
        // [/snippet]
    }

    /// The line of code that makes this motion.
    fn code(&self) -> String {
        let side = SIDES[self.side];
        let millis = [300, 600, 900, 1500][self.time];
        let ease = ["Overshoot", "Back", "Out", "In", "InOut", "Linear"][self.ease];
        let mut code = match self.kind {
            0 => format!("Motion::bounce(Side::{side})"),
            1 => format!("Motion::slide(Side::{side}).with_ease(Ease::{ease})"),
            _ => "Motion::fade()".to_owned(),
        };
        if self.fade && self.kind != 2 {
            code.push_str(".with_fade()");
        }
        code.push_str(&format!(".lasting({millis})"));
        code
    }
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
            area.height.saturating_sub(4),
        );
        let mut changed = false;
        let mut row = |ui: &mut Ui<'_, Dyn>, label: &str, options: &[&str], value: &mut usize| {
            ui.text(controls.take_top(1), label, TextStyle::new(theme.muted));
            let response = ui.cycler(controls.take_top(1), label, options, value);
            controls.take_top(1);
            response.changed
        };
        changed |= row(ui, "Motion", &KINDS, &mut self.kind);
        changed |= row(ui, "From", &SIDES, &mut self.side);
        changed |= row(ui, "Curve (slides)", &EASES, &mut self.ease);
        changed |= row(ui, "Time", &TIMES, &mut self.time);
        changed |= ui
            .toggle(controls.take_top(1), "Fade in too", &mut self.fade)
            .changed;
        controls.take_top(1);
        let replay = ui
            .button(controls.take_top(1).take_left(12), "Replay")
            .clicked;
        // A new take name each change, so the card arrives again.
        let settled = seconds - self.arrived > 2.5;
        if changed || replay || settled {
            self.take += 1;
            self.arrived = seconds;
        }
        // The stage, and the card arriving on it.
        ui.fill(stage, Color::rgb(22, 26, 34));
        let card = stage.centered(28.min(stage.width), 7.min(stage.height));
        let name = format!("card {}", self.take);
        let motion = self.motion();
        ui.entering(&name, motion.within(), stage, |ui| {
            ui.fill(card, theme.accent);
            ui.big_text(card.inset(1), "Hi!", theme.on_accent, Align::Center);
        });
        let code = self.code();
        let line = Rect::new(stage.x, stage.bottom() + 1, stage.width, 1);
        ui.text(line, &code, TextStyle::new(Color::rgb(255, 214, 120)));
    }
}
