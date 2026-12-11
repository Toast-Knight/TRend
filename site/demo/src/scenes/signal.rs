//! The background behind the page: a slow loop in black and white dither. Skulls drift across
//! leaving copies; hatched rings pulse around a checkered skull; hatched cubes turn; a field of
//! symbols breathes. Each scene comes in as checker blocks and leaves by melting down the
//! screen in drips.

use std::f32::consts::TAU;

use trend::{Cell, CellFrame, Color, PixelAspect, PixelBuffer};
use trend_3d::{Background, Light, Mesh, OrbitCamera, RenderStyle, Renderer, UpAxis, Vec3};
use trend_ui::Ui;

use super::Scene;
use super::dots::{Dots, Texture, bayer, blank};
use super::skull::{Pose, Skull, grey, hash};
use crate::Dyn;

/// Seconds each scene lasts, how long it takes to come in, and how long it melts at the end.
const LENGTH: f32 = 16.0;
const ENTER: f32 = 1.4;
const MELT: f32 = 2.6;
const SCENES: usize = 4;

/// Symbols from nothing to full, for the breathing field.
const SYMBOLS: [char; 10] = [' ', '.', ':', '+', 'x', 'X', '%', '#', '@', '▓'];

struct Drifter {
    /// The top left corner, in dots, and dots a second across.
    x: f32,
    base: f32,
    speed: f32,
    phase: f32,
    /// Where it left its last copy.
    copied: f32,
}

pub struct Signal {
    skull: Skull,
    cubes: Cubes,
    dots: Dots,
    trail: Dots,
    frame: CellFrame,
    held: Vec<(u32, Color)>,
    scene: usize,
    drifters: Vec<Drifter>,
    thrown: i32,
    /// When the next skull sets off.
    next: f32,
    last: f32,
}

impl Signal {
    pub fn new() -> Self {
        Self {
            skull: Skull::new(),
            cubes: Cubes::default(),
            dots: Dots::default(),
            trail: Dots::default(),
            frame: CellFrame::default(),
            held: Vec::new(),
            scene: usize::MAX,
            drifters: Vec::new(),
            thrown: 0,
            next: 0.0,
            last: 0.0,
        }
    }

    /// Skulls drifting slowly across, leaving whole copies of themselves a skull apart.
    fn trails(&mut self, seconds: f32, step: f32) {
        let (width, height) = (self.dots.width as f32, self.dots.height as f32);
        let size = ((height * 0.42) as u16 / 4 * 4).max(8);
        let span = f32::from(size);
        if self.drifters.len() < 2 && seconds >= self.next {
            let n = self.thrown;
            self.thrown += 1;
            self.next = seconds + 3.5 + 4.0 * hash(n, 9, 0);
            let rightward = n % 2 == 0;
            self.drifters.push(Drifter {
                x: if rightward { -span } else { width },
                base: height * (0.08 + 0.45 * hash(n, 1, 0)),
                speed: if rightward { 1.0 } else { -1.0 } * (9.0 + 7.0 * hash(n, 2, 0)),
                phase: TAU * hash(n, 3, 0),
                copied: f32::MAX,
            });
        }
        self.trail.fade((-step / 9.0).exp());
        let mut live = Vec::new();
        self.drifters.retain_mut(|drifter| {
            drifter.x += drifter.speed * step;
            drifter.x > -span - 2.0 && drifter.x < width + 2.0
        });
        for drifter in &mut self.drifters {
            let y = drifter.base + (seconds * 0.5 + drifter.phase).sin() * height * 0.08;
            let pose = Pose {
                jaw: 0.03 + 0.12 * (seconds * 1.7 + drifter.phase).sin().max(0.0),
                yaw: 0.5 * (seconds * 0.35 + drifter.phase).sin() + drifter.speed.signum() * 0.3,
                pitch: 0.08 * (seconds * 0.6 + drifter.phase).sin(),
                roll: 0.1 * (seconds * 0.4 + drifter.phase).sin(),
                ..Pose::default()
            };
            let copy =
                drifter.copied == f32::MAX || (drifter.x - drifter.copied).abs() >= span * 1.1;
            if copy {
                drifter.copied = drifter.x;
            }
            live.push((pose, drifter.x as i32, y as i32, copy));
        }
        for (pose, left, top, copy) in live {
            let light = self.skull.dots(pose, size, size).to_vec();
            if copy {
                stamp(&mut self.trail, &light, size, left, top, 0.75);
            }
            self.dots.over(&self.trail);
            stamp(&mut self.dots, &light, size, left, top, 1.0);
        }
        if self.drifters.is_empty() {
            self.dots.over(&self.trail);
        }
    }

    /// Hatched rings pulsing out from a checkered skull, with stripes glitching across.
    fn rings(&mut self, seconds: f32) {
        let (width, height) = (self.dots.width as i32, self.dots.height as i32);
        let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
        let reach = cx.hypot(cy);
        for y in 0..height {
            for x in 0..width {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let r = dx.hypot(dy);
                let wobble = r + 3.0 * (dy.atan2(dx) * 3.0 + seconds * 0.7).sin();
                let band = ((wobble - seconds * 6.0) / 9.0).floor() as i32;
                if band.rem_euclid(2) == 1 {
                    continue;
                }
                let texture = [Texture::Lines, Texture::Diagonal, Texture::Checker]
                    [(band / 2).rem_euclid(3) as usize];
                if texture.ink(x, y) {
                    self.dots.set(x, y, 0.95 - 0.55 * (r / reach));
                }
            }
        }
        // Now and then a block of stripes tears across.
        let slot = (seconds * 3.0) as i32;
        if hash(slot, 1, 7) < 0.35 {
            let (bw, bh) = (width / 4, height / 6);
            let left = (hash(slot, 2, 7) * (width - bw) as f32) as i32;
            let top = (hash(slot, 3, 7) * (height - bh) as f32) as i32;
            for y in top..top + bh {
                for x in left..left + bw {
                    let on = (x + y + slot * 3).rem_euclid(6) < 3;
                    self.dots.set(x, y, if on { 1.0 } else { 0.0 });
                }
            }
        }
        let size = ((height as f32 * 0.62) as u16 / 4 * 4).max(8);
        let pose = Pose {
            jaw: 0.03 + 0.18 * (seconds * 2.3).sin().max(0.0) * (seconds * 0.4).sin().abs(),
            yaw: 0.6 * (seconds * 0.4).sin(),
            pitch: 0.06 * (seconds * 0.7).sin(),
            ..Pose::default()
        };
        let light = self.skull.dots(pose, size, size).to_vec();
        let left = (cx - f32::from(size) / 2.0) as i32;
        let top = (cy - f32::from(size) / 2.0) as i32;
        stamp(&mut self.dots, &light, size, left, top, 1.0);
    }

    /// Hatched cubes turning slowly: the brighter a face, the denser its hatching.
    fn cubes(&mut self, seconds: f32) {
        let (width, height) = (self.dots.width as u32, self.dots.height as u32);
        let light = self.cubes.render(seconds, width, height);
        for y in 0..height as i32 {
            for x in 0..width as i32 {
                let lit = light[y as usize * width as usize + x as usize].min(1.0);
                let texture = if lit > 0.82 {
                    Texture::Solid
                } else if lit > 0.6 {
                    Texture::Checker
                } else if lit > 0.36 {
                    Texture::Diagonal
                } else if lit > 0.12 {
                    Texture::Lines
                } else {
                    continue;
                };
                if texture.ink(x, y) {
                    self.dots.set(x, y, 0.3 + 0.7 * lit);
                }
            }
        }
    }

    /// A field of symbols breathing in waves, drifting slowly sideways.
    fn symbols(&mut self, seconds: f32, columns: u16, rows: u16) {
        let drift = (seconds * 1.5) as i32;
        let cells = self.frame.cells_mut();
        for row in (0..i32::from(rows)).step_by(2) {
            for column in (0..i32::from(columns)).filter(|c| (c + drift).rem_euclid(4) == 0) {
                let dx = column as f32 - f32::from(columns) / 2.0;
                let dy = (row as f32 - f32::from(rows) / 2.0) * 2.0;
                let distance = dx.hypot(dy);
                let wave = 0.5
                    + 0.5
                        * (distance * 0.16 - seconds * 1.1
                            + 2.0 * (seconds * 0.3 + row as f32 * 0.15).sin())
                        .sin();
                let index = (wave * (SYMBOLS.len() - 1) as f32).round() as usize;
                if index == 0 {
                    continue;
                }
                let cell = &mut cells[row as usize * usize::from(columns) + column as usize];
                cell.glyph = SYMBOLS[index] as u32;
                cell.foreground = grey(0.15 + 0.8 * wave);
                cell.attributes = Cell::BOLD;
            }
        }
    }

    /// Melts the frame down the screen: each column slides down at its own speed, leaving a
    /// drip behind where it was, and everything fades. `progress` runs from 0 to 1.
    fn melt(&mut self, progress: f32, columns: u16, rows: u16) {
        let fade = (1.0 - progress).powf(0.7);
        self.held.clear();
        self.held.extend(
            self.frame
                .cells()
                .iter()
                .map(|cell| (cell.glyph, cell.foreground)),
        );
        let lit = |(glyph, _): (u32, Color)| glyph != ' ' as u32;
        let (columns, rows) = (usize::from(columns), usize::from(rows));
        let cells = self.frame.cells_mut();
        for x in 0..columns {
            let speed = 0.3 + 1.2 * hash(x as i32, 4, 11);
            let drop = (progress * progress * rows as f32 * speed * 1.5) as usize;
            for y in 0..rows {
                let cell = &mut cells[y * columns + x];
                let here = self.held[y * columns + x];
                let (glyph, color) = if y >= drop && lit(self.held[(y - drop) * columns + x]) {
                    self.held[(y - drop) * columns + x]
                } else if drop > 0 && lit(here) {
                    let streak = if hash(x as i32, y as i32, 5) < 0.5 {
                        '│'
                    } else {
                        '┃'
                    };
                    (streak as u32, grey(0.35))
                } else {
                    (' ' as u32, grey(0.0))
                };
                cell.glyph = glyph;
                cell.foreground = scale(color, fade);
            }
        }
    }
}

/// Stamps a skull rendered as `size` by `size` dots at `(left, top)`: ordered dither turns its
/// light into checkers, and the dark inside its outline rubs out what was under it.
fn stamp(dots: &mut Dots, light: &[f32], size: u16, left: i32, top: i32, brightness: f32) {
    let size = i32::from(size);
    for y in 0..size {
        for x in 0..size {
            let lit = (light[(y * size + x) as usize] * 1.25).min(1.0);
            if lit < 0.03 {
                continue;
            }
            let (px, py) = (left + x, top + y);
            let on = lit > bayer(px, py) * 0.85 + 0.08;
            dots.set(
                px,
                py,
                if on {
                    (0.3 + 0.7 * lit) * brightness
                } else {
                    0.0
                },
            );
        }
    }
}

fn scale(color: Color, by: f32) -> Color {
    let channel = |value: u8| (f32::from(value) * by) as u8;
    Color::rgb(
        channel(color.red),
        channel(color.green),
        channel(color.blue),
    )
}

impl Scene for Signal {
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        let (columns, rows) = (area.width, area.height);
        let step = (seconds - self.last).clamp(0.0, 0.1);
        self.last = seconds;
        let resized = self.dots.fit(columns, rows);
        self.trail.fit(columns, rows);
        let scene = (seconds / LENGTH) as usize % SCENES;
        let local = seconds % LENGTH;
        if scene != self.scene || resized {
            self.scene = scene;
            self.trail.clear();
            self.drifters.clear();
            self.next = seconds;
        }
        self.frame.resize(columns, rows).ok();
        blank(&mut self.frame, false);
        self.dots.clear();
        match scene {
            0 => self.trails(seconds, step),
            1 => self.rings(seconds),
            2 => self.cubes(seconds),
            _ => self.symbols(seconds, columns, rows),
        }
        self.dots.draw(&mut self.frame, columns, grey);

        // Coming in: blocks of two by two cells appear in dither order.
        if local < ENTER {
            let progress = local / ENTER;
            for (index, cell) in self.frame.cells_mut().iter_mut().enumerate() {
                let (x, y) = (index % usize::from(columns), index / usize::from(columns));
                if bayer(x as i32 / 2, y as i32 / 2) > progress {
                    cell.glyph = ' ' as u32;
                }
            }
        }
        // Going out: it melts.
        if local > LENGTH - MELT {
            self.melt((local - (LENGTH - MELT)) / MELT, columns, rows);
        }
        ui.cells(i32::from(area.x), i32::from(area.y), &self.frame);
    }
}

/// Cubes floating and turning, rendered by trend-3d.
#[derive(Default)]
struct Cubes {
    renderer: Option<Renderer>,
    camera: Option<OrbitCamera>,
    mesh: Mesh,
    pixels: Option<PixelBuffer>,
    light: Vec<f32>,
}

/// Where the cubes float, how big they are, and how fast they turn.
const CUBES: [(f32, f32, f32, f32); 7] = [
    (-7.5, 2.0, 1.5, 0.9),
    (-2.8, -2.2, 1.2, 1.3),
    (2.4, 2.6, 1.7, 0.7),
    (7.2, -1.4, 1.4, 1.1),
    (0.0, 0.2, 1.9, 0.5),
    (-5.2, -3.4, 0.9, 1.6),
    (5.0, 3.6, 1.0, 1.4),
];

impl Cubes {
    fn render(&mut self, seconds: f32, width: u32, height: u32) -> &[f32] {
        const CORNERS: [Vec3; 8] = [
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
        ];
        const FACES: [[u32; 3]; 12] = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [3, 6, 2],
            [3, 7, 6],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ];
        self.mesh.positions.clear();
        self.mesh.triangles.clear();
        for (index, &(x, y, size, speed)) in CUBES.iter().enumerate() {
            let k = index as f32;
            let turn = rotation(
                seconds * 0.31 * speed + k,
                seconds * 0.43 * speed + k * 2.0,
                seconds * 0.17 * speed,
            );
            let lift = 0.5 * (seconds * 0.5 + k).sin();
            let base = self.mesh.positions.len() as u32;
            for corner in CORNERS {
                let [a, b, c] = corner.map(|value| value * size * 0.75);
                let turned =
                    [0, 1, 2].map(|row| turn[row][0] * a + turn[row][1] * b + turn[row][2] * c);
                self.mesh
                    .positions
                    .push([turned[0] + x * 1.25, turned[1] + y + lift, turned[2]]);
            }
            self.mesh
                .triangles
                .extend(FACES.iter().map(|face| face.map(|corner| corner + base)));
        }
        self.mesh.corner_normals.clear();
        self.mesh.compute_normals(20.0);
        let camera = self.camera.get_or_insert_with(|| {
            let mut camera = OrbitCamera::framing_mesh(&self.mesh, UpAxis::Y).unwrap_or_default();
            camera.yaw = 0.0;
            camera.pitch = 0.0;
            camera.target = [0.0, 0.0, 0.0];
            camera.distance *= 0.8;
            camera
        });
        let pixels = match &mut self.pixels {
            Some(pixels) if pixels.width() == width && pixels.height() == height => pixels,
            slot => slot.insert(PixelBuffer::new(width.max(1), height.max(1)).expect("a picture")),
        };
        let style = RenderStyle {
            background: Background::Solid([0, 0, 0]),
            base_color: [235, 235, 235],
            exposure: 0.55,
            environment_strength: 0.2,
            light: Light {
                color: [255, 255, 255],
                intensity: 1.9,
                azimuth: -35.0,
                elevation: 40.0,
            },
            cull_back_faces: true,
            ..RenderStyle::default()
        };
        let square = PixelAspect {
            width: 1,
            height: 1,
        };
        self.renderer.get_or_insert_with(Renderer::new).render(
            &self.mesh,
            camera,
            &style,
            pixels.view_mut(),
            square,
        );
        self.light.clear();
        self.light
            .extend(pixels.pixels().as_chunks::<4>().0.iter().map(|pixel| {
                (u32::from(pixel[0]) * 54 + u32::from(pixel[1]) * 183 + u32::from(pixel[2]) * 19)
                    as f32
                    / (256.0 * 255.0)
            }));
        &self.light
    }
}

/// A turn about x, then y, then z, as a 3 × 3 matrix.
fn rotation(x: f32, y: f32, z: f32) -> [[f32; 3]; 3] {
    let (sx, cx) = x.sin_cos();
    let (sy, cy) = y.sin_cos();
    let (sz, cz) = z.sin_cos();
    [
        [cy * cz, sx * sy * cz - cx * sz, cx * sy * cz + sx * sz],
        [cy * sz, sx * sy * sz + cx * cz, cx * sy * sz - sx * cz],
        [-sy, sx * cy, cx * cy],
    ]
}
