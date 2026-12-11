//! The same picture through four encoders side by side: how many pixels each cell holds.

use std::sync::Arc;

use trend::text::TextStyle;
use trend::{Cell, Color, Surface, TerminalCapabilities, TerminalColorMode, Viewport};
use trend_3d::{
    Background, Environment, EnvironmentPreset, Material, Mesh, OrbitCamera, RenderStyle, Renderer,
    UpAxis,
};
use trend_term::MouseAction;
use trend_ui::{Rect, Ui};

use super::{Scene, Style, torus_knot};
use crate::Dyn;

pub struct Cells {
    mesh: Mesh,
    camera: OrbitCamera,
    style: RenderStyle,
    renderer: Renderer,
    /// One surface per encoder, each the size of its pane.
    panes: Vec<(Style, Option<Surface<Dyn>>)>,
    drag: Option<(f32, f32)>,
    /// Turning by itself, until the pointer turns it.
    spin: bool,
}

impl Cells {
    pub fn new() -> Self {
        let mesh = torus_knot(
            2.0,
            3.0,
            0.28,
            Material {
                color: [230, 120, 40, 255],
                metallic: 0.6,
                roughness: 0.3,
                ..Material::new("copper")
            },
        );
        let camera = OrbitCamera::framing_mesh(&mesh, UpAxis::Y).unwrap_or_default();
        let style = RenderStyle {
            environment: Some(Arc::new(Environment::preset(EnvironmentPreset::Sunset))),
            background: Background::Gradient {
                top: [24, 30, 44],
                bottom: [8, 9, 14],
            },
            ..RenderStyle::default()
        };
        Self {
            mesh,
            camera,
            style,
            renderer: Renderer::new(),
            panes: [
                Style::HalfBlock,
                Style::Quadrant,
                Style::Sextant,
                Style::Braille,
            ]
            .into_iter()
            .map(|style| (style, None))
            .collect(),
            drag: None,
            spin: true,
        }
    }
}

impl Scene for Cells {
    fn frame(&mut self, ui: &mut Ui<'_, Dyn>, seconds: f32) {
        let area = ui.area();
        let theme_background = Color::rgb(13, 16, 22);
        ui.fill(area, theme_background);
        for input in ui.mouse(area, "turn") {
            match input.action {
                MouseAction::Down(_) => self.drag = Some((input.x, input.y)),
                MouseAction::Drag(_) => {
                    if let Some((x, y)) = self.drag {
                        self.camera
                            .orbit((input.x - x) * 0.08, (input.y - y) * 0.16);
                        self.spin = false;
                    }
                    self.drag = Some((input.x, input.y));
                }
                MouseAction::Up(_) => self.drag = None,
                _ => {}
            }
        }
        if self.spin {
            self.camera.yaw = seconds * 0.5;
        }
        // Four panes, two by two (or four across on a wide screen).
        let across = if area.width >= area.height * 6 { 4 } else { 2 };
        let down = 4 / across;
        let width = area.width / across;
        let height = area.height / down;
        for (index, (style, surface)) in self.panes.iter_mut().enumerate() {
            let pane = Rect::new(
                area.x + (index as u16 % across) * width,
                area.y + (index as u16 / across) * height,
                width,
                height,
            );
            let picture = pane.inset_by(1, 0);
            let mut picture = picture;
            let label = picture.take_top(1);
            if picture.is_empty() {
                continue;
            }
            let viewport = Viewport {
                width: picture.width,
                height: picture.height,
            };
            let surface = surface.get_or_insert_with(|| {
                Surface::new(
                    style.encoder(),
                    viewport,
                    TerminalCapabilities {
                        color: TerminalColorMode::TrueColor,
                        unicode: true,
                    },
                )
                .expect("a pane fits in memory")
            });
            if surface.viewport() != viewport {
                let _ = surface.resize(viewport);
            }
            // [snippet:cells]
            // Draw the model into the pane's pixels, at the shape of this encoder's pixels.
            let (mesh, camera, look) = (&self.mesh, &self.camera, &self.style);
            let renderer = &mut self.renderer;
            let _ = surface.draw(|pixels, spec| {
                renderer.render(mesh, camera, look, pixels, spec.pixel_aspect());
            });
            // The surface now holds cells; the interface lays them in the pane.
            ui.cells(i32::from(picture.x), i32::from(picture.y), surface.cells());
            // [/snippet]
            let grid = style.encoder().grid();
            let name = format!(
                "{}  ·  {} pixels a cell",
                style.label(),
                u16::from(grid.columns) * u16::from(grid.rows)
            );
            ui.text(
                label,
                &name,
                TextStyle::new(Color::rgb(236, 238, 242)).with_attributes(Cell::BOLD),
            );
        }
    }
}
