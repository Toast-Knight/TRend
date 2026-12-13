//! A 3D viewer: a model lit by its surroundings, turned with the pointer, with an interface
//! beside it to change how it is drawn.

use std::sync::Arc;

use trend::Color;
use trend::text::TextStyle;
use trend_3d::{
    Background, Environment, EnvironmentPreset, Material, Mesh, OrbitCamera, RenderMode,
    RenderStyle, UpAxis,
};
use trend_term::MouseAction;
use trend_ui::{Motion, Side, Ui};

use super::skull::Skull;
use super::{Scene, Style, sphere, torus_knot};
use crate::Dyn;

const MODELS: [&str; 4] = ["Spheres", "Skull", "Torus knot", "Trefoil"];

/// What the skull and the knots can be made of: name, colour, how metal, how rough.
const MATERIALS: [(&str, [u8; 3], f32, f32); 7] = [
    ("Bone", [205, 196, 180], 0.0, 0.6),
    ("Gold", [255, 200, 110], 1.0, 0.22),
    ("Chrome", [235, 236, 240], 1.0, 0.06),
    ("Copper", [240, 140, 90], 1.0, 0.35),
    ("Ceramic", [236, 236, 230], 0.0, 0.25),
    ("Jade", [70, 190, 130], 0.0, 0.18),
    ("Glass blue", [120, 200, 255], 0.2, 0.25),
];
/// The material each model starts in.
const STARTS: [usize; 4] = [0, 0, 6, 1];
const SKIES: [&str; 6] = ["Studio", "Sky", "Sunset", "Night", "Neon", "Overcast"];
const MODES: [&str; 3] = ["Shaded", "Shaded + edges", "Wireframe"];

pub struct ModelView {
    meshes: [Mesh; 4],
    model: usize,
    material: usize,
    sky: usize,
    mode: usize,
    encoder: usize,
    spin: bool,
    exposure: f32,
    camera: OrbitCamera,
    environments: Vec<Option<Arc<Environment>>>,
    renderer: trend_3d::Renderer,
    drag: Option<(f32, f32)>,
    panel: bool,
}

/// Ten spheres from mirror-smooth to rough, in metal and in plastic, and a glowing one.
fn spheres() -> Mesh {
    let mut mesh = Mesh::default();
    for (row, metallic) in [(0, 1.0_f32), (1, 0.0)] {
        for column in 0..5 {
            let roughness = 0.05 + column as f32 * 0.23;
            mesh.materials.push(Material {
                color: if metallic > 0.5 {
                    [255, 215, 150, 255]
                } else {
                    [200, 40, 60, 255]
                },
                metallic,
                roughness,
                ..Material::new("sphere")
            });
            let material = mesh.materials.len() as u32 - 1;
            sphere(
                &mut mesh,
                [column as f32 * 2.2 - 4.4, 1.1 - row as f32 * 2.2, 0.0],
                1.0,
                material,
            );
        }
    }
    mesh.ensure_normals();
    mesh.ensure_tangents();
    mesh
}

impl ModelView {
    pub fn new() -> Self {
        let meshes = [
            spheres(),
            Skull::new().statue(),
            torus_knot(3.0, 4.0, 0.22, Material::new("knot")),
            torus_knot(2.0, 3.0, 0.42, Material::new("trefoil")),
        ];
        let camera = OrbitCamera::framing_mesh(&meshes[0], UpAxis::Y).unwrap_or_default();
        let mut view = Self {
            meshes,
            model: 0,
            material: 0,
            sky: 0,
            mode: 0,
            encoder: 0,
            spin: true,
            exposure: 0.5,
            camera,
            environments: vec![None; SKIES.len()],
            renderer: trend_3d::Renderer::new(),
            drag: None,
            panel: true,
        };
        for (model, &start) in STARTS.iter().enumerate().skip(1) {
            view.dress(model, start);
        }
        view
    }

    /// Makes model `model` (not the spheres, which show a range of materials) of material
    /// `material`.
    fn dress(&mut self, model: usize, material: usize) {
        let (name, [red, green, blue], metallic, roughness) = MATERIALS[material];
        if let Some(slot) = self.meshes[model].materials.first_mut() {
            *slot = Material {
                color: [red, green, blue, 255],
                metallic,
                roughness,
                ..Material::new(name)
            };
        }
    }

    fn environment(&mut self) -> Arc<Environment> {
        let preset = EnvironmentPreset::ALL[self.sky];
        self.environments[self.sky]
            .get_or_insert_with(|| Arc::new(Environment::preset(preset)))
            .clone()
    }
}

impl Scene for ModelView {
    fn style(&self) -> Style {
        Style::ALL[self.encoder]
    }

    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, _seconds: f32) {
        let area = ui.area();
        let panel_width = 30.min(area.width / 2);
        // The model is drawn beside the panel while it is open, so the panel never covers it.
        let picture = if self.panel {
            trend_ui::Rect::new(
                area.x,
                area.y,
                area.width.saturating_sub(panel_width),
                area.height,
            )
        } else {
            area
        };
        // Turn with a drag, zoom with the wheel.
        for input in ui.mouse(picture, "model") {
            match input.action {
                MouseAction::Down(_) => self.drag = Some((input.x, input.y)),
                MouseAction::Drag(_) => {
                    if let Some((x, y)) = self.drag {
                        self.camera
                            .orbit((input.x - x) * 0.06, (input.y - y) * 0.12);
                        self.spin = false;
                    }
                    self.drag = Some((input.x, input.y));
                }
                MouseAction::Up(_) => self.drag = None,
                MouseAction::ScrollUp => self.camera.zoom(0.9),
                MouseAction::ScrollDown => self.camera.zoom(1.1),
                _ => {}
            }
        }
        if self.spin {
            self.camera.orbit(0.004, 0.0);
        }
        // [snippet:model]
        let style = RenderStyle {
            mode: RenderMode::ALL[self.mode],
            environment: Some(self.environment()),
            background: Background::Solid([0, 0, 0]),
            exposure: 0.4 + self.exposure * 1.6,
            ..RenderStyle::default()
        };
        let mesh = &self.meshes[self.model];
        let (camera, renderer) = (&self.camera, &mut self.renderer);
        let aspect = ui.spec().pixel_aspect();
        ui.picture(picture, |pixels| {
            renderer.render(mesh, camera, &style, pixels, aspect);
        });
        // [/snippet]
        // The panel slides in from the right over the picture.
        let panel = trend_ui::Rect::new(
            area.right().saturating_sub(panel_width),
            area.y,
            panel_width,
            area.height,
        );
        let motion = Motion::bounce(Side::Right).with_fade().within();
        let shown = self.panel;
        let mut changed_model = false;
        ui.animated("panel", shown, motion, panel, |ui| {
            ui.fill(panel, Color::rgb(12, 12, 12));
            let mut inner = ui.panel(panel, " View ");
            inner = inner.inset_by(1, 0);
            let mut row = |ui: &mut Ui<'_, Dyn>, label: &str| {
                let line = inner.take_top(2);
                ui.text(
                    line.row(0),
                    label,
                    TextStyle::new(Color::rgb(150, 160, 175)),
                );
                line.row(1)
            };
            let line = row(ui, "Model");
            changed_model = ui.cycler(line, "model", &MODELS, &mut self.model).changed;
            if changed_model {
                self.material = STARTS[self.model];
            }
            let line = row(ui, "Made of");
            if self.model == 0 {
                ui.text(
                    line,
                    "metal top, plastic below",
                    TextStyle::new(Color::rgb(110, 116, 126)),
                );
            } else {
                let names: Vec<&str> = MATERIALS.iter().map(|(name, ..)| *name).collect();
                if ui
                    .cycler(line, "material", &names, &mut self.material)
                    .changed
                {
                    self.dress(self.model, self.material);
                }
            }
            let line = row(ui, "Surroundings");
            ui.cycler(line, "sky", &SKIES, &mut self.sky);
            let line = row(ui, "Drawn as");
            ui.cycler(line, "mode", &MODES, &mut self.mode);
            let line = row(ui, "Cells");
            ui.cycler(line, "encoder", &Style::LABELS, &mut self.encoder);
            let line = row(ui, "Light");
            ui.slider(line, "exposure", &mut self.exposure);
            let line = inner.take_top(2).row(1);
            ui.toggle(line, "Turn by itself", &mut self.spin);
            let help = inner.take_bottom(3);
            let triangles = self.meshes[self.model].triangles.len();
            ui.text(
                help.row(0),
                &format!("{triangles} triangles"),
                TextStyle::new(Color::rgb(95, 215, 255)),
            );
            ui.text(
                help.row(1),
                "Drag: turn. Wheel: zoom.",
                TextStyle::new(Color::rgb(130, 138, 150)),
            );
            ui.text(
                help.row(2),
                "Press P for the panel.",
                TextStyle::new(Color::rgb(130, 138, 150)),
            );
        });
        if changed_model
            && let Some(camera) = OrbitCamera::framing_mesh(&self.meshes[self.model], UpAxis::Y)
        {
            self.camera = camera;
        }
        if ui.pressed(trend_term::Key::Char('p')) {
            self.panel = !self.panel;
        }
    }
}
