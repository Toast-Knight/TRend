//! How ExploreMinal looks: its colours, and the touches that make a look its own (bevels,
//! title bars, gloss, how cards are framed). Four looks: the dark one it has always had, one
//! after Windows 98, one after Frutiger Aero, the glossy sky-blue of the late 2000s, and one
//! after TRend's own website: black, greys and white, with cyan and pink where it counts.

use trend::Color;

use crate::icons::IconFamily;

/// A look for the whole explorer.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Skin {
    #[default]
    Dark,
    Windows98,
    Aero,
    Trend,
}

impl Skin {
    pub const ALL: [Self; 4] = [Self::Dark, Self::Windows98, Self::Aero, Self::Trend];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Dark => "Dark",
            Self::Windows98 => "Windows 98",
            Self::Aero => "Frutiger Aero",
            Self::Trend => "TRend",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Windows98 => "win98",
            Self::Aero => "aero",
            Self::Trend => "trend",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|skin| skin.key() == key)
    }

    pub fn cycle(self, direction: isize) -> Self {
        let index = Self::ALL.iter().position(|&skin| skin == self).unwrap_or(0) as isize;
        Self::ALL[(index + direction.signum()).rem_euclid(Self::ALL.len() as isize) as usize]
    }

    pub const fn palette(self) -> Palette {
        match self {
            Self::Dark => DARK,
            Self::Windows98 => WINDOWS_98,
            Self::Aero => AERO,
            Self::Trend => TREND,
        }
    }
}

/// How a card in the grid is framed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Cards {
    /// A rounded box, filled when hovered or selected.
    Rounded,
    /// No box: the icon stands on the page and its name is highlighted when selected, as
    /// on a 1998 desktop.
    Plain,
}

/// The line under the toolbar.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rule {
    /// From one colour to another, fading out to the right, with a light that runs along it.
    Glint(Color, Color),
    /// A groove, as between a 1998 toolbar and what is under it.
    Etched,
}

/// Every colour and touch of a look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Palette {
    /// Behind the files.
    pub background: Color,
    /// The places pane, and the kit's menus and windows.
    pub panel: Color,
    /// The toolbar, top to bottom: a single colour, or a gloss from `toolbar` to
    /// `toolbar_low` with a step halfway.
    pub toolbar: Color,
    pub toolbar_low: Color,
    pub glossy: bool,
    pub menu_bar: Color,
    pub status: Color,
    pub text: Color,
    pub muted: Color,
    pub border: Color,
    pub hover: Color,
    pub selected: Color,
    /// Text on `selected`.
    pub selected_text: Color,
    pub stripe: Color,
    /// Inside text fields.
    pub input: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub warning: Color,
    /// The page behind the files fades to this at the bottom (the same as `background` for
    /// none).
    pub background_low: Color,
    pub cards: Cards,
    pub rule: Rule,
    /// Raised and sunken edges on buttons and fields.
    pub bevels: bool,
    /// Windows get a title bar from the first colour to the second, with text in the third.
    pub title: Option<(Color, Color, Color)>,
    /// The toolbar's icons are drawn in this colour.
    pub button_ink: Color,
    /// The logo's "Explore".
    pub name_ink: Color,
    /// Square corners instead of round ones.
    pub square: bool,
    /// Boxes have their corners picked out in a brighter colour, like the brackets round a
    /// target on a head-up display.
    pub brackets: bool,
    /// The page behind the files is dotted towards its edges, like a halftone print.
    pub halftone: bool,
    /// Headings are written as tags in the accent colour: `[ QUICK ACCESS ]`.
    pub tags: bool,
    /// Which drawing of each icon the look uses.
    pub icons: IconFamily,
}

pub const DARK: Palette = Palette {
    background: Color::rgb(43, 46, 49),
    panel: Color::rgb(35, 38, 41),
    toolbar: Color::rgb(28, 30, 33),
    toolbar_low: Color::rgb(28, 30, 33),
    glossy: false,
    menu_bar: Color::rgb(28, 30, 33),
    status: Color::rgb(28, 30, 33),
    text: Color::rgb(235, 237, 239),
    muted: Color::rgb(166, 172, 178),
    border: Color::rgb(73, 78, 83),
    hover: Color::rgb(54, 60, 66),
    selected: Color::rgb(50, 79, 101),
    selected_text: Color::rgb(235, 237, 239),
    stripe: Color::rgb(40, 43, 46),
    input: Color::rgb(22, 24, 27),
    accent: Color::rgb(83, 166, 215),
    on_accent: Color::rgb(10, 22, 31),
    warning: Color::rgb(230, 120, 110),
    background_low: Color::rgb(43, 46, 49),
    cards: Cards::Rounded,
    rule: Rule::Glint(Color::rgb(255, 100, 0), Color::rgb(255, 255, 30)),
    bevels: false,
    title: None,
    button_ink: Color::rgb(226, 230, 236),
    name_ink: Color::rgb(235, 237, 239),
    square: false,
    brackets: false,
    halftone: false,
    tags: false,
    icons: IconFamily::Classic,
};

const GREY: Color = Color::rgb(192, 192, 192);
const NAVY: Color = Color::rgb(0, 0, 128);

pub const WINDOWS_98: Palette = Palette {
    background: Color::rgb(255, 255, 255),
    panel: GREY,
    toolbar: GREY,
    toolbar_low: GREY,
    glossy: false,
    menu_bar: GREY,
    status: GREY,
    text: Color::rgb(0, 0, 0),
    muted: Color::rgb(64, 64, 64),
    border: Color::rgb(128, 128, 128),
    hover: Color::rgb(224, 224, 224),
    selected: NAVY,
    selected_text: Color::rgb(255, 255, 255),
    stripe: Color::rgb(255, 255, 255),
    input: Color::rgb(255, 255, 255),
    accent: NAVY,
    on_accent: Color::rgb(255, 255, 255),
    warning: Color::rgb(128, 0, 0),
    background_low: Color::rgb(255, 255, 255),
    cards: Cards::Plain,
    rule: Rule::Etched,
    bevels: true,
    title: Some((NAVY, Color::rgb(16, 132, 208), Color::rgb(255, 255, 255))),
    button_ink: Color::rgb(0, 0, 0),
    name_ink: Color::rgb(0, 0, 0),
    square: true,
    brackets: false,
    halftone: false,
    tags: false,
    icons: IconFamily::Classic,
};

pub const AERO: Palette = Palette {
    background: Color::rgb(253, 254, 255),
    panel: Color::rgb(236, 244, 252),
    toolbar: Color::rgb(232, 243, 254),
    toolbar_low: Color::rgb(140, 196, 240),
    glossy: true,
    menu_bar: Color::rgb(244, 249, 255),
    status: Color::rgb(222, 236, 250),
    text: Color::rgb(24, 44, 74),
    muted: Color::rgb(84, 108, 142),
    border: Color::rgb(150, 190, 228),
    hover: Color::rgb(222, 240, 255),
    selected: Color::rgb(196, 226, 252),
    selected_text: Color::rgb(24, 44, 74),
    stripe: Color::rgb(242, 248, 254),
    input: Color::rgb(255, 255, 255),
    accent: Color::rgb(30, 140, 220),
    on_accent: Color::rgb(255, 255, 255),
    warning: Color::rgb(190, 40, 40),
    background_low: Color::rgb(214, 236, 252),
    cards: Cards::Rounded,
    rule: Rule::Glint(Color::rgb(0, 170, 225), Color::rgb(130, 214, 60)),
    bevels: false,
    title: Some((
        Color::rgb(186, 220, 250),
        Color::rgb(120, 182, 238),
        Color::rgb(16, 40, 76),
    )),
    button_ink: Color::rgb(30, 90, 160),
    name_ink: Color::rgb(24, 60, 120),
    square: false,
    brackets: false,
    halftone: false,
    tags: false,
    icons: IconFamily::Classic,
};

const INK: Color = Color::rgb(228, 228, 228);
const CYAN: Color = Color::rgb(0, 215, 215);
const PINK: Color = Color::rgb(255, 0, 135);

/// After TRend's website: black, greys and white, square corners, a halftone edge, and the
/// two colours that are allowed to shout.
pub const TREND: Palette = Palette {
    background: Color::rgb(6, 6, 6),
    panel: Color::rgb(14, 14, 14),
    toolbar: Color::rgb(10, 10, 10),
    toolbar_low: Color::rgb(10, 10, 10),
    glossy: false,
    menu_bar: Color::rgb(0, 0, 0),
    status: Color::rgb(10, 10, 10),
    text: INK,
    muted: Color::rgb(138, 138, 138),
    border: Color::rgb(68, 68, 68),
    hover: Color::rgb(30, 30, 30),
    selected: Color::rgb(0, 54, 58),
    selected_text: Color::rgb(236, 255, 255),
    stripe: Color::rgb(11, 11, 11),
    input: Color::rgb(0, 0, 0),
    accent: CYAN,
    on_accent: Color::rgb(0, 0, 0),
    warning: PINK,
    background_low: Color::rgb(6, 6, 6),
    cards: Cards::Rounded,
    rule: Rule::Glint(PINK, CYAN),
    bevels: false,
    title: Some((INK, Color::rgb(150, 150, 150), Color::rgb(0, 0, 0))),
    button_ink: INK,
    name_ink: Color::rgb(238, 238, 238),
    square: true,
    brackets: true,
    halftone: true,
    tags: true,
    icons: IconFamily::Hud,
};

/// `from` to `to`, `part` of the way.
pub fn blend(from: Color, to: Color, part: f32) -> Color {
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

impl Palette {
    /// The toolbar's colour on each of its `rows`, top to bottom. A glossy toolbar is light
    /// in its upper half and steps down to a deeper colour in its lower half, like glass.
    pub fn toolbar_rows(&self, rows: u16) -> Vec<Color> {
        let rows = usize::from(rows.max(1));
        if !self.glossy {
            return vec![self.toolbar; rows];
        }
        let half = rows.div_ceil(2);
        (0..rows)
            .map(|row| {
                if row < half {
                    let part = row as f32 / half as f32;
                    blend(
                        self.toolbar,
                        blend(self.toolbar, self.toolbar_low, 0.35),
                        part,
                    )
                } else {
                    let part = (row - half) as f32 / (rows - half).saturating_sub(1).max(1) as f32;
                    blend(
                        blend(self.toolbar, self.toolbar_low, 0.6),
                        self.toolbar_low,
                        part,
                    )
                }
            })
            .collect()
    }

    /// The page behind the files on each of `rows`, top to bottom.
    pub fn page_rows(&self, rows: u16) -> Vec<Color> {
        let rows = rows.max(1);
        (0..rows)
            .map(|row| {
                blend(
                    self.background,
                    self.background_low,
                    f32::from(row) / f32::from(rows),
                )
            })
            .collect()
    }

    /// How strongly the halftone shows at a place on a page `width` by `height` cells: 0 for
    /// no dot, then 1 to 3, heavier towards the edges. Dots sit on every other cell of every
    /// other row, staggered.
    pub fn halftone_at(&self, column: u16, row: u16, width: u16, height: u16) -> u8 {
        if !self.halftone || width < 8 || height < 4 {
            return 0;
        }
        if !row.is_multiple_of(2) || !(column + row).is_multiple_of(4) {
            return 0;
        }
        let along = |at: u16, size: u16| {
            let half = f32::from(size) / 2.0;
            ((f32::from(at) + 0.5 - half) / half).abs()
        };
        let edge = along(column, width).max(along(row, height));
        match edge {
            edge if edge < 0.62 => 0,
            edge if edge < 0.78 => 1,
            edge if edge < 0.92 => 2,
            _ => 3,
        }
    }

    /// The colour of a halftone dot of `level` 1 to 3.
    pub fn halftone_color(&self, level: u8) -> Color {
        blend(self.background, self.border, 0.25 + 0.25 * f32::from(level))
    }

    /// A raised edge's light and shadow (a sunken edge swaps them).
    pub const fn edges(&self) -> (Color, Color) {
        (Color::rgb(255, 255, 255), Color::rgb(128, 128, 128))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skins_round_trip_and_glossy_toolbars_step_down() {
        for skin in Skin::ALL {
            assert_eq!(Skin::from_key(skin.key()), Some(skin));
            assert_ne!(skin.cycle(1), skin);
        }
        let rows = AERO.toolbar_rows(8);
        assert_eq!(rows.len(), 8);
        assert_eq!(rows[0], AERO.toolbar);
        assert_eq!(rows[7], AERO.toolbar_low);
        // The step at the middle is the gloss.
        assert!(rows[4].blue < rows[3].blue || rows[4].green < rows[3].green);
        assert!(WINDOWS_98.toolbar_rows(5).iter().all(|&row| row == GREY));
    }

    #[test]
    fn the_halftone_is_heavier_towards_the_edges_and_only_where_a_look_has_one() {
        let (width, height) = (80, 24);
        let level = |column, row| TREND.halftone_at(column, row, width, height);
        // Nothing in the middle, where the files are read.
        assert_eq!(level(40, 12), 0);
        // Dots at the edge, heavier than those further in.
        assert_eq!(level(0, 0), 3);
        assert!(level(8, 12) > 0 && level(8, 12) < 3 || level(12, 12) > 0);
        // Staggered: a dot's neighbours across and down are bare.
        assert_eq!(level(1, 0), 0);
        assert_eq!(level(0, 1), 0);
        // A page too small to read through dots gets none, and other looks never do.
        assert_eq!(TREND.halftone_at(0, 0, 6, 3), 0);
        assert_eq!(DARK.halftone_at(0, 0, width, height), 0);
        assert_ne!(TREND.halftone_color(3), TREND.halftone_color(1));
    }
}
