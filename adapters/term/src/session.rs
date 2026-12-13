//! The terminal itself, through `crossterm`: [`Session`] and [`FrameClock`]. Built with the
//! `terminal` feature (on by default); without it the crate is only the plain event and option
//! types, for hosts that are not a terminal (such as a web page).

use std::collections::HashMap;
use std::io::{self, Write};
use std::sync::Once;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossterm::event::{self as backend, KeyEventKind, KeyModifiers};
use crossterm::{cursor, execute, style, terminal};
use trend::{CellEncoder, RenderError, Surface, TerminalCapabilities, Viewport};

use crate::{
    Event, FrameTiming, Key, KeyState, Modifiers, MouseAction, MouseButton, SessionOptions,
    TerminalInfo,
};

/// Keeps a steady frame rate, and tells each frame how much time has passed so that movement
/// can be measured in seconds instead of frames.
///
/// ```
/// use trend_term::FrameClock;
///
/// let mut clock = FrameClock::new(120);
/// let mut distance = 0.0;
/// for _ in 0..3 {
///     // Waits for the next frame, then says how long the last one took.
///     let seconds = clock.tick().as_secs_f32();
///     distance += 50.0 * seconds;
/// }
/// assert!(distance > 0.0);
/// ```
#[derive(Clone, Debug)]
pub struct FrameClock {
    interval: Duration,
    /// When the next frame is due.
    due: Instant,
    last: Option<Instant>,
    rate: f32,
}

impl FrameClock {
    /// The longest time one [`Self::tick`] reports: a program that was suspended, or stalled
    /// on a slow terminal, moves on by this much instead of leaping ahead.
    pub const LONGEST_STEP: Duration = Duration::from_millis(250);

    /// A clock for `frames_per_second` frames a second (at least 1).
    pub fn new(frames_per_second: u32) -> Self {
        let frames = frames_per_second.max(1);
        Self {
            interval: Duration::from_secs(1) / frames,
            due: Instant::now(),
            last: None,
            rate: frames as f32,
        }
    }

    /// Sleeps until the next frame is due, then returns the time since the previous call: zero
    /// the first time, and never more than [`Self::LONGEST_STEP`]. Call it once per frame. A
    /// frame that took too long is not waited for, and the clock does not hurry afterwards to
    /// catch up.
    pub fn tick(&mut self) -> Duration {
        let mut now = Instant::now();
        if now < self.due {
            std::thread::sleep(self.due - now);
            now = Instant::now();
            // On time: the next frame is one interval after this one was due, so small
            // differences in waking up do not add up.
            self.due = (self.due + self.interval).max(now);
        } else {
            // Late: the next frame is a full interval from now.
            self.due = now + self.interval;
        }
        let step = self.last.map_or(Duration::ZERO, |last| now - last);
        self.last = Some(now);
        if step > Duration::ZERO {
            self.rate += (1.0 / step.as_secs_f32() - self.rate) * 0.1;
        }
        step.min(Self::LONGEST_STEP)
    }

    /// The frame rate actually reached, smoothed over the last few frames.
    pub fn frames_per_second(&self) -> f32 {
        self.rate
    }
}

/// What to undo, shared with the panic hook.
static RAW: AtomicBool = AtomicBool::new(false);
static ALTERNATE: AtomicBool = AtomicBool::new(false);
static CURSOR_HIDDEN: AtomicBool = AtomicBool::new(false);
static MOUSE: AtomicBool = AtomicBool::new(false);
static KEYBOARD: AtomicBool = AtomicBool::new(false);
static HOOK: Once = Once::new();

/// Puts back whatever a session changed. Safe to call more than once.
fn restore() {
    let mut out = io::stdout();
    if KEYBOARD.swap(false, Ordering::SeqCst) {
        let _ = execute!(out, backend::PopKeyboardEnhancementFlags);
    }
    if MOUSE.swap(false, Ordering::SeqCst) {
        let _ = execute!(out, backend::DisableMouseCapture);
    }
    if CURSOR_HIDDEN.swap(false, Ordering::SeqCst) {
        let _ = execute!(out, cursor::Show);
    }
    let entered = RAW.load(Ordering::SeqCst);
    if entered {
        // Whatever colours the last frame left set must not leak into the shell's prompt.
        let _ = execute!(out, style::SetAttribute(style::Attribute::Reset));
    }
    if ALTERNATE.swap(false, Ordering::SeqCst) {
        let _ = execute!(out, terminal::LeaveAlternateScreen);
    }
    if RAW.swap(false, Ordering::SeqCst) {
        let _ = terminal::disable_raw_mode();
    }
    let _ = out.flush();
}

/// How long a key counts as held after its last event when the terminal reports no releases: the
/// first auto-repeat comes after about half a second, later ones much faster.
fn held_window(presses: u32) -> Duration {
    Duration::from_millis(if presses > 1 { 140 } else { 560 })
}

/// Keys held down, from press, repeat and release events.
#[derive(Debug, Default)]
struct HeldKeys {
    keys: HashMap<Key, (Instant, u32)>,
    shift: Option<Instant>,
    releases: bool,
}

impl HeldKeys {
    fn record(&mut self, key: Key, modifiers: Modifiers, state: KeyState, now: Instant) {
        match state {
            KeyState::Release => {
                self.releases = true;
                self.keys.remove(&key);
            }
            KeyState::Press | KeyState::Repeat => {
                let entry = self.keys.entry(key).or_insert((now, 0));
                entry.0 = now;
                entry.1 += 1;
            }
        }
        if modifiers.shift && state != KeyState::Release {
            self.shift = Some(now);
        } else if !modifiers.shift {
            self.shift = None;
        }
    }

    fn is_down(&self, key: Key, now: Instant) -> bool {
        self.keys.get(&key).is_some_and(|&(last, presses)| {
            self.releases || now.duration_since(last) < held_window(presses)
        })
    }

    fn shift(&self, now: Instant) -> bool {
        self.shift
            .is_some_and(|last| now.duration_since(last) < held_window(2))
    }
}

/// How often [`Session::poll`] compares the terminal's size with the last one it reported.
const SIZE_CHECK: Duration = Duration::from_millis(250);

/// The terminal, taken over for a program's lifetime. See the crate documentation.
#[derive(Debug)]
pub struct Session {
    info: TerminalInfo,
    held: HeldKeys,
    size_checked: Instant,
}

/// The terminal's size in cells, asked of the terminal itself.
fn viewport_now() -> io::Result<Viewport> {
    let (columns, rows) = terminal::size()?;
    Ok(Viewport {
        width: columns.max(1),
        height: rows.max(1),
    })
}

fn modifiers(from: KeyModifiers) -> Modifiers {
    Modifiers {
        shift: from.contains(KeyModifiers::SHIFT),
        control: from.contains(KeyModifiers::CONTROL),
        alt: from.contains(KeyModifiers::ALT),
    }
}

fn key(code: backend::KeyCode) -> Option<Key> {
    use backend::KeyCode;
    Some(match code {
        KeyCode::Char(character) => Key::Char(character.to_ascii_lowercase()),
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Tab | KeyCode::BackTab => Key::Tab,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Insert => Key::Insert,
        KeyCode::Delete => Key::Delete,
        KeyCode::F(number) => Key::Function(number),
        _ => return None,
    })
}

fn button(from: backend::MouseButton) -> MouseButton {
    match from {
        backend::MouseButton::Left => MouseButton::Left,
        backend::MouseButton::Right => MouseButton::Right,
        backend::MouseButton::Middle => MouseButton::Middle,
    }
}

/// Turns a backend event into ours; `None` for events this crate does not report.
fn translate(event: backend::Event) -> Option<Event> {
    Some(match event {
        backend::Event::Key(event) => {
            let mut mods = modifiers(event.modifiers);
            if event.code == backend::KeyCode::BackTab
                || matches!(event.code, backend::KeyCode::Char(c) if c.is_ascii_uppercase())
            {
                mods.shift = true;
            }
            Event::Key {
                key: key(event.code)?,
                modifiers: mods,
                state: match event.kind {
                    KeyEventKind::Press => KeyState::Press,
                    KeyEventKind::Repeat => KeyState::Repeat,
                    KeyEventKind::Release => KeyState::Release,
                },
            }
        }
        backend::Event::Mouse(event) => {
            use backend::MouseEventKind;
            let action = match event.kind {
                MouseEventKind::Down(from) => MouseAction::Down(button(from)),
                MouseEventKind::Up(from) => MouseAction::Up(button(from)),
                MouseEventKind::Drag(from) => MouseAction::Drag(button(from)),
                MouseEventKind::Moved => MouseAction::Moved,
                MouseEventKind::ScrollUp => MouseAction::ScrollUp,
                MouseEventKind::ScrollDown => MouseAction::ScrollDown,
                _ => return None,
            };
            Event::Mouse {
                action,
                column: event.column,
                row: event.row,
                modifiers: modifiers(event.modifiers),
            }
        }
        backend::Event::Resize(columns, rows) => Event::Resize(Viewport {
            width: columns.max(1),
            height: rows.max(1),
        }),
        backend::Event::FocusGained => Event::FocusGained,
        backend::Event::FocusLost => Event::FocusLost,
        _ => return None,
    })
}

/// The cell size in pixels from the terminal's size report, if it gives one.
fn cell_pixels() -> Option<(u16, u16)> {
    let size = terminal::window_size().ok()?;
    if size.columns == 0 || size.rows == 0 || size.width == 0 || size.height == 0 {
        return None;
    }
    let cell = (size.width / size.columns, size.height / size.rows);
    (cell.0 > 0 && cell.1 > 0).then_some(cell)
}

impl Session {
    /// Takes over the terminal as `options` ask. Fails if standard output is not a terminal.
    pub fn enter(options: SessionOptions) -> io::Result<Self> {
        // A panic's message is only readable on the normal screen with the terminal restored.
        HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                restore();
                previous(info);
            }));
        });
        let viewport = viewport_now()?;
        // TRend's output is escape sequences; a console that cannot be switched to them (before
        // Windows 10) would show them as text.
        #[cfg(windows)]
        if !crossterm::ansi_support::supports_ansi() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "this console does not support ANSI escape sequences",
            ));
        }
        terminal::enable_raw_mode()?;
        RAW.store(true, Ordering::SeqCst);
        let mut out = io::stdout();
        let entered = (|| -> io::Result<bool> {
            if let Some(title) = &options.title {
                // The title goes out inside an escape sequence, so a control character in it
                // could end that sequence and start another: they are left out.
                let title: String = title.chars().filter(|glyph| !glyph.is_control()).collect();
                execute!(out, terminal::SetTitle(title))?;
            }
            if options.alternate_screen {
                execute!(out, terminal::EnterAlternateScreen)?;
                ALTERNATE.store(true, Ordering::SeqCst);
            }
            if options.hide_cursor {
                execute!(out, cursor::Hide)?;
                CURSOR_HIDDEN.store(true, Ordering::SeqCst);
            }
            if options.mouse {
                execute!(out, backend::EnableMouseCapture)?;
                MOUSE.store(true, Ordering::SeqCst);
            }
            let mut releases = cfg!(windows);
            if options.key_releases && terminal::supports_keyboard_enhancement().unwrap_or(false) {
                execute!(
                    out,
                    backend::PushKeyboardEnhancementFlags(
                        backend::KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES
                            | backend::KeyboardEnhancementFlags::REPORT_EVENT_TYPES
                    )
                )?;
                KEYBOARD.store(true, Ordering::SeqCst);
                releases = true;
            }
            Ok(releases)
        })();
        let key_releases = match entered {
            Ok(releases) => releases,
            Err(error) => {
                restore();
                return Err(error);
            }
        };
        Ok(Self {
            info: TerminalInfo {
                viewport,
                capabilities: TerminalCapabilities::detect(),
                cell_pixels: cell_pixels(),
                key_releases,
            },
            held: HeldKeys {
                releases: key_releases,
                ..HeldKeys::default()
            },
            size_checked: Instant::now(),
        })
    }

    /// What is known about the terminal; the size follows [`Event::Resize`].
    pub const fn info(&self) -> TerminalInfo {
        self.info
    }

    /// Compares the terminal's size with the last one reported; `Some` when it changed.
    fn size_changed(&mut self) -> Option<Event> {
        self.size_checked = Instant::now();
        let viewport = viewport_now().ok()?;
        if viewport == self.info.viewport {
            return None;
        }
        self.info.viewport = viewport;
        self.info.cell_pixels = cell_pixels();
        Some(Event::Resize(viewport))
    }

    /// The next event, waiting up to `timeout` (zero only checks). `None` when nothing arrived.
    ///
    /// [`Event::Resize`] is reported once per change of size, with the size the terminal gives
    /// when asked. The size is also checked a few times a second, so a resize is seen on terminals
    /// that do not announce it.
    pub fn poll(&mut self, timeout: Duration) -> io::Result<Option<Event>> {
        let deadline = Instant::now() + timeout;
        loop {
            if self.size_checked.elapsed() >= SIZE_CHECK
                && let Some(resize) = self.size_changed()
            {
                return Ok(Some(resize));
            }
            let wait = deadline.saturating_duration_since(Instant::now());
            if !backend::poll(wait.min(SIZE_CHECK))? {
                if wait <= SIZE_CHECK {
                    return Ok(None);
                }
                continue;
            }
            let Some(event) = translate(backend::read()?) else {
                continue;
            };
            match event {
                Event::Key {
                    key,
                    modifiers,
                    state,
                } => self.held.record(key, modifiers, state, Instant::now()),
                // The backend's own numbers are not used: on the Windows console they describe
                // the scroll-back buffer, not the window.
                Event::Resize(_) => match self.size_changed() {
                    Some(resize) => return Ok(Some(resize)),
                    None => continue,
                },
                // Keys released while the window was unfocused never report it.
                Event::FocusLost => self.held.keys.clear(),
                _ => {}
            }
            return Ok(Some(event));
        }
    }

    /// The next event that has already arrived, without waiting: the same as
    /// `poll(Duration::ZERO)`. A frame loop calls it until it returns `None`.
    pub fn poll_now(&mut self) -> io::Result<Option<Event>> {
        self.poll(Duration::ZERO)
    }

    /// Whether `key` is held down now. Exact where the terminal reports key releases
    /// ([`TerminalInfo::key_releases`]); elsewhere a key counts as held while it auto-repeats.
    pub fn is_down(&self, key: Key) -> bool {
        self.held.is_down(key, Instant::now())
    }

    /// Whether Shift was held with the latest key events.
    pub fn shift_down(&self) -> bool {
        self.held.shift(Instant::now())
    }

    /// A [`Surface`] that fills this terminal and is set up for it: its size, its colours, the
    /// shape of its cells where the terminal reports it, and
    /// [`TerminalInfo::recommended_output_options`]. Resize it on [`Event::Resize`].
    pub fn surface<E: CellEncoder>(&self, encoder: E) -> Result<Surface<E>, RenderError> {
        let info = self.info;
        let mut surface = Surface::new(encoder, info.viewport, info.capabilities)?;
        surface.set_cell_aspect(info.cell_aspect())?;
        surface.set_output_options(info.recommended_output_options());
        Ok(surface)
    }

    /// Shows what changed on `surface` since it was last presented: the same as
    /// `write_frame(surface.present_bytes())`.
    pub fn present<E: CellEncoder>(&mut self, surface: &mut Surface<E>) -> io::Result<FrameTiming> {
        self.write_frame(surface.present_bytes())
    }

    /// Writes a frame's bytes (from `Surface::present_bytes`) and flushes, timing how long the
    /// terminal takes to accept them.
    pub fn write_frame(&mut self, bytes: &[u8]) -> io::Result<FrameTiming> {
        let started = Instant::now();
        let mut out = io::stdout().lock();
        out.write_all(bytes)?;
        out.flush()?;
        Ok(FrameTiming {
            bytes: bytes.len(),
            write: started.elapsed(),
        })
    }

    /// Clears the screen, as after a resize when the old picture no longer lines up.
    pub fn clear(&mut self) -> io::Result<()> {
        execute!(io::stdout(), terminal::Clear(terminal::ClearType::All))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        restore();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use backend::{KeyCode, KeyEvent, MouseEvent, MouseEventKind};
    use trend::CellAspect;

    #[test]
    fn backend_events_become_plain_events() {
        let pressed = translate(backend::Event::Key(KeyEvent::new(
            KeyCode::Char('W'),
            KeyModifiers::CONTROL,
        )));
        assert_eq!(
            pressed,
            Some(Event::Key {
                key: Key::Char('w'),
                modifiers: Modifiers {
                    shift: true,
                    control: true,
                    alt: false
                },
                state: KeyState::Press,
            })
        );
        let wheel = translate(backend::Event::Mouse(MouseEvent {
            kind: MouseEventKind::ScrollDown,
            column: 7,
            row: 3,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(matches!(
            wheel,
            Some(Event::Mouse {
                action: MouseAction::ScrollDown,
                column: 7,
                row: 3,
                ..
            })
        ));
        assert_eq!(
            translate(backend::Event::Resize(0, 40)),
            Some(Event::Resize(Viewport {
                width: 1,
                height: 40
            }))
        );
        assert_eq!(translate(backend::Event::Paste("x".into())), None);
        assert_eq!(key(KeyCode::F(5)), Some(Key::Function(5)));
        assert_eq!(key(KeyCode::CapsLock), None);
    }

    #[test]
    fn held_keys_follow_releases_or_auto_repeat() {
        let start = Instant::now();
        let none = Modifiers::default();
        // A terminal without key releases: held while repeats keep coming.
        let mut held = HeldKeys::default();
        held.record(Key::Char('w'), none, KeyState::Press, start);
        assert!(held.is_down(Key::Char('w'), start + Duration::from_millis(500)));
        assert!(!held.is_down(Key::Char('w'), start + Duration::from_millis(600)));
        held.record(
            Key::Char('w'),
            none,
            KeyState::Repeat,
            start + Duration::from_millis(500),
        );
        assert!(held.is_down(Key::Char('w'), start + Duration::from_millis(600)));
        assert!(!held.is_down(Key::Char('w'), start + Duration::from_millis(700)));
        // With releases: held until released, however long.
        let mut held = HeldKeys {
            releases: true,
            ..HeldKeys::default()
        };
        let shift = Modifiers {
            shift: true,
            ..none
        };
        held.record(Key::Up, shift, KeyState::Press, start);
        assert!(held.is_down(Key::Up, start + Duration::from_secs(60)));
        assert!(held.shift(start + Duration::from_millis(100)));
        held.record(
            Key::Up,
            none,
            KeyState::Release,
            start + Duration::from_secs(61),
        );
        assert!(!held.is_down(Key::Up, start + Duration::from_secs(61)));
        assert!(!held.is_down(Key::Down, start));
    }

    #[test]
    fn the_frame_clock_paces_frames_and_measures_them() {
        let mut clock = FrameClock::new(200);
        let started = Instant::now();
        assert_eq!(clock.tick(), Duration::ZERO);
        let mut total = Duration::ZERO;
        for _ in 0..10 {
            let step = clock.tick();
            assert!(step > Duration::ZERO && step <= FrameClock::LONGEST_STEP);
            total += step;
        }
        // Ten frames at 200 a second take at least 50 ms, and the steps add up to the time.
        let elapsed = started.elapsed();
        assert!(elapsed >= Duration::from_millis(49), "{elapsed:?}");
        assert!(
            total <= elapsed && total >= Duration::from_millis(45),
            "{total:?}"
        );
        assert!(clock.frames_per_second() > 20.0 && clock.frames_per_second() <= 210.0);
        // A long pause is reported as one bounded step, with no hurry afterwards.
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(clock.tick(), FrameClock::LONGEST_STEP);
        let before = Instant::now();
        clock.tick();
        assert!(before.elapsed() >= Duration::from_millis(4));
        assert_eq!(FrameClock::new(0).interval, Duration::from_secs(1));
    }

    #[test]
    fn info_gives_the_cell_shape_and_output_options() {
        let mut info = TerminalInfo {
            viewport: Viewport {
                width: 80,
                height: 24,
            },
            capabilities: TerminalCapabilities::detect(),
            cell_pixels: None,
            key_releases: false,
        };
        assert_eq!(info.cell_aspect(), CellAspect::default());
        info.cell_pixels = Some((9, 20));
        assert_eq!(
            info.cell_aspect(),
            CellAspect {
                width: 9,
                height: 20
            }
        );
        let _ = info.recommended_output_options();
        // Restoring with nothing entered does nothing and is safe to repeat.
        restore();
        restore();
    }
}
