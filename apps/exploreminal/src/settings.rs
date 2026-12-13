use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use trend::{CellEncoder, Density, DensityRamp, OutputOptions, SamplingFilter, TerminalColorMode};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum CardSize {
    Compact,
    #[default]
    Comfortable,
    Spacious,
}

impl CardSize {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Compact => "Compact",
            Self::Comfortable => "Comfortable",
            Self::Spacious => "Spacious",
        }
    }

    pub const fn cycle(self, direction: isize) -> Self {
        match (self, direction.is_negative()) {
            (Self::Compact, false) | (Self::Spacious, true) => Self::Comfortable,
            (Self::Comfortable, false) => Self::Spacious,
            (Self::Comfortable, true) => Self::Compact,
            (Self::Spacious, false) => Self::Compact,
            (Self::Compact, true) => Self::Spacious,
        }
    }
}

/// Labels and headings drawn as scaled pixel text on big terminals (see `bigtext`).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum ScaledText {
    /// The system font where labels are large, the pixel font where they are small.
    #[default]
    Auto,
    /// Always the built-in pixel font.
    PixelFont,
    /// Ordinary terminal text everywhere.
    Off,
}

impl ScaledText {
    pub const ALL: [Self; 3] = [Self::Auto, Self::PixelFont, Self::Off];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::PixelFont => "Pixel font",
            Self::Off => "Off",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::PixelFont => "pixel",
            Self::Off => "off",
        }
    }

    pub fn cycle(self, direction: isize) -> Self {
        let index = Self::ALL
            .iter()
            .position(|&value| value == self)
            .unwrap_or(0) as isize;
        Self::ALL[(index + direction.signum()).rem_euclid(Self::ALL.len() as isize) as usize]
    }
}

/// How menus, panels and folders arrive on screen.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum MotionLevel {
    /// Nothing moves.
    Off,
    /// Short fades and slides.
    Gentle,
    /// Slides that overshoot and bounce into place.
    #[default]
    Lively,
}

impl MotionLevel {
    pub const ALL: [Self; 3] = [Self::Off, Self::Gentle, Self::Lively];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Gentle => "Gentle",
            Self::Lively => "Bouncy",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Gentle => "gentle",
            Self::Lively => "lively",
        }
    }

    pub fn cycle(self, direction: isize) -> Self {
        let index = Self::ALL
            .iter()
            .position(|&value| value == self)
            .unwrap_or(0) as isize;
        Self::ALL[(index + direction.signum()).rem_euclid(Self::ALL.len() as isize) as usize]
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum RenderSampling {
    Fast,
    #[default]
    Balanced,
    Quality,
}

impl RenderSampling {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Fast => "Fast",
            Self::Balanced => "Balanced",
            Self::Quality => "Quality",
        }
    }

    pub const fn filter(self) -> SamplingFilter {
        match self {
            Self::Fast => SamplingFilter::Nearest,
            Self::Balanced => SamplingFilter::Bilinear,
            Self::Quality => SamplingFilter::Area,
        }
    }

    pub const fn cycle(self, direction: isize) -> Self {
        match (self, direction.is_negative()) {
            (Self::Fast, false) | (Self::Quality, true) => Self::Balanced,
            (Self::Balanced, false) => Self::Quality,
            (Self::Balanced, true) => Self::Fast,
            (Self::Quality, false) => Self::Fast,
            (Self::Fast, true) => Self::Quality,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum DitherLevel {
    #[default]
    Off,
    Subtle,
    Strong,
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum ColorFidelity {
    Color16,
    Color256,
    #[default]
    FullColor,
}

impl ColorFidelity {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Color16 => "16 Color",
            Self::Color256 => "256 Color",
            Self::FullColor => "Full Color",
        }
    }

    pub const fn mode(self) -> TerminalColorMode {
        match self {
            Self::Color16 => TerminalColorMode::Ansi16,
            Self::Color256 => TerminalColorMode::Ansi256,
            Self::FullColor => TerminalColorMode::TrueColor,
        }
    }

    pub const fn cycle(self, direction: isize) -> Self {
        match (self, direction.is_negative()) {
            (Self::Color16, false) | (Self::FullColor, true) => Self::Color256,
            (Self::Color256, false) => Self::FullColor,
            (Self::Color256, true) => Self::Color16,
            (Self::FullColor, false) => Self::Color16,
            (Self::Color16, true) => Self::FullColor,
        }
    }
}

impl DitherLevel {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Subtle => "Subtle",
            Self::Strong => "Strong",
        }
    }

    pub const fn strength(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Subtle => 8,
            Self::Strong => 20,
        }
    }

    pub const fn cycle(self, direction: isize) -> Self {
        match (self, direction.is_negative()) {
            (Self::Off, false) | (Self::Strong, true) => Self::Subtle,
            (Self::Subtle, false) => Self::Strong,
            (Self::Subtle, true) => Self::Off,
            (Self::Strong, false) => Self::Off,
            (Self::Off, true) => Self::Strong,
        }
    }
}

/// Which TRend cell encoder turns pixels into terminal cells. Half block is the original ExploreMinal
/// output; the others come from TRend's staged pipeline (M5).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum CellStyle {
    #[default]
    HalfBlock,
    Quadrant,
    Sextant,
    Braille,
    Density,
}

impl CellStyle {
    pub const ALL: [Self; 5] = [
        Self::HalfBlock,
        Self::Quadrant,
        Self::Sextant,
        Self::Braille,
        Self::Density,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::HalfBlock => "Half block",
            Self::Quadrant => "Quadrant",
            Self::Sextant => "Sextant",
            Self::Braille => "Braille",
            Self::Density => "Density",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::HalfBlock => "half_block",
            Self::Quadrant => "quadrant",
            Self::Sextant => "sextant",
            Self::Braille => "braille",
            Self::Density => "density",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.key() == key)
    }

    pub fn cycle(self, direction: isize) -> Self {
        let index = Self::ALL
            .iter()
            .position(|&style| style == self)
            .unwrap_or(0) as isize;
        let count = Self::ALL.len() as isize;
        Self::ALL[(index + direction.signum()).rem_euclid(count) as usize]
    }

    /// The TRend encoder for this style, on the CPU or the graphics card as the Drawing
    /// setting says (see [`crate::gpu`]).
    pub fn encoder(self) -> Box<dyn CellEncoder + Send + Sync> {
        Box::new(trend_gpu::Switchable::new(
            self.gpu_encoding(),
            crate::gpu::switch(),
        ))
    }

    /// The same encoder as the graphics card runs it.
    pub const fn gpu_encoding(self) -> trend_gpu::GpuEncoding {
        match self {
            Self::HalfBlock => trend_gpu::GpuEncoding::HalfBlock,
            Self::Quadrant => trend_gpu::GpuEncoding::Quadrant,
            Self::Sextant => trend_gpu::GpuEncoding::Sextant,
            Self::Braille => trend_gpu::GpuEncoding::Braille,
            Self::Density => {
                trend_gpu::GpuEncoding::Density(Density::new(DensityRamp::Shades, true))
            }
        }
    }
}

/// Most cards per row the grid setting offers.
pub const MAX_CARDS_PER_ROW: u8 = 12;
/// Most rows on screen the grid setting offers.
pub const MAX_ROWS_ON_SCREEN: u8 = 8;

/// Steps a grid count setting (0 = Auto, then 1..=max), wrapping at both ends.
pub fn cycle_count(value: u8, max: u8, direction: isize) -> u8 {
    let count = isize::from(max) + 1;
    (isize::from(value.min(max)) + direction.signum()).rem_euclid(count) as u8
}

/// Label for a grid count setting.
pub fn count_label(value: u8) -> String {
    if value == 0 {
        "Auto".to_owned()
    } else {
        value.to_string()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExplorerSettings {
    pub thumbnails: bool,
    pub card_size: CardSize,
    /// Grid cards per row; 0 = Auto (as many as fit at the card size).
    pub cards_per_row: u8,
    /// Grid rows that fill the pane height; 0 = Auto (card size decides).
    pub rows_on_screen: u8,
    pub sampling: RenderSampling,
    pub color_fidelity: ColorFidelity,
    pub dithering: DitherLevel,
    pub cell_style: CellStyle,
    /// TRend `OutputOptions::compact_indexed_colors`: same screen, fewer bytes in 256/16 colors.
    pub compact_colors: bool,
    /// TRend `OutputOptions::synchronized_updates` (DEC mode 2026): whole frames, no tearing.
    pub synchronized_updates: bool,
    /// Big labels and headings on big terminals.
    pub scaled_text: ScaledText,
    /// How menus, panels and folders arrive.
    pub motion: MotionLevel,
    /// The look: colours, edges, title bars.
    pub skin: crate::skin::Skin,
    /// Music as the explorer starts.
    pub start_music: bool,
    /// Shows the developer section of the settings, and the pixel view in the media viewer.
    pub developer: bool,
    /// What draws: the CPU, the graphics card where it is quicker, or the card for everything.
    pub drawing: Drawing,
}

/// The Drawing setting (see [`crate::gpu`]).
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Drawing {
    /// Everything on the CPU, as without a graphics card.
    #[default]
    Cpu,
    /// The card for 3D models and large frames, where it is the quicker; photos and video stay
    /// with the CPU's threads, which fit them faster.
    Auto,
    /// The card for everything it can do, photos and video included.
    Gpu,
}

impl Drawing {
    pub const ALL: [Self; 3] = [Self::Cpu, Self::Auto, Self::Gpu];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Cpu => "CPU",
            Self::Auto => "Auto",
            Self::Gpu => "GPU",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Cpu => "cpu",
            Self::Auto => "auto",
            Self::Gpu => "gpu",
        }
    }

    pub fn cycle(self, direction: isize) -> Self {
        let index = Self::ALL
            .iter()
            .position(|&drawing| drawing == self)
            .unwrap_or(0) as isize;
        Self::ALL[(index + direction.signum()).rem_euclid(Self::ALL.len() as isize) as usize]
    }
}

impl Default for ExplorerSettings {
    fn default() -> Self {
        Self {
            thumbnails: true,
            card_size: CardSize::Comfortable,
            cards_per_row: 0,
            rows_on_screen: 0,
            sampling: RenderSampling::Quality,
            color_fidelity: ColorFidelity::FullColor,
            dithering: DitherLevel::Off,
            cell_style: CellStyle::HalfBlock,
            compact_colors: false,
            synchronized_updates: false,
            scaled_text: ScaledText::Auto,
            motion: MotionLevel::Lively,
            skin: crate::skin::Skin::Dark,
            start_music: true,
            developer: false,
            drawing: Drawing::Cpu,
        }
    }
}

impl ExplorerSettings {
    /// The presenter options these settings select. The default settings reproduce the original bytes.
    pub fn output_options(self) -> OutputOptions {
        let mut options = OutputOptions::new();
        options.compact_indexed_colors = self.compact_colors;
        options.synchronized_updates = self.synchronized_updates;
        options
    }

    pub fn load() -> io::Result<Self> {
        let Some(path) = settings_path() else {
            return Ok(Self::default());
        };
        Self::load_from(&path)
    }

    pub fn save(self) -> io::Result<()> {
        let Some(path) = settings_path() else {
            return Ok(());
        };
        self.save_to(&path)
    }

    fn load_from(path: &Path) -> io::Result<Self> {
        let content = match fs::read_to_string(path) {
            Ok(content) => content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut settings = Self::default();
        for line in content.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match (key.trim(), value.trim()) {
                ("thumbnails", "true") => settings.thumbnails = true,
                ("thumbnails", "false") => settings.thumbnails = false,
                ("card_size", "compact") => settings.card_size = CardSize::Compact,
                ("card_size", "comfortable") => settings.card_size = CardSize::Comfortable,
                ("card_size", "spacious") => settings.card_size = CardSize::Spacious,
                ("cards_per_row", value) => {
                    if let Ok(count) = value.parse::<u8>() {
                        settings.cards_per_row = count.min(MAX_CARDS_PER_ROW);
                    }
                }
                ("rows_on_screen", value) => {
                    if let Ok(count) = value.parse::<u8>() {
                        settings.rows_on_screen = count.min(MAX_ROWS_ON_SCREEN);
                    }
                }
                ("sampling", "fast") => settings.sampling = RenderSampling::Fast,
                ("sampling", "balanced") => settings.sampling = RenderSampling::Balanced,
                ("sampling", "quality") => settings.sampling = RenderSampling::Quality,
                ("color_fidelity", "16") => settings.color_fidelity = ColorFidelity::Color16,
                ("color_fidelity", "256") => settings.color_fidelity = ColorFidelity::Color256,
                ("color_fidelity", "full") => {
                    settings.color_fidelity = ColorFidelity::FullColor;
                }
                ("dithering", "off") => settings.dithering = DitherLevel::Off,
                ("dithering", "subtle") => settings.dithering = DitherLevel::Subtle,
                ("dithering", "strong") => settings.dithering = DitherLevel::Strong,
                ("cell_style", value) => {
                    if let Some(style) = CellStyle::from_key(value) {
                        settings.cell_style = style;
                    }
                }
                ("compact_colors", "true") => settings.compact_colors = true,
                ("compact_colors", "false") => settings.compact_colors = false,
                ("synchronized_updates", "true") => settings.synchronized_updates = true,
                ("synchronized_updates", "false") => settings.synchronized_updates = false,
                ("scaled_text", value) => {
                    if let Some(mode) = ScaledText::ALL.into_iter().find(|mode| mode.key() == value)
                    {
                        settings.scaled_text = mode;
                    }
                }
                ("start_music", "true") => settings.start_music = true,
                ("start_music", "false") => settings.start_music = false,
                ("developer", "true") => settings.developer = true,
                ("developer", "false") => settings.developer = false,
                ("drawing", value) => {
                    if let Some(drawing) = Drawing::ALL
                        .into_iter()
                        .find(|drawing| drawing.key() == value)
                    {
                        settings.drawing = drawing;
                    }
                }
                // Settings saved before Drawing had an Auto choice.
                ("gpu", "true") => settings.drawing = Drawing::Gpu,
                ("gpu", "false") => settings.drawing = Drawing::Cpu,
                ("skin", value) => {
                    if let Some(skin) = crate::skin::Skin::from_key(value) {
                        settings.skin = skin;
                    }
                }
                ("motion", value) => {
                    if let Some(level) = MotionLevel::ALL
                        .into_iter()
                        .find(|level| level.key() == value)
                    {
                        settings.motion = level;
                    }
                }
                _ => {}
            }
        }
        Ok(settings)
    }

    fn save_to(self, path: &Path) -> io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(
            path,
            format!(
                "version=1\nthumbnails={}\ncard_size={}\ncards_per_row={}\nrows_on_screen={}\nsampling={}\ncolor_fidelity={}\ndithering={}\ncell_style={}\ncompact_colors={}\nsynchronized_updates={}\nscaled_text={}\nmotion={}\nskin={}\nstart_music={}\ndeveloper={}\ndrawing={}\n",
                self.thumbnails,
                match self.card_size {
                    CardSize::Compact => "compact",
                    CardSize::Comfortable => "comfortable",
                    CardSize::Spacious => "spacious",
                },
                self.cards_per_row,
                self.rows_on_screen,
                match self.sampling {
                    RenderSampling::Fast => "fast",
                    RenderSampling::Balanced => "balanced",
                    RenderSampling::Quality => "quality",
                },
                match self.color_fidelity {
                    ColorFidelity::Color16 => "16",
                    ColorFidelity::Color256 => "256",
                    ColorFidelity::FullColor => "full",
                },
                match self.dithering {
                    DitherLevel::Off => "off",
                    DitherLevel::Subtle => "subtle",
                    DitherLevel::Strong => "strong",
                },
                self.cell_style.key(),
                self.compact_colors,
                self.synchronized_updates,
                self.scaled_text.key(),
                self.motion.key(),
                self.skin.key(),
                self.start_music,
                self.developer,
                self.drawing.key(),
            ),
        )
    }
}

/// ExploreMinal under TRend keeps its own settings file, so it never changes the standalone
/// ExploreMinal's persisted preferences (`Exploreminal\settings.conf`).
fn settings_path() -> Option<PathBuf> {
    config_directory().map(|directory| directory.join("settings.conf"))
}

/// Where ExploreMinal under TRend keeps its files: `%APPDATA%\ExploreMinal-TRend` on Windows,
/// `$XDG_CONFIG_HOME/ExploreMinal-TRend` or `~/.config/ExploreMinal-TRend` elsewhere.
pub fn config_directory() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .map(|directory| directory.join("ExploreMinal-TRend"))
}

pub const SETTINGS_ROWS: usize = 17;

/// Settings panel row names, in row order.
pub const SETTING_LABELS: [&str; SETTINGS_ROWS] = [
    "View",
    "Thumbnails",
    "Card size",
    "Cards per row",
    "Rows on screen",
    "Sampling",
    "Icon colors",
    "Dithering",
    "Cell encoder",
    "Compact colors",
    "Sync updates",
    "Scaled text",
    "Motion",
    "Theme",
    "Start music",
    "Developer options",
    "Drawing",
];

/// One-line help for each settings row, shown for the selected row.
pub const SETTING_DESCRIPTIONS: [&str; SETTINGS_ROWS] = [
    "Show folders as a grid of cards or as a detailed list.",
    "Show image and video previews instead of file-type icons.",
    "Base size of grid cards. Cards also grow with the window's cell count.",
    "A fixed number of cards per row, or Auto to fit as many as the card size allows.",
    "A fixed number of card rows filling the pane height, or Auto.",
    "Image sampling: Fast (nearest), Balanced (bilinear) or Quality (area).",
    "Terminal colors for icons and previews: full color, 256 colors or 16 colors.",
    "Ordered dithering before encoding to cells; helps gradients in fewer colors.",
    "How pixels become cells: half block, quadrant, sextant, braille or density shading.",
    "Shorter escape codes in 256 and 16 color modes. Same picture, fewer bytes.",
    "Draw whole frames at once (DEC mode 2026) so the terminal never shows half a frame.",
    "Big labels and headings on large terminals, drawn as pixels: a system font when large, else a pixel font.",
    "How menus, panels and folders arrive: still, with short fades and slides, or with a bounce.",
    "The whole look: the dark one, Windows 98 (grey bevels, navy title bars), Frutiger Aero (glossy sky blue) or TRend (black and grey with cyan and pink, after the website).",
    "Music as ExploreMinal starts: the module in its music folder, from 9 seconds, fading out from 25.",
    "Adds the Developer section, and the pixel view: P in the media viewer opens a larger copy of the picture in your browser.",
    "What draws: the CPU; Auto, the graphics card for 3D models and large frames, where it is quicker; or GPU, the card for photos and video too. The picture is the same either way, and with no card the CPU draws.",
];

/// Settings sections: a title and the rows it holds, in the order they are shown.
pub const SETTING_GROUPS: [(&str, &[usize]); 5] = [
    ("Look", &[13, 12, 0, 11]),
    ("Folders", &[1, 2, 3, 4]),
    ("Pictures", &[8, 6, 16]),
    ("System", &[14, 15]),
    ("Developer", &[5, 7, 9, 10]),
];

/// The section only shown with developer options on.
pub const DEVELOPER_GROUP: usize = 4;

/// The sections shown, as places in [`SETTING_GROUPS`].
pub fn visible_groups(developer: bool) -> impl Iterator<Item = usize> {
    (0..SETTING_GROUPS.len()).filter(move |&group| developer || group != DEVELOPER_GROUP)
}

/// Every row shown, section by section.
pub fn visible_rows(developer: bool) -> Vec<usize> {
    visible_groups(developer)
        .flat_map(|group| SETTING_GROUPS[group].1.iter().copied())
        .collect()
}

/// The section that holds settings row `row`.
pub fn group_of(row: usize) -> usize {
    SETTING_GROUPS
        .iter()
        .position(|(_, rows)| rows.contains(&row))
        .unwrap_or(0)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SettingsPanelState {
    pub selected: usize,
}

impl Default for SettingsPanelState {
    /// The first row of the first section.
    fn default() -> Self {
        Self {
            selected: SETTING_GROUPS[0].1[0],
        }
    }
}

impl SettingsPanelState {
    /// Moves `delta` rows through the rows shown, stopping at the ends.
    pub fn select_delta(&mut self, delta: isize, developer: bool) {
        let rows = visible_rows(developer);
        let at = rows
            .iter()
            .position(|&row| row == self.selected)
            .unwrap_or(0);
        let to = at.saturating_add_signed(delta).min(rows.len() - 1);
        self.selected = rows[to];
    }

    /// Moves to the first row of the next (`1`) or previous (`-1`) section shown, going round.
    pub fn select_group(&mut self, delta: isize, developer: bool) {
        let groups: Vec<usize> = visible_groups(developer).collect();
        let at = groups
            .iter()
            .position(|&group| group == group_of(self.selected))
            .unwrap_or(0) as isize;
        let to = (at + delta).rem_euclid(groups.len() as isize) as usize;
        self.selected = SETTING_GROUPS[groups[to]].1[0];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trend::{AnsiPresenter, Cell, CellFrame, Color};

    #[test]
    fn rendering_options_cycle_in_both_directions() {
        assert_eq!(CardSize::Comfortable.cycle(1), CardSize::Spacious);
        assert_eq!(cycle_count(0, MAX_CARDS_PER_ROW, 1), 1);
        assert_eq!(cycle_count(0, MAX_CARDS_PER_ROW, -1), MAX_CARDS_PER_ROW);
        assert_eq!(cycle_count(MAX_ROWS_ON_SCREEN, MAX_ROWS_ON_SCREEN, 1), 0);
        assert_eq!(count_label(0), "Auto");
        assert_eq!(count_label(4), "4");
        assert_eq!(CardSize::Comfortable.cycle(-1), CardSize::Compact);
        assert_eq!(DitherLevel::Off.cycle(-1), DitherLevel::Strong);
        assert_eq!(RenderSampling::Fast.filter(), SamplingFilter::Nearest);
        assert_eq!(RenderSampling::Balanced.filter(), SamplingFilter::Bilinear);
        assert_eq!(RenderSampling::Quality.filter(), SamplingFilter::Area);
        assert_eq!(RenderSampling::Balanced.cycle(1), RenderSampling::Quality);
        assert_eq!(
            ColorFidelity::FullColor.mode(),
            TerminalColorMode::TrueColor
        );
        assert_eq!(ColorFidelity::FullColor.cycle(-1), ColorFidelity::Color256);
        let defaults = ExplorerSettings::default();
        assert_eq!(defaults.sampling, RenderSampling::Quality);
        assert_eq!(defaults.color_fidelity, ColorFidelity::FullColor);
    }

    #[test]
    fn defaults_keep_original_output_and_styles_cycle() {
        let defaults = ExplorerSettings::default();
        assert_eq!(defaults.cell_style, CellStyle::HalfBlock);
        assert_eq!(defaults.output_options(), OutputOptions::default());
        let mut style = CellStyle::HalfBlock;
        for _ in 0..CellStyle::ALL.len() {
            style = style.cycle(1);
        }
        assert_eq!(style, CellStyle::HalfBlock);
        assert_eq!(CellStyle::HalfBlock.cycle(-1), CellStyle::Density);
    }

    #[test]
    fn settings_selection_is_clamped() {
        let mut panel = SettingsPanelState::default();
        panel.select_delta(99, false);
        assert_eq!(panel.selected, 15, "the last row shown, developer options");
        panel.select_delta(99, true);
        assert_eq!(
            panel.selected, 10,
            "the developer section comes last when shown"
        );
        panel.select_delta(-99, false);
        assert_eq!(panel.selected, 13, "the first row, the theme");
        panel.select_group(1, false);
        assert_eq!(panel.selected, 1, "Folders starts with thumbnails");
        panel.select_group(-2, false);
        assert_eq!(panel.selected, 14, "round to System, without Developer");
    }

    #[test]
    fn color_fidelity_controls_real_trend_ansi_output() {
        let mut frame = CellFrame::default();
        frame.resize(1, 1).unwrap();
        frame.cells_mut()[0] =
            Cell::with_glyph('#', Color::rgb(17, 91, 203), Color::rgb(7, 19, 31));

        let mut full_color = AnsiPresenter::new(ColorFidelity::FullColor.mode());
        assert!(
            full_color
                .present(&frame)
                .windows(7)
                .any(|bytes| bytes == b"\x1b[38;2;")
        );
        let mut reduced = AnsiPresenter::new(ColorFidelity::Color256.mode());
        assert!(
            reduced
                .present(&frame)
                .windows(7)
                .any(|bytes| bytes == b"\x1b[38;5;")
        );
    }

    #[test]
    fn rendering_preferences_round_trip_and_unknown_values_are_safe() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.conf");
        let expected = ExplorerSettings {
            thumbnails: false,
            card_size: CardSize::Compact,
            cards_per_row: 5,
            rows_on_screen: 3,
            sampling: RenderSampling::Fast,
            color_fidelity: ColorFidelity::Color256,
            dithering: DitherLevel::Subtle,
            cell_style: CellStyle::Sextant,
            compact_colors: true,
            synchronized_updates: true,
            scaled_text: ScaledText::PixelFont,
            motion: MotionLevel::Gentle,
            skin: crate::skin::Skin::Aero,
            start_music: false,
            developer: true,
            drawing: Drawing::Auto,
        };
        expected.save_to(&path).unwrap();
        assert_eq!(ExplorerSettings::load_from(&path).unwrap(), expected);

        fs::write(
            &path,
            "sampling=unknown\ncolor_fidelity=unknown\ncell_style=unknown\nmotion=unknown\n",
        )
        .unwrap();
        assert_eq!(
            ExplorerSettings::load_from(&path).unwrap(),
            ExplorerSettings::default()
        );
    }
}
