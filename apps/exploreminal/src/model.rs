//! 3D models in ExploreMinal, drawn by `trend-3d`: grid thumbnails, the model file icon, and the
//! interactive model viewer. glTF/GLB, OBJ, STL and PLY are read by `trend-3d` (with textures
//! decoded by [`crate::textures`]); other formats come from plug-ins as
//! [`ModelDocument`]s with their own options. The viewer adds its own "View" and "Light" options
//! (see [`crate::viewer_settings`]).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use exploreminal_plugin::{ModelDocument, ModelOption};
use trend::{CellFrame, PixelAspect, PixelBuffer, RenderError, Viewport};
use trend_3d::{
    Background, Environment, EnvironmentPreset, Mesh, ModelFormat, ModelLimits, OrbitCamera,
    RenderMode, RenderStyle, Renderer, Shading, UpAxis,
};

use crate::imaging::CellImager;
use crate::media::PreviewFrame;
use crate::plugins;
use crate::settings::{CellStyle, DitherLevel};
use crate::textures::decode_texture;
use crate::viewer_settings::{EnvironmentLibrary, Row, ViewerSettings};

/// True when `path` is a model file `trend-3d` or a plug-in reads (checked by content).
pub fn is_model(path: &Path) -> bool {
    ModelFormat::detect(path).is_some() || plugins::registry().model_for(path).is_some()
}

const SQUARE: PixelAspect = PixelAspect {
    width: 1,
    height: 1,
};

/// Models from CAD and 3D printing (STL) stand on Z; the other formats are usually Y-up.
fn default_up(format: ModelFormat) -> UpAxis {
    match format {
        ModelFormat::Stl => UpAxis::Z,
        _ => UpAxis::Y,
    }
}

/// A glTF, OBJ, STL or PLY file read by `trend-3d`: a mesh and nothing to adjust.
struct BuiltinDocument {
    mesh: Mesh,
    format: ModelFormat,
}

impl ModelDocument for BuiltinDocument {
    fn mesh(&self) -> &Mesh {
        &self.mesh
    }

    fn up_axis(&self) -> UpAxis {
        default_up(self.format)
    }

    fn format_name(&self) -> &str {
        self.format.name()
    }
}

/// Opens `path` with a plug-in or `trend-3d`.
pub fn open_document(path: &Path, limits: ModelLimits) -> Result<Box<dyn ModelDocument>, String> {
    if let Some(plugin) = plugins::registry().model_for(path) {
        return plugin.open(path);
    }
    let format = ModelFormat::detect(path).ok_or("Not a model this viewer reads")?;
    let mesh =
        trend_3d::load_with(path, limits, &decode_texture).map_err(|error| error.to_string())?;
    Ok(Box::new(BuiltinDocument { mesh, format }))
}

/// Brightness that puts the model's surfaces at a comfortable level: game textures are often
/// dark because the engine adds strong lighting. Between 1 and 2.5; the tone mapping keeps bright
/// models from washing out, so only dark ones are lifted, and gently.
pub fn auto_exposure(mesh: &Mesh) -> f32 {
    let mut total = 0.0_f64;
    let mut weight = 0.0_f64;
    let mut counts = vec![0_u32; mesh.materials.len()];
    for &material in &mesh.triangle_materials {
        if let Some(count) = counts.get_mut(material as usize) {
            *count += 1;
        }
    }
    for (material, &count) in mesh.materials.iter().zip(&counts) {
        if count == 0 {
            continue;
        }
        let luminance = |rgb: [f64; 3]| 0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2];
        let tint = material.color.map(f64::from);
        let mut value = luminance([tint[0], tint[1], tint[2]]);
        if let Some(texture) = &material.texture {
            // Every 16th texel is plenty for an average.
            let mut sum = [0.0_f64; 3];
            let mut samples = 0.0;
            for texel in texture.pixels().as_chunks::<4>().0.iter().step_by(16) {
                if texel[3] < 128 {
                    continue;
                }
                for (channel, &byte) in sum.iter_mut().zip(texel) {
                    *channel += f64::from(byte);
                }
                samples += 1.0;
            }
            if samples > 0.0 {
                value = value / 255.0 * luminance(sum.map(|channel| channel / samples));
            }
        }
        total += value * f64::from(count);
        weight += f64::from(count);
    }
    if weight == 0.0 {
        return 1.0;
    }
    let average = total / weight;
    ((110.0 / average.max(1.0)).powf(0.6) as f32).clamp(1.0, 2.5)
}

/// Limits for grid thumbnails: generous, but a thumbnail never ties a worker up for long.
fn thumbnail_limits() -> ModelLimits {
    ModelLimits {
        max_file_bytes: 256 * 1024 * 1024,
        max_vertices: 4_000_000,
        max_triangles: 4_000_000,
    }
}

/// Renders `mesh` into a new `size` x `size` RGBA buffer with a transparent background.
fn render_square(mesh: &Mesh, up: UpAxis, size: u32, style: RenderStyle) -> Option<PixelBuffer> {
    let camera = OrbitCamera::framing_mesh(mesh, up)?;
    let mut buffer = PixelBuffer::new(size, size).ok()?;
    Renderer::new().render(mesh, &camera, &style, buffer.view_mut(), SQUARE);
    Some(buffer)
}

/// A grid preview of the model at `path`, or `None` when it cannot be read.
pub fn thumbnail(path: &Path, size: u32) -> Option<PreviewFrame> {
    let document = open_document(path, thumbnail_limits()).ok()?;
    let style = RenderStyle {
        background: Background::Transparent,
        exposure: auto_exposure(document.mesh()),
        environment: Some(studio()),
        ..RenderStyle::default()
    };
    let buffer = render_square(document.mesh(), document.up_axis(), size, style)?;
    let view = buffer.view();
    Some(crop_to_content(
        view.pixels(),
        view.width(),
        view.height(),
        view.stride(),
    ))
}

/// The studio environment thumbnails are lit by, built once.
fn studio() -> Arc<Environment> {
    static STUDIO: OnceLock<Arc<Environment>> = OnceLock::new();
    Arc::clone(STUDIO.get_or_init(|| Arc::new(Environment::preset(EnvironmentPreset::Studio))))
}

/// Cuts away the transparent border around a rendered model (keeping a small margin), so the
/// preview fills its card instead of floating in the middle of its bounding sphere's square.
fn crop_to_content(pixels: &[u8], width: u32, height: u32, stride: usize) -> PreviewFrame {
    let opaque = |x: u32, y: u32| pixels[y as usize * stride + x as usize * 4 + 3] != 0;
    let rows: Vec<u32> = (0..height)
        .filter(|&y| (0..width).any(|x| opaque(x, y)))
        .collect();
    let columns: Vec<u32> = (0..width)
        .filter(|&x| (0..height).any(|y| opaque(x, y)))
        .collect();
    let (Some(&top), Some(&bottom), Some(&left), Some(&right)) =
        (rows.first(), rows.last(), columns.first(), columns.last())
    else {
        return PreviewFrame {
            pixels: pixels.to_vec(),
            width,
            height,
            stride,
        };
    };
    let margin = (width.max(height) / 32).max(1);
    let left = left.saturating_sub(margin);
    let top = top.saturating_sub(margin);
    let right = (right + margin).min(width - 1);
    let bottom = (bottom + margin).min(height - 1);
    let crop_width = right - left + 1;
    let mut cropped = Vec::with_capacity(crop_width as usize * (bottom - top + 1) as usize * 4);
    for y in top..=bottom {
        let start = y as usize * stride + left as usize * 4;
        cropped.extend_from_slice(&pixels[start..start + crop_width as usize * 4]);
    }
    PreviewFrame {
        pixels: cropped,
        width: crop_width,
        height: bottom - top + 1,
        stride: crop_width as usize * 4,
    }
}

/// The icon for model files: a lit, coloured cube drawn by `trend-3d`.
pub fn icon_pixels(size: u32) -> (Vec<u8>, u32, u32) {
    let mut mesh = Mesh {
        positions: vec![
            [-1.0, -1.0, -1.0],
            [1.0, -1.0, -1.0],
            [1.0, 1.0, -1.0],
            [-1.0, 1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [1.0, -1.0, 1.0],
            [1.0, 1.0, 1.0],
            [-1.0, 1.0, 1.0],
        ],
        ..Mesh::default()
    };
    let faces: [([u32; 4], [u8; 4]); 6] = [
        ([4, 5, 6, 7], [83, 166, 215, 255]),
        ([1, 0, 3, 2], [83, 166, 215, 255]),
        ([5, 1, 2, 6], [60, 130, 180, 255]),
        ([0, 4, 7, 3], [60, 130, 180, 255]),
        ([7, 6, 2, 3], [140, 205, 240, 255]),
        ([0, 1, 5, 4], [140, 205, 240, 255]),
    ];
    for ([a, b, c, d], color) in faces {
        mesh.triangles.extend([[a, b, c], [a, c, d]]);
        mesh.triangle_colors.extend([color, color]);
    }
    mesh.ensure_normals();
    let style = RenderStyle {
        background: Background::Transparent,
        mode: RenderMode::ShadedEdges,
        shading: Shading::Flat,
        edge_color: [20, 40, 60],
        edge_width: size as f32 / 48.0,
        ..RenderStyle::default()
    };
    let buffer = render_square(&mesh, UpAxis::Y, size, style).expect("icon size is valid");
    let view = buffer.view();
    (view.pixels().to_vec(), view.width(), view.height())
}

/// A model opened for the viewer.
struct LoadedModel {
    document: Box<dyn ModelDocument>,
    load_time: Duration,
}

/// What the viewer shows about the current model.
#[derive(Clone, Debug)]
pub struct ModelInfo {
    pub triangles: usize,
    pub format: String,
    pub summary: String,
    pub load_time: Duration,
    pub render_time: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct RenderedFor {
    viewport: Viewport,
    cell_style: CellStyle,
    dithering: DitherLevel,
}

/// The interactive model viewer: loads in the background, orbits, zooms, pans, shows the model's
/// options (skins, parts, body groups from plug-ins) and renders through `trend-3d` into the cell
/// encoder's pixels.
pub struct ModelViewer {
    path: Option<PathBuf>,
    loading: Option<Receiver<Result<LoadedModel, String>>>,
    model: Option<LoadedModel>,
    error: Option<String>,
    /// The document's options, then the viewer's own.
    options: Vec<ModelOption>,
    document_options: usize,
    viewer: ViewerSettings,
    environments: EnvironmentLibrary,
    /// Where viewer settings are saved; `None` keeps them for this run only.
    settings_path: Option<PathBuf>,
    selected_option: usize,
    show_options: bool,
    camera: OrbitCamera,
    home: OrbitCamera,
    style: RenderStyle,
    auto_rotate: bool,
    last_tick: Option<Instant>,
    renderer: Renderer,
    /// The same renderer on the graphics card, made when the Drawing setting first asks for it.
    card: Option<trend_gpu::GpuRenderer>,
    imager: CellImager,
    frame: CellFrame,
    rendered_for: Option<RenderedFor>,
    dirty: bool,
    generation: u64,
    render_time: Duration,
}

impl std::fmt::Debug for ModelViewer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ModelViewer")
            .field("path", &self.path)
            .field("loaded", &self.model.is_some())
            .field("error", &self.error)
            .field("options", &self.options.len())
            .field("mode", &self.style.mode)
            .field("auto_rotate", &self.auto_rotate)
            .finish()
    }
}

impl Default for ModelViewer {
    fn default() -> Self {
        let threads = thread::available_parallelism()
            .map_or(1, |count| count.get())
            .min(8);
        Self {
            path: None,
            loading: None,
            model: None,
            error: None,
            options: Vec::new(),
            document_options: 0,
            viewer: ViewerSettings::default(),
            environments: EnvironmentLibrary::default(),
            settings_path: None,
            selected_option: 0,
            show_options: true,
            camera: OrbitCamera::default(),
            home: OrbitCamera::default(),
            style: RenderStyle::default(),
            auto_rotate: true,
            last_tick: None,
            renderer: Renderer::with_threads(threads),
            card: None,
            imager: CellImager::new(),
            frame: CellFrame::default(),
            rendered_for: None,
            dirty: true,
            generation: 0,
            render_time: Duration::ZERO,
        }
    }
}

/// Turn speed while auto-rotating, radians per second.
const AUTO_ROTATE_SPEED: f32 = 0.6;

impl ModelViewer {
    /// A viewer with the saved look (`model-viewer.conf`) and the user's environment pictures, that
    /// saves changes to the look.
    pub fn with_saved_settings() -> Self {
        Self::with_settings_at(
            ViewerSettings::default_path(),
            EnvironmentLibrary::default_folder(),
        )
    }

    /// A viewer whose look is kept at `settings_path`, with environment pictures from `folder`.
    pub fn with_settings_at(settings_path: Option<PathBuf>, folder: Option<PathBuf>) -> Self {
        let mut viewer = Self {
            viewer: settings_path
                .as_deref()
                .map(ViewerSettings::load_from)
                .unwrap_or_default(),
            environments: EnvironmentLibrary::new(folder),
            settings_path,
            ..Self::default()
        };
        viewer.apply_look();
        viewer
    }

    /// Puts the viewer settings into the render style and rebuilds the option rows.
    fn apply_look(&mut self) {
        let environment = self.environments.get(&self.viewer.environment);
        self.viewer.apply(&mut self.style, environment);
        self.rebuild_options();
        self.dirty = true;
    }

    fn rebuild_options(&mut self) {
        let document = self
            .model
            .as_ref()
            .map(|model| model.document.options())
            .unwrap_or_default();
        self.document_options = document.len();
        self.options = document;
        self.options
            .extend(self.viewer.options(self.environments.files()));
        self.selected_option = self
            .selected_option
            .min(self.options.len().saturating_sub(1));
    }

    /// The viewer's look.
    pub const fn viewer_settings(&self) -> &ViewerSettings {
        &self.viewer
    }

    /// The folder environment pictures are read from.
    pub fn environment_folder(&self) -> Option<&Path> {
        self.environments.folder()
    }

    /// The colour swatch option `index` shows, if any.
    pub fn option_swatch(&self, index: usize) -> Option<[u8; 3]> {
        let row = Row::ALL.get(index.checked_sub(self.document_options)?)?;
        self.viewer.swatch(*row)
    }

    /// Loads `path` if it is new, advances auto-rotation, and renders when anything changed.
    /// Returns the cells to show once the model is loaded.
    pub fn update(
        &mut self,
        path: &Path,
        width: u16,
        height: u16,
        cell_style: CellStyle,
        dithering: DitherLevel,
    ) -> Result<Option<&CellFrame>, RenderError> {
        if self.path.as_deref() != Some(path) {
            self.open(path);
        }
        self.accept_load();
        let Some(model) = &self.model else {
            return Ok(None);
        };
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let now = Instant::now();
        if self.auto_rotate {
            if let Some(last) = self.last_tick {
                let seconds = now.duration_since(last).as_secs_f32().min(0.25);
                self.camera.orbit(seconds * AUTO_ROTATE_SPEED, 0.0);
                self.dirty = true;
            }
            self.last_tick = Some(now);
        } else {
            self.last_tick = None;
        }
        let wanted = RenderedFor {
            viewport: Viewport { width, height },
            cell_style,
            dithering,
        };
        if self.dirty || self.rendered_for != Some(wanted) {
            let started = Instant::now();
            if crate::gpu::enabled() && self.card.is_none() {
                self.card = trend_gpu::shared().map(trend_gpu::GpuRenderer::new);
            }
            let card = self.card.as_mut().filter(|_| crate::gpu::enabled());
            let (renderer, camera, style) = (&mut self.renderer, &self.camera, &self.style);
            let mesh = model.document.mesh();
            self.generation = self.generation.wrapping_add(1);
            self.imager.draw_native(
                cell_style,
                wanted.viewport,
                dithering.strength(),
                self.generation,
                &mut self.frame,
                |pixels, spec| match card {
                    Some(card) => {
                        card.render(mesh, camera, style, pixels, spec.pixel_aspect());
                    }
                    None => {
                        renderer.render(mesh, camera, style, pixels, spec.pixel_aspect());
                    }
                },
            )?;
            self.render_time = started.elapsed();
            self.rendered_for = Some(wanted);
            self.dirty = false;
        }
        Ok(Some(&self.frame))
    }

    fn open(&mut self, path: &Path) {
        self.close();
        self.path = Some(path.to_path_buf());
        // Pictures may have been added to the environments folder since the last model.
        self.environments.rescan();
        self.rebuild_options();
        let (sender, receiver) = mpsc::channel();
        let path = path.to_path_buf();
        let spawned = thread::Builder::new()
            .name("exploreminal-model-load".into())
            .spawn(move || {
                let started = Instant::now();
                let result =
                    open_document(&path, ModelLimits::default()).map(|document| LoadedModel {
                        document,
                        load_time: started.elapsed(),
                    });
                let _ = sender.send(result);
            });
        match spawned {
            Ok(_) => self.loading = Some(receiver),
            Err(error) => self.error = Some(error.to_string()),
        }
    }

    fn accept_load(&mut self) {
        let Some(receiver) = &self.loading else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(model)) => {
                let document = &model.document;
                match OrbitCamera::framing_mesh(document.mesh(), document.up_axis()) {
                    Some(camera) => {
                        self.camera = camera;
                        self.home = camera;
                        self.style.exposure = auto_exposure(document.mesh());
                        self.selected_option = 0;
                        self.model = Some(model);
                        self.rebuild_options();
                    }
                    None => self.error = Some("Model has no visible geometry".into()),
                }
                self.loading = None;
                self.dirty = true;
            }
            Ok(Err(error)) => {
                self.error = Some(error);
                self.loading = None;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                self.error = Some("Model loading stopped".into());
                self.loading = None;
            }
        }
    }

    /// Forgets the model; a background load still running is detached and its result dropped.
    pub fn close(&mut self) {
        self.path = None;
        self.loading = None;
        self.model = None;
        self.error = None;
        self.rebuild_options();
        self.selected_option = 0;
        self.rendered_for = None;
        self.last_tick = None;
        self.auto_rotate = true;
        self.dirty = true;
    }

    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn info(&self) -> Option<ModelInfo> {
        self.model.as_ref().map(|model| ModelInfo {
            triangles: model.document.mesh().triangles.len(),
            format: model.document.format_name().to_owned(),
            summary: model.document.summary(),
            load_time: model.load_time,
            render_time: self.render_time,
        })
    }

    /// The model's adjustable options (none for plain glTF/OBJ/STL/PLY files), then the viewer's.
    pub fn options(&self) -> &[ModelOption] {
        &self.options
    }

    pub const fn selected_option(&self) -> usize {
        self.selected_option
    }

    pub const fn options_visible(&self) -> bool {
        self.show_options
    }

    pub fn toggle_options(&mut self) {
        self.show_options = !self.show_options;
    }

    /// Moves the option selection by `delta`, wrapping.
    pub fn select_option(&mut self, delta: isize) {
        if self.options.is_empty() {
            return;
        }
        let count = self.options.len() as isize;
        self.selected_option = (self.selected_option as isize + delta).rem_euclid(count) as usize;
    }

    /// Steps option `index` to its next (`delta` > 0) or previous choice, wrapping.
    pub fn step_option(&mut self, index: usize, delta: isize) {
        let Some(option) = self.options.get(index) else {
            return;
        };
        let count = option.choices.len() as isize;
        if count == 0 {
            return;
        }
        let choice = (option.current as isize + delta.signum()).rem_euclid(count) as usize;
        self.selected_option = index;
        self.choose_option(index, choice);
    }

    /// Sets option `index` to `choice` and redraws when the model or the look changed.
    pub fn choose_option(&mut self, index: usize, choice: usize) {
        if let Some(&row) = index
            .checked_sub(self.document_options)
            .and_then(|row| Row::ALL.get(row))
        {
            let before = self.viewer.clone();
            self.viewer.choose(row, choice, self.environments.files());
            if self.viewer != before {
                self.apply_look();
                if row == Row::Environment
                    && self.style.environment.is_none()
                    && self.viewer.environment != crate::viewer_settings::EnvironmentChoice::None
                {
                    self.error = Some("That environment picture could not be read".into());
                }
                if let Some(path) = &self.settings_path
                    && let Err(error) = self.viewer.save_to(path)
                {
                    self.error = Some(format!("Viewer settings not saved: {error}"));
                }
            }
            return;
        }
        let Some(model) = &mut self.model else {
            return;
        };
        match model.document.set_option(index, choice) {
            Ok(true) => {
                self.rebuild_options();
                let Some(model) = &self.model else {
                    return;
                };
                let mesh = model.document.mesh();
                self.style.exposure = auto_exposure(mesh);
                if let Some(framed) = OrbitCamera::framing_mesh(mesh, self.camera.up) {
                    // Parts change the model's size: keep the view, but frame the new model on reset.
                    self.home = framed;
                    self.camera.subject_radius = framed.subject_radius;
                }
                self.error = None;
                self.dirty = true;
            }
            Ok(false) => {}
            Err(error) => {
                self.rebuild_options();
                self.error = Some(error);
            }
        }
    }

    /// Turns the model by `yaw` and `pitch` radians. Manual turning stops auto-rotation.
    pub fn orbit(&mut self, yaw: f32, pitch: f32) {
        self.auto_rotate = false;
        self.camera.orbit(yaw, pitch);
        self.dirty = true;
    }

    /// Zooms in (`steps` > 0) or out, 12% per step.
    pub fn zoom(&mut self, steps: i32) {
        self.camera.zoom(0.88_f32.powi(steps));
        self.dirty = true;
    }

    /// Slides the view by fractions of the viewing distance.
    pub fn pan(&mut self, right: f32, up: f32) {
        self.camera.pan(right, up);
        self.dirty = true;
    }

    pub fn reset(&mut self) {
        self.camera = self.home;
        self.dirty = true;
    }

    pub fn toggle_auto_rotate(&mut self) {
        self.auto_rotate = !self.auto_rotate;
        self.last_tick = None;
    }

    pub const fn auto_rotate(&self) -> bool {
        self.auto_rotate
    }

    pub fn cycle_mode(&mut self) {
        let index = RenderMode::ALL
            .iter()
            .position(|&mode| mode == self.style.mode)
            .unwrap_or(0);
        self.style.mode = RenderMode::ALL[(index + 1) % RenderMode::ALL.len()];
        self.dirty = true;
    }

    pub const fn mode(&self) -> RenderMode {
        self.style.mode
    }

    pub fn toggle_shading(&mut self) {
        self.style.shading = match self.style.shading {
            Shading::Smooth => Shading::Flat,
            Shading::Flat => Shading::Smooth,
        };
        self.dirty = true;
    }

    pub const fn shading(&self) -> Shading {
        self.style.shading
    }

    /// Brightness multiplier; starts at the model's automatic exposure.
    pub const fn exposure(&self) -> f32 {
        self.style.exposure
    }

    /// Brighter (`steps` > 0) or darker, 25% per step, between 0.25 and 8.
    pub fn adjust_exposure(&mut self, steps: i32) {
        self.style.exposure = (self.style.exposure * 1.25_f32.powi(steps)).clamp(0.25, 8.0);
        self.dirty = true;
    }

    /// Switches between Y-up and Z-up and frames the model again.
    pub fn toggle_up_axis(&mut self) {
        let up = self.camera.up.toggled();
        if let Some(model) = &self.model
            && let Some(camera) = OrbitCamera::framing_mesh(model.document.mesh(), up)
        {
            self.camera = camera;
            self.home = camera;
            self.dirty = true;
        }
    }

    pub const fn up_axis(&self) -> UpAxis {
        self.camera.up
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODELS: [&str; 4] = [
        "torus_knot.obj",
        "gear.stl",
        "sphere.ply",
        "pbr-showcase.glb",
    ];

    fn model(name: &str) -> PathBuf {
        Path::new("test-media/models").join(name)
    }

    #[test]
    fn sample_models_are_detected_and_thumbnailed() {
        for name in MODELS {
            assert!(is_model(&model(name)), "{name}");
            let preview = thumbnail(&model(name), 96).unwrap();
            // Cropped to the model with a small margin.
            assert!(preview.width <= 96 && preview.height <= 96);
            assert!(
                preview.width.max(preview.height) >= 72,
                "{name}: {}x{}",
                preview.width,
                preview.height
            );
            assert_eq!(
                preview.pixels.len(),
                (preview.width * preview.height * 4) as usize
            );
            let opaque = preview
                .pixels
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[3] == 255)
                .count();
            let area = (preview.width * preview.height) as usize;
            assert!(opaque > area / 4, "{name}: {opaque} of {area}");
        }
        assert!(!is_model(Path::new("test-media/ColorTest.png")));
        assert!(thumbnail(Path::new("test-media/ColorTest.png"), 32).is_none());
    }

    #[test]
    fn gltf_models_load_with_textures() {
        let document = open_document(&model("pbr-showcase.glb"), ModelLimits::default()).unwrap();
        assert_eq!(document.format_name(), "GLB");
        let mesh = document.mesh();
        assert_eq!(mesh.materials.len(), 5);
        let tiles = &mesh.materials[0];
        assert!(tiles.texture.is_some() && tiles.normal_texture.is_some());
        assert!(tiles.emissive_texture.is_some() && tiles.metallic_roughness_texture.is_some());
        assert_eq!(mesh.corner_tangents.len(), mesh.triangles.len() * 3);
        assert!(mesh.materials[2].metallic > 0.9 && mesh.materials[2].roughness < 0.1);
    }

    #[test]
    fn viewer_look_changes_the_picture_and_is_saved() {
        let folder = tempfile::tempdir().unwrap();
        let settings = folder.path().join("model-viewer.conf");
        let mut viewer = ModelViewer::with_settings_at(Some(settings.clone()), None);
        let path = model("sphere.ply");
        let started = Instant::now();
        let first = loop {
            if let Some(frame) = viewer
                .update(&path, 30, 10, CellStyle::HalfBlock, DitherLevel::Off)
                .unwrap()
            {
                break frame.cells().to_vec();
            }
            assert!(started.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(2));
        };
        viewer.toggle_auto_rotate();
        let light_color = viewer_row(&viewer, Row::LightColor);
        assert!(viewer.option_swatch(light_color).is_some());
        assert!(
            viewer
                .option_swatch(viewer_row(&viewer, Row::Reflections))
                .is_none()
        );
        viewer.choose_option(light_color, 6); // red
        viewer.choose_option(viewer_row(&viewer, Row::Background), 0); // sky box
        let second = viewer
            .update(&path, 30, 10, CellStyle::HalfBlock, DitherLevel::Off)
            .unwrap()
            .unwrap()
            .cells()
            .to_vec();
        assert_ne!(first, second);
        assert!(viewer.error().is_none(), "{:?}", viewer.error());
        let saved = ViewerSettings::load_from(&settings);
        assert_eq!(saved.light.color, [255, 72, 64]);
        assert_eq!(&saved, viewer.viewer_settings());
    }

    fn viewer_row(viewer: &ModelViewer, wanted: Row) -> usize {
        let offset = viewer.options().len() - Row::ALL.len();
        offset + Row::ALL.iter().position(|&row| row == wanted).unwrap()
    }

    #[test]
    fn icon_is_a_visible_square() {
        let (pixels, width, height) = icon_pixels(64);
        assert_eq!((width, height), (64, 64));
        assert!(
            pixels
                .as_chunks::<4>()
                .0
                .iter()
                .any(|pixel| pixel[3] == 255)
        );
        assert_eq!(pixels[3], 0);
    }

    #[test]
    fn viewer_loads_in_the_background_and_renders_cells() {
        let mut viewer = ModelViewer::default();
        let path = model("torus_knot.obj");
        let started = Instant::now();
        loop {
            let frame = viewer
                .update(&path, 40, 12, CellStyle::HalfBlock, DitherLevel::Off)
                .unwrap()
                .cloned();
            if let Some(frame) = frame {
                assert_eq!((frame.width(), frame.height()), (40, 12));
                break;
            }
            assert!(viewer.error().is_none(), "{:?}", viewer.error());
            assert!(started.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(2));
        }
        let info = viewer.info().unwrap();
        assert_eq!(info.format, "OBJ");
        assert_eq!(info.triangles, 11_520);
        // A plain OBJ has no options of its own: only the viewer's look.
        assert_eq!(viewer.options().len(), Row::ALL.len());
        assert!(
            viewer
                .options()
                .iter()
                .all(|option| option.group == "View" || option.group == "Light")
        );
        assert!(viewer.exposure() >= 1.0);
        viewer.adjust_exposure(2);

        // Controls change what is drawn.
        let before = viewer
            .update(&path, 40, 12, CellStyle::HalfBlock, DitherLevel::Off)
            .unwrap()
            .unwrap()
            .cells()
            .to_vec();
        viewer.orbit(0.8, 0.2);
        assert!(!viewer.auto_rotate());
        viewer.cycle_mode();
        assert_eq!(viewer.mode(), RenderMode::ShadedEdges);
        let after = viewer
            .update(&path, 40, 12, CellStyle::Sextant, DitherLevel::Off)
            .unwrap()
            .unwrap()
            .cells()
            .to_vec();
        assert_ne!(before, after);
        viewer.toggle_up_axis();
        assert_eq!(viewer.up_axis(), UpAxis::Z);
        viewer.zoom(3);
        viewer.pan(0.1, 0.0);
        viewer.reset();
        viewer.toggle_shading();
        assert_eq!(viewer.shading(), Shading::Flat);

        viewer.close();
        assert!(viewer.info().is_none());
    }

    #[test]
    fn unreadable_models_report_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let broken = folder.path().join("broken.obj");
        std::fs::write(&broken, "v 0 0 0\nf 1 2 3\n").unwrap();
        let mut viewer = ModelViewer::default();
        let started = Instant::now();
        while viewer.error().is_none() {
            assert!(
                viewer
                    .update(&broken, 20, 8, CellStyle::HalfBlock, DitherLevel::Off)
                    .unwrap()
                    .is_none()
            );
            assert!(started.elapsed() < Duration::from_secs(10));
            thread::sleep(Duration::from_millis(2));
        }
        assert!(viewer.error().unwrap().contains("line 2"));
    }
}
