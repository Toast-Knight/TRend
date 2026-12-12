//! What the interface remembers between frames.

use std::collections::HashMap;
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;

use trend::{CellEncoder, Surface};
use trend_term::{Event, Key, KeyState, Modifiers, MouseAction, MouseButton};

use crate::ui::Cover;
use crate::{Theme, Ui};

/// A key that went down, with what was held with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyPress {
    /// Which key.
    pub key: Key,
    /// The modifier keys held with it.
    pub modifiers: Modifiers,
}

impl KeyPress {
    /// The character this press types, if it types one. The terminal reports letters in
    /// lower case with Shift noted beside them; this gives the capital back.
    pub const fn typed(&self) -> Option<char> {
        match self.key {
            Key::Char(letter) if !self.modifiers.control && !self.modifiers.alt => {
                Some(if self.modifiers.shift {
                    letter.to_ascii_uppercase()
                } else {
                    letter
                })
            }
            _ => None,
        }
    }

    /// Without Control or Alt (Shift is allowed: it is how capitals are typed).
    pub(crate) const fn plain(&self) -> bool {
        !self.modifiers.control && !self.modifiers.alt
    }

    /// With Control, and without Alt.
    pub(crate) const fn control(&self) -> bool {
        self.modifiers.control && !self.modifiers.alt
    }
}

/// Something the mouse did, as it came from the terminal, for [`Ui::mouse`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct RawMouse {
    pub action: MouseAction,
    /// The cell of the interface it happened in.
    pub cell: (u16, u16),
    /// The same place more finely: in a scaled interface one of its cells is several of the
    /// terminal's, and this is the middle of the terminal's.
    pub fine: (f32, f32),
    pub modifiers: Modifiers,
}

/// Two clicks this close together, on the same cell, are a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(450);

/// How long a toast stays up.
pub(crate) const TOAST: Duration = Duration::from_millis(2600);

/// What the interface remembers between frames: what the person did since the last frame,
/// which widget has the keyboard, and what is open. Keep one for the life of the program.
#[derive(Debug)]
pub struct UiState {
    pub(crate) keys: Vec<KeyPress>,
    pub(crate) pointer: Option<(u16, u16)>,
    /// The mouse did something since the last frame. A pointer that is only resting on a menu
    /// does not take the lit line back from the keyboard.
    pub(crate) moved: bool,
    /// Where the left button went down since the last frame.
    pub(crate) pressed: Option<(u16, u16)>,
    /// Where it went down, for as long as it stays down.
    pub(crate) held: Option<(u16, u16)>,
    /// The widget the button went down on, which keeps the drag even if it moves from under
    /// the pointer (a divider being dragged does).
    pub(crate) active: Option<u64>,
    /// Tab moved the keyboard this frame: whatever it landed on is scrolled into view.
    pub(crate) tabbed: bool,
    /// A finished click: where the button went down and where it came up.
    pub(crate) click: Option<((u16, u16), (u16, u16))>,
    /// That click was the second of two in quick succession on the same cell.
    pub(crate) double: bool,
    /// Where the right button went down since the last frame.
    pub(crate) right_pressed: Option<(u16, u16)>,
    /// Where the middle button went down since the last frame.
    pub(crate) middle_pressed: Option<(u16, u16)>,
    /// Everything the mouse did since the last frame, in order.
    pub(crate) mouse: Vec<RawMouse>,
    /// The area made with [`Ui::mouse`] that a button went down in: it hears the mouse until
    /// the button comes up, wherever the pointer goes.
    pub(crate) captured: Option<u64>,
    /// How many terminal cells each cell of the interface takes, each way.
    pub(crate) scale: u32,
    next_scale: Option<u32>,
    /// Whether Tab moves the keyboard between widgets.
    tab_focus: bool,
    /// When ([`Self::now`]) and where the last single click was.
    last_click: Option<(f32, (u16, u16))>,
    pub(crate) wheel: i32,
    pub(crate) focus: Option<u64>,
    /// The widgets that could take the keyboard last frame, in the order they were made.
    pub(crate) order: Vec<u64>,
    /// What lay over the ordinary widgets last frame, the lowest first: each overlay, the part
    /// of the screen it took, and whether it was a dialog (nothing under one takes input).
    pub(crate) covers: Vec<Cover>,
    /// The left button went down on something that can take the keyboard this frame.
    pub(crate) claimed: bool,
    /// The drop-down, menu or pop-up that is open, and which of its lines is lit.
    pub(crate) open: Option<u64>,
    pub(crate) open_index: usize,
    /// For a menu bar: which line of the open menu is lit. For a menu at the pointer: unused.
    pub(crate) open_item: usize,
    /// Where a menu opened at the pointer has its corner.
    pub(crate) open_at: (u16, u16),
    pub(crate) clipboard: String,
    copied: Option<String>,
    theme: Option<Theme>,
    /// Each message with when it was shown, in the interface's seconds.
    pub(crate) toasts: Vec<(String, f32)>,
    pub(crate) started: Wall,
    /// A clock of the program's own, in place of the real one.
    clock: Option<f32>,
    /// How far along each named motion is.
    pub(crate) motions: HashMap<u64, Presence>,
    /// Numbers on their way to where they were last told to go.
    pub(crate) tweens: HashMap<u64, Tween>,
    /// Something was still moving in the frame being made, or the last one made.
    pub(crate) animating: bool,
}

/// How far along a motion is, from 0 (gone) to 1 (here).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Presence {
    pub along: f32,
    /// When it was last asked about, in the interface's seconds.
    pub last: f32,
    /// It was asked about this frame. One that is not is forgotten, so that it plays again
    /// the next time it appears.
    pub seen: bool,
}

/// A number easing from one value to another.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tween {
    pub from: f32,
    pub to: f32,
    pub since: f32,
    pub seen: bool,
}

impl Default for UiState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiState {
    /// An empty state, for the start of a program.
    pub fn new() -> Self {
        Self {
            keys: Vec::new(),
            pointer: None,
            moved: false,
            pressed: None,
            held: None,
            active: None,
            tabbed: false,
            click: None,
            double: false,
            right_pressed: None,
            middle_pressed: None,
            mouse: Vec::new(),
            captured: None,
            scale: 1,
            next_scale: None,
            tab_focus: true,
            last_click: None,
            wheel: 0,
            focus: None,
            order: Vec::new(),
            covers: Vec::new(),
            claimed: false,
            open: None,
            open_index: 0,
            open_item: 0,
            open_at: (0, 0),
            clipboard: String::new(),
            copied: None,
            theme: None,
            toasts: Vec::new(),
            started: Wall::start(),
            clock: None,
            motions: HashMap::new(),
            tweens: HashMap::new(),
            animating: false,
        }
    }

    /// Takes note of something the terminal reported. Call it for every event.
    pub fn handle(&mut self, event: &Event) {
        match *event {
            Event::Key {
                key,
                modifiers,
                state,
            } if state != KeyState::Release => self.keys.push(KeyPress { key, modifiers }),
            Event::Mouse {
                action,
                column,
                row,
                modifiers,
            } => {
                let scale = self.scale.max(1) as u16;
                let at = (column / scale, row / scale);
                self.pointer = Some(at);
                self.moved = true;
                self.mouse.push(RawMouse {
                    action,
                    cell: at,
                    fine: (
                        (f32::from(column) + 0.5) / f32::from(scale),
                        (f32::from(row) + 0.5) / f32::from(scale),
                    ),
                    modifiers,
                });
                match action {
                    MouseAction::Down(MouseButton::Left) => {
                        self.pressed = Some(at);
                        self.held = Some(at);
                        self.active = None;
                    }
                    MouseAction::Up(MouseButton::Left) => {
                        if let Some(down) = self.held.take() {
                            self.click = Some((down, at));
                            let now = self.now();
                            self.double = self.last_click.is_some_and(|(when, place)| {
                                place == at && now - when < DOUBLE_CLICK.as_secs_f32()
                            });
                            // A third click starts over, so three quick clicks are not two
                            // double clicks.
                            self.last_click = (!self.double).then_some((now, at));
                        }
                    }
                    MouseAction::Down(MouseButton::Right) => self.right_pressed = Some(at),
                    MouseAction::Down(MouseButton::Middle) => self.middle_pressed = Some(at),
                    MouseAction::ScrollUp => self.wheel -= 1,
                    MouseAction::ScrollDown => self.wheel += 1,
                    _ => {}
                }
            }
            Event::FocusLost => self.held = None,
            _ => {}
        }
    }

    /// Whether any widget has the keyboard.
    pub const fn has_focus(&self) -> bool {
        self.focus.is_some()
    }

    /// Takes the keyboard away from whichever widget has it.
    pub fn clear_focus(&mut self) {
        self.focus = None;
    }

    /// Whether Tab and Shift+Tab move the keyboard from widget to widget (they do unless this
    /// is turned off). Off, Tab is a key like any other, left for the program: for one whose
    /// own content wants it, such as a page with a form in it.
    pub fn set_tab_focus(&mut self, on: bool) {
        self.tab_focus = on;
    }

    /// How many terminal cells each cell of the interface takes, each way.
    pub const fn scale(&self) -> u32 {
        self.scale
    }

    /// Makes the interface larger: each of its cells takes `scale` terminal cells each way,
    /// and from 2 up its text is drawn as pixels in the built-in font instead of written as
    /// terminal text. For a terminal zoomed far out to show finer pictures, where terminal
    /// text is too small to read. [`crate::readable_scale`] gives the least scale at which the
    /// drawn text has all its pixels.
    ///
    /// Everything is laid out in the interface's own cells, so nothing else changes:
    /// [`Ui::area`] is that many times smaller, and the mouse is reported in the same cells.
    /// Two differences from an interface of ordinary size: the whole screen is encoded every
    /// frame, and what is drawn over a picture is drawn into its pixels, so a picture has to
    /// be drawn again every frame.
    pub fn set_scale(&mut self, scale: u32) {
        self.scale = scale.clamp(1, 64);
        self.next_scale = None;
    }

    pub(crate) fn ask_for_scale(&mut self, scale: u32) {
        self.next_scale = Some(scale.clamp(1, 64));
    }

    /// Whether a drop-down, menu or dialog is open.
    pub fn has_overlay(&self) -> bool {
        self.open.is_some() || self.covers.iter().any(|cover| cover.modal)
    }

    /// Shows a short message at the bottom of the screen for a few seconds.
    pub fn toast(&mut self, message: impl Into<String>) {
        let now = self.now();
        self.toasts.push((message.into(), now));
        // The newest few are enough; a flood would cover the screen.
        let extra = self.toasts.len().saturating_sub(3);
        self.toasts.drain(..extra);
    }

    /// Whether a toast is showing. A program that only draws when something happens should
    /// keep drawing while this is true, so the toast goes away when its time is up.
    pub fn has_toasts(&self) -> bool {
        !self.toasts.is_empty()
    }

    /// What was last copied or cut in a text field or text area.
    pub fn clipboard(&self) -> &str {
        &self.clipboard
    }

    /// Puts text where Ctrl+V in a text field will find it, such as text from the system
    /// clipboard.
    pub fn set_clipboard(&mut self, text: impl Into<String>) {
        self.clipboard = text.into();
    }

    /// Text that was copied or cut since this was last asked, for handing on to the system
    /// clipboard. [`crate::App`] does that by itself.
    pub fn take_copied(&mut self) -> Option<String> {
        self.copied.take()
    }

    /// A theme asked for with [`Ui::set_theme`] since this was last asked. [`crate::App`]
    /// switches to it by itself; a loop of your own passes it to [`Self::frame`] from then on.
    pub fn take_theme(&mut self) -> Option<Theme> {
        self.theme.take()
    }

    pub(crate) fn ask_for_theme(&mut self, theme: Theme) {
        self.theme = Some(theme);
    }

    pub(crate) fn copy(&mut self, text: String) {
        self.copied = Some(text.clone());
        self.clipboard = text;
    }

    /// Seconds since this was made, or what [`Self::set_clock`] last said.
    pub(crate) fn now(&self) -> f32 {
        self.clock.unwrap_or_else(|| self.started.seconds())
    }

    /// Sets the interface's clock by hand: from now on its time is `seconds`, until this is
    /// called again. Motions and [`Ui::time`] go by it. For tests, and for recording frames
    /// at a fixed rate whatever the machine's speed.
    pub fn set_clock(&mut self, seconds: f32) {
        self.clock = Some(seconds);
    }

    /// Whether anything in the last frame was still moving ([`Ui::animated`],
    /// [`Ui::animate`], a floating part arriving). A program that draws only when something
    /// happens should draw again while this is true.
    pub const fn is_animating(&self) -> bool {
        self.animating
    }

    /// Starts a frame on `surface`. Make the widgets, then call [`Ui::finish`].
    pub fn frame<'a, E: CellEncoder>(
        &'a mut self,
        surface: &'a mut Surface<E>,
        theme: &Theme,
    ) -> Ui<'a, E> {
        // Tab moves the keyboard along last frame's widgets, before any of this frame's ask
        // whether they have it.
        while self.tab_focus
            && let Some(index) = self
                .keys
                .iter()
                .position(|press| press.key == Key::Tab && press.plain())
        {
            let back = self.keys.remove(index).modifiers.shift;
            let count = self.order.len();
            if count == 0 {
                continue;
            }
            let at = self
                .focus
                .and_then(|focus| self.order.iter().position(|&id| id == focus));
            let next = match (at, back) {
                (Some(at), false) => (at + 1) % count,
                (Some(at), true) => (at + count - 1) % count,
                (None, false) => 0,
                (None, true) => count - 1,
            };
            self.focus = Some(self.order[next]);
            self.tabbed = true;
        }
        let now = self.now();
        self.toasts
            .retain(|(_, since)| now - *since < TOAST.as_secs_f32());
        self.animating = false;
        Ui::begin(self, surface, theme)
    }

    /// Clears what happened this frame and keeps what carries over.
    pub(crate) fn end_frame(&mut self, order: Vec<u64>, covers: Vec<Cover>) {
        // A press on nothing that takes the keyboard (the background, a picture, a label) takes
        // it away from whatever had it, so that the program's own keys work again. A press
        // inside something laid over the rest (a menu, a panel) leaves it where it is.
        if let Some((column, row)) = self.pressed
            && !std::mem::take(&mut self.claimed)
            && !covers.iter().any(|cover| cover.rect.contains(column, row))
        {
            self.focus = None;
        }
        self.claimed = false;
        self.keys.clear();
        self.moved = false;
        self.tabbed = false;
        self.pressed = None;
        self.right_pressed = None;
        self.middle_pressed = None;
        self.mouse.clear();
        if self.held.is_none() {
            self.captured = None;
        }
        if let Some(scale) = self.next_scale.take() {
            self.scale = scale;
        }
        self.click = None;
        self.double = false;
        self.wheel = 0;
        if self.focus.is_some_and(|focus| !order.contains(&focus)) {
            self.focus = None;
        }
        self.order = order;
        self.covers = covers;
        // A motion nobody asked about this frame is over: its thing is no longer made.
        self.motions
            .retain(|_, motion| std::mem::take(&mut motion.seen));
        self.tweens
            .retain(|_, tween| std::mem::take(&mut tween.seen));
    }
}

/// The real clock, where a program can read one. WebAssembly in a browser has none that Rust
/// can read on its own, so there it always says 0 and the interface's time is what
/// [`UiState::set_clock`] last said: the page passes its own clock in each frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wall {
    #[cfg(not(target_arch = "wasm32"))]
    started: Instant,
}

impl Wall {
    pub(crate) fn start() -> Self {
        Self {
            #[cfg(not(target_arch = "wasm32"))]
            started: Instant::now(),
        }
    }

    /// Seconds since [`Self::start`]; always 0 where there is no clock to read.
    pub(crate) fn seconds(&self) -> f32 {
        #[cfg(not(target_arch = "wasm32"))]
        return self.started.elapsed().as_secs_f32();
        #[cfg(target_arch = "wasm32")]
        0.0
    }
}
