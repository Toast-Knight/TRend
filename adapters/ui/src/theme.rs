//! Colours and characters the widgets draw with.

use trend::Color;

use crate::motion::Motions;

/// The characters widgets are drawn with. [`Glyphs::UNICODE`] uses box-drawing characters;
/// [`Glyphs::ASCII`] uses only what every terminal and font has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Glyphs {
    pub horizontal: char,
    pub vertical: char,
    pub top_left: char,
    pub top_right: char,
    pub bottom_left: char,
    pub bottom_right: char,
    pub checked: char,
    /// The part of a scroll bar that shows where you are.
    pub thumb: char,
    /// The rest of a scroll bar.
    pub track: char,
    /// The filled part of a slider or progress bar.
    pub bar: char,
    /// The unfilled part.
    pub bar_empty: char,
    pub knob: char,
    /// Shown where text was cut to fit.
    pub ellipsis: char,
    /// Beside a table column sorted smallest first, and largest first.
    pub ascending: char,
    pub descending: char,
    /// Beside a tree branch that is closed, and one that is open (also on drop-downs).
    pub closed: char,
    pub opened: char,
    /// Each side of a value to step through, and between the parts of a path.
    pub previous: char,
    pub next: char,
}

impl Glyphs {
    pub const UNICODE: Self = Self {
        horizontal: '─',
        vertical: '│',
        top_left: '╭',
        top_right: '╮',
        bottom_left: '╰',
        bottom_right: '╯',
        checked: '■',
        thumb: '█',
        track: '│',
        bar: '━',
        bar_empty: '─',
        knob: '●',
        ellipsis: '…',
        ascending: '▲',
        descending: '▼',
        closed: '▸',
        opened: '▾',
        previous: '‹',
        next: '›',
    };

    pub const ASCII: Self = Self {
        horizontal: '-',
        vertical: '|',
        top_left: '+',
        top_right: '+',
        bottom_left: '+',
        bottom_right: '+',
        checked: 'x',
        thumb: '#',
        track: '|',
        bar: '=',
        bar_empty: '-',
        knob: 'O',
        ellipsis: '~',
        ascending: '^',
        descending: 'v',
        closed: '+',
        opened: '-',
        previous: '<',
        next: '>',
    };
}

/// The colours and characters of an interface. Start from [`Theme::dark`] or [`Theme::light`]
/// and change what differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Behind everything.
    pub background: Color,
    /// Behind panels, fields and buttons at rest.
    pub panel: Color,
    pub text: Color,
    /// Less important text: hints, borders' titles, placeholders.
    pub muted: Color,
    pub border: Color,
    /// What is selected, pressed or filled.
    pub accent: Color,
    /// Text on the accent colour.
    pub on_accent: Color,
    /// Behind a button or row under the pointer.
    pub hover: Color,
    /// The border of whatever has the keyboard.
    pub focus: Color,
    pub glyphs: Glyphs,
    /// How menus, dialogs, tips and messages arrive. Nothing moves unless asked to: see
    /// [`Self::with_motion`].
    pub motion: Motions,
}

impl Theme {
    pub const fn dark() -> Self {
        Self {
            background: Color::rgb(22, 24, 29),
            panel: Color::rgb(33, 36, 43),
            text: Color::rgb(228, 231, 238),
            muted: Color::rgb(140, 148, 162),
            border: Color::rgb(70, 77, 90),
            accent: Color::rgb(240, 181, 74),
            on_accent: Color::rgb(27, 21, 8),
            hover: Color::rgb(48, 53, 63),
            focus: Color::rgb(127, 180, 255),
            glyphs: Glyphs::UNICODE,
            motion: Motions::none(),
        }
    }

    pub const fn light() -> Self {
        Self {
            background: Color::rgb(236, 238, 242),
            panel: Color::rgb(255, 255, 255),
            text: Color::rgb(27, 30, 36),
            muted: Color::rgb(96, 104, 118),
            border: Color::rgb(190, 196, 206),
            accent: Color::rgb(154, 100, 16),
            on_accent: Color::rgb(255, 255, 255),
            hover: Color::rgb(226, 229, 235),
            focus: Color::rgb(29, 111, 214),
            glyphs: Glyphs::UNICODE,
            motion: Motions::none(),
        }
    }

    /// The same colours drawn with plain ASCII, for terminals and fonts without box-drawing
    /// characters.
    pub const fn ascii(mut self) -> Self {
        self.glyphs = Glyphs::ASCII;
        self
    }

    /// The same theme with its floating parts arriving as `motion` says:
    /// [`Motions::gentle`] for short fades and slides, [`Motions::lively`] for a bounce.
    pub const fn with_motion(mut self, motion: Motions) -> Self {
        self.motion = motion;
        self
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::dark()
    }
}
