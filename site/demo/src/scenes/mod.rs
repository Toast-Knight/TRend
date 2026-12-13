//! The demos. Each is a [`Scene`]: it draws one frame of its interface into a [`Ui`] and says
//! which encoder its pictures are made with.

use std::f32::consts::{PI, TAU};

use trend::{Braille, CellEncoder, CellFrame, Density, DensityRamp, HalfBlock, Quadrant, Sextant};
use trend_3d::{Material, Mesh};
use trend_ui::Ui;

use crate::Dyn;

mod cells;
mod chorus;
mod dots;
mod drop;
mod effects;
pub(crate) mod hero;
mod intro;
mod kit;
mod model;
mod motion;
mod signal;
mod skull;
mod type_;

/// One demo: what it draws each frame.
pub trait Scene {
    /// Draws a frame. `seconds` is the page's clock.
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32);

    /// The encoder the screen's pictures are made with. A change makes a new surface.
    fn style(&self) -> Style {
        Style::HalfBlock
    }

    /// Whether cells it leaves empty show the page behind, rather than the theme's black.
    fn see_through(&self) -> bool {
        false
    }

    /// A message from the page: `code` says what, `values` say the rest. Scenes that expect
    /// none ignore them.
    fn signal(&mut self, _code: u32, _values: [i32; 4]) {}
}

/// The demos, by the number the page asks for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SceneKind {
    Hero,
    Cells,
    Model,
    Kit,
    Motion,
    Type,
    Effects,
    Signal,
    Chorus,
    Intro,
    Drop,
}

impl SceneKind {
    pub const ALL: [Self; 11] = [
        Self::Hero,
        Self::Cells,
        Self::Model,
        Self::Kit,
        Self::Motion,
        Self::Type,
        Self::Effects,
        Self::Signal,
        Self::Chorus,
        Self::Intro,
        Self::Drop,
    ];

    /// The demo the page means by `number`: its place in [`Self::ALL`].
    pub fn from_number(number: u32) -> Option<Self> {
        Self::ALL.get(number as usize).copied()
    }

    pub(crate) fn make(self) -> Box<dyn Scene> {
        match self {
            Self::Hero => Box::new(hero::Hero::new()),
            Self::Cells => Box::new(cells::Cells::new()),
            Self::Model => Box::new(model::ModelView::new()),
            Self::Kit => Box::new(kit::Kit::default()),
            Self::Motion => Box::new(motion::Lab::default()),
            Self::Type => Box::new(type_::Type::new()),
            Self::Effects => Box::new(effects::Effects::default()),
            Self::Signal => Box::new(signal::Signal::new()),
            Self::Intro => Box::new(intro::Intro::new()),
            Self::Drop => Box::new(drop::Drop::new()),
            Self::Chorus => Box::new(chorus::Chorus::new()),
        }
    }
}

/// How pixels become cells.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Style {
    /// `▀`: two pixels a cell, each its own colour.
    #[default]
    HalfBlock,
    /// `▛`: four pixels a cell, in two colours.
    Quadrant,
    /// `🬗`: six pixels a cell, in two colours.
    Sextant,
    /// `⣿`: eight dots a cell, in one colour on the background.
    Braille,
    /// ` ░▒▓█`: one shade a cell.
    Density,
    /// ` .:-=+*#%@`: one character a cell, from plain ASCII.
    Ascii,
}

impl Style {
    pub const ALL: [Self; 6] = [
        Self::HalfBlock,
        Self::Quadrant,
        Self::Sextant,
        Self::Braille,
        Self::Density,
        Self::Ascii,
    ];

    pub const LABELS: [&'static str; 6] = [
        "Half block",
        "Quadrant",
        "Sextant",
        "Braille",
        "Density",
        "ASCII",
    ];

    pub fn encoder(self) -> Dyn {
        let encoder: Box<dyn CellEncoder> = match self {
            Self::HalfBlock => Box::new(HalfBlock),
            Self::Quadrant => Box::new(Quadrant),
            Self::Sextant => Box::new(Sextant),
            Self::Braille => Box::new(Braille),
            Self::Density => Box::new(Density::new(DensityRamp::Shades, true)),
            Self::Ascii => Box::new(Density::new(DensityRamp::Ascii, true)),
        };
        encoder
    }

    pub fn label(self) -> &'static str {
        Self::LABELS[self as usize]
    }
}

/// A torus knot (`p` times round one way, `q` the other) as a tube of `radius`, with smooth
/// normals: a shape that shows off light from every side.
pub(crate) fn torus_knot(p: f32, q: f32, radius: f32, material: Material) -> Mesh {
    let (along, around) = (220_u32, 18_u32);
    let mut mesh = Mesh::default();
    mesh.materials.push(material);
    let centre = |t: f32| {
        let r = 1.0 + 0.45 * (q * t).cos();
        [r * (p * t).cos(), r * (p * t).sin(), 0.45 * (q * t).sin()]
    };
    for step in 0..along {
        let t = step as f32 / along as f32 * TAU;
        let here = centre(t);
        let ahead = centre(t + 0.001);
        let tangent = normalize(sub(ahead, here));
        let side = normalize(cross(tangent, [0.0, 0.0, 1.0]));
        let up = cross(side, tangent);
        for turn in 0..around {
            let angle = turn as f32 / around as f32 * TAU;
            let (s, c) = angle.sin_cos();
            let out = [
                side[0] * c + up[0] * s,
                side[1] * c + up[1] * s,
                side[2] * c + up[2] * s,
            ];
            mesh.positions.push([
                here[0] + out[0] * radius,
                here[1] + out[1] * radius,
                here[2] + out[2] * radius,
            ]);
            mesh.uvs.push([
                step as f32 / along as f32 * 8.0,
                turn as f32 / around as f32,
            ]);
        }
    }
    for step in 0..along {
        let next = (step + 1) % along;
        for turn in 0..around {
            let turn_next = (turn + 1) % around;
            let a = step * around + turn;
            let b = next * around + turn;
            let c = next * around + turn_next;
            let d = step * around + turn_next;
            for triangle in [[a, b, c], [a, c, d]] {
                mesh.triangles.push(triangle);
                mesh.triangle_materials.push(0);
            }
        }
    }
    mesh.ensure_normals();
    mesh.ensure_tangents();
    mesh
}

/// A UV sphere of `radius` at `centre`, added to `mesh` with `material`.
pub(crate) fn sphere(mesh: &mut Mesh, centre: [f32; 3], radius: f32, material: u32) {
    let (rings, segments) = (18_u32, 36_u32);
    let base = mesh.positions.len() as u32;
    for ring in 0..=rings {
        let theta = ring as f32 / rings as f32 * PI;
        for segment in 0..=segments {
            let phi = segment as f32 / segments as f32 * TAU;
            let direction = [
                theta.sin() * phi.cos(),
                theta.cos(),
                theta.sin() * phi.sin(),
            ];
            mesh.positions.push(std::array::from_fn(|axis| {
                centre[axis] + direction[axis] * radius
            }));
            mesh.uvs
                .push([segment as f32 / segments as f32, ring as f32 / rings as f32]);
        }
    }
    let row = segments + 1;
    for ring in 0..rings {
        for segment in 0..segments {
            let a = base + ring * row + segment;
            let (b, c, d) = (a + row, a + row + 1, a + 1);
            for triangle in [[a, d, c], [a, c, b]] {
                mesh.triangles.push(triangle);
                mesh.triangle_materials.push(material);
            }
        }
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let length = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt().max(1e-6);
    [a[0] / length, a[1] / length, a[2] / length]
}

/// A colour from a palette that runs round red, gold, teal and violet as `t` goes from 0 to 1.
pub(crate) fn palette(t: f32) -> [u8; 3] {
    let channel = |phase: f32| {
        let value = 0.5 + 0.5 * (TAU * (t + phase)).cos();
        (value * 255.0) as u8
    };
    [channel(0.0), channel(0.33), channel(0.67)]
}

/// Linear interpolation between two colours.
pub(crate) fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|index| {
        (f32::from(a[index]) + (f32::from(b[index]) - f32::from(a[index])) * t) as u8
    })
}

/// A number from 0 to 1 that depends only on what goes in: the same every time.
pub(crate) fn chance(a: u32, b: u32) -> f32 {
    let mut value = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA6B);
    value ^= value >> 15;
    value = value.wrapping_mul(0x2C1B_3C6D);
    value ^= value >> 12;
    (value & 0xFFFF) as f32 / 65535.0
}

/// A few rows slide sideways, differently eight times a second: a bad signal.
pub(crate) fn tear(cells: &mut CellFrame, seconds: f32) {
    let (width, height) = (usize::from(cells.width()), cells.height());
    if width < 4 {
        return;
    }
    let moment = (seconds * 8.0) as u32;
    for row in 0..height {
        if chance(moment, u32::from(row)) > 0.12 {
            continue;
        }
        let by = 1 + (chance(moment + 7, u32::from(row)) * 6.0) as usize;
        let line = &mut cells.cells_mut()[usize::from(row) * width..][..width];
        if chance(moment + 3, u32::from(row)) > 0.5 {
            line.rotate_left(by.min(width - 1));
        } else {
            line.rotate_right(by.min(width - 1));
        }
    }
}
