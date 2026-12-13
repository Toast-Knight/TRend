//! The live demos on TRend's website.
//!
//! Each demo is a [`Host`]: a TRend [`Surface`] of cells, a `trend-ui` interface state and a
//! [`Scene`] that draws a frame. The page owns the screen. It passes in its size, the time, and
//! the mouse and keys, as the same `trend_term::Event`s a terminal program gets, and draws the
//! cells it gets back on a canvas. Nothing here knows it is in a browser: the tests run every
//! demo natively.
//!
//! The functions at the bottom are what the page calls. They pass only numbers, so the page
//! needs no generated glue: `site.js` loads the module and calls them directly.

use std::cell::RefCell;

use trend::{Cell, CellEncoder, Color, Surface, TerminalCapabilities, TerminalColorMode, Viewport};
use trend_term::{Event, Key, KeyState, Modifiers, MouseAction, MouseButton};
use trend_ui::{Motions, Theme, UiState};

pub mod scenes;
pub mod studio;

pub use scenes::{Scene, SceneKind};

/// The encoder a demo draws with, chosen at run time.
pub type Dyn = Box<dyn CellEncoder>;

/// One demo on the page.
pub struct Host {
    state: UiState,
    surface: Surface<Dyn>,
    theme: Theme,
    scene: Box<dyn Scene>,
    /// The encoder the surface was made with, so a scene can change it.
    style: scenes::Style,
    /// The cells, four numbers each, for the page: see [`Host::frame`].
    packed: Vec<u32>,
    /// Colours as a 256-colour terminal shows them (the default), or in full.
    colours: Colours,
}

impl Host {
    /// A demo of `kind`, `columns` by `rows` cells.
    pub fn new(kind: SceneKind, columns: u16, rows: u16) -> Self {
        let scene = kind.make();
        let style = scene.style();
        let mut theme = hud_theme();
        if scene.see_through() {
            theme.background = Color::DEFAULT;
        }
        let viewport = viewport(columns, rows);
        Self {
            state: UiState::new(),
            surface: surface_for(style, viewport),
            theme,
            scene,
            style,
            packed: Vec::new(),
            colours: Colours::Palette256,
        }
    }

    /// Takes the page's new size.
    pub fn resize(&mut self, columns: u16, rows: u16) {
        let viewport = viewport(columns, rows);
        if self.surface.viewport() != viewport {
            // A new size is always possible for a surface that already exists.
            let _ = self.surface.resize(viewport);
        }
    }

    /// Passes one event to the interface.
    pub fn event(&mut self, event: &Event) {
        self.state.handle(event);
    }

    /// Draws a frame at `seconds` and returns its cells, four numbers to a cell, row by row:
    /// the character, the text colour, the background colour and the attributes (bold and so
    /// on). A colour is `0xRRGGBB`, or [`DEFAULT_COLOR`] for the page's own.
    pub fn frame(&mut self, seconds: f32) -> &[u32] {
        let wanted = self.scene.style();
        if wanted != self.style {
            self.style = wanted;
            self.surface = surface_for(wanted, self.surface.viewport());
        }
        self.state.set_clock(seconds);
        let mut ui = self.state.frame(&mut self.surface, &self.theme);
        self.scene.frame(&mut ui, seconds);
        // Only an impossible size fails here; the last frame then stays up.
        let _ = ui.finish();
        pack(self.surface.cells().cells(), self.colours, &mut self.packed);
        &self.packed
    }

    /// Shows colours as a terminal with that many would.
    pub fn set_colours(&mut self, colours: Colours) {
        self.colours = colours;
    }

    /// Passes a message from the page to the scene: see [`site_signal`].
    pub fn signal(&mut self, code: u32, values: [i32; 4]) {
        self.scene.signal(code, values);
    }

    /// The size in cells.
    pub fn size(&self) -> (u16, u16) {
        let viewport = self.surface.viewport();
        (viewport.width, viewport.height)
    }
}

/// The kit's look on the site: near-black, neon cyan and magenta, square corners, lively motion.
pub fn hud_theme() -> Theme {
    let mut theme = Theme::dark().with_motion(Motions::lively());
    // Black and greys, with the two colours that stand out: all in the 256-colour palette.
    theme.background = Color::rgb(0, 0, 0);
    theme.panel = Color::rgb(18, 18, 18);
    theme.text = Color::rgb(228, 228, 228);
    theme.muted = Color::rgb(138, 138, 138);
    theme.border = Color::rgb(68, 68, 68);
    theme.accent = Color::rgb(95, 215, 255);
    theme.on_accent = Color::rgb(0, 0, 0);
    theme.hover = Color::rgb(38, 38, 38);
    theme.focus = Color::rgb(255, 0, 95);
    theme.glyphs.top_left = '┌';
    theme.glyphs.top_right = '┐';
    theme.glyphs.bottom_left = '└';
    theme.glyphs.bottom_right = '┘';
    theme
}

/// The colour code for "the page's own colour" in [`Host::frame`]'s numbers.
pub const DEFAULT_COLOR: u32 = 0xFF00_0000;

fn viewport(columns: u16, rows: u16) -> Viewport {
    Viewport {
        width: columns.clamp(8, 400),
        height: rows.clamp(4, 200),
    }
}

fn surface_for(style: scenes::Style, viewport: Viewport) -> Surface<Dyn> {
    let capabilities = TerminalCapabilities {
        color: TerminalColorMode::TrueColor,
        unicode: true,
    };
    Surface::new(style.encoder(), viewport, capabilities)
        .expect("a surface of at most 400 by 200 cells fits in memory")
}

/// How many colours a demo is shown in, as terminals of each kind would show it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Colours {
    /// Every colour as drawn (24-bit).
    Full,
    /// The 256-colour palette: the 6 × 6 × 6 cube and 24 greys.
    #[default]
    Palette256,
    /// The 16 basic colours.
    Basic16,
    /// No colour: greys by brightness, like a monochrome monitor.
    Mono,
}

impl Colours {
    /// The mode the page means by `number`: 0 full, 1 256, 2 16, 3 mono.
    pub fn from_number(number: u32) -> Self {
        match number {
            0 => Self::Full,
            2 => Self::Basic16,
            3 => Self::Mono,
            _ => Self::Palette256,
        }
    }
}

/// The 16 basic colours as most terminals show them.
const BASIC: [u32; 16] = [
    0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xC0C0C0, 0x808080,
    0xFF0000, 0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF, 0x00FFFF, 0xFFFFFF,
];

fn pack(cells: &[Cell], colours: Colours, out: &mut Vec<u32>) {
    let colour = |color: Color| {
        if color == Color::DEFAULT {
            return DEFAULT_COLOR;
        }
        let (r, g, b) = (
            u32::from(color.red),
            u32::from(color.green),
            u32::from(color.blue),
        );
        match colours {
            Colours::Full => (r << 16) | (g << 8) | b,
            Colours::Palette256 => palette_rgb(trend::color::ansi256_index(color)),
            Colours::Basic16 => BASIC[usize::from(trend::color::ansi16_index(color))],
            Colours::Mono => {
                let grey = (r * 54 + g * 183 + b * 19) / 256;
                (grey << 16) | (grey << 8) | grey
            }
        }
    };
    out.clear();
    out.reserve(cells.len() * 4);
    for cell in cells {
        out.extend_from_slice(&[
            cell.glyph,
            colour(cell.foreground),
            colour(cell.background),
            u32::from(cell.attributes),
        ]);
    }
}

/// The colour a terminal shows for entry `index` of the 256-colour palette, as `0xRRGGBB`:
/// TRend only picks from the 6 × 6 × 6 cube (16 to 231) and the greys (232 to 255).
pub fn palette_rgb(index: u8) -> u32 {
    const LEVELS: [u32; 6] = [0, 95, 135, 175, 215, 255];
    match index {
        16..=231 => {
            let cube = u32::from(index - 16);
            (LEVELS[(cube / 36) as usize] << 16)
                | (LEVELS[(cube / 6 % 6) as usize] << 8)
                | LEVELS[(cube % 6) as usize]
        }
        232..=255 => {
            let grey = 8 + 10 * u32::from(index - 232);
            (grey << 16) | (grey << 8) | grey
        }
        _ => 0x00C0_C0C0,
    }
}

// What the page calls. Every demo on the page is a number from `site_new`.

thread_local! {
    static HOSTS: RefCell<Vec<Option<Host>>> = const { RefCell::new(Vec::new()) };
}

fn with_host<R>(handle: u32, run: impl FnOnce(&mut Host) -> R) -> Option<R> {
    HOSTS.with(|hosts| {
        hosts
            .borrow_mut()
            .get_mut(handle as usize)
            .and_then(Option::as_mut)
            .map(run)
    })
}

/// Starts demo `kind` (see [`SceneKind::from_number`]) at `columns` by `rows` cells and
/// returns its number, or `u32::MAX` for a kind that does not exist.
#[unsafe(no_mangle)]
pub extern "C" fn site_new(kind: u32, columns: u32, rows: u32) -> u32 {
    let Some(kind) = SceneKind::from_number(kind) else {
        return u32::MAX;
    };
    let host = Host::new(kind, clamp16(columns), clamp16(rows));
    HOSTS.with(|hosts| {
        let mut hosts = hosts.borrow_mut();
        hosts.push(Some(host));
        (hosts.len() - 1) as u32
    })
}

/// Gives demo `handle` a new size in cells.
#[unsafe(no_mangle)]
pub extern "C" fn site_resize(handle: u32, columns: u32, rows: u32) {
    with_host(handle, |host| host.resize(clamp16(columns), clamp16(rows)));
}

/// Draws a frame of demo `handle` at `seconds` and returns where its cells are in the
/// module's memory (see [`Host::frame`]); [`site_cells_len`] says how many numbers.
#[unsafe(no_mangle)]
pub extern "C" fn site_frame(handle: u32, seconds: f64) -> *const u32 {
    with_host(handle, |host| host.frame(seconds as f32).as_ptr()).unwrap_or(std::ptr::null())
}

/// Shows demo `handle`'s colours as a terminal with that many would: `mode` 0 in full (24-bit),
/// 1 the 256-colour palette (the default), 2 the 16 basic colours, 3 none (greys).
#[unsafe(no_mangle)]
pub extern "C" fn site_palette(handle: u32, mode: u32) {
    with_host(handle, |host| host.set_colours(Colours::from_number(mode)));
}

/// A message from the page to demo `handle`. To the intro, code 1: the skull at the top of the
/// page sits at column `a`, row `b` of the window, `c` rows tall, so the intro's skull goes
/// there at the end. To the top, code 2: the intro has handed its skull over.
#[unsafe(no_mangle)]
pub extern "C" fn site_signal(handle: u32, code: u32, a: i32, b: i32, c: i32, d: i32) {
    with_host(handle, |host| host.signal(code, [a, b, c, d]));
}

/// Where the skull sits in a top `columns` by `rows` cells: its column, row and height in rows,
/// a byte each, low to high.
#[unsafe(no_mangle)]
pub extern "C" fn site_hero_skull(columns: u32, rows: u32) -> u32 {
    let (left, top, tall) = scenes::hero::skull_place(columns as u16, rows as u16);
    u32::from(left.min(255)) | (u32::from(top.min(255)) << 8) | (u32::from(tall.min(255)) << 16)
}

/// How many numbers the last frame of demo `handle` holds: four per cell.
#[unsafe(no_mangle)]
pub extern "C" fn site_cells_len(handle: u32) -> u32 {
    with_host(handle, |host| host.packed.len() as u32).unwrap_or(0)
}

/// A key for demo `handle`. `code` is a character (its Unicode number) when `special` is 0,
/// else one of the keys [`special_key`] lists. `modifiers`: 1 Shift, 2 Ctrl, 4 Alt.
#[unsafe(no_mangle)]
pub extern "C" fn site_key(handle: u32, special: u32, code: u32, modifiers: u32) {
    let key = if special == 0 {
        char::from_u32(code).map(Key::Char)
    } else {
        special_key(code)
    };
    let Some(key) = key else {
        return;
    };
    let event = Event::Key {
        key,
        modifiers: modifiers_from(modifiers),
        state: KeyState::Press,
    };
    with_host(handle, |host| host.event(&event));
}

/// The mouse over demo `handle`, at a cell. `action`: 0 moved, 1 down, 2 up, 3 dragged,
/// 4 wheel up, 5 wheel down. `button`: 0 left, 1 middle, 2 right.
#[unsafe(no_mangle)]
pub extern "C" fn site_mouse(handle: u32, action: u32, button: u32, column: u32, row: u32) {
    let button = match button {
        1 => MouseButton::Middle,
        2 => MouseButton::Right,
        _ => MouseButton::Left,
    };
    let action = match action {
        1 => MouseAction::Down(button),
        2 => MouseAction::Up(button),
        3 => MouseAction::Drag(button),
        4 => MouseAction::ScrollUp,
        5 => MouseAction::ScrollDown,
        _ => MouseAction::Moved,
    };
    let event = Event::Mouse {
        action,
        column: clamp16(column),
        row: clamp16(row),
        modifiers: Modifiers::default(),
    };
    with_host(handle, |host| host.event(&event));
}

/// The keys `site_key` takes by number: 1 Enter, 2 Esc, 3 Tab, 4 Backspace, 5 Left, 6 Right,
/// 7 Up, 8 Down, 9 Home, 10 End, 11 Page Up, 12 Page Down, 13 Delete.
pub fn special_key(code: u32) -> Option<Key> {
    Some(match code {
        1 => Key::Enter,
        2 => Key::Esc,
        3 => Key::Tab,
        4 => Key::Backspace,
        5 => Key::Left,
        6 => Key::Right,
        7 => Key::Up,
        8 => Key::Down,
        9 => Key::Home,
        10 => Key::End,
        11 => Key::PageUp,
        12 => Key::PageDown,
        13 => Key::Delete,
        _ => return None,
    })
}

fn modifiers_from(bits: u32) -> Modifiers {
    Modifiers {
        shift: bits & 1 != 0,
        control: bits & 2 != 0,
        alt: bits & 4 != 0,
    }
}

fn clamp16(value: u32) -> u16 {
    value.min(u32::from(u16::MAX)) as u16
}
