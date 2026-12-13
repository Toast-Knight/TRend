//! A skull drawn in characters. A 3D model is rendered by trend-3d into a few pixels a cell,
//! and each cell's light becomes a character: the brighter the cell, the more ink.

use trend::{Color, PixelAspect, PixelBuffer};
use trend_3d::{
    Background, Light, Material, Mesh, OrbitCamera, RenderStyle, Renderer, UpAxis, Vec3,
};

/// The skull and its jaw, made small for the page: see `assets/skull/README.md`.
const DATA: &[u8] = include_bytes!("../../assets/skull/skull.bin");

/// Rendered pixels per cell, across and down. A cell is twice as tall as wide, so each pixel
/// is square.
const ACROSS: u32 = 3;
const DOWN: u32 = 6;

/// Characters from the least ink to the most, as the page's terminal font draws them.
pub const RAMP: &[u8] =
    b"`'.-_\",:^=!(><)}{+;*?iv/\\|Lx7z1csloTrjtJ[~]Fa0%Y2enfZCuX36$E4PV95SOKG&8AUD#HRQWNB@M";

/// Where the head is turned and how far the mouth is open. Angles are in radians.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub jaw: f32,
    pub pitch: f32,
    pub yaw: f32,
    pub roll: f32,
    /// Moves the head, in the model's units (the skull is about 50 across).
    pub x: f32,
    pub y: f32,
}

struct Part {
    positions: Vec<Vec3>,
    dark: Vec<u8>,
    triangles: Vec<[u32; 3]>,
}

pub struct Skull {
    cranium: Part,
    jaw: Part,
    hinge: Vec3,
    mesh: Mesh,
    /// Each triangle corner's normal with the mouth shut and the head straight, worked out once:
    /// each frame they are only turned, which is far cheaper than working them out again.
    rest_normals: Vec<Vec3>,
    /// The first corner that belongs to the jaw.
    jaw_corners: usize,
    camera: OrbitCamera,
    renderer: Renderer,
    pixels: Option<PixelBuffer>,
    light: Vec<f32>,
}

/// Reads the packed model (format in `assets/skull/README.md`).
fn read(data: &[u8]) -> Option<(Part, Part, Vec3)> {
    let mut at = 4;
    if data.get(..4)? != b"TSK1" {
        return None;
    }
    let mut take = |count: usize| -> Option<&[u8]> {
        let bytes = data.get(at..at + count)?;
        at += count;
        Some(bytes)
    };
    let mut parts = Vec::new();
    for _ in 0..2 {
        let counts = take(8)?;
        let vertices = u32::from_le_bytes(counts[..4].try_into().ok()?) as usize;
        let triangles = u32::from_le_bytes(counts[4..].try_into().ok()?) as usize;
        let floats = take(24)?;
        let float = |index: usize| {
            f32::from_le_bytes(
                floats[index * 4..index * 4 + 4]
                    .try_into()
                    .unwrap_or([0; 4]),
            )
        };
        let (low, scale) = (
            [float(0), float(1), float(2)],
            [float(3), float(4), float(5)],
        );
        let positions = take(vertices * 6)?
            .as_chunks::<6>()
            .0
            .iter()
            .map(|chunk| {
                let mut point = [0.0; 3];
                for axis in 0..3 {
                    let value = i16::from_le_bytes([chunk[axis * 2], chunk[axis * 2 + 1]]);
                    point[axis] = low[axis] + (f32::from(value) + 32768.0) / 65535.0 * scale[axis];
                }
                point
            })
            .collect();
        let dark = take(vertices)?.to_vec();
        let triangles = take(triangles * 6)?
            .as_chunks::<6>()
            .0
            .iter()
            .map(|chunk| {
                let index = |n: usize| u32::from(u16::from_le_bytes([chunk[n], chunk[n + 1]]));
                [index(0), index(2), index(4)]
            })
            .collect();
        parts.push(Part {
            positions,
            dark,
            triangles,
        });
    }
    let hinge = take(12)?;
    let float = |index: usize| {
        f32::from_le_bytes(hinge[index * 4..index * 4 + 4].try_into().unwrap_or([0; 4]))
    };
    let jaw = parts.pop()?;
    let cranium = parts.pop()?;
    Some((cranium, jaw, [float(0), float(1), float(2)]))
}

impl Skull {
    pub fn new() -> Self {
        let (cranium, jaw, hinge) = read(DATA).expect("the skull data is part of the program");
        let mut mesh = Mesh::default();
        let offset = cranium.positions.len() as u32;
        mesh.triangles.extend_from_slice(&cranium.triangles);
        mesh.triangles.extend(
            jaw.triangles
                .iter()
                .map(|t| [t[0] + offset, t[1] + offset, t[2] + offset]),
        );
        // Bone, going black in the eye sockets, the nose and inside the mouth.
        mesh.vertex_colors = cranium
            .dark
            .iter()
            .chain(&jaw.dark)
            .map(|&dark| {
                // Anything more than a little dark goes fully black, so the eyes, nose and
                // mouth read as holes.
                let t = ((f32::from(dark) - 30.0) / 90.0).clamp(0.0, 1.0);
                let bone = 1.0 - t * t * (3.0 - 2.0 * t);
                let shade = |value: f32| (value * bone) as u8;
                [shade(170.0), shade(166.0), shade(158.0), 255]
            })
            .collect();
        mesh.positions = cranium
            .positions
            .iter()
            .chain(&jaw.positions)
            .copied()
            .collect();
        mesh.ensure_normals();
        let rest_normals = mesh.corner_normals.clone();
        let jaw_corners = cranium.triangles.len() * 3;
        let mut camera = OrbitCamera::framing_mesh(&mesh, UpAxis::Y).unwrap_or_default();
        camera.yaw = 0.0;
        camera.pitch = 0.0;
        camera.distance *= 0.9;
        Self {
            cranium,
            jaw,
            hinge,
            mesh,
            rest_normals,
            jaw_corners,
            camera,
            renderer: Renderer::new(),
            pixels: None,
            light: Vec::new(),
        }
    }

    /// The skull as a plain model for the 3D viewer: jaw shut, grey where it is bone and black
    /// in the hollows, so a material's colour shows through, with every triangle on material 0.
    pub fn statue(&self) -> Mesh {
        let mut mesh = self.mesh.clone();
        mesh.vertex_colors = mesh
            .vertex_colors
            .iter()
            .map(|&[red, ..]| {
                let level = (f32::from(red) / 170.0 * 255.0).min(255.0) as u8;
                [level, level, level, 255]
            })
            .collect();
        mesh.triangle_materials = vec![0; mesh.triangles.len()];
        mesh.materials = vec![Material::new("bone")];
        mesh
    }

    /// Draws the skull in `pose` for a space `columns` by `rows` cells, and returns how much
    /// light falls in each cell, 0 to 1, row by row.
    pub fn light(&mut self, pose: Pose, columns: u16, rows: u16) -> &[f32] {
        self.light_at(pose, columns, rows, ACROSS, DOWN)
    }

    /// Draws the skull in `pose` as `width` by `height` square pixels and returns each pixel's
    /// light, 0 to 1, row by row: for pictures made of dots rather than characters. A cell
    /// holds two by four of them.
    pub fn dots(&mut self, pose: Pose, width: u16, height: u16) -> &[f32] {
        self.light_at(pose, width, height, 1, 1)
    }

    /// The light of each block of `across` by `down` pixels in a picture `columns` by `rows`
    /// blocks.
    fn light_at(&mut self, pose: Pose, columns: u16, rows: u16, across: u32, down: u32) -> &[f32] {
        let (columns, rows) = (u32::from(columns.max(1)), u32::from(rows.max(1)));
        // The jaw swings open about its hinge, gliding forward a little as it does.
        let (sin_jaw, cos_jaw) = pose.jaw.max(0.0).sin_cos();
        let glide = [0.0, -pose.jaw * 1.5, pose.jaw * 4.0];
        let hinge = self.hinge;
        let turn = head_turn(pose);
        let moved = [pose.x, pose.y, 0.0];
        self.mesh.positions.clear();
        self.mesh.positions.extend(
            self.cranium
                .positions
                .iter()
                .map(|&point| add(rotate(&turn, point), moved)),
        );
        self.mesh
            .positions
            .extend(self.jaw.positions.iter().map(|&point| {
                let [x, y, z] = [
                    point[0] - hinge[0],
                    point[1] - hinge[1],
                    point[2] - hinge[2],
                ];
                let opened = [
                    x + hinge[0] + glide[0],
                    y * cos_jaw - z * sin_jaw + hinge[1] + glide[1],
                    y * sin_jaw + z * cos_jaw + hinge[2] + glide[2],
                ];
                add(rotate(&turn, opened), moved)
            }));
        let jaw_turn = multiply(
            &turn,
            &[
                [1.0, 0.0, 0.0],
                [0.0, cos_jaw, -sin_jaw],
                [0.0, sin_jaw, cos_jaw],
            ],
        );
        self.mesh.corner_normals.clear();
        self.mesh
            .corner_normals
            .extend(
                self.rest_normals
                    .iter()
                    .enumerate()
                    .map(|(corner, &normal)| {
                        if corner < self.jaw_corners {
                            rotate(&turn, normal)
                        } else {
                            rotate(&jaw_turn, normal)
                        }
                    }),
            );

        let (width, height) = (columns * across, rows * down);
        let pixels = match &mut self.pixels {
            Some(pixels) if pixels.width() == width && pixels.height() == height => pixels,
            slot => slot.insert(PixelBuffer::new(width, height).expect("a small picture")),
        };
        let style = RenderStyle {
            background: Background::Solid([0, 0, 0]),
            exposure: 0.6,
            environment_strength: 0.3,
            light: Light {
                color: [255, 255, 255],
                intensity: 1.8,
                azimuth: -18.0,
                elevation: 22.0,
            },
            ..RenderStyle::default()
        };
        let square = PixelAspect {
            width: 1,
            height: 1,
        };
        self.renderer
            .render(&self.mesh, &self.camera, &style, pixels.view_mut(), square);

        // Each cell's light: the mean brightness of its pixels.
        self.light.clear();
        self.light.resize((columns * rows) as usize, 0.0);
        let stride = (width * 4) as usize;
        let bytes = pixels.pixels();
        for row in 0..rows {
            for column in 0..columns {
                let mut sum = 0u32;
                for y in row * down..(row + 1) * down {
                    let start = y as usize * stride + (column * across) as usize * 4;
                    for pixel in bytes[start..start + across as usize * 4].as_chunks::<4>().0 {
                        sum += u32::from(pixel[0]) * 54
                            + u32::from(pixel[1]) * 183
                            + u32::from(pixel[2]) * 19;
                    }
                }
                self.light[(row * columns + column) as usize] =
                    sum as f32 / (256.0 * 255.0 * (across * down) as f32);
            }
        }
        &self.light
    }
}

/// The head's turn: yaw about the up axis, then pitch, then roll (the order three.js calls
/// "YXZ"), as a 3 × 3 matrix.
fn head_turn(pose: Pose) -> [[f32; 3]; 3] {
    let (sy, cy) = pose.yaw.sin_cos();
    let (sx, cx) = pose.pitch.sin_cos();
    let (sz, cz) = pose.roll.sin_cos();
    let y = [[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]];
    let x = [[1.0, 0.0, 0.0], [0.0, cx, -sx], [0.0, sx, cx]];
    let z = [[cz, -sz, 0.0], [sz, cz, 0.0], [0.0, 0.0, 1.0]];
    multiply(&multiply(&y, &x), &z)
}

fn multiply(a: &[[f32; 3]; 3], b: &[[f32; 3]; 3]) -> [[f32; 3]; 3] {
    let mut out = [[0.0; 3]; 3];
    for (row, out_row) in out.iter_mut().enumerate() {
        for (column, value) in out_row.iter_mut().enumerate() {
            *value = (0..3).map(|k| a[row][k] * b[k][column]).sum();
        }
    }
    out
}

fn rotate(matrix: &[[f32; 3]; 3], point: Vec3) -> Vec3 {
    [0, 1, 2].map(|row| {
        matrix[row][0] * point[0] + matrix[row][1] * point[1] + matrix[row][2] * point[2]
    })
}

fn add(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// A number from 0 to 1 that looks random but is always the same for the same three numbers.
pub fn hash(a: i32, b: i32, c: i32) -> f32 {
    let mut x = (a as u32).wrapping_mul(0x9E37_79B1)
        ^ (b as u32).wrapping_mul(0x85EB_CA77)
        ^ (c as u32).wrapping_mul(0xC2B2_AE3D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    x = x.wrapping_mul(0x297A_2D39);
    x ^= x >> 15;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// A grey, 0 black to 1 white.
pub fn grey(level: f32) -> Color {
    let value = (level.clamp(0.0, 1.0) * 238.0 + 8.0) as u8;
    Color::rgb(value, value, value)
}

/// The character and brightness (0 to 1) for a cell of the skull that `lit` light reaches:
/// denser for brighter, re-rolled now and then so the skull crawls.
pub fn cell_glyph(lit: f32, column: i32, row: i32, seconds: f32) -> (char, f32) {
    let glyphs = RAMP.len() as f32;
    let tick = (seconds * (4.0 + 10.0 * hash(column, row, 1)) + hash(column, row, 2) * 7.0) as i32;
    let roll = hash(column, row, tick);
    let index = ((lit.powf(0.8) * 0.9 + (roll - 0.5) * 0.28) * glyphs).clamp(0.0, glyphs - 1.0);
    let bright = (lit.powf(1.6) * 1.3 * (0.5 + 0.6 * hash(column, row, tick + 9))).min(1.0);
    (RAMP[index as usize] as char, bright)
}
