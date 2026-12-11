//! The pictures: bars, a mirror of them, the wave itself, and rings, each in a few colours.
//!
//! They are drawn into a [`Canvas`] the app keeps from frame to frame, so that a picture can
//! leave a trail of itself behind, and copied from there onto the screen.

use crate::spectrum::Analyser;

/// A picture of the app's own: plain colours, kept between frames.
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    pixels: Vec<[u8; 3]>,
}

impl Canvas {
    pub const fn new() -> Self {
        Self {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        }
    }

    /// Makes it `width` by `height`. A change of size starts it black.
    pub fn resize(&mut self, width: usize, height: usize) {
        if (self.width, self.height) != (width, height) {
            self.width = width;
            self.height = height;
            self.pixels = vec![[0; 3]; width * height];
        }
    }

    pub fn row(&self, y: usize) -> &[[u8; 3]] {
        &self.pixels[y * self.width..(y + 1) * self.width]
    }

    pub fn get(&self, x: usize, y: usize) -> [u8; 3] {
        self.pixels[y * self.width + x]
    }

    /// Fades everything toward `ground`, keeping `keep` (0 to 1) of what is there: what was
    /// drawn before becomes a trail.
    pub fn fade(&mut self, ground: [u8; 3], keep: f32) {
        let keep = (keep.clamp(0.0, 1.0) * 256.0) as u32;
        for pixel in &mut self.pixels {
            for channel in 0..3 {
                let (now, to) = (u32::from(pixel[channel]), u32::from(ground[channel]));
                pixel[channel] = ((now * keep + to * (256 - keep)) >> 8) as u8;
            }
        }
    }

    pub fn set(&mut self, x: i32, y: i32, color: [u8; 3]) {
        if x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height {
            self.pixels[y as usize * self.width + x as usize] = color;
        }
    }

    /// Fills from `(left, top)` up to but not including `(right, bottom)`.
    pub fn fill(&mut self, left: i32, top: i32, right: i32, bottom: i32, color: [u8; 3]) {
        let (left, right) = (left.max(0), right.min(self.width as i32));
        let (top, bottom) = (top.max(0), bottom.min(self.height as i32));
        for y in top..bottom {
            let row = y as usize * self.width;
            for x in left..right {
                self.pixels[row + x as usize] = color;
            }
        }
    }

    /// A line one pixel wide from one point to another.
    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), color: [u8; 3]) {
        let (mut x, mut y) = from;
        let (across, down) = ((to.0 - x).abs(), -(to.1 - y).abs());
        let (step_x, step_y) = ((to.0 - x).signum(), (to.1 - y).signum());
        let mut error = across + down;
        // Never more steps than a line across the whole picture could take.
        for _ in 0..=(self.width + self.height) * 2 {
            self.set(x, y, color);
            if (x, y) == to {
                break;
            }
            let twice = error * 2;
            if twice >= down {
                error += down;
                x += step_x;
            }
            if twice <= across {
                error += across;
                y += step_y;
            }
        }
    }

    /// A filled oval about `(x, y)`.
    pub fn disc(&mut self, x: f32, y: f32, across: f32, down: f32, color: [u8; 3]) {
        if across <= 0.0 || down <= 0.0 {
            return;
        }
        for row in (y - down).floor() as i32..=(y + down).ceil() as i32 {
            let part = (row as f32 - y) / down;
            if part.abs() > 1.0 {
                continue;
            }
            let half = across * (1.0 - part * part).sqrt();
            self.fill(
                (x - half).round() as i32,
                row,
                (x + half).round() as i32 + 1,
                row + 1,
                color,
            );
        }
    }
}

impl Default for Canvas {
    fn default() -> Self {
        Self::new()
    }
}

/// Which picture is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Bars,
    Mirror,
    Wave,
    Rings,
}

impl Mode {
    pub const ALL: [Self; 4] = [Self::Bars, Self::Mirror, Self::Wave, Self::Rings];
    pub const NAMES: [&'static str; 4] = ["Bars", "Mirror", "Wave", "Rings"];

    pub const fn name(self) -> &'static str {
        Self::NAMES[self as usize]
    }
}

/// A set of colours: from quiet to loud, and what is behind them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    pub name: &'static str,
    stops: [[u8; 3]; 4],
    pub ground: [u8; 3],
}

pub const PALETTES: [Palette; 5] = [
    Palette {
        name: "Ember",
        stops: [
            [130, 24, 12],
            [232, 78, 24],
            [250, 166, 44],
            [255, 238, 176],
        ],
        ground: [14, 8, 8],
    },
    Palette {
        name: "Aurora",
        stops: [
            [22, 92, 116],
            [40, 192, 152],
            [124, 232, 124],
            [224, 252, 204],
        ],
        ground: [6, 12, 16],
    },
    Palette {
        name: "Neon",
        stops: [
            [78, 34, 168],
            [204, 44, 184],
            [250, 84, 124],
            [255, 214, 124],
        ],
        ground: [10, 6, 18],
    },
    Palette {
        name: "Ocean",
        stops: [
            [12, 44, 124],
            [22, 112, 204],
            [64, 192, 232],
            [212, 246, 255],
        ],
        ground: [5, 9, 18],
    },
    Palette {
        name: "Mono",
        stops: [
            [72, 72, 78],
            [142, 142, 152],
            [206, 206, 216],
            [255, 255, 255],
        ],
        ground: [10, 10, 12],
    },
];

impl Palette {
    pub const NAMES: [&'static str; 5] = ["Ember", "Aurora", "Neon", "Ocean", "Mono"];

    /// The colour `part` of the way from quiet (0) to loud (1).
    pub fn at(&self, part: f32) -> [u8; 3] {
        let along = part.clamp(0.0, 1.0) * 3.0;
        let from = (along.floor() as usize).min(2);
        let mix = along - from as f32;
        let (low, high) = (self.stops[from], self.stops[from + 1]);
        [0, 1, 2].map(|channel| {
            (f32::from(low[channel]) + (f32::from(high[channel]) - f32::from(low[channel])) * mix)
                as u8
        })
    }

    /// The colour the rest of the interface picks up.
    pub const fn accent(&self) -> [u8; 3] {
        self.stops[2]
    }
}

/// How the picture is to look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub mode: Mode,
    pub palette: usize,
    /// The marks that stay above each band for a moment.
    pub peaks: bool,
    /// The wave and the rings leave a trail of themselves.
    pub trails: bool,
}

impl Look {
    pub fn colours(&self) -> &'static Palette {
        &PALETTES[self.palette % PALETTES.len()]
    }
}

/// Where on the canvas the picture goes: the rows between `top` and `bottom` (the rest is
/// under the menu and the controls).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    pub top: i32,
    pub bottom: i32,
}

/// A colour toward white by `part`.
fn lit(color: [u8; 3], part: f32) -> [u8; 3] {
    color.map(|channel| {
        (f32::from(channel) + (255.0 - f32::from(channel)) * part.clamp(0.0, 1.0)) as u8
    })
}

/// Draws one frame of the picture. `shape` is a pixel's width over its height, so that the
/// rings come out round.
pub fn draw(canvas: &mut Canvas, stage: Stage, heard: &Analyser, look: &Look, shape: f32) {
    let colours = look.colours();
    // The ground lifts a little on each beat.
    let ground = lit(colours.ground, heard.beat * 0.06);
    let trailing = look.trails && matches!(look.mode, Mode::Wave | Mode::Rings);
    if trailing {
        canvas.fade(ground, 0.80);
    } else {
        canvas.fade(ground, 0.0);
    }
    let (width, top) = (canvas.width as i32, stage.top.max(0));
    let bottom = stage.bottom.min(canvas.height as i32);
    let tall = bottom - top;
    if width < 4 || tall < 4 {
        return;
    }
    match look.mode {
        Mode::Bars | Mode::Mirror => {
            let count = heard.bands.len().min(width as usize).max(1) as i32;
            // Each band's share of the width, with a pixel between where there is room.
            let share = width / count;
            let gap = i32::from(share >= 3);
            let left = (width - share * count) / 2;
            let mirror = look.mode == Mode::Mirror;
            let (floor, reach) = if mirror {
                (top + tall / 2, tall / 2)
            } else {
                (bottom, tall)
            };
            if mirror {
                // The line the bars grow from, where they are silent.
                canvas.fill(
                    left,
                    floor - 1,
                    left + share * count - gap,
                    floor + 1,
                    colours.at(0.0),
                );
            }
            for band in 0..count {
                let index = band as usize * heard.bands.len() / count as usize;
                let along = band as f32 / count as f32;
                let height = (heard.bands[index] * reach as f32).round() as i32;
                let (x, right) = (left + band * share, left + band * share + share - gap);
                for step in 0..height {
                    // Brighter the higher it reaches, shifted a little along the row.
                    let color = colours.at(step as f32 / reach as f32 * 0.8 + along * 0.2);
                    canvas.fill(x, floor - step - 1, right, floor - step, color);
                    if mirror {
                        canvas.fill(x, floor + step, right, floor + step + 1, color);
                    }
                }
                if look.peaks {
                    // The mark is the topmost pixel the band has lately reached.
                    let peak = (heard.peaks[index] * reach as f32).round() as i32;
                    if peak > 0 {
                        let color = lit(colours.at(1.0), 0.3);
                        canvas.fill(x, floor - peak, right, floor - peak + 1, color);
                        if mirror {
                            canvas.fill(x, floor + peak - 1, right, floor + peak, color);
                        }
                    }
                }
            }
        }
        Mode::Wave => {
            // Start where the wave crosses upward, so that a steady note stands still.
            let sides = &heard.sides;
            let half = sides.len() / 2;
            let start = (1..half)
                .find(|&at| {
                    let before = sides[at - 1][0] + sides[at - 1][1];
                    let after = sides[at][0] + sides[at][1];
                    before <= 0.0 && after > 0.0
                })
                .unwrap_or(0);
            // Loud music fills the height; quiet music is drawn larger than it is.
            let reach = tall as f32 * 0.24;
            let swell = (0.7 / heard.level.max(0.12)).min(4.0);
            for (side, part) in [(0_usize, 0.32_f32), (1, 0.68)] {
                let middle = top as f32 + tall as f32 * part;
                let color = colours.at(if side == 0 { 0.85 } else { 0.5 });
                let mut last: Option<(i32, i32)> = None;
                for x in 0..width {
                    let at = start + x as usize * half / width as usize;
                    let value = sides[at.min(sides.len() - 1)][side] * swell;
                    let y = (middle - value.clamp(-1.6, 1.6) * reach).round() as i32;
                    let y = y.clamp(top, bottom - 1);
                    if let Some(last) = last {
                        canvas.line(last, (x, y), color);
                    }
                    last = Some((x, y));
                }
            }
        }
        Mode::Rings => {
            let shape = shape.clamp(0.2, 5.0);
            let (centre_x, centre_y) = (width as f32 / 2.0, top as f32 + tall as f32 / 2.0);
            // The largest circle that fits, measured in rows.
            let outer = (tall as f32 / 2.0).min(width as f32 * shape / 2.0) * 0.96;
            let inner = outer * (0.26 + heard.beat * 0.05 + heard.level * 0.04);
            let count = heard.bands.len();
            // Low pitches at the top, running down both sides to the high ones at the bottom.
            let spokes = (count * 2).max(8);
            for spoke in 0..spokes {
                let band = if spoke < count {
                    spoke
                } else {
                    spokes - 1 - spoke
                };
                let turn = (spoke as f32 + 0.5) / spokes as f32 * std::f32::consts::TAU;
                let (across, down) = (turn.sin(), -turn.cos());
                let level = heard.bands[band.min(count - 1)];
                let length = level * (outer - inner);
                let point = |radius: f32| {
                    (
                        (centre_x + across * radius / shape).round() as i32,
                        (centre_y + down * radius).round() as i32,
                    )
                };
                let steps = length.ceil() as i32;
                for step in 0..steps {
                    let color = colours.at(step as f32 / (outer - inner) * 0.85 + 0.1);
                    let (x, y) = point(inner + step as f32);
                    canvas.set(x, y, color);
                    canvas.set(x + 1, y, color);
                }
                if look.peaks {
                    let (x, y) = point(inner + heard.peaks[band.min(count - 1)] * (outer - inner));
                    canvas.set(x, y, lit(colours.at(1.0), 0.3));
                }
            }
            let heart = colours.at(0.2 + heard.beat * 0.5);
            canvas.disc(
                centre_x,
                centre_y,
                inner * 0.82 / shape,
                inner * 0.82,
                heart,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An analyser whose bands rise from silent on the left to full on the right.
    fn rising(bands: usize) -> Analyser {
        let mut heard = Analyser::new(bands);
        for band in 0..bands {
            heard.bands[band] = band as f32 / (bands - 1) as f32;
            heard.peaks[band] = heard.bands[band];
        }
        for (index, side) in heard.sides.iter_mut().enumerate() {
            let value = (index as f32 * 0.05).sin() * 0.5;
            *side = [value, -value];
        }
        heard.level = 0.5;
        heard
    }

    fn look(mode: Mode) -> Look {
        Look {
            mode,
            palette: 0,
            peaks: true,
            trails: false,
        }
    }

    /// How many pixels of `column` between two rows are not the ground.
    fn drawn(canvas: &Canvas, x: usize, rows: std::ops::Range<usize>, ground: [u8; 3]) -> usize {
        rows.filter(|&y| canvas.get(x, y) != ground).count()
    }

    #[test]
    fn colours_run_from_quiet_to_loud() {
        for palette in PALETTES {
            assert_eq!(palette.at(0.0), palette.stops[0]);
            assert_eq!(palette.at(1.0), palette.stops[3]);
            assert_eq!(palette.at(-4.0), palette.at(0.0));
            let middle = palette.at(0.5);
            assert!(middle != palette.stops[0] && middle != palette.stops[3]);
        }
        assert_eq!(PALETTES.map(|palette| palette.name), Palette::NAMES);
        assert_eq!(Mode::ALL.map(Mode::name), Mode::NAMES);
    }

    #[test]
    fn bars_stand_as_tall_as_their_bands_and_stay_on_their_stage() {
        let mut canvas = Canvas::new();
        canvas.resize(160, 60);
        let heard = rising(16);
        let stage = Stage { top: 6, bottom: 54 };
        draw(&mut canvas, stage, &heard, &look(Mode::Bars), 0.75);
        let ground = PALETTES[0].ground;
        // The first band is silent, the last is full, and they grow in between.
        let heights: Vec<usize> = (0..16)
            .map(|band| drawn(&canvas, band * 10 + 4, 0..60, ground))
            .collect();
        assert_eq!(heights[0], 0);
        assert!(heights[15] >= 47, "{heights:?}");
        assert!(
            heights.windows(2).all(|pair| pair[1] >= pair[0]),
            "{heights:?}"
        );
        // Nothing above or below the stage, and a gap between bars.
        for x in 0..160 {
            assert_eq!(
                drawn(&canvas, x, 0..6, ground) + drawn(&canvas, x, 54..60, ground),
                0
            );
        }
        assert_eq!(drawn(&canvas, 159, 0..60, ground), 0);
        // Brighter at the top of a tall bar than at its foot.
        let (foot, head) = (canvas.get(154, 52), canvas.get(154, 10));
        assert!(
            u32::from(head[1]) > u32::from(foot[1]) + 40,
            "{foot:?} {head:?}"
        );
    }

    #[test]
    fn the_mirror_is_the_same_above_and_below_its_middle() {
        let mut canvas = Canvas::new();
        canvas.resize(120, 50);
        let heard = rising(12);
        draw(
            &mut canvas,
            Stage { top: 0, bottom: 50 },
            &heard,
            &look(Mode::Mirror),
            0.75,
        );
        for x in [15, 65, 115] {
            for step in 1..24 {
                assert_eq!(
                    canvas.get(x, 25 - step),
                    canvas.get(x, 24 + step),
                    "{x} {step}"
                );
            }
        }
    }

    #[test]
    fn the_wave_and_the_rings_draw_and_leave_trails_when_asked() {
        let ground = PALETTES[0].ground;
        for mode in [Mode::Wave, Mode::Rings] {
            let mut canvas = Canvas::new();
            canvas.resize(140, 60);
            let mut heard = rising(24);
            let stage = Stage { top: 0, bottom: 60 };
            let mut style = look(mode);
            draw(&mut canvas, stage, &heard, &style, 0.75);
            let lit = |canvas: &Canvas| {
                (0..60)
                    .flat_map(|y| (0..140).map(move |x| (x, y)))
                    .filter(|&(x, y)| canvas.get(x, y) != ground)
                    .count()
            };
            let first = lit(&canvas);
            assert!(first > 150, "{mode:?} drew {first}");
            // Silence, without trails: the picture is gone at once (the rings keep their
            // heart).
            heard.bands.fill(0.0);
            heard.peaks.fill(0.0);
            heard.sides.fill([0.0; 2]);
            let mut quiet = Canvas::new();
            quiet.resize(140, 60);
            draw(&mut quiet, stage, &heard, &style, 0.75);
            let resting = lit(&quiet);
            // With trails what was drawn fades instead of vanishing.
            style.trails = true;
            draw(&mut canvas, stage, &heard, &style, 0.75);
            assert!(lit(&canvas) > resting + 100, "{mode:?}");
            for _ in 0..60 {
                draw(&mut canvas, stage, &heard, &style, 0.75);
            }
            assert_eq!(lit(&canvas), resting, "{mode:?}");
        }
    }

    #[test]
    fn rings_are_round_whatever_shape_a_pixel_is() {
        let mut heard = Analyser::new(16);
        heard.bands.fill(1.0);
        let ground = PALETTES[0].ground;
        // Pixels half as wide as tall: the ring is twice as many pixels across as down.
        let mut canvas = Canvas::new();
        canvas.resize(200, 60);
        draw(
            &mut canvas,
            Stage { top: 0, bottom: 60 },
            &heard,
            &look(Mode::Rings),
            0.5,
        );
        // The furthest it reaches each way.
        let lit: Vec<(usize, usize)> = (0..60)
            .flat_map(|y| (0..200).map(move |x| (x, y)))
            .filter(|&(x, y)| canvas.get(x, y) != ground)
            .collect();
        let span = |pick: fn(&(usize, usize)) -> usize| {
            lit.iter().map(pick).max().unwrap() - lit.iter().map(pick).min().unwrap() + 1
        };
        let (across, down) = (span(|point| point.0), span(|point| point.1));
        assert!(down >= 50, "{down}");
        let ratio = across as f32 / down as f32;
        assert!((1.6..2.4).contains(&ratio), "{across} across, {down} down");
    }

    #[test]
    fn drawing_on_a_tiny_or_empty_canvas_does_nothing_wrong() {
        let heard = rising(8);
        for (width, height) in [(0, 0), (1, 1), (3, 40), (40, 3), (2, 2)] {
            let mut canvas = Canvas::new();
            canvas.resize(width, height);
            for mode in Mode::ALL {
                draw(
                    &mut canvas,
                    Stage {
                        top: -5,
                        bottom: 500,
                    },
                    &heard,
                    &look(mode),
                    0.75,
                );
            }
            canvas.line((-50, -50), (500, 900), [1, 2, 3]);
            canvas.disc(1.0, 1.0, 900.0, 900.0, [1, 2, 3]);
        }
    }
}
