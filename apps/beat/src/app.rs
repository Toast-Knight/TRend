//! The app: the picture behind everything, and trend-ui's menus, drawers and controls over
//! it, all arriving with whatever motion is chosen.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use trend::text::TextStyle;
use trend::{Cell, CellEncoder, Color};
use trend_text::{Font, TextStyle as PixelStyle, draw_text};
use trend_ui::prelude::*;
use trend_ui::{Ease, Motion, Motions, Side, Stretch};

use crate::music::{self, Track};
use crate::player::Player;
use crate::spectrum::Analyser;
use crate::visual::{self, Canvas, Look, Mode, PALETTES, Palette, Stage};

const MENUS: [Menu<'static>; 4] = [
    Menu {
        title: "File",
        items: &[
            "Open music",
            "Play the default music",
            "Play the built-in tune",
            "-",
            "Quit",
        ],
    },
    Menu {
        title: "View",
        items: &[
            "Bars",
            "Mirror",
            "Wave",
            "Rings",
            "-",
            "Next colours",
            "Look drawer",
            "-",
            "Full picture",
            "Large interface",
        ],
    },
    Menu {
        title: "Motion",
        items: &[
            "Off",
            "Gentle",
            "Bounce",
            "Custom, from the lab",
            "-",
            "Motion lab",
        ],
    },
    Menu {
        title: "Help",
        items: &["Keys", "About"],
    },
];

const MOTIONS: [&str; 4] = ["Off", "Gentle", "Bounce", "Custom"];
const KINDS: [&str; 3] = ["Slide", "Bounce", "Fade only"];
const SIDES: [&str; 4] = ["Left", "Right", "Top", "Bottom"];
const EASES: [&str; 6] = ["Linear", "In", "Out", "In and out", "Back", "Overshoot"];

const KEYS: [(&str, &str); 14] = [
    ("Space", "Play or pause"),
    ("Left, Right", "Back or forward 5 seconds"),
    ("Up, Down", "Louder or quieter"),
    ("N, P", "Next or previous piece"),
    ("T", "The default music"),
    ("O", "The music drawer"),
    ("S", "The look drawer"),
    ("M", "The motion lab"),
    ("V", "The next picture"),
    ("C", "The next colours"),
    ("F", "The picture alone"),
    ("?", "These keys"),
    ("Esc", "Close, then leave"),
    ("Ctrl+Q", "Leave at once"),
];

/// One line of the music drawer's list.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    shown: String,
    path: PathBuf,
    folder: bool,
}

/// The motion being tried out in the lab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lab {
    /// 0 slides, 1 slides and bounces, 2 only fades.
    pub kind: usize,
    pub side: usize,
    pub ease: usize,
    /// How long it takes, as a slider's 0 to 1: a tenth of a second to a second and a half.
    pub time: f32,
    pub fade: bool,
    pub within: bool,
    pub repeat: bool,
    /// How many times the card has been sent in: each is a new arrival.
    pub plays: u32,
    played_at: f32,
}

impl Lab {
    const fn side(&self) -> Side {
        [Side::Left, Side::Right, Side::Top, Side::Bottom][self.side % 4]
    }

    const fn ease(&self) -> Ease {
        [
            Ease::Linear,
            Ease::In,
            Ease::Out,
            Ease::InOut,
            Ease::Back,
            Ease::Overshoot,
        ][self.ease % 6]
    }

    /// Thousandths of a second, in steps of twenty.
    pub fn millis(&self) -> u16 {
        (100.0 + self.time.clamp(0.0, 1.0) * 1400.0).round() as u16 / 20 * 20
    }

    /// The motion its controls describe.
    pub fn motion(&self) -> Motion {
        let mut motion = match self.kind {
            0 => Motion::slide(self.side()).with_ease(self.ease()),
            1 => Motion::bounce(self.side()),
            _ => Motion::fade(),
        };
        if self.fade && self.kind != 2 {
            motion = motion.with_fade();
        }
        if self.within && self.kind != 2 {
            motion = motion.within();
        }
        motion.lasting(self.millis())
    }

    /// The same motion as it is written in a program.
    pub fn code(&self) -> String {
        let side = format!("Side::{}", SIDES[self.side % 4]);
        let mut code = match self.kind {
            0 => {
                let ease = ["Linear", "In", "Out", "InOut", "Back", "Overshoot"][self.ease % 6];
                if self.ease() == Ease::Out {
                    format!("Motion::slide({side})")
                } else {
                    format!("Motion::slide({side}).with_ease(Ease::{ease})")
                }
            }
            1 => format!("Motion::bounce({side})"),
            _ => "Motion::fade()".to_owned(),
        };
        if self.fade && self.kind != 2 {
            code.push_str(".with_fade()");
        }
        if self.within && self.kind != 2 {
            code.push_str(".within()");
        }
        code + &format!(".lasting({})", self.millis())
    }
}

/// The whole app, between frames.
pub struct Beat {
    pub player: Player,
    heard: Analyser,
    canvas: Canvas,
    pub look: Look,
    /// How many bands, as a slider's 0 to 1 (8 to 96).
    bands: f32,
    gain: f32,
    smooth: f32,
    /// The pieces in the folder being played from, and which is playing (none: the tune).
    playlist: Vec<PathBuf>,
    current: Option<usize>,
    /// The piece played when nothing else is asked for; without one, the tune made here.
    default: Option<PathBuf>,
    told_failure: bool,
    /// Whether it has been said that there is no sound device.
    told_silence: bool,
    // The music drawer.
    folder: PathBuf,
    entries: Vec<Entry>,
    list: ListState,
    pub music_open: bool,
    music_showing: bool,
    // The look drawer.
    pub look_open: bool,
    look_showing: bool,
    // The lab.
    pub lab_open: bool,
    lab_showing: bool,
    pub lab: Lab,
    /// How the floating parts and the drawers arrive: an index into [`MOTIONS`].
    pub motion: usize,
    /// The picture alone, without the menu and the controls.
    pub full: bool,
    pub large: bool,
    /// Whether the picture is turned into cells on the graphics card; the encoder holds a
    /// copy of this switch.
    pub gpu: std::sync::Arc<std::sync::atomic::AtomicBool>,
    help_open: bool,
    about_open: bool,
    quitting: bool,
    /// When the piece last changed, to show its name for a while.
    named_at: f32,
    last: f32,
}

fn rgb(color: [u8; 3]) -> Color {
    Color::rgb(color[0], color[1], color[2])
}

/// A length of time as minutes and seconds.
fn clock(seconds: f32) -> String {
    let whole = seconds.max(0.0) as u32;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// Where music is likely to be: the Music folder of whoever is using this, else here.
pub fn usual_folder() -> PathBuf {
    ["USERPROFILE", "HOME"]
        .iter()
        .filter_map(std::env::var_os)
        .map(|home| PathBuf::from(home).join("Music"))
        .find(|folder| folder.is_dir())
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

impl Beat {
    /// The app around `player` (which is already playing), with `folder` in its music drawer.
    /// `default` is the piece to go back to when nothing else is asked for; without one that
    /// is the tune made here.
    pub fn new(player: Player, folder: PathBuf, default: Option<PathBuf>) -> Self {
        let mut beat = Self {
            player,
            heard: Analyser::new(48),
            canvas: Canvas::new(),
            look: Look {
                mode: Mode::Bars,
                palette: 0,
                peaks: true,
                trails: true,
            },
            bands: 0.45,
            gain: 0.5,
            smooth: 0.5,
            playlist: Vec::new(),
            current: None,
            default,
            told_failure: false,
            told_silence: false,
            folder: PathBuf::new(),
            entries: Vec::new(),
            list: ListState::default(),
            music_open: false,
            music_showing: false,
            look_open: false,
            look_showing: false,
            lab_open: false,
            lab_showing: false,
            lab: Lab {
                kind: 1,
                side: 0,
                ease: 2,
                time: 0.37,
                fade: true,
                within: false,
                repeat: false,
                plays: 0,
                played_at: 0.0,
            },
            motion: 2,
            full: false,
            large: false,
            gpu: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            help_open: false,
            about_open: false,
            quitting: false,
            named_at: 0.0,
            last: 0.0,
        };
        beat.enter(folder);
        beat
    }

    /// The interface's colours: dark, tinted by the picture's own, with its floating parts
    /// arriving as the motion chosen says.
    pub fn theme(&self) -> Theme {
        let colours = self.look.colours();
        let lift = |by: u8| {
            let ground = colours.ground;
            Color::rgb(
                ground[0].saturating_add(by),
                ground[1].saturating_add(by),
                ground[2].saturating_add(by + by / 4),
            )
        };
        Theme {
            background: rgb(colours.ground),
            panel: lift(16),
            hover: lift(34),
            border: lift(62),
            accent: rgb(colours.accent()),
            on_accent: Color::rgb(14, 12, 10),
            focus: rgb(colours.at(0.95)),
            motion: self.motions(),
            ..Theme::dark()
        }
    }

    /// How the kit's own menus, dialogs, tips and messages arrive.
    fn motions(&self) -> Motions {
        match self.motion {
            0 => Motions::none(),
            1 => Motions::gentle(),
            2 => Motions::lively(),
            _ => {
                let tried = self.lab.motion();
                let from = |side: Side| Motion {
                    slide: tried.slide.map(|_| side),
                    ..tried
                };
                Motions {
                    // A menu comes out of what it hangs from, whatever else is chosen.
                    menu: from(Side::Top).within(),
                    popup: tried,
                    dialog: tried,
                    tooltip: Motion::fade().lasting(120),
                    toast: from(Side::Bottom),
                }
            }
        }
    }

    /// How a drawer or a bar arrives from `side`.
    fn arrival(&self, side: Side) -> Motion {
        match self.motion {
            0 => Motion::none(),
            1 => Motion::slide(side).with_fade(),
            2 => Motion::bounce(side).with_fade(),
            _ => {
                let tried = self.lab.motion();
                Motion {
                    slide: tried.slide.map(|_| side),
                    within: false,
                    ..tried
                }
            }
        }
    }

    // ------------------------------------------------------------------ the music

    /// Lists `folder` in the music drawer: the folders in it, then the music.
    pub fn enter(&mut self, folder: PathBuf) {
        let mut entries = Vec::new();
        if let Some(above) = folder
            .parent()
            .filter(|above| !above.as_os_str().is_empty())
        {
            entries.push(Entry {
                shown: "../".to_owned(),
                path: above.to_path_buf(),
                folder: true,
            });
        }
        let mut found: Vec<Entry> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    return None;
                }
                let folder = path.is_dir();
                (folder || music::is_music(&path)).then(|| Entry {
                    shown: if folder { format!("{name}/") } else { name },
                    path,
                    folder,
                })
            })
            .collect();
        found.sort_by(|a, b| {
            b.folder
                .cmp(&a.folder)
                .then_with(|| a.shown.to_lowercase().cmp(&b.shown.to_lowercase()))
        });
        entries.extend(found);
        self.entries = entries;
        self.folder = folder;
        self.list = ListState::default();
    }

    /// Plays the file at `path`, and lines up the rest of its folder after it.
    pub fn open(&mut self, path: &Path) {
        if let Some(folder) = path.parent()
            && folder != self.folder
            && !folder.as_os_str().is_empty()
        {
            self.enter(folder.to_path_buf());
        }
        self.playlist = self
            .entries
            .iter()
            .filter(|entry| !entry.folder)
            .map(|entry| entry.path.clone())
            .collect();
        self.current = self.playlist.iter().position(|piece| piece == path);
        if self.current.is_none() {
            self.playlist.push(path.to_path_buf());
            self.current = Some(self.playlist.len() - 1);
        }
        self.start(Track::open(path));
    }

    /// Plays the default music, going round; or the tune made here if there is none.
    pub fn play_default(&mut self) {
        match self.default.clone() {
            Some(path) => {
                self.current = None;
                self.start(Track::open_as(&path, true));
            }
            None => self.play_tune(),
        }
    }

    /// Plays the tune made here.
    pub fn play_tune(&mut self) {
        self.current = None;
        self.start(music::tune());
    }

    fn start(&mut self, track: Arc<Track>) {
        self.player.play(track);
        self.player.set_paused(false);
        self.told_failure = false;
        self.named_at = self.last;
    }

    /// The piece `steps` after this one in its folder, going round. With no folder, the
    /// default music from its start.
    fn step(&mut self, steps: i32) {
        match (self.current, self.playlist.len()) {
            (Some(now), count) if count > 0 => {
                let next = (now as i32 + steps).rem_euclid(count as i32) as usize;
                let path = self.playlist[next].clone();
                self.current = Some(next);
                self.start(Track::open(&path));
            }
            _ => self.play_default(),
        }
    }

    // ------------------------------------------------------------------ one frame

    /// Makes one frame. Call it from [`trend_ui::App::run`], or with a frame of your own.
    pub fn frame<E: CellEncoder>(&mut self, ui: &mut Ui<'_, E>) -> Flow {
        let now = ui.time();
        let passed = (now - self.last).clamp(0.0, 0.25);
        self.last = now;

        // The music moves on, and is listened to.
        self.player.advance(passed);
        if self.player.finished() {
            self.step(1);
        }
        let track = self.player.track().clone();
        if !self.told_failure
            && let Some(why) = track.failure()
        {
            self.told_failure = true;
            ui.toast(format!("{}: {why}", track.name));
        }
        if !self.told_silence {
            self.told_silence = true;
            // Wanted and not to be had: said once, and the pictures go on without it.
            if self.player.sound_failed
                && let Some(why) = &self.player.silent_because
            {
                ui.toast(format!("{why}; the pictures move silently"));
            }
        }
        let position = self.player.position();
        self.heard
            .set_bands(8 + (self.bands.clamp(0.0, 1.0) * 88.0).round() as usize);
        self.heard
            .update(&track, position, passed, self.gain, self.smooth);

        // Keys that work wherever the keyboard is.
        let mut toasted: Option<String> = None;
        if ui.pressed(Key::Char(' ')) {
            self.player.toggle();
        }
        if ui.pressed(Key::Char('o')) {
            self.music_open = !self.music_open;
        }
        if ui.pressed(Key::Char('s')) {
            self.look_open = !self.look_open;
        }
        if ui.pressed(Key::Char('m')) {
            self.open_lab(now, !self.lab_open);
        }
        if ui.pressed(Key::Char('v')) {
            self.look.mode = Mode::ALL[(self.look.mode as usize + 1) % Mode::ALL.len()];
            toasted = Some(format!("Picture: {}", self.look.mode.name()));
        }
        if ui.pressed(Key::Char('c')) {
            toasted = Some(self.next_colours(ui));
        }
        if ui.pressed(Key::Char('f')) {
            toasted = self.set_full(!self.full);
        }
        if ui.pressed(Key::Char('n')) {
            self.step(1);
        }
        if ui.pressed(Key::Char('p')) {
            self.step(-1);
        }
        if ui.pressed(Key::Char('t')) {
            self.play_default();
        }
        if ui.pressed(Key::Char('?')) || ui.pressed(Key::Function(1)) {
            self.help_open = true;
        }

        let area = ui.area();
        let mut body = area;
        let top = body.take_top(1);
        let controls = body.take_bottom(3.min(body.height));

        // How much of the menu and the controls is out, so that the picture grows into
        // their room as they leave.
        let hiding = if self.motion == 0 { 0 } else { 260 };
        let chrome = ui.animate(
            "chrome",
            if self.full { 0.0 } else { 1.0 },
            hiding,
            Ease::InOut,
        );
        // The piece's name comes in from the left when it changes, and fades away.
        let named = now - self.named_at < 4.5;
        let name_along = ui.presence("name", named, 700);
        let (_, down) = ui.cell_pixels();
        let aspect = ui.spec().pixel_aspect();
        let shape = aspect.width as f32 / aspect.height.max(1) as f32;
        let bounce = self.motion >= 2;
        let (canvas, heard, look) = (&mut self.canvas, &self.heard, &self.look);
        ui.backdrop(|mut pixels| {
            let (wide, tall) = (pixels.width() as usize, pixels.height() as usize);
            canvas.resize(wide, tall);
            let stage = Stage {
                top: (chrome * f32::from(top.height) * down as f32).round() as i32,
                bottom: tall as i32
                    - (chrome * f32::from(controls.height) * down as f32).round() as i32,
            };
            visual::draw(canvas, stage, heard, look, shape);
            for y in 0..tall {
                for (pixel, color) in pixels
                    .row_mut(y as u32)
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .zip(canvas.row(y))
                {
                    pixel.copy_from_slice(&[color[0], color[1], color[2], 255]);
                }
            }
            if name_along > 0.0 {
                // As large as fits across; a motion of the app's own, from the same curves.
                let font = Font::pixel();
                // Twice the size on a screen with room for it.
                let fits = |size: f32| {
                    font.measure(&track.name, &PixelStyle::new(size, [0; 4]))
                        .width
                        < wide as f32 * 0.6
                };
                let size = if wide >= 420 && fits(20.0) {
                    20.0
                } else {
                    10.0
                };
                let width = font
                    .measure(&track.name, &PixelStyle::new(size, [0; 4]))
                    .width;
                let (eased, solid) = if named {
                    let ease = if bounce { Ease::Overshoot } else { Ease::Out };
                    (ease.at(name_along), (name_along * 2.0).min(1.0))
                } else {
                    (1.0, name_along)
                };
                let x = -width + (width + 6.0) * eased;
                let ink = look.colours().at(0.95);
                let style = PixelStyle::new(size, [ink[0], ink[1], ink[2], (solid * 255.0) as u8]);
                draw_text(
                    &mut pixels,
                    x,
                    stage.top as f32 + 4.0,
                    &track.name,
                    &font,
                    &style,
                );
                // Who made it, smaller and dimmer, under the name and a little behind it.
                if let Some(artist) = &track.artist {
                    let dim = look.colours().at(0.6);
                    let small =
                        PixelStyle::new(10.0, [dim[0], dim[1], dim[2], (solid * 255.0) as u8]);
                    let late = if named {
                        let ease = if bounce { Ease::Overshoot } else { Ease::Out };
                        ease.at((name_along * 1.25 - 0.25).max(0.0))
                    } else {
                        1.0
                    };
                    let wide = font.measure(artist, &small).width;
                    draw_text(
                        &mut pixels,
                        -wide + (wide + 6.0) * late,
                        stage.top as f32 + 4.0 + size + 2.0,
                        artist,
                        &font,
                        &small,
                    );
                }
            }
        });

        // The menu along the top.
        let slide = |side: Side| {
            if hiding == 0 {
                Motion::none()
            } else {
                Motion::slide(side).lasting(hiding)
            }
        };
        let chosen = ui
            .animated("menu bar", !self.full, slide(Side::Top), top, |ui| {
                ui.menu_bar(top, &MENUS)
            })
            .flatten();
        match chosen {
            Some((0, 0)) => self.music_open = true,
            Some((0, 1)) => self.play_default(),
            Some((0, 2)) => self.play_tune(),
            Some((0, 4)) => self.quitting = true,
            Some((1, mode @ 0..=3)) => self.look.mode = Mode::ALL[mode],
            Some((1, 5)) => toasted = Some(self.next_colours(ui)),
            Some((1, 6)) => self.look_open = !self.look_open,
            Some((1, 8)) => toasted = self.set_full(true),
            Some((1, 9)) => self.set_large(ui, !self.large),
            Some((2, motion @ 0..=3)) => {
                self.motion = motion;
                ui.set_theme(self.theme());
                toasted = Some(format!("Motion: {}", MOTIONS[motion]));
            }
            Some((2, 5)) => self.open_lab(now, true),
            Some((3, 0)) => self.help_open = true,
            Some((3, 1)) => self.about_open = true,
            _ => {}
        }

        // The controls along the bottom.
        ui.animated(
            "controls",
            !self.full,
            slide(Side::Bottom),
            controls,
            |ui| {
                self.controls(ui, controls, &mut toasted);
            },
        );

        // The drawers and the lab, over the picture.
        self.music_drawer(ui, body);
        self.look_drawer(ui, body, now);
        self.lab_panel(ui, body, now);

        if let Some(message) = toasted {
            ui.toast(message);
        }

        // Ctrl+Q leaves whatever is open, a dialog included.
        if ui
            .take_key_anywhere(|press| {
                press.key == Key::Char('q') && press.modifiers.control && !press.modifiers.alt
            })
            .is_some()
        {
            return Flow::Quit;
        }

        // What everything else waits for.
        if self.help_open {
            let tall = (KEYS.len() as u16 + 6).min(area.height);
            let close = ui.modal("Keys", (60.min(area.width), tall), |ui, inside| {
                let mut inside = inside.inset_by(1, 0);
                let button = inside.take_bottom(1);
                inside.take_bottom(1);
                inside.take_top(1);
                for (key, does) in KEYS.iter().take(usize::from(inside.height)) {
                    ui.option_row(inside.take_top(1), key, does, false);
                }
                ui.button(button.centered(12, 1), "Close").clicked || ui.pressed(Key::Esc)
            });
            if close {
                self.help_open = false;
            }
        }
        if self.about_open {
            let sound = match &self.player.silent_because {
                None => "Sound is playing through the system's output.".to_owned(),
                Some(why) => format!("The pictures move silently ({why})."),
            };
            let about = format!(
                "TRend Beat: music as pictures in the terminal. The picture is drawn into \
                 pixels by TRend; the menus, drawers and their motion are trend-ui.\n{sound}"
            );
            if ui.dialog("About", &about, &["Close"]).is_some() {
                self.about_open = false;
            }
        }
        if self.quitting {
            match ui.dialog("Leave", "Stop the music and leave?", &["Leave", "Stay"]) {
                Some(0) => return Flow::Quit,
                Some(_) => self.quitting = false,
                None => {}
            }
        }

        // Keys nothing above wanted.
        if ui.pressed(Key::Left) {
            self.player.seek_by(-5.0);
        }
        if ui.pressed(Key::Right) {
            self.player.seek_by(5.0);
        }
        if ui.pressed(Key::Up) {
            self.player.set_volume(self.player.volume() + 0.05);
        }
        if ui.pressed(Key::Down) {
            self.player.set_volume(self.player.volume() - 0.05);
        }
        if ui.pressed(Key::Esc) {
            // The nearest thing first: the lab, a drawer, the picture alone, the keyboard's
            // place, and only then the way out.
            if self.lab_open {
                self.lab_open = false;
            } else if self.music_open || self.look_open {
                (self.music_open, self.look_open) = (false, false);
            } else if self.full {
                self.full = false;
            } else if ui.has_focus() {
                ui.clear_focus();
            } else {
                self.quitting = true;
            }
        }
        Flow::Continue
    }

    fn next_colours<E: CellEncoder>(&mut self, ui: &mut Ui<'_, E>) -> String {
        self.look.palette = (self.look.palette + 1) % PALETTES.len();
        ui.set_theme(self.theme());
        format!("Colours: {}", self.look.colours().name)
    }

    fn set_full(&mut self, full: bool) -> Option<String> {
        self.full = full;
        if full {
            (self.music_open, self.look_open, self.lab_open) = (false, false, false);
        }
        full.then(|| "F or Esc brings the controls back".to_owned())
    }

    fn set_large<E: CellEncoder>(&mut self, ui: &mut Ui<'_, E>, large: bool) {
        self.large = large;
        ui.set_scale(if large {
            trend_ui::readable_scale(ui.spec())
        } else {
            1
        });
    }

    fn open_lab(&mut self, now: f32, open: bool) {
        self.lab_open = open;
        if open {
            self.full = false;
            self.lab.plays += 1;
            self.lab.played_at = now;
        }
    }

    // ------------------------------------------------------------------ the controls

    fn controls<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        rect: Rect,
        toasted: &mut Option<String>,
    ) {
        let theme = *ui.theme();
        ui.fill(rect, theme.panel);
        if rect.height < 3 {
            return;
        }
        // How far through, over how much has been read.
        let mut at = self.player.fraction();
        let read: [Stretch; 1] = [(0.0, self.player.read_fraction(), theme.border)];
        if ui
            .seek_bar(rect.row(0).inset_by(1, 0), "seek", &mut at, &read)
            .changed
        {
            self.player.seek_to_fraction(at);
        }

        let mut row = rect.row(1).inset_by(1, 0);
        if ui.button(row.take_left(6), "Prev").clicked {
            self.step(-1);
        }
        row.take_left(1);
        let paused = self.player.is_paused();
        if ui
            .button(row.take_left(7), if paused { "Play" } else { "Pause" })
            .clicked
        {
            self.player.toggle();
        }
        row.take_left(1);
        if ui.button(row.take_left(6), "Next").clicked {
            self.step(1);
        }
        row.take_left(2);
        // A light that jumps on the beat.
        let light = row.take_left(2);
        let glow = self.look.colours().at(0.25 + self.heard.beat * 0.75);
        ui.disc(light, rgb(glow));
        ui.tooltip(light, "It jumps on the beat");
        row.take_left(1);
        let length = self.player.track().seconds();
        let time = format!("{} / {}", clock(self.player.seconds()), clock(length));
        ui.label(row.take_left(time.len() as u16 + 2), &time);

        // From the right: how loud, then the piece's name in what is left.
        let mut volume = self.player.volume();
        let bar = row.take_right(16.min(row.width));
        if ui.slider(bar, "volume", &mut volume).changed {
            self.player.set_volume(volume);
        }
        ui.tooltip(bar, "How loud");
        ui.hint(row.take_right(4.min(row.width)), "Vol");
        let name = match &self.player.track().artist {
            Some(artist) => format!("{}  \u{B7}  {artist}", self.player.track().name),
            None => self.player.track().name.clone(),
        };
        let reading = if self.player.track().is_done() {
            ""
        } else {
            "  (reading)"
        };
        ui.text(
            row.inset_by(1, 0),
            &format!("{name}{reading}"),
            TextStyle::new(theme.text).with_attributes(Cell::BOLD),
        );

        let hints = [
            ("Space", "play"),
            ("O", "music"),
            ("S", "look"),
            ("M", "motion"),
            ("V", "picture"),
            ("C", "colours"),
            ("F", "full"),
            ("?", "keys"),
        ];
        match ui.key_hints(rect.row(2).inset_by(1, 0), &hints) {
            Some(0) => self.player.toggle(),
            Some(1) => self.music_open = !self.music_open,
            Some(2) => self.look_open = !self.look_open,
            Some(3) => {
                let now = ui.time();
                self.open_lab(now, !self.lab_open);
            }
            Some(4) => {
                self.look.mode = Mode::ALL[(self.look.mode as usize + 1) % Mode::ALL.len()];
                *toasted = Some(format!("Picture: {}", self.look.mode.name()));
            }
            Some(5) => *toasted = Some(self.next_colours(ui)),
            Some(6) => *toasted = self.set_full(true),
            Some(7) => self.help_open = true,
            _ => {}
        }
    }

    // ------------------------------------------------------------------ the drawers

    fn music_drawer<E: CellEncoder>(&mut self, ui: &mut Ui<'_, E>, body: Rect) {
        if !(self.music_open || self.music_showing) {
            return;
        }
        let mut room = body;
        let spot = room.take_left(42.min(body.width));
        let (open, motion) = (self.music_open, self.arrival(Side::Left));
        // Only while it is open does it keep the mouse from what is under it: on its way
        // out, the picture it uncovers can be clicked at once.
        let cover = if open { spot } else { Rect::new(0, 0, 0, 0) };
        let shown = ui.overlay(cover, false, |ui| {
            ui.animated("music drawer", open, motion, spot, |ui| {
                let mut inside = ui.panel(spot, "Music").inset_by(1, 0);
                // Where it is looking: press a part of the path to go back up to it.
                let parts: Vec<String> = self
                    .folder
                    .components()
                    .map(|part| part.as_os_str().to_string_lossy().into_owned())
                    .filter(|part| !part.is_empty() && part != "/" && part != "\\")
                    .collect();
                let names: Vec<&str> = parts.iter().map(String::as_str).collect();
                let mut go: Option<PathBuf> = None;
                if let Some(index) = ui.breadcrumbs(inside.take_top(1), &names) {
                    // The path up to and including the part that was pressed.
                    let keep = self.folder.components().count() - (parts.len() - 1 - index);
                    go = Some(self.folder.components().take(keep).collect());
                }
                inside.take_top(1);
                let mut foot = inside.take_bottom(1);
                inside.take_bottom(1);
                let note = inside.take_bottom(1);
                let names: Vec<&str> = self
                    .entries
                    .iter()
                    .map(|entry| entry.shown.as_str())
                    .collect();
                let mut play: Option<PathBuf> = None;
                if names.is_empty() {
                    ui.hint(inside.row(0), "No music here.");
                } else if let Some(index) =
                    ui.list(inside, "music", &names, &mut self.list).activated
                    && let Some(entry) = self.entries.get(index)
                {
                    if entry.folder {
                        go = Some(entry.path.clone());
                    } else {
                        play = Some(entry.path.clone());
                    }
                }
                ui.hint(note, "Enter or a double click opens");
                if ui.button(foot.take_left(17), "Default music").clicked {
                    self.play_default();
                }
                let close = ui.button(foot.take_right(9), "Close").clicked;
                if let Some(folder) = go {
                    self.enter(folder);
                }
                if let Some(path) = play {
                    self.open(&path);
                }
                close
            })
        });
        self.music_showing = shown.is_some();
        if shown == Some(true) {
            self.music_open = false;
        }
    }

    fn look_drawer<E: CellEncoder>(&mut self, ui: &mut Ui<'_, E>, body: Rect, now: f32) {
        if !(self.look_open || self.look_showing) {
            return;
        }
        let mut room = body;
        let spot = room.take_right(38.min(body.width));
        let (open, motion) = (self.look_open, self.arrival(Side::Right));
        // Only while it is open does it keep the mouse from what is under it: on its way
        // out, the picture it uncovers can be clicked at once.
        let cover = if open { spot } else { Rect::new(0, 0, 0, 0) };
        let shown = ui.overlay(cover, false, |ui| {
            ui.animated("look drawer", open, motion, spot, |ui| {
                let mut inside = ui.panel(spot, "Look").inset_by(1, 0);
                let mut close = inside.take_bottom(1);
                inside.take_bottom(1);
                // A name at the left, its control at the right, and a row between where there
                // is room for all of it.
                let airy = inside.height >= 19;
                let line = |ui: &mut Ui<'_, E>, inside: &mut Rect, name: &str| {
                    let mut row = inside.take_top(1);
                    ui.label(row.take_left(13.min(row.width)), name);
                    inside.take_top(u16::from(airy));
                    row
                };
                let mut mode = self.look.mode as usize;
                let row = line(ui, &mut inside, "Picture");
                if ui.cycler(row, "picture", &Mode::NAMES, &mut mode).changed {
                    self.look.mode = Mode::ALL[mode % Mode::ALL.len()];
                }
                let before = self.look.palette;
                let row = line(ui, &mut inside, "Colours");
                ui.cycler(row, "colours", &Palette::NAMES, &mut self.look.palette);
                let row = line(ui, &mut inside, "Bands");
                ui.slider(row, "bands", &mut self.bands);
                let row = line(ui, &mut inside, "Sensitivity");
                ui.slider(row, "sensitivity", &mut self.gain);
                let row = line(ui, &mut inside, "Smoothing");
                ui.slider(row, "smoothing", &mut self.smooth);
                let [marks, trails] = inside.take_top(1).columns([Size::Fill(1), Size::Fill(1)]);
                ui.toggle(marks, "Peaks", &mut self.look.peaks);
                ui.toggle(trails, "Trails", &mut self.look.trails);
                inside.take_top(1);
                ui.heading(inside.take_top(1), "Motion");
                let moved = self.motion;
                let row = line(ui, &mut inside, "Arrivals");
                ui.cycler(row, "arrivals", &MOTIONS, &mut self.motion);
                if before != self.look.palette || moved != self.motion {
                    ui.set_theme(self.theme());
                }
                if ui
                    .button(inside.take_top(1).centered(18, 1), "Motion lab")
                    .clicked
                {
                    self.open_lab(now, true);
                }
                inside.take_top(1);
                let mut large = self.large;
                if ui
                    .toggle(inside.take_top(1), "Large interface", &mut large)
                    .changed
                {
                    self.set_large(ui, large);
                }
                let mut gpu = self.gpu.load(std::sync::atomic::Ordering::Relaxed);
                if ui
                    .toggle(inside.take_top(1), "Draw on the GPU", &mut gpu)
                    .changed
                {
                    self.gpu.store(gpu, std::sync::atomic::Ordering::Relaxed);
                    ui.toast(if gpu {
                        match trend_gpu::shared() {
                            Some(card) => format!("{} draws large windows", card.name()),
                            None => "No graphics card answered: the CPU draws".to_string(),
                        }
                    } else {
                        "Drawing on the CPU".to_string()
                    });
                }
                ui.button(close.take_right(9), "Close").clicked
            })
        });
        self.look_showing = shown.is_some();
        if shown == Some(true) {
            self.look_open = false;
        }
    }

    // ------------------------------------------------------------------ the lab

    /// A place to try a motion out: its controls, a stage where a card arrives by it, and
    /// the line of code that asks for it.
    fn lab_panel<E: CellEncoder>(&mut self, ui: &mut Ui<'_, E>, body: Rect, now: f32) {
        if !(self.lab_open || self.lab_showing) {
            return;
        }
        let spot = body.centered(66.min(body.width), 19.min(body.height));
        let (open, motion) = (self.lab_open, self.arrival(Side::Top));
        // With "Repeat" on the card comes in again a little after it has landed.
        let length = f32::from(self.lab.millis()) / 1000.0;
        if self.lab.repeat && self.lab_open && now - self.lab.played_at > length + 0.8 {
            self.lab.plays += 1;
            self.lab.played_at = now;
        }
        // Only while it is open does it keep the mouse from what is under it: on its way
        // out, the picture it uncovers can be clicked at once.
        let cover = if open { spot } else { Rect::new(0, 0, 0, 0) };
        let shown = ui.overlay(cover, false, |ui| {
            ui.animated("lab", open, motion, spot, |ui| {
                let theme = *ui.theme();
                let mut inside = ui.panel(spot, "Motion lab").inset_by(1, 0);
                let code = inside.take_bottom(1);
                inside.take_bottom(1);
                let [mut left, right] = inside.columns([Size::Cells(30), Size::Fill(1)]);
                left.take_right(2);
                let before = self.lab;
                let airy = left.height >= 13;
                let line = |ui: &mut Ui<'_, E>, left: &mut Rect, name: &str| {
                    let mut row = left.take_top(1);
                    ui.label(row.take_left(6.min(row.width)), name);
                    left.take_top(u16::from(airy));
                    row
                };
                let row = line(ui, &mut left, "Kind");
                ui.cycler(row, "kind", &KINDS, &mut self.lab.kind);
                let fading_only = self.lab.kind == 2;
                let row = line(ui, &mut left, "From");
                ui.disabled(fading_only, |ui| {
                    ui.cycler(row, "from", &SIDES, &mut self.lab.side);
                });
                // A bounce has its own curve; a fade has none to choose.
                let row = line(ui, &mut left, "Ease");
                ui.disabled(self.lab.kind != 0, |ui| {
                    let mut shown = if self.lab.kind == 1 { 5 } else { self.lab.ease };
                    ui.cycler(row, "ease", &EASES, &mut shown);
                    if self.lab.kind == 0 {
                        self.lab.ease = shown;
                    }
                });
                let mut row = line(ui, &mut left, "Time");
                let figure = format!("{} ms", self.lab.millis());
                ui.hint(row.take_right(8.min(row.width)), &figure);
                ui.slider(row, "time", &mut self.lab.time);
                let [fade, within] = left.take_top(1).columns([Size::Fill(1), Size::Fill(1)]);
                ui.disabled(fading_only, |ui| {
                    ui.toggle(fade, "Fade", &mut self.lab.fade);
                    ui.toggle(within, "In box", &mut self.lab.within);
                });
                left.take_top(1);
                ui.toggle(left.take_top(1), "Repeat", &mut self.lab.repeat);
                left.take_top(1);
                let mut buttons = left.take_top(1);
                let play = ui.button(buttons.take_left(8), "Play").clicked;
                buttons.take_left(1);
                if ui.button(buttons.take_left(18), "Use everywhere").clicked {
                    self.motion = 3;
                    ui.set_theme(self.theme());
                    ui.toast("Menus, drawers and messages now arrive this way");
                }
                // Any change sends the card in again.
                let changed = Lab {
                    plays: before.plays,
                    played_at: before.played_at,
                    repeat: before.repeat,
                    ..self.lab
                } != before;
                if play || changed {
                    self.lab.plays += 1;
                    self.lab.played_at = now;
                    if self.motion == 3 {
                        ui.set_theme(self.theme());
                    }
                }

                // The stage: a card arrives on it by the motion above.
                let stage = ui.panel(right, "Stage");
                let card = stage.centered(18.min(stage.width), 5.min(stage.height));
                let tried = self.lab.motion();
                let accent = theme.accent;
                ui.clipped(stage, |ui| {
                    ui.entering(&format!("card {}", self.lab.plays), tried, card, |ui| {
                        ui.fill(card, accent);
                        let mut face = card.inset_by(2, 1);
                        ui.text(
                            face.take_top(1),
                            "A card",
                            TextStyle::new(theme.on_accent).with_attributes(Cell::BOLD),
                        );
                        ui.text(face.take_top(1), "arrives", TextStyle::new(theme.on_accent));
                    });
                });
                ui.hint(code, &self.lab.code());
                if ui.pressed(Key::Enter) {
                    self.lab.plays += 1;
                    self.lab.played_at = now;
                }
            })
        });
        self.lab_showing = shown.is_some();
    }
}
