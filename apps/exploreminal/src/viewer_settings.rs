//! The model viewer's look: the environment (sky box) that lights the model and shows in shiny
//! surfaces, the background, and the key light's colour, strength and direction. Shown in the
//! viewer's options panel under "View" and "Light", and kept in `model-viewer.conf`.
//!
//! Environments are the built-in presets plus any `.hdr`, `.png`, `.jpg`, `.tga` or `.bmp`
//! panorama (equirectangular, 2:1) in the `environments` folder next to the settings file.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use exploreminal_plugin::ModelOption;
use trend_3d::{Background, Environment, EnvironmentPreset, Light, RenderStyle};

use crate::settings::config_directory;
use crate::textures::{MAX_ENVIRONMENT_WIDTH, decode_scaled};

/// What fills the space behind the model.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BackgroundMode {
    /// The environment, sharp: a sky box around the model.
    SkyBox,
    /// The environment, softly blurred, so the model stands out.
    BlurredSky,
    /// The background colour fading to a darker shade.
    Gradient,
    /// The background colour.
    Solid,
}

impl BackgroundMode {
    pub const ALL: [Self; 4] = [Self::SkyBox, Self::BlurredSky, Self::Gradient, Self::Solid];

    pub const fn label(self) -> &'static str {
        match self {
            Self::SkyBox => "Sky box",
            Self::BlurredSky => "Blurred sky",
            Self::Gradient => "Gradient",
            Self::Solid => "Solid colour",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::SkyBox => "sky",
            Self::BlurredSky => "blurred",
            Self::Gradient => "gradient",
            Self::Solid => "solid",
        }
    }
}

/// Named light colours.
pub const LIGHT_COLORS: [(&str, [u8; 3]); 14] = [
    ("Daylight", [255, 250, 240]),
    ("White", [255, 255, 255]),
    ("Warm white", [255, 228, 196]),
    ("Cool white", [214, 228, 255]),
    ("Candle", [255, 176, 96]),
    ("Sunset", [255, 136, 72]),
    ("Red", [255, 72, 64]),
    ("Orange", [255, 160, 48]),
    ("Yellow", [255, 232, 96]),
    ("Green", [112, 255, 136]),
    ("Cyan", [96, 232, 255]),
    ("Blue", [104, 144, 255]),
    ("Purple", [184, 112, 255]),
    ("Pink", [255, 128, 200]),
];

/// Named background colours.
pub const BACKGROUND_COLORS: [(&str, [u8; 3]); 15] = [
    ("Charcoal", [52, 58, 66]),
    ("Black", [0, 0, 0]),
    ("Graphite", [30, 32, 36]),
    ("Slate", [70, 80, 95]),
    ("Grey", [128, 128, 128]),
    ("Light grey", [200, 202, 206]),
    ("White", [245, 245, 245]),
    ("Navy", [20, 30, 60]),
    ("Midnight", [12, 16, 32]),
    ("Teal", [20, 70, 75]),
    ("Forest", [25, 55, 35]),
    ("Wine", [70, 20, 35]),
    ("Sand", [200, 180, 140]),
    ("Sky blue", [120, 170, 220]),
    ("Green screen", [0, 177, 64]),
];

const REFLECTIONS: [f32; 8] = [0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0, 3.0];
const LIGHT_STRENGTHS: [f32; 13] = [
    0.0, 0.5, 1.0, 1.5, 2.0, 2.2, 2.5, 3.0, 3.5, 4.0, 5.0, 6.0, 8.0,
];

/// A colour as hue (degrees), saturation and value (0 to 1), so it can be picked one part at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hsv {
    pub hue: f32,
    pub saturation: f32,
    pub value: f32,
}

impl Hsv {
    pub fn from_rgb(rgb: [u8; 3]) -> Self {
        let [r, g, b] = rgb.map(|channel| f32::from(channel) / 255.0);
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let delta = max - min;
        let hue = if delta <= f32::EPSILON {
            0.0
        } else if max == r {
            60.0 * ((g - b) / delta).rem_euclid(6.0)
        } else if max == g {
            60.0 * ((b - r) / delta + 2.0)
        } else {
            60.0 * ((r - g) / delta + 4.0)
        };
        Self {
            hue,
            saturation: if max <= f32::EPSILON {
                0.0
            } else {
                delta / max
            },
            value: max,
        }
    }

    pub fn to_rgb(self) -> [u8; 3] {
        let hue = self.hue.rem_euclid(360.0) / 60.0;
        let chroma = self.value * self.saturation;
        let x = chroma * (1.0 - (hue % 2.0 - 1.0).abs());
        let (r, g, b) = match hue as u32 {
            0 => (chroma, x, 0.0),
            1 => (x, chroma, 0.0),
            2 => (0.0, chroma, x),
            3 => (0.0, x, chroma),
            4 => (x, 0.0, chroma),
            _ => (chroma, 0.0, x),
        };
        let m = self.value - chroma;
        [r, g, b].map(|channel| ((channel + m).clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

/// Which environment lights the model.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EnvironmentChoice {
    Preset(EnvironmentPreset),
    /// A picture in the environments folder, by file name.
    File(String),
    /// No environment: a plain grey fill light and no reflections of a scene.
    None,
}

/// The viewer's look; see the module documentation.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewerSettings {
    pub environment: EnvironmentChoice,
    pub background: BackgroundMode,
    pub background_color: [u8; 3],
    /// How strongly the environment lights and reflects in the model (1 = as is).
    pub reflections: f32,
    /// Turns the environment around the model, degrees.
    pub sky_rotation: f32,
    pub light: Light,
}

impl Default for ViewerSettings {
    fn default() -> Self {
        Self {
            environment: EnvironmentChoice::Preset(EnvironmentPreset::Studio),
            background: BackgroundMode::Gradient,
            background_color: BACKGROUND_COLORS[0].1,
            reflections: 1.0,
            sky_rotation: 0.0,
            light: Light::default(),
        }
    }
}

/// The rows the viewer adds to the options panel, in order.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Row {
    Environment,
    Background,
    BackgroundColor,
    BackgroundHue,
    BackgroundSaturation,
    BackgroundBrightness,
    Reflections,
    SkyTurn,
    LightColor,
    LightHue,
    LightSaturation,
    LightStrength,
    LightFrom,
    LightHeight,
}

impl Row {
    pub const ALL: [Self; 14] = [
        Self::Environment,
        Self::Background,
        Self::BackgroundColor,
        Self::BackgroundHue,
        Self::BackgroundSaturation,
        Self::BackgroundBrightness,
        Self::Reflections,
        Self::SkyTurn,
        Self::LightColor,
        Self::LightHue,
        Self::LightSaturation,
        Self::LightStrength,
        Self::LightFrom,
        Self::LightHeight,
    ];
}

fn nearest(values: &[f32], value: f32) -> usize {
    values
        .iter()
        .enumerate()
        .min_by(|a, b| (a.1 - value).abs().total_cmp(&(b.1 - value).abs()))
        .map_or(0, |(index, _)| index)
}

fn palette_index(palette: &[(&str, [u8; 3])], color: [u8; 3]) -> Option<usize> {
    palette
        .iter()
        .position(|(_, entry)| entry.iter().zip(color).all(|(&a, b)| a.abs_diff(b) <= 2))
}

/// Palette names, then "Custom" when the colour is not one of them.
fn palette_choices(palette: &[(&str, [u8; 3])], color: [u8; 3]) -> (Vec<String>, usize) {
    let mut choices: Vec<String> = palette.iter().map(|(name, _)| (*name).to_owned()).collect();
    let current = palette_index(palette, color).unwrap_or_else(|| {
        choices.push("Custom".into());
        choices.len() - 1
    });
    (choices, current)
}

fn direction_label(azimuth: f32) -> String {
    let azimuth = azimuth.round() as i32;
    match azimuth {
        0 => "Front".into(),
        180 | -180 => "Behind".into(),
        value if value > 0 => format!("Right {value}°"),
        value => format!("Left {}°", -value),
    }
}

const AZIMUTHS: [f32; 24] = {
    let mut values = [0.0; 24];
    let mut index = 0;
    while index < 24 {
        values[index] = -165.0 + 15.0 * index as f32;
        index += 1;
    }
    values
};

const ELEVATIONS: [f32; 10] = [-45.0, -30.0, -15.0, 0.0, 15.0, 30.0, 40.0, 60.0, 75.0, 90.0];

impl ViewerSettings {
    /// Applies these settings to a render style. `environment` is the loaded environment for
    /// [`Self::environment`], if any.
    pub fn apply(&self, style: &mut RenderStyle, environment: Option<Arc<Environment>>) {
        let has_environment = environment.is_some();
        style.environment = environment;
        style.environment_strength = self.reflections;
        style.environment_rotation = self.sky_rotation.to_radians();
        style.light = self.light;
        let color = self.background_color;
        let darker = color.map(|channel| (f32::from(channel) * 0.4).round() as u8);
        style.background = match self.background {
            BackgroundMode::SkyBox if has_environment => Background::Environment { blur: 0.0 },
            BackgroundMode::BlurredSky if has_environment => Background::Environment { blur: 0.6 },
            BackgroundMode::Solid => Background::Solid(color),
            _ => Background::Gradient {
                top: color,
                bottom: darker,
            },
        };
    }

    /// The panel rows, with `environments` the names of the pictures in the environments folder.
    pub fn options(&self, environments: &[String]) -> Vec<ModelOption> {
        Row::ALL
            .iter()
            .map(|&row| self.option(row, environments))
            .collect()
    }

    fn environment_choices(environments: &[String]) -> Vec<EnvironmentChoice> {
        EnvironmentPreset::ALL
            .into_iter()
            .map(EnvironmentChoice::Preset)
            .chain(environments.iter().cloned().map(EnvironmentChoice::File))
            .chain([EnvironmentChoice::None])
            .collect()
    }

    fn option(&self, row: Row, environments: &[String]) -> ModelOption {
        let view = |label: &str, choices: Vec<String>, current: usize| ModelOption {
            group: "View".into(),
            label: label.into(),
            choices,
            current,
        };
        let light = |label: &str, choices: Vec<String>, current: usize| ModelOption {
            group: "Light".into(),
            ..view(label, choices, current)
        };
        let background = Hsv::from_rgb(self.background_color);
        let light_hsv = Hsv::from_rgb(self.light.color);
        let hues = || {
            (0..24)
                .map(|step| format!("{}°", step * 15))
                .collect::<Vec<_>>()
        };
        let percents = |count: usize, step: usize| {
            (0..count)
                .map(|index| format!("{}%", index * step))
                .collect::<Vec<_>>()
        };
        match row {
            Row::Environment => {
                let choices = Self::environment_choices(environments);
                let current = choices
                    .iter()
                    .position(|choice| *choice == self.environment)
                    .unwrap_or(choices.len() - 1);
                let labels = choices
                    .iter()
                    .map(|choice| match choice {
                        EnvironmentChoice::Preset(preset) => preset.label().to_owned(),
                        EnvironmentChoice::File(name) => name.clone(),
                        EnvironmentChoice::None => "None".to_owned(),
                    })
                    .collect();
                view("Environment", labels, current)
            }
            Row::Background => view(
                "Background",
                BackgroundMode::ALL
                    .iter()
                    .map(|mode| mode.label().to_owned())
                    .collect(),
                BackgroundMode::ALL
                    .iter()
                    .position(|&mode| mode == self.background)
                    .unwrap_or(0),
            ),
            Row::BackgroundColor => {
                let (choices, current) = palette_choices(&BACKGROUND_COLORS, self.background_color);
                view("Colour", choices, current)
            }
            Row::BackgroundHue => {
                view("Hue", hues(), (background.hue / 15.0).round() as usize % 24)
            }
            Row::BackgroundSaturation => view(
                "Saturation",
                percents(11, 10),
                (background.saturation * 10.0).round() as usize,
            ),
            Row::BackgroundBrightness => view(
                "Brightness",
                percents(21, 5),
                (background.value * 20.0).round() as usize,
            ),
            Row::Reflections => view(
                "Reflections",
                REFLECTIONS
                    .iter()
                    .map(|&value| {
                        if value == 0.0 {
                            "Off".to_owned()
                        } else {
                            format!("{}%", (value * 100.0).round())
                        }
                    })
                    .collect(),
                nearest(&REFLECTIONS, self.reflections),
            ),
            Row::SkyTurn => view(
                "Sky turn",
                hues(),
                (self.sky_rotation.rem_euclid(360.0) / 15.0).round() as usize % 24,
            ),
            Row::LightColor => {
                let (choices, current) = palette_choices(&LIGHT_COLORS, self.light.color);
                light("Colour", choices, current)
            }
            Row::LightHue => light("Hue", hues(), (light_hsv.hue / 15.0).round() as usize % 24),
            Row::LightSaturation => light(
                "Saturation",
                percents(11, 10),
                (light_hsv.saturation * 10.0).round() as usize,
            ),
            Row::LightStrength => light(
                "Strength",
                LIGHT_STRENGTHS
                    .iter()
                    .map(|&value| {
                        if value == 0.0 {
                            "Off".to_owned()
                        } else {
                            format!("{value:.1}")
                        }
                    })
                    .collect(),
                nearest(&LIGHT_STRENGTHS, self.light.intensity),
            ),
            Row::LightFrom => light(
                "From",
                AZIMUTHS
                    .iter()
                    .map(|&value| direction_label(value))
                    .collect(),
                nearest(&AZIMUTHS, self.light.azimuth),
            ),
            Row::LightHeight => light(
                "Height",
                ELEVATIONS
                    .iter()
                    .map(|&value| format!("{}°", value as i32))
                    .collect(),
                nearest(&ELEVATIONS, self.light.elevation),
            ),
        }
    }

    /// Sets `row` to `choice` (an index into that row's choices).
    pub fn choose(&mut self, row: Row, choice: usize, environments: &[String]) {
        let mut background = Hsv::from_rgb(self.background_color);
        let mut light = Hsv::from_rgb(self.light.color);
        match row {
            Row::Environment => {
                if let Some(environment) = Self::environment_choices(environments).get(choice) {
                    self.environment = environment.clone();
                }
            }
            Row::Background => {
                if let Some(&mode) = BackgroundMode::ALL.get(choice) {
                    self.background = mode;
                }
            }
            Row::BackgroundColor => {
                if let Some((_, color)) = BACKGROUND_COLORS.get(choice) {
                    self.background_color = *color;
                }
            }
            Row::BackgroundHue => {
                background.hue = choice as f32 * 15.0;
                // A hue needs some colour to show.
                if background.saturation < 0.05 {
                    background.saturation = 0.5;
                }
                if background.value < 0.05 {
                    background.value = 0.3;
                }
                self.background_color = background.to_rgb();
            }
            Row::BackgroundSaturation => {
                background.saturation = (choice as f32 / 10.0).min(1.0);
                self.background_color = background.to_rgb();
            }
            Row::BackgroundBrightness => {
                background.value = (choice as f32 / 20.0).min(1.0);
                self.background_color = background.to_rgb();
            }
            Row::Reflections => self.reflections = REFLECTIONS[choice.min(REFLECTIONS.len() - 1)],
            Row::SkyTurn => self.sky_rotation = (choice % 24) as f32 * 15.0,
            Row::LightColor => {
                if let Some((_, color)) = LIGHT_COLORS.get(choice) {
                    self.light.color = *color;
                }
            }
            Row::LightHue => {
                light.hue = choice as f32 * 15.0;
                if light.saturation < 0.05 {
                    light.saturation = 0.6;
                }
                light.value = 1.0;
                self.light.color = light.to_rgb();
            }
            Row::LightSaturation => {
                light.saturation = (choice as f32 / 10.0).min(1.0);
                light.value = 1.0;
                self.light.color = light.to_rgb();
            }
            Row::LightStrength => {
                self.light.intensity = LIGHT_STRENGTHS[choice.min(LIGHT_STRENGTHS.len() - 1)];
            }
            Row::LightFrom => self.light.azimuth = AZIMUTHS[choice.min(AZIMUTHS.len() - 1)],
            Row::LightHeight => {
                self.light.elevation = ELEVATIONS[choice.min(ELEVATIONS.len() - 1)];
            }
        }
    }

    /// The colour a row shows as a swatch, if any.
    pub fn swatch(&self, row: Row) -> Option<[u8; 3]> {
        match row {
            Row::BackgroundColor => Some(self.background_color),
            Row::LightColor => Some(self.light.color),
            _ => None,
        }
    }

    /// The default location: `model-viewer.conf` beside the explorer's settings.
    pub fn default_path() -> Option<PathBuf> {
        config_directory().map(|directory| directory.join("model-viewer.conf"))
    }

    /// Reads settings saved by [`Self::save_to`]; unknown or bad lines keep their defaults.
    pub fn load_from(path: &Path) -> Self {
        let mut settings = Self::default();
        let Ok(content) = fs::read_to_string(path) else {
            return settings;
        };
        let color = |value: &str| -> Option<[u8; 3]> {
            let value = value.trim().trim_start_matches('#');
            (value.len() == 6).then_some(())?;
            let channel = |at: usize| u8::from_str_radix(&value[at..at + 2], 16).ok();
            Some([channel(0)?, channel(2)?, channel(4)?])
        };
        let number = |value: &str| value.trim().parse::<f32>().ok().filter(|v| v.is_finite());
        for line in content.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "environment" => {
                    settings.environment = if value == "none" {
                        EnvironmentChoice::None
                    } else if let Some(name) = value.strip_prefix("file:") {
                        EnvironmentChoice::File(name.to_owned())
                    } else {
                        EnvironmentPreset::ALL
                            .into_iter()
                            .find(|preset| preset.label().eq_ignore_ascii_case(value))
                            .map_or(settings.environment.clone(), EnvironmentChoice::Preset)
                    };
                }
                "background" => {
                    if let Some(mode) = BackgroundMode::ALL.iter().find(|mode| mode.key() == value)
                    {
                        settings.background = *mode;
                    }
                }
                "background_color" => {
                    settings.background_color = color(value).unwrap_or(settings.background_color);
                }
                "reflections" => {
                    settings.reflections =
                        number(value).map_or(settings.reflections, |v| v.clamp(0.0, 4.0));
                }
                "sky_rotation" => {
                    settings.sky_rotation = number(value).map_or(0.0, |v| v.rem_euclid(360.0));
                }
                "light_color" => {
                    settings.light.color = color(value).unwrap_or(settings.light.color)
                }
                "light_intensity" => {
                    settings.light.intensity =
                        number(value).map_or(settings.light.intensity, |v| v.clamp(0.0, 10.0));
                }
                "light_azimuth" => {
                    settings.light.azimuth =
                        number(value).map_or(settings.light.azimuth, |v| v.clamp(-180.0, 180.0));
                }
                "light_elevation" => {
                    settings.light.elevation =
                        number(value).map_or(settings.light.elevation, |v| v.clamp(-90.0, 90.0));
                }
                _ => {}
            }
        }
        settings
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let hex = |[r, g, b]: [u8; 3]| format!("{r:02x}{g:02x}{b:02x}");
        let environment = match &self.environment {
            EnvironmentChoice::Preset(preset) => preset.label().to_owned(),
            EnvironmentChoice::File(name) => format!("file:{name}"),
            EnvironmentChoice::None => "none".to_owned(),
        };
        let content = format!(
            "# ExploreMinal model viewer\nenvironment={environment}\nbackground={}\nbackground_color={}\n\
             reflections={}\nsky_rotation={}\nlight_color={}\nlight_intensity={}\nlight_azimuth={}\n\
             light_elevation={}\n",
            self.background.key(),
            hex(self.background_color),
            self.reflections,
            self.sky_rotation,
            hex(self.light.color),
            self.light.intensity,
            self.light.azimuth,
            self.light.elevation,
        );
        fs::write(path, content)
    }
}

/// Picture files that can be environments, by extension.
const ENVIRONMENT_EXTENSIONS: [&str; 6] = ["hdr", "png", "jpg", "jpeg", "tga", "bmp"];

/// Environments, built once and kept: presets and the pictures in a folder.
#[derive(Default)]
pub struct EnvironmentLibrary {
    folder: Option<PathBuf>,
    files: Vec<String>,
    built: HashMap<String, Option<Arc<Environment>>>,
}

impl std::fmt::Debug for EnvironmentLibrary {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EnvironmentLibrary")
            .field("folder", &self.folder)
            .field("files", &self.files)
            .finish_non_exhaustive()
    }
}

impl EnvironmentLibrary {
    /// A library reading pictures from `folder` (which need not exist yet).
    pub fn new(folder: Option<PathBuf>) -> Self {
        let mut library = Self {
            folder,
            ..Self::default()
        };
        library.rescan();
        library
    }

    /// The default folder: `environments` beside the settings file.
    pub fn default_folder() -> Option<PathBuf> {
        config_directory().map(|directory| directory.join("environments"))
    }

    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// Lists the folder's pictures again (sorted by name).
    pub fn rescan(&mut self) {
        self.files.clear();
        let Some(entries) = self
            .folder
            .as_ref()
            .and_then(|folder| fs::read_dir(folder).ok())
        else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let wanted = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    ENVIRONMENT_EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
                });
            if wanted
                && path.is_file()
                && let Some(name) = path.file_name().and_then(|name| name.to_str())
            {
                self.files.push(name.to_owned());
            }
        }
        self.files.sort_by_key(|name| name.to_lowercase());
    }

    /// The pictures in the folder, by file name.
    pub fn files(&self) -> &[String] {
        &self.files
    }

    /// The environment for `choice`, built on first use. `None` for [`EnvironmentChoice::None`] or a
    /// picture that cannot be read.
    pub fn get(&mut self, choice: &EnvironmentChoice) -> Option<Arc<Environment>> {
        let key = match choice {
            EnvironmentChoice::Preset(preset) => preset.label().to_owned(),
            EnvironmentChoice::File(name) => format!("file:{name}"),
            EnvironmentChoice::None => return None,
        };
        if let Some(built) = self.built.get(&key) {
            return built.clone();
        }
        let environment = match choice {
            EnvironmentChoice::Preset(preset) => Some(Environment::preset(*preset)),
            EnvironmentChoice::File(name) => self.load_file(name),
            EnvironmentChoice::None => None,
        }
        .map(Arc::new);
        self.built.insert(key, environment.clone());
        environment
    }

    fn load_file(&self, name: &str) -> Option<Environment> {
        // Only plain names inside the folder.
        if name.contains(['/', '\\']) || name == ".." {
            return None;
        }
        let path = self.folder.as_ref()?.join(name);
        if fs::metadata(&path).ok()?.len() > 256 * 1024 * 1024 {
            return None;
        }
        let bytes = fs::read(&path).ok()?;
        let label = Path::new(name)
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or(name)
            .to_owned();
        if name.to_ascii_lowercase().ends_with(".hdr") {
            Environment::from_hdr(label, &bytes)
        } else {
            let picture = decode_scaled(&bytes, MAX_ENVIRONMENT_WIDTH)?;
            Environment::from_texture(label, &picture)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_round_trip_through_hsv() {
        for (_, color) in LIGHT_COLORS.iter().chain(&BACKGROUND_COLORS) {
            let back = Hsv::from_rgb(*color).to_rgb();
            assert!(
                back.iter().zip(color).all(|(a, b)| a.abs_diff(*b) <= 1),
                "{color:?} -> {back:?}"
            );
        }
    }

    #[test]
    fn options_change_the_settings() {
        let mut settings = ViewerSettings::default();
        let files = vec!["beach.hdr".to_owned()];
        let options = settings.options(&files);
        assert_eq!(options.len(), Row::ALL.len());
        assert_eq!(options[0].choices.last().map(String::as_str), Some("None"));
        assert!(options[0].choices.contains(&"beach.hdr".to_owned()));
        assert_eq!(options[0].current, 0, "Studio");

        settings.choose(Row::Environment, EnvironmentPreset::ALL.len(), &files);
        assert_eq!(
            settings.environment,
            EnvironmentChoice::File("beach.hdr".into())
        );
        settings.choose(Row::LightColor, 6, &files);
        assert_eq!(settings.light.color, [255, 72, 64]);
        // Picking a hue makes a custom colour.
        settings.choose(Row::LightHue, 8, &files);
        let options = settings.options(&files);
        let light = &options[Row::ALL
            .iter()
            .position(|&row| row == Row::LightColor)
            .unwrap()];
        assert_eq!(light.choices[light.current], "Custom");
        assert_eq!(settings.swatch(Row::LightColor), Some(settings.light.color));
        assert_eq!(settings.swatch(Row::LightHue), None);
        settings.choose(Row::LightFrom, 11, &files);
        assert_eq!(settings.light.azimuth, 0.0);
        assert_eq!(direction_label(-45.0), "Left 45°");

        let mut style = RenderStyle::default();
        settings.choose(Row::Background, 0, &files);
        settings.apply(&mut style, None);
        assert!(
            matches!(style.background, Background::Gradient { .. }),
            "no sky to show"
        );
        settings.apply(
            &mut style,
            Some(Arc::new(Environment::preset(EnvironmentPreset::Sky))),
        );
        assert_eq!(style.background, Background::Environment { blur: 0.0 });
    }

    #[test]
    fn settings_are_saved_and_loaded() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("deeper").join("model-viewer.conf");
        let mut settings = ViewerSettings::default();
        let files = vec!["night city.png".to_owned()];
        settings.choose(Row::Environment, EnvironmentPreset::ALL.len(), &files);
        settings.choose(Row::Background, 3, &files);
        settings.choose(Row::BackgroundColor, 13, &files);
        settings.choose(Row::Reflections, 6, &files);
        settings.choose(Row::SkyTurn, 5, &files);
        settings.choose(Row::LightColor, 4, &files);
        settings.choose(Row::LightStrength, 9, &files);
        settings.choose(Row::LightHeight, 0, &files);
        settings.save_to(&path).unwrap();
        assert_eq!(ViewerSettings::load_from(&path), settings);
        fs::write(&path, "environment=sky\nlight_color=zz\nreflections=nan\n").unwrap();
        let loaded = ViewerSettings::load_from(&path);
        assert_eq!(
            loaded.environment,
            EnvironmentChoice::Preset(EnvironmentPreset::Sky)
        );
        assert_eq!(loaded.light, Light::default());
        assert_eq!(
            ViewerSettings::load_from(&folder.path().join("missing")),
            ViewerSettings::default()
        );
    }

    #[test]
    fn library_lists_and_builds_environments() {
        let folder = tempfile::tempdir().unwrap();
        let mut picture = Vec::new();
        image::RgbImage::from_pixel(64, 32, image::Rgb([40, 90, 200]))
            .write_to(
                &mut std::io::Cursor::new(&mut picture),
                image::ImageFormat::Png,
            )
            .unwrap();
        fs::write(folder.path().join("Blue.png"), &picture).unwrap();
        fs::write(folder.path().join("broken.hdr"), b"nope").unwrap();
        fs::write(folder.path().join("notes.txt"), b"hi").unwrap();
        let mut library = EnvironmentLibrary::new(Some(folder.path().to_path_buf()));
        assert_eq!(library.files(), ["Blue.png", "broken.hdr"]);
        let blue = library
            .get(&EnvironmentChoice::File("Blue.png".into()))
            .unwrap();
        assert_eq!(blue.name(), "Blue");
        let sky = blue.radiance([0.0, 0.0, 1.0], 0.0);
        assert!(sky[2] > sky[0]);
        assert!(
            library
                .get(&EnvironmentChoice::File("broken.hdr".into()))
                .is_none()
        );
        assert!(
            library
                .get(&EnvironmentChoice::File("../escape.png".into()))
                .is_none()
        );
        assert!(
            library
                .get(&EnvironmentChoice::Preset(EnvironmentPreset::Night))
                .is_some()
        );
        assert!(library.get(&EnvironmentChoice::None).is_none());
    }
}
