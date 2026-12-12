//! Things that move: a panel sliding in, a menu fading up, a value easing to where it should
//! be.
//!
//! The interface is made anew every frame, so a motion is something the kit remembers by
//! name between frames: how far along it is. Draw the thing where it belongs, inside
//! [`Ui::animated`] or [`Ui::entering`], and it is moved and faded on its way there.
//!
//! A motion needs frames to be seen. [`crate::App`] draws all the time; a loop of your own
//! that draws only when something happens should keep drawing while
//! [`UiState::is_animating`](crate::UiState::is_animating) is true.
//!
//! What a terminal allows: the smallest step is one cell, so a slide moves a cell at a time
//! and a bounce is made large enough for each of its swings to be seen. A fade changes
//! colours, part of the way from what is behind; over a picture that is the theme's
//! background, since a cell cannot be seen through. A picture made with [`Ui::picture`] is
//! squeezed while part of it is off the screen; one made with [`Ui::canvas`] slides whole.

use trend::text::TextBackground;
use trend::{CellEncoder, Color};

use crate::Rect;
use crate::state::Presence;
use crate::ui::{Op, Ui};

/// How a motion gets from its start (0) to its end (1) as its time goes from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ease {
    /// The same speed all the way.
    Linear,
    /// Slow, then fast.
    In,
    /// Fast, then slow. The usual choice for something arriving.
    #[default]
    Out,
    /// Slow, fast, slow.
    InOut,
    /// Past the end once, then back to it.
    Back,
    /// Past the end, back out short of it, in past it once more by less, then onto it: a
    /// panel that lands with a bounce.
    Overshoot,
}

/// How far past the end, short of it, and past it again [`Ease::Overshoot`] goes, as parts of
/// the whole distance.
const OVERSHOOT: [f32; 3] = [0.12, 0.06, 0.025];

/// The overshoot curve with its three swings given: past the end by `swing[0]`, back short of
/// it by `swing[1]`, past it again by `swing[2]`, then at rest. Each turn is smooth.
fn overshoot(time: f32, swing: [f32; 3]) -> f32 {
    // When each leg ends, and where.
    const WHEN: [f32; 5] = [0.0, 0.42, 0.64, 0.84, 1.0];
    let places = [0.0, 1.0 + swing[0], 1.0 - swing[1], 1.0 + swing[2], 1.0];
    let time = time.clamp(0.0, 1.0);
    let leg = (1..4).find(|&leg| time < WHEN[leg]).unwrap_or(4);
    let along = (time - WHEN[leg - 1]) / (WHEN[leg] - WHEN[leg - 1]);
    let (from, to) = (places[leg - 1], places[leg]);
    let eased = if leg == 1 {
        // Arriving: fast at first, stopping at the furthest point.
        (along * std::f32::consts::FRAC_PI_2).sin()
    } else {
        // Between two turning points: still at both.
        (1.0 - (along * std::f32::consts::PI).cos()) / 2.0
    };
    from + (to - from) * eased
}

impl Ease {
    /// Where a motion is when `time` (0 to 1) of it has passed. 0 gives 0 and 1 gives 1;
    /// [`Self::Back`] and [`Self::Overshoot`] go above 1 on the way.
    pub fn at(self, time: f32) -> f32 {
        let time = time.clamp(0.0, 1.0);
        match self {
            Self::Linear => time,
            Self::In => time * time,
            Self::Out => 1.0 - (1.0 - time) * (1.0 - time),
            Self::InOut => time * time * (3.0 - 2.0 * time),
            Self::Back => {
                let back = time - 1.0;
                1.0 + 2.70158 * back * back * back + 1.70158 * back * back
            }
            Self::Overshoot => overshoot(time, OVERSHOOT),
        }
    }

    /// The same shape without going past the end: what a thing does on its way out.
    const fn settled(self) -> Self {
        match self {
            Self::Back | Self::Overshoot => Self::Out,
            other => other,
        }
    }
}

/// An edge of the screen, or of a thing: where something slides in from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// The left edge.
    Left,
    /// The right edge.
    Right,
    /// The top edge.
    Top,
    /// The bottom edge.
    Bottom,
}

/// How a widget, a panel or a menu arrives, and leaves by the same way.
///
/// ```
/// use trend_ui::{Ease, Motion, Side};
///
/// // In from the left edge with a bounce, fading up as it comes.
/// let lively = Motion::bounce(Side::Left).with_fade();
/// // Quietly: a short fade.
/// let quiet = Motion::fade().lasting(120);
/// // A list coming down out of the button it hangs from.
/// let unrolled = Motion::slide(Side::Top).within().with_ease(Ease::Out);
/// # let _ = (lively, quiet, unrolled);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motion {
    /// The side it slides in from, if it slides.
    pub slide: Option<Side>,
    /// Whether it fades up from what is behind it.
    pub fade: bool,
    /// How its speed changes along the way.
    pub ease: Ease,
    /// How long it takes, in thousandths of a second.
    pub millis: u16,
    /// It stays inside its own rectangle as it moves, as if coming out of a slot at that
    /// edge: a menu out of its bar. Otherwise it comes from the edge of the screen (or of
    /// whatever it is clipped to).
    pub within: bool,
}

impl Motion {
    /// No motion: the thing is simply there.
    pub const fn none() -> Self {
        Self {
            slide: None,
            fade: false,
            ease: Ease::Out,
            millis: 0,
            within: false,
        }
    }

    /// Fades up from what is behind it.
    pub const fn fade() -> Self {
        Self {
            fade: true,
            millis: 180,
            ..Self::none()
        }
    }

    /// Slides in from `from`, slowing as it arrives.
    pub const fn slide(from: Side) -> Self {
        Self {
            slide: Some(from),
            millis: 240,
            ..Self::none()
        }
    }

    /// Slides in from `from` and lands with a bounce: past where it belongs, back out, in
    /// past it once more by less, then onto it ([`Ease::Overshoot`]).
    pub const fn bounce(from: Side) -> Self {
        Self {
            slide: Some(from),
            ease: Ease::Overshoot,
            millis: 620,
            ..Self::none()
        }
    }

    /// Also fades up as it comes.
    pub const fn with_fade(mut self) -> Self {
        self.fade = true;
        self
    }

    /// Sets how its speed changes along the way.
    pub const fn with_ease(mut self, ease: Ease) -> Self {
        self.ease = ease;
        self
    }

    /// Takes `millis` thousandths of a second.
    pub const fn lasting(mut self, millis: u16) -> Self {
        self.millis = millis;
        self
    }

    /// Stays inside its own rectangle as it slides (see [`Self::within`]).
    pub const fn within(mut self) -> Self {
        self.within = true;
        self
    }

    /// Whether this does anything at all.
    pub const fn is_none(&self) -> bool {
        self.millis == 0 || (self.slide.is_none() && !self.fade)
    }
}

impl Default for Motion {
    fn default() -> Self {
        Self::none()
    }
}

/// How the kit's own floating parts arrive. Part of a [`crate::Theme`]; none of them move
/// unless asked to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Motions {
    /// Drop-downs, the menus of a menu bar, and menus at the pointer.
    pub menu: Motion,
    /// [`Ui::popup`].
    pub popup: Motion,
    /// [`Ui::modal`] and [`Ui::dialog`].
    pub dialog: Motion,
    /// [`Ui::tooltip`].
    pub tooltip: Motion,
    /// Messages from [`Ui::toast`], which also leave this way.
    pub toast: Motion,
}

impl Motions {
    /// Nothing moves.
    pub const fn none() -> Self {
        Self {
            menu: Motion::none(),
            popup: Motion::none(),
            dialog: Motion::none(),
            tooltip: Motion::none(),
            toast: Motion::none(),
        }
    }

    /// Short and quiet: menus come down out of what they hang from, the rest fades.
    pub const fn gentle() -> Self {
        Self {
            menu: Motion::slide(Side::Top).within().lasting(140),
            popup: Motion::fade().lasting(140),
            dialog: Motion::fade().lasting(160),
            tooltip: Motion::fade().lasting(120),
            toast: Motion::slide(Side::Bottom).with_fade().lasting(220),
        }
    }

    /// With a bounce: menus drop and settle, dialogs and messages land with an overshoot.
    pub const fn lively() -> Self {
        Self {
            menu: Motion::slide(Side::Top)
                .within()
                .with_ease(Ease::Back)
                .lasting(220),
            popup: Motion::slide(Side::Top).with_fade().within().lasting(200),
            dialog: Motion::bounce(Side::Top).with_fade(),
            tooltip: Motion::fade().lasting(120),
            toast: Motion::bounce(Side::Bottom).with_fade().lasting(520),
        }
    }
}

impl Default for Motions {
    fn default() -> Self {
        Self::none()
    }
}

/// A colour `part` of the way from `from` to `to`.
pub(crate) fn mix(from: Color, to: Color, part: f32) -> Color {
    let part = part.clamp(0.0, 1.0);
    let channel = |from: u8, to: u8| {
        (f32::from(from) + (f32::from(to) - f32::from(from)) * part).round() as u8
    };
    Color::rgb(
        channel(from.red, to.red),
        channel(from.green, to.green),
        channel(from.blue, to.blue),
    )
}

/// How many cells from rest something is, `eased` of the way along a slide of `distance`
/// cells: whole cells, signed, never past what the curve says.
fn cells_out(distance: i32, eased: f32) -> i32 {
    (distance as f32 * (1.0 - eased)).round() as i32
}

impl<E: CellEncoder> Ui<'_, E> {
    /// How far along something named `name` is, from 0 (gone) to 1 (here): it climbs while
    /// `shown` is true and falls while it is false, taking `millis` thousandths of a second
    /// each way. Ask every frame. Put it through an [`Ease`] to shape it.
    ///
    /// This is what [`Self::animated`] runs on; use it directly for a motion of your own,
    /// such as a bar that grows or a colour that changes.
    pub fn presence(&mut self, name: &str, shown: bool, millis: u16) -> f32 {
        let id = self.id("presence", name);
        self.presence_of(id, shown, millis)
    }

    pub(crate) fn presence_of(&mut self, id: u64, shown: bool, millis: u16) -> f32 {
        let now = self.state.now();
        let entry = self.state.motions.entry(id).or_insert(Presence {
            // Something first heard of is on its way in if it is shown, and simply absent
            // if it is not.
            along: 0.0,
            last: now,
            seen: true,
        });
        let passed = (now - entry.last).max(0.0);
        entry.last = now;
        entry.seen = true;
        let step = if millis == 0 {
            1.0
        } else {
            passed * 1000.0 / f32::from(millis)
        };
        entry.along = if shown {
            (entry.along + step).min(1.0)
        } else {
            (entry.along - step).max(0.0)
        };
        let along = entry.along;
        if (shown && along < 1.0) || (!shown && along > 0.0) {
            self.state.animating = true;
        }
        along
    }

    /// A number that follows `target`: when the target changes, the number eases to it over
    /// `millis` thousandths of a second instead of jumping. Ask every frame. For a highlight
    /// that glides between rows, a bar that fills, a size that grows.
    pub fn animate(&mut self, name: &str, target: f32, millis: u16, ease: Ease) -> f32 {
        let id = self.id("tween", name);
        let now = self.state.now();
        let tween = self.state.tweens.entry(id).or_insert(crate::state::Tween {
            from: target,
            to: target,
            // Already there: the first value asked for is where it starts.
            since: f32::NEG_INFINITY,
            seen: true,
        });
        tween.seen = true;
        let length = f32::from(millis.max(1)) / 1000.0;
        let value = |tween: &crate::state::Tween| {
            let along = ((now - tween.since) / length).clamp(0.0, 1.0);
            (tween.from + (tween.to - tween.from) * ease.at(along), along)
        };
        if (tween.to - target).abs() > f32::EPSILON {
            // A new place to go: from wherever it has got to.
            tween.from = value(tween).0;
            tween.to = target;
            tween.since = now;
        }
        let (at, along) = value(tween);
        if along < 1.0 && millis > 0 {
            self.state.animating = true;
            at
        } else {
            target
        }
    }

    /// Whether anything made so far this frame is still moving.
    pub const fn is_animating(&self) -> bool {
        self.state.animating
    }

    /// Runs `body` with everything in it moved by `by` cells (across, down). It is cut where
    /// it leaves the screen or whatever it is clipped to, and the mouse follows it.
    pub fn moved<R>(&mut self, by: (i32, i32), body: impl FnOnce(&mut Self) -> R) -> R {
        self.shifted(by, body)
    }

    /// Runs `body` with everything in it faded: `amount` is 1 for solid and 0 for not there,
    /// and in between each colour is that far from what is behind it. Pictures fade too.
    pub fn faded<R>(&mut self, amount: f32, body: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.fade;
        self.fade = before * amount.clamp(0.0, 1.0);
        let result = body(self);
        self.fade = before;
        result
    }

    /// Makes what `body` draws arrive with `motion`, the first time it is made after not
    /// being made: for something that is drawn only while it is open. `rect` is where it
    /// belongs, which says how far a slide has to come. It leaves at once when you stop
    /// making it; for a way out as well, use [`Self::animated`].
    pub fn entering<R>(
        &mut self,
        name: &str,
        motion: Motion,
        rect: Rect,
        body: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let id = self.id("motion", name);
        self.arriving(id, motion, rect, body)
    }

    /// What `body` draws, arriving with `motion` from the first frame it is made in.
    pub(crate) fn arriving<R>(
        &mut self,
        id: u64,
        motion: Motion,
        rect: Rect,
        body: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if motion.is_none() {
            return body(self);
        }
        let along = self.presence_of(id, true, motion.millis);
        self.drawn(along, true, motion, rect, body)
    }

    /// Makes what `body` draws arrive with `motion` when `shown` becomes true, and leave by
    /// the same way when it becomes false. Keep calling it while `shown` is false: `body`
    /// runs until the thing is gone, and then this returns `None` without running it.
    ///
    /// `body` draws the thing where it belongs, at `rect`; the kit moves and fades it. A
    /// bounce is only on the way in. While it moves it still hears the mouse and the keys.
    ///
    /// ```no_run
    /// # use trend_ui::prelude::*;
    /// # use trend_ui::{Motion, Side};
    /// # fn frame<E: trend::CellEncoder>(ui: &mut Ui<'_, E>, open: bool) {
    /// let side = ui.area().take_left(30);
    /// ui.animated("sidebar", open, Motion::bounce(Side::Left).with_fade(), side, |ui| {
    ///     let inside = ui.panel(side, "Places");
    ///     ui.label(inside.row(0), "Home");
    /// });
    /// # }
    /// ```
    pub fn animated<R>(
        &mut self,
        name: &str,
        shown: bool,
        motion: Motion,
        rect: Rect,
        body: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        let id = self.id("motion", name);
        self.in_motion(id, shown, motion, rect, body)
    }

    pub(crate) fn in_motion<R>(
        &mut self,
        id: u64,
        shown: bool,
        motion: Motion,
        rect: Rect,
        body: impl FnOnce(&mut Self) -> R,
    ) -> Option<R> {
        if motion.is_none() {
            return shown.then(|| body(self));
        }
        let along = self.presence_of(id, shown, motion.millis);
        if !shown && along <= 0.0 {
            return None;
        }
        Some(self.drawn(along, shown, motion, rect, body))
    }

    /// Draws `body` as it stands `along` (0 to 1) a motion, arriving if `shown` and leaving
    /// if not.
    pub(crate) fn drawn<R>(
        &mut self,
        along: f32,
        shown: bool,
        motion: Motion,
        rect: Rect,
        body: impl FnOnce(&mut Self) -> R,
    ) -> R {
        if along >= 1.0 || motion.is_none() {
            return body(self);
        }
        // Where it has got to. On the way out nothing bounces.
        let offset = motion.slide.map_or((0, 0), |from| {
            let across = matches!(from, Side::Left | Side::Right);
            let screen = self.clip;
            let (x, y) = (
                i32::from(rect.x) + self.shift.0,
                i32::from(rect.y) + self.shift.1,
            );
            let distance = if motion.within {
                i32::from(if across { rect.width } else { rect.height })
            } else {
                match from {
                    Side::Left => x + i32::from(rect.width) - i32::from(screen.x),
                    Side::Right => i32::from(screen.right()) - x,
                    Side::Top => y + i32::from(rect.height) - i32::from(screen.y),
                    Side::Bottom => i32::from(screen.bottom()) - y,
                }
            }
            .max(1);
            let eased = if !shown {
                motion.ease.settled().at(along)
            } else if motion.ease == Ease::Overshoot {
                // Each swing is at least a cell or two, so that a short slide still shows
                // all of them: a cell is the smallest step there is. Cells are about twice
                // as tall as wide, so a swing across takes more of them.
                let least: [f32; 3] = if across {
                    [4.0, 2.0, 1.0]
                } else {
                    [2.0, 1.0, 1.0]
                };
                let far = distance as f32;
                overshoot(
                    along,
                    [
                        OVERSHOOT[0].max(least[0] / far),
                        OVERSHOOT[1].max(least[1] / far),
                        OVERSHOOT[2].max(least[2] / far),
                    ],
                )
            } else {
                motion.ease.at(along)
            };
            let out = cells_out(distance, eased);
            match from {
                Side::Left => (-out, 0),
                Side::Right => (out, 0),
                Side::Top => (0, -out),
                Side::Bottom => (0, out),
            }
        });
        // Solid a little before it lands, so that the last of the slide is seen clearly.
        let solid = if motion.fade {
            (along / 0.6).min(1.0)
        } else {
            1.0
        };
        let moved = |ui: &mut Self| ui.shifted(offset, |ui| ui.faded(solid, body));
        if motion.within {
            self.clipped(rect, moved)
        } else {
            moved(self)
        }
    }

    /// `op` as it should be drawn while fading: each colour part of the way from what is
    /// behind it.
    pub(crate) fn fade_op(&self, op: Op) -> Op {
        let part = self.fade;
        match op {
            Op::Fill(rect, color) => Op::Fill(rect, mix(self.under(rect.x, rect.y), color, part)),
            Op::Text {
                x,
                y,
                text,
                mut style,
            } => {
                let under = self.under(x, y);
                let ground = match style.background {
                    TextBackground::Color(color) => {
                        let color = mix(under, color, part);
                        style.background = TextBackground::Color(color);
                        color
                    }
                    _ => under,
                };
                style.foreground = mix(ground, style.foreground, part);
                Op::Text { x, y, text, style }
            }
            Op::Cells(rect, mut cells) => {
                // Row by row, as their see-through cells took the colour behind each row.
                let across = usize::from(rect.width).max(1);
                for (line, row) in cells.chunks_mut(across).enumerate() {
                    let under = self.under(rect.x, rect.y + line as u16);
                    for cell in row {
                        cell.background = mix(under, cell.background, part);
                        cell.foreground = mix(under, cell.foreground, part);
                    }
                }
                Op::Cells(rect, cells)
            }
            picture @ Op::Picture(_) => picture,
        }
    }
}
