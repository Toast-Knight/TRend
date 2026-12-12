//! The whole app with no terminal and no sound device: frames made on a surface of the test's
//! own, with the clock set by hand, and keys and the mouse fed in as a terminal would.

use std::path::PathBuf;

use trend::{Sextant, Surface, TerminalCapabilities, TerminalColorMode, Viewport};
use trend_beat::app::Beat;
use trend_beat::music;
use trend_beat::player::Player;
use trend_beat::visual::Mode;
use trend_term::{Event, Key, KeyState, Modifiers, MouseAction, MouseButton};
use trend_ui::{Flow, UiState};

struct Session {
    beat: Beat,
    state: UiState,
    surface: Surface<Sextant>,
    clock: f32,
    left: bool,
}

impl Session {
    fn new(columns: u16, rows: u16, folder: PathBuf) -> Self {
        let capabilities = TerminalCapabilities {
            color: TerminalColorMode::TrueColor,
            unicode: true,
        };
        let viewport = Viewport {
            width: columns,
            height: rows,
        };
        let player = Player::new(music::tune(), false, None);
        Self {
            beat: Beat::new(player, folder, None),
            state: UiState::new(),
            surface: Surface::new(Sextant, viewport, capabilities).unwrap(),
            clock: 0.0,
            left: false,
        }
    }

    /// One frame, a sixtieth of a second on.
    fn frame(&mut self) {
        self.clock += 1.0 / 60.0;
        self.state.set_clock(self.clock);
        let theme = self.state.take_theme().unwrap_or_else(|| self.beat.theme());
        let mut ui = self.state.frame(&mut self.surface, &theme);
        if self.beat.frame(&mut ui) == Flow::Quit {
            self.left = true;
        }
        ui.finish().unwrap();
    }

    fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds * 60.0).round() as usize {
            self.frame();
        }
    }

    fn key(&mut self, key: Key) {
        self.state.handle(&Event::Key {
            key,
            modifiers: Modifiers::default(),
            state: KeyState::Press,
        });
        self.frame();
        self.frame();
    }

    fn click(&mut self, column: u16, row: u16) {
        for action in [
            MouseAction::Down(MouseButton::Left),
            MouseAction::Up(MouseButton::Left),
        ] {
            self.state.handle(&Event::Mouse {
                action,
                column,
                row,
                modifiers: Modifiers::default(),
            });
        }
        self.frame();
        self.frame();
    }

    /// Waits, in real time, until the playing file has been read to its end. A file is read
    /// on a thread of its own at the speed of the machine, while this clock is moved by hand
    /// and runs far faster: without the wait, a slow machine can still be reading when the
    /// test expects the piece to have ended.
    fn wait_for_the_file(&self) {
        let started = std::time::Instant::now();
        while !self.beat.player.track().is_done() {
            assert!(
                started.elapsed() < std::time::Duration::from_secs(10),
                "the file is still being read"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn row(&self, y: u16) -> String {
        self.surface
            .cells()
            .view()
            .row(y)
            .iter()
            .filter_map(|cell| char::from_u32(cell.glyph))
            .collect()
    }

    fn screen(&self) -> String {
        (0..self.surface.cells().height())
            .map(|y| self.row(y) + "\n")
            .collect()
    }

    /// The column and row where `words` are on the screen.
    fn find(&self, words: &str) -> Option<(u16, u16)> {
        (0..self.surface.cells().height()).find_map(|y| {
            let row = self.row(y);
            row.find(words)
                .map(|at| (row[..at].chars().count() as u16, y))
        })
    }

    fn click_on(&mut self, words: &str) {
        let (x, y) = self
            .find(words)
            .unwrap_or_else(|| panic!("no {words:?} on the screen:\n{}", self.screen()));
        self.click(x + 1, y);
    }
}

/// A folder holding two short pieces and something that is not music.
fn music_folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("trend-beat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("More")).unwrap();
    for (file, hertz) in [("Alpha.wav", 330.0_f32), ("Beta.wav", 660.0)] {
        let rate = 8_000_u32;
        let frames = rate as usize / 2;
        let mut bytes = Vec::new();
        let data = frames as u32 * 4;
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&2_u16.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * 4).to_le_bytes());
        bytes.extend_from_slice(&4_u16.to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        for frame in 0..frames {
            let value = ((frame as f32 / rate as f32 * hertz * std::f32::consts::TAU).sin()
                * 16_000.0) as i16;
            bytes.extend_from_slice(&value.to_le_bytes());
            bytes.extend_from_slice(&value.to_le_bytes());
        }
        std::fs::write(folder.join(file), bytes).unwrap();
    }
    std::fs::write(folder.join("notes.txt"), "not music").unwrap();
    folder
}

#[test]
fn it_plays_its_own_tune_and_answers_to_the_keys() {
    let mut session = Session::new(120, 34, std::env::temp_dir());
    session.run(1.1);
    // The menu, the controls and the tune's name; the picture is drawn behind them.
    assert!(session.row(0).contains("File") && session.row(0).contains("Motion"));
    assert!(session.row(32).contains("Pause") && session.row(32).contains("The built-in tune"));
    assert!(session.row(33).contains("Space") && session.row(33).contains("keys"));
    assert!(
        session.row(32).contains("0:01 / 0:16"),
        "{}",
        session.row(32)
    );
    let lit = |session: &mut Session| {
        let pixels = session.surface.pixels_mut();
        let (wide, tall) = (pixels.width() as i32, pixels.height() as i32);
        (0..tall)
            .flat_map(|y| (0..wide).map(move |x| (x, y)))
            .filter(|&(x, y)| pixels.get(x, y).is_some_and(|pixel| pixel[0] > 100))
            .count()
    };
    assert!(lit(&mut session) > 800, "the bars are drawn");

    // Space holds the music and lets it go.
    session.key(Key::Char(' '));
    assert!(session.beat.player.is_paused() && session.row(32).contains("Play"));
    let held = session.beat.player.position();
    session.run(0.5);
    assert_eq!(session.beat.player.position(), held);
    session.key(Key::Char(' '));
    session.run(0.5);
    assert!(session.beat.player.position() > held);

    // Right goes on five seconds; Down turns it down.
    let before = session.beat.player.seconds();
    session.key(Key::Right);
    assert!(session.beat.player.seconds() > before + 4.5);
    let loud = session.beat.player.volume();
    session.key(Key::Down);
    assert!(session.beat.player.volume() < loud);

    // V goes round the pictures and says which; C changes the colours of everything.
    for mode in [Mode::Mirror, Mode::Wave, Mode::Rings, Mode::Bars] {
        session.key(Key::Char('v'));
        assert_eq!(session.beat.look.mode, mode);
        session.run(0.3);
        assert!(lit(&mut session) > 150, "{mode:?} draws");
    }
    session.run(0.7);
    assert!(session.screen().contains("Picture: Bars"));
    let accent = session.beat.theme().accent;
    session.key(Key::Char('c'));
    assert_eq!(session.beat.look.palette, 1);
    assert_ne!(session.beat.theme().accent, accent);

    // It goes round: after its sixteen seconds it is near its start again.
    session.run(17.0);
    assert!(session.beat.player.seconds() < 16.0);
    assert!(!session.left);
}

#[test]
fn the_drawers_slide_in_and_the_music_drawer_plays_a_file() {
    let folder = music_folder("drawers");
    let mut session = Session::new(120, 34, folder.clone());
    session.run(0.2);
    // O brings the music drawer in from the left: part of the way first, then home.
    session.state.handle(&Event::Key {
        key: Key::Char('o'),
        modifiers: Modifiers::default(),
        state: KeyState::Press,
    });
    let mut places = Vec::new();
    for _ in 0..60 {
        session.frame();
        places.push(session.find("Alpha.wav").map(|(x, _)| x));
    }
    assert_eq!(places[0], None, "it starts off the screen");
    let rest = places[59].unwrap();
    assert!(
        places.iter().flatten().any(|&x| x > rest),
        "it goes past: {places:?}"
    );
    assert!(places[45..].iter().all(|&x| x == Some(rest)));
    // Its list: the way up, the folder in it, the music, and nothing else.
    let screen = session.screen();
    for shown in ["../", "More/", "Alpha.wav", "Beta.wav"] {
        assert!(screen.contains(shown), "{shown}\n{screen}");
    }
    assert!(!screen.contains("notes.txt"));

    // A double click on a piece plays it, with the rest of the folder lined up after it.
    let (x, y) = session.find("Alpha.wav").unwrap();
    session.click(x + 2, y);
    session.click(x + 2, y);
    session.wait_for_the_file();
    session.run(0.3);
    assert_eq!(session.beat.player.track().name, "Alpha");
    assert!(session.row(32).contains("Alpha"), "{}", session.row(32));
    // Half a second long: when it ends the next one starts by itself.
    session.run(0.6);
    assert_eq!(session.beat.player.track().name, "Beta");
    // N goes on (round to the first), P goes back.
    session.key(Key::Char('n'));
    assert_eq!(session.beat.player.track().name, "Alpha");
    session.key(Key::Char('p'));
    assert_eq!(session.beat.player.track().name, "Beta");
    // T goes back to the tune.
    session.key(Key::Char('t'));
    assert_eq!(session.beat.player.track().name, "The built-in tune");

    // Into a folder and back up by the path along the top.
    session.click_on("More/");
    session.click_on("More/");
    session.run(0.2);
    assert!(session.screen().contains("No music here") || !session.screen().contains("Alpha.wav"));
    session.click_on("../");
    session.click_on("../");
    session.run(0.2);
    assert!(session.screen().contains("Alpha.wav"));

    // The look drawer, from the right; its sliders and switches are the kit's.
    session.key(Key::Char('s'));
    session.run(1.0);
    let screen = session.screen();
    for shown in [
        "Look",
        "Picture",
        "Sensitivity",
        "Peaks",
        "Arrivals",
        "Bounce",
    ] {
        assert!(screen.contains(shown), "{shown}\n{screen}");
    }
    session.click_on("Peaks");
    assert!(!session.beat.look.peaks);
    // Esc closes the drawers: they leave, and then are gone.
    session.key(Key::Esc);
    assert!(!session.beat.music_open && !session.beat.look_open);
    session.run(1.0);
    assert!(!session.screen().contains("Sensitivity") && !session.screen().contains("Alpha.wav"));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_default_music_goes_round_and_is_what_it_goes_back_to() {
    let folder = music_folder("default");
    let piece = folder.join("Alpha.wav");
    let mut session = Session::new(120, 34, std::env::temp_dir());
    // As the program starts it: playing the default piece, going round.
    session.beat = Beat::new(
        Player::new(music::Track::open_as(&piece, true), false, None),
        std::env::temp_dir(),
        Some(piece.clone()),
    );
    session.run(0.2);
    assert_eq!(session.beat.player.track().name, "Alpha");
    assert!(session.row(32).contains("Alpha"), "{}", session.row(32));
    // Half a second long: after two seconds it has gone round and is still the one playing.
    session.run(2.0);
    assert_eq!(session.beat.player.track().name, "Alpha");
    assert!(session.beat.player.seconds() < 0.5);
    assert!(!session.beat.player.is_paused());
    // The tune made here is still to be had from the File menu, and T goes back.
    session.click_on("File");
    session.run(0.6);
    session.click_on("Play the built-in tune");
    session.run(0.2);
    assert_eq!(session.beat.player.track().name, "The built-in tune");
    session.key(Key::Char('t'));
    assert_eq!(session.beat.player.track().name, "Alpha");
    // With no folder lined up, Next starts the default again.
    session.run(0.3);
    session.key(Key::Char('n'));
    assert_eq!(session.beat.player.track().name, "Alpha");
    assert!(session.beat.player.seconds() < 0.2);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_lab_sends_a_card_in_by_the_motion_its_controls_describe() {
    let mut session = Session::new(120, 34, std::env::temp_dir());
    session.run(0.2);
    session.key(Key::Char('m'));
    session.run(1.2);
    let screen = session.screen();
    for shown in [
        "Motion lab",
        "Kind",
        "Bounce",
        "Stage",
        "A card",
        "Use everywhere",
    ] {
        assert!(screen.contains(shown), "{shown}\n{screen}");
    }
    assert!(screen.contains("Motion::bounce(Side::Left).with_fade().lasting(600)"));
    let rest = session.find("A card").unwrap();

    // Play sends the card in again: from the left, past its place, and back to it.
    session.click_on("Play");
    let mut places = Vec::new();
    for _ in 0..50 {
        session.frame();
        places.push(session.find("A card").map(|(x, _)| x));
    }
    assert!(places.iter().flatten().any(|&x| x < rest.0), "{places:?}");
    assert!(places.iter().flatten().any(|&x| x > rest.0), "{places:?}");
    assert_eq!(places[49], Some(rest.0));

    // Changing a control changes the motion and the line of code, and plays it: the arrow
    // at the right of "Kind" goes on from a bounce to a fade, then round to a slide.
    let plays = session.beat.lab.plays;
    let (_, y) = session.find("Kind").unwrap();
    let arrow = session
        .row(y)
        .chars()
        .position(|glyph| glyph == '\u{203A}')
        .unwrap() as u16;
    session.click(arrow, y);
    assert_eq!(session.beat.lab.kind, 2);
    assert!(session.beat.lab.plays > plays);
    session.run(1.0);
    assert!(session.screen().contains("Motion::fade().lasting(600)"));
    session.click(arrow, y);
    session.run(1.0);
    assert!(
        session
            .screen()
            .contains("Motion::slide(Side::Left).with_fade().lasting(600)"),
        "{}",
        session.screen()
    );
    assert_eq!(session.find("A card"), Some(rest));

    // "Use everywhere" makes it the way everything arrives.
    session.click_on("Use everywhere");
    assert_eq!(session.beat.motion, 3);
    assert_eq!(
        session.beat.theme().motion.dialog,
        session.beat.lab.motion()
    );
    session.key(Key::Esc);
    assert!(!session.beat.lab_open);
}

#[test]
fn the_picture_can_have_the_screen_to_itself_and_the_way_out_asks_first() {
    let mut session = Session::new(100, 30, std::env::temp_dir());
    session.run(0.5);
    session.key(Key::Char('f'));
    session.run(1.0);
    assert!(session.beat.full);
    assert!(!session.row(0).contains("File") && !session.screen().contains("Pause"));
    // The picture reaches the top and bottom rows now.
    let pixels = session.surface.pixels_mut();
    let tall = pixels.height() as i32;
    assert!(
        (0..pixels.width() as i32).any(|x| pixels.get(x, tall - 2).is_some_and(|p| p[0] > 100))
    );
    session.key(Key::Esc);
    session.run(1.0);
    assert!(session.row(0).contains("File") && session.screen().contains("Pause"));

    // Esc with nothing open asks; Esc again stays; then the first button leaves.
    session.key(Key::Esc);
    session.run(1.0);
    assert!(session.screen().contains("Stop the music and leave?"));
    session.key(Key::Esc);
    session.run(0.5);
    assert!(!session.screen().contains("Stop the music") && !session.left);
    session.key(Key::Esc);
    session.run(1.0);
    session.key(Key::Enter);
    assert!(session.left);

    // Ctrl+Q leaves at once, even with the question up.
    let mut session = Session::new(100, 30, std::env::temp_dir());
    session.run(0.5);
    session.key(Key::Esc);
    session.run(1.0);
    assert!(session.screen().contains("Stop the music and leave?") && !session.left);
    session.state.handle(&Event::Key {
        key: Key::Char('q'),
        modifiers: Modifiers {
            control: true,
            ..Modifiers::default()
        },
        state: KeyState::Press,
    });
    session.frame();
    assert!(session.left);
}

#[test]
fn it_draws_at_any_size_and_with_a_large_interface() {
    for (columns, rows) in [(20, 8), (40, 12), (80, 24), (200, 60)] {
        let mut session = Session::new(columns, rows, std::env::temp_dir());
        session.run(0.3);
        for key in ['o', 's', 'm', '?'] {
            session.key(Key::Char(key));
            session.run(0.2);
        }
        session.key(Key::Esc);
        session.key(Key::Esc);
        session.run(0.2);
    }
    // A terminal zoomed far out: the same interface on a coarser grid, drawn as pixels.
    let mut session = Session::new(360, 100, std::env::temp_dir());
    session.run(0.3);
    session.key(Key::Char('s'));
    session.run(1.0);
    session.click_on("Large interface");
    session.run(1.0);
    assert!(session.beat.large && session.state.scale() == 3);
    // Text is pixels now: no letters in the cells.
    assert!(!session.screen().contains("Sensitivity"));
    session.key(Key::Char('v'));
    session.run(0.5);
    assert_eq!(session.beat.look.mode, Mode::Mirror);
}

#[test]
fn a_menu_opened_over_a_drawer_is_on_top_and_only_it_hears_the_click() {
    let folder = music_folder("menu-over-drawer");
    let mut session = Session::new(120, 34, folder.clone());
    session.run(0.2);
    session.key(Key::Char('o'));
    session.run(1.0);
    session.click_on("File");
    session.run(0.6);
    // The menu's lines are drawn whole, over the drawer's list.
    let screen = session.screen();
    assert!(screen.contains("Play the built-in tune"), "{screen}");
    // A click on a line of the menu chooses it, and nothing in the drawer under it.
    session.beat.play_default();
    session.click_on("Play the built-in tune");
    session.run(0.3);
    assert_eq!(session.beat.player.track().name, "The built-in tune");
    assert!(session.beat.music_open);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_dialog_is_the_only_thing_that_hears_while_it_is_up() {
    let mut session = Session::new(120, 34, std::env::temp_dir());
    session.run(0.2);
    // The lab is open (it listens for Enter itself), then the question to leave.
    session.key(Key::Char('m'));
    session.run(1.0);
    session.click_on("File");
    session.run(0.6);
    session.click_on("Quit");
    session.run(1.0);
    assert!(session.screen().contains("Stop the music and leave?"));
    let plays = session.beat.lab.plays;
    // Enter answers the question with its first button, and the lab does not hear it.
    session.key(Key::Enter);
    assert!(session.left, "{}", session.screen());
    assert_eq!(session.beat.lab.plays, plays);
}

#[test]
fn a_click_on_nothing_gives_the_keys_back_to_the_app() {
    let mut session = Session::new(120, 34, std::env::temp_dir());
    session.run(0.5);
    // A press on the volume slider gives it the keyboard: Left and Right move it.
    let (x, y) = session.find("Vol").unwrap();
    session.click(x + 12, y);
    let volume = session.beat.player.volume();
    session.key(Key::Right);
    assert!(session.beat.player.volume() > volume);
    // A press on the picture, where there is nothing to press, takes the keyboard away from
    // it: Right goes forward through the music again.
    session.click(60, 15);
    let (volume, at) = (session.beat.player.volume(), session.beat.player.seconds());
    session.key(Key::Right);
    assert_eq!(session.beat.player.volume(), volume);
    assert!(session.beat.player.seconds() > at + 4.0);
}
