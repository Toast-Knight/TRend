//! ExploreMinal's interface, drawn with `trend-ui`.
//!
//! The kit draws the chrome (the menu bar, fields, buttons, rows, the settings and viewer
//! windows, menus, messages) and hears the mouse and the keys. What ExploreMinal encodes
//! itself (icons, previews, big labels, the media and model viewers' pictures) is placed in
//! the kit's layers as cells, so a menu or a window opened over it covers it.
//!
//! [`ExplorerUi::frame`] draws one frame and answers with what the person did, as
//! [`Action`]s for the event loop to carry out.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use trend::text::{TextBackground, TextStyle};
use trend::{Cell, CellEncoder, CellFrame, Color, FitMode, RenderError};
use trend_term::{Key as KitKey, MouseAction};
use trend_ui::{Motion, Motions, Side, TextState, Theme, Ui, width_of};

use crate::bigtext::{Align, BigText};
use crate::commands::ExplorerCommand;
use crate::filesystem::{FileType, IconKind, Volume};
use crate::icons::{IconRenderer, IconTheme, UiIcon};
use crate::input::{Key, Modifiers, Point};
use crate::layout::{ExplorerLayout, LayoutProfile, Rect, UiScale};
use crate::logo::{Logo, LogoKind};
use crate::media::{MediaViewer, ThumbnailManager, ViewerKind};
use crate::model::ModelViewer;
use crate::settings::{
    MotionLevel, SETTING_DESCRIPTIONS, SETTING_GROUPS, SETTING_LABELS, SETTINGS_ROWS, ScaledText,
    group_of, visible_groups,
};
use crate::skin::{Cards, Palette, Rule, Skin, blend};
use crate::state::{ExplorerState, ViewMode};
use crate::view::{FileViewModel, GridMetrics, ListColumns, format_size, kind_label};

/// Smallest toolbar icon (cells) drawn; below it the button shows its glyph.
const MIN_TOOLBAR_ICON: (u16, u16) = (8, 4);

/// The kit's colours and glyphs for ExploreMinal in `skin`, and the motion the Motion setting
/// asks for.
pub fn theme(unicode: bool, motion: MotionLevel, skin: Skin) -> Theme {
    let p = skin.palette();
    let mut theme = Theme {
        background: p.background,
        panel: p.panel,
        text: p.text,
        muted: p.muted,
        border: p.border,
        accent: p.accent,
        on_accent: p.on_accent,
        hover: p.hover,
        focus: p.accent,
        ..Theme::dark()
    }
    .with_motion(match motion {
        MotionLevel::Off => Motions::none(),
        MotionLevel::Gentle => Motions::gentle(),
        MotionLevel::Lively => Motions::lively(),
    });
    if p.square {
        theme.glyphs.top_left = '┌';
        theme.glyphs.top_right = '┐';
        theme.glyphs.bottom_left = '└';
        theme.glyphs.bottom_right = '┘';
    }
    if unicode { theme } else { theme.ascii() }
}

/// Something on the screen that does something when pressed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HitTarget {
    Back,
    Forward,
    Parent,
    Refresh,
    Address,
    Search,
    Home,
    Navigation(usize),
    Entry(usize),
    GridView,
    ListView,
    Settings,
    Setting(usize),
    /// A settings row's ‹ or › arrow: step that row by -1 or +1.
    SettingStep(usize, i8),
    /// One of a setting's choices in the details pane.
    SettingChoice(usize, usize),
    /// The settings panel itself (clicks there do not close it).
    SettingsPanel,
    /// A settings section or row's name: select that row, changing nothing.
    SettingFocus(usize),
    /// An open menu (clicks there reach nothing underneath).
    MenuArea,
    CloseSettings,
    ViewerClose,
    ViewerPlayPause,
    ViewerSeekBack,
    ViewerSeekForward,
    ViewerSeekTo(u16, u16),
    ViewerPhotoFit,
    ViewerPhotoZoomOut,
    ViewerPhotoZoomIn,
    ViewerPhotoReset,
    /// The previous (`-1`) or next (`1`) picture or video in the folder.
    ViewerStep(i8),
    ViewerModelSpin,
    ViewerModelMode,
    ViewerModelShading,
    ViewerModelUp,
    /// Zoom in (+1) or out (-1).
    ViewerModelZoom(i8),
    ViewerModelReset,
    /// Brighter (+1) or darker (-1); clicking the button brightens, cycling back from the top.
    ViewerModelLight(i8),
    /// Show or hide the options panel.
    ViewerModelOptions,
    /// The options panel background (clicks there do nothing).
    ViewerModelPanel,
    /// An option row: select it and step to its next choice.
    ViewerModelOption(usize),
    /// An option's ‹ or › arrow.
    ViewerModelOptionStep(usize, i8),
}

/// What the person did this frame, for the event loop to carry out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Something was clicked.
    Hit(HitTarget),
    /// An entry was double-clicked: select it and open it.
    Open(usize),
    /// A key no part of the interface used.
    Key(Key, Modifiers),
    /// A command from a menu or a key hint.
    Command(ExplorerCommand),
    /// Go to this folder: a typed path, or a part of the path pressed.
    GoTo(PathBuf),
    /// The address field was left without going anywhere.
    CancelAddress,
    /// The search box now holds this.
    Search(String),
    /// Enter in the search box.
    SearchDone,
    /// The search box took the keyboard (after Ctrl+F).
    SearchFocused,
    /// Open this entry with the system's application for it.
    OpenWithSystem(usize),
    /// Put this text on the clipboard.
    Copy(String),
    /// Scroll the text viewer by this many lines.
    ScrollText(isize),
    /// Read the folders in this folder for the path's list (see [`ExplorerUi::show_folders`]).
    ListFolders(PathBuf),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct HitRegion {
    rect: Rect,
    target: HitTarget,
}

/// A window of words over everything: the keys, about, an entry's properties.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Note {
    Keys,
    About,
    Properties(usize),
}

#[derive(Debug)]
pub struct ExplorerUi {
    icons: IconRenderer,
    thumbnails: ThumbnailManager,
    media_viewer: MediaViewer,
    model_viewer: ModelViewer,
    text_path: Option<PathBuf>,
    text_lines: Vec<String>,
    text_error: Option<String>,
    hits: Vec<HitRegion>,
    big: BigText,
    unicode: bool,
    /// The address field while a path is being typed.
    address: TextState,
    editing_address: bool,
    search: TextState,
    /// The folder shown last frame, and how many folders have been shown: a new one arrives
    /// with its motion.
    folder: PathBuf,
    folders: u64,
    /// Whether developer options are on (the pixel view is one).
    developer: bool,
    /// The menu that is open, and the item the keys are on.
    menu_open: Option<usize>,
    menu_item: usize,
    /// Whether the settings and viewer windows were open last frame.
    settings_open: bool,
    viewer_open: bool,
    /// Where a drag over the model or a photo was last frame, in cells.
    drag: Option<(f32, f32)>,
    /// Whether the pointer moved since it went down on the picture (a drag, not a click).
    dragged: bool,
    note: Option<Note>,
    logo: Logo,
    /// This frame's colours and touches, from the Theme setting.
    p: Palette,
    /// The list dropped from the path, while it is open.
    crumb_menu: Option<CrumbMenu>,
    search_focused: bool,
}

impl ExplorerUi {
    /// How boxes' corners are drawn in this look, on this terminal.
    fn corners(&self) -> Corners {
        if !self.unicode {
            Corners::Ascii
        } else if self.p.square {
            Corners::Square
        } else {
            Corners::Round
        }
    }

    pub fn new(unicode: bool) -> Self {
        Self {
            icons: IconRenderer::default(),
            thumbnails: ThumbnailManager::default(),
            media_viewer: MediaViewer::default(),
            model_viewer: if cfg!(test) {
                ModelViewer::default()
            } else {
                ModelViewer::with_saved_settings()
            },
            text_path: None,
            text_lines: Vec::new(),
            text_error: None,
            hits: Vec::with_capacity(128),
            big: BigText::default(),
            unicode,
            address: TextState::default(),
            editing_address: false,
            search: TextState::default(),
            folder: PathBuf::new(),
            folders: 0,
            developer: false,
            menu_open: None,
            menu_item: 0,
            settings_open: false,
            viewer_open: false,
            drag: None,
            dragged: false,
            note: None,
            logo: Logo::default(),
            p: Skin::Dark.palette(),
            crumb_menu: None,
            search_focused: false,
        }
    }

    /// Draws one frame of the whole interface on `ui` and says what the person did.
    pub fn frame<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        state: &ExplorerState,
        volumes: &[Volume],
    ) -> Vec<Action> {
        let p = self.p;
        let mut actions = Vec::new();
        self.hits.clear();
        self.p = state.settings.skin.palette();
        self.thumbnails.set_context(&state.current_directory);
        self.icons.configure(
            state.settings.sampling,
            state.settings.dithering,
            state.settings.cell_style,
        );
        self.icons.set_family(self.p.icons);
        self.developer = state.settings.developer;
        // Scaled text needs the sextant glyphs, so only on Unicode terminals.
        self.big.set_mode(if self.unicode {
            state.settings.scaled_text
        } else {
            ScaledText::Off
        });
        if self.folder != state.current_directory {
            self.folder = state.current_directory.clone();
            self.folders = self.folders.wrapping_add(1);
        }
        let area = ui.area();
        ui.fill(area, p.background);
        if area.width >= 4 && area.height >= 3 {
            let menu_rows = menu_rows(self.big.mode(), area.width, area.height);
            let layout = layout_under_menu(area, menu_rows);
            if let Err(error) = self.draw_main(ui, layout, state, volumes, &mut actions) {
                ui.text(
                    layout.content,
                    &error.to_string(),
                    TextStyle::new(p.warning),
                );
            }
            let bar = Rect::new(0, 0, area.width, menu_rows);
            self.menu_bar(ui, bar, state, &mut actions);
            if state.viewer.is_some() {
                self.viewer(ui, state, &mut actions);
            } else if self.viewer_open {
                self.viewer_open = false;
                self.drag = None;
            }
            if state.settings_panel.is_some() {
                self.settings(ui, state, &mut actions);
            } else {
                self.settings_open = false;
            }
            self.notes(ui, state, &mut actions);
            // An open menu is drawn last, over everything.
            self.menu_drop(ui, bar, state, &mut actions);
        }
        // Keys nothing above used are the app's.
        while let Some(press) = ui.take_key_anywhere(|_| true) {
            if let Some((key, modifiers)) = app_key(&press) {
                actions.push(Action::Key(key, modifiers));
            }
        }
        actions
    }

    fn draw_main<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        layout: ExplorerLayout,
        state: &ExplorerState,
        volumes: &[Volume],
        actions: &mut Vec<Action>,
    ) -> Result<(), RenderError> {
        self.toolbar(ui, layout, state, actions)?;
        self.navigation(ui, layout, volumes, state, actions)?;
        self.content(ui, layout, state, actions)?;
        self.status_bar(ui, layout, state, actions);
        Ok(())
    }

    /// How many rows the menu bar takes on a terminal `width` by `height` cells.
    pub fn menu_height(&self, width: u16, height: u16) -> u16 {
        menu_rows(self.big.mode(), width, height)
    }

    /// The target at a cell, as last drawn.
    pub fn hit_test(&self, point: Point) -> Option<HitTarget> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.rect.contains(point.x, point.y))
            .map(|hit| hit.target)
    }

    pub fn toggle_viewer_playback(&mut self) {
        self.media_viewer.toggle_playback();
    }

    pub fn seek_viewer(&mut self, seconds: i64) {
        self.media_viewer.seek_by(seconds);
    }

    pub fn seek_viewer_to_fraction(&mut self, numerator: u16, denominator: u16) {
        self.media_viewer.seek_to_fraction(numerator, denominator);
    }

    pub fn seek_viewer_to_start(&mut self) {
        self.media_viewer.seek_to(std::time::Duration::ZERO);
    }

    pub fn seek_viewer_to_end(&mut self) {
        if let Some(duration) = self.media_viewer.info().and_then(|info| info.duration) {
            self.media_viewer
                .seek_to(duration.saturating_sub(std::time::Duration::from_millis(1)));
        }
    }

    pub fn adjust_viewer_volume(&mut self, delta: i16) {
        self.media_viewer.adjust_volume(delta);
    }

    pub fn viewer_is_static_image(&self) -> bool {
        self.media_viewer.is_static_image()
    }

    pub fn viewer_has_external_audio(&self) -> bool {
        self.media_viewer.has_external_audio()
    }

    pub fn cycle_photo_fit(&mut self) {
        self.media_viewer.cycle_photo_fit();
    }

    pub fn zoom_photo(&mut self, delta: i16) {
        self.media_viewer.zoom_photo(delta);
    }

    pub fn pan_photo(&mut self, delta_x: i32, delta_y: i32) {
        self.media_viewer.pan_photo(delta_x, delta_y);
    }

    pub fn reset_photo_view(&mut self) {
        self.media_viewer.reset_photo_view();
    }

    /// Starts (`Some`) or stops (`None`) feeding the pixel host from the media viewer.
    pub fn set_pixel_sink(&mut self, sink: Option<crate::pixel_host::PixelSink>) {
        self.media_viewer.set_pixel_sink(sink);
    }

    pub const fn pixel_view_active(&self) -> bool {
        self.media_viewer.pixel_view_active()
    }

    /// The 3D model viewer, for its controls.
    pub fn model_viewer(&mut self) -> &mut ModelViewer {
        &mut self.model_viewer
    }

    pub fn close_viewer(&mut self) {
        self.media_viewer.close();
        self.model_viewer.close();
        self.text_path = None;
        self.text_lines.clear();
        self.text_error = None;
    }

    /// Shows the keys window.
    pub fn show_keys(&mut self) {
        self.note = Some(Note::Keys);
    }

    /// Shows an entry's properties.
    pub fn show_properties(&mut self, index: usize) {
        self.note = Some(Note::Properties(index));
    }

    fn hit(&mut self, rect: Rect, target: HitTarget) {
        self.hits.push(HitRegion { rect, target });
    }

    /// `text` big in `rect` when scaled text is on and there is room; else nothing, and
    /// `false`.
    fn big_label<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        rect: Rect,
        text: &str,
        foreground: Color,
        background: Color,
        align: Align,
    ) -> bool {
        match self
            .big
            .cells(rect.width, rect.height, text, foreground, background, align)
        {
            Some(cells) => {
                place(ui, rect.x, rect.y, cells);
                true
            }
            None => false,
        }
    }
}

/// How many rows the menu bar takes: three, with large text, on a large terminal; else one.
/// `mode` is the scaled text in use (off on terminals without Unicode).
pub fn menu_rows(mode: ScaledText, width: u16, height: u16) -> u16 {
    if mode != ScaledText::Off && UiScale::for_terminal(width, height).quarters() >= 6 {
        BigText::min_rows().max(3)
    } else {
        1
    }
}

/// ExploreMinal's layout under the menu bar, `rows` tall.
fn layout_under_menu(area: Rect, rows: u16) -> ExplorerLayout {
    let mut layout = ExplorerLayout::calculate(area.width, area.height.saturating_sub(rows));
    let down = |rect: Rect| Rect {
        y: rect.y.saturating_add(rows),
        ..rect
    };
    layout.viewport = down(layout.viewport);
    layout.toolbar = down(layout.toolbar);
    layout.navigation = layout.navigation.map(down);
    layout.breadcrumb = down(layout.breadcrumb);
    layout.content = down(layout.content);
    layout.status = down(layout.status);
    layout
}

/// A key press as ExploreMinal's own keys, for the handlers that act on them.
pub fn app_key(press: &trend_ui::KeyPress) -> Option<(Key, Modifiers)> {
    let modifiers = Modifiers {
        shift: press.modifiers.shift,
        control: press.modifiers.control,
        alt: press.modifiers.alt,
        super_key: false,
    };
    let key = match press.key {
        KitKey::Char(_) => Key::Character(press.typed().unwrap_or(match press.key {
            KitKey::Char(letter) => letter,
            _ => ' ',
        })),
        KitKey::Enter => Key::Enter,
        KitKey::Esc => Key::Escape,
        KitKey::Tab => Key::Tab,
        KitKey::Backspace => Key::Backspace,
        KitKey::Left => Key::Left,
        KitKey::Right => Key::Right,
        KitKey::Up => Key::Up,
        KitKey::Down => Key::Down,
        KitKey::Home => Key::Home,
        KitKey::End => Key::End,
        KitKey::PageUp => Key::PageUp,
        KitKey::PageDown => Key::PageDown,
        KitKey::Delete => Key::Delete,
        KitKey::Function(number) => Key::Function(number),
        _ => return None,
    };
    Some((key, modifiers))
}

// ---------------------------------------------------------------------------------------------
// Drawing helpers.

/// Cells ExploreMinal made itself, at a cell.
fn place<E: CellEncoder>(ui: &mut Ui<'_, E>, x: u16, y: u16, cells: &CellFrame) {
    ui.cells(i32::from(x), i32::from(y), cells);
}

/// Cells cut to `clip`.
fn place_clipped<E: CellEncoder>(
    ui: &mut Ui<'_, E>,
    x: u16,
    y: u16,
    cells: &CellFrame,
    clip: Rect,
) {
    ui.clipped(clip, |ui| place(ui, x, y, cells));
}

/// A row of `rect` filled with `background` and `value` written on it.
fn write<E: CellEncoder>(
    ui: &mut Ui<'_, E>,
    rect: Rect,
    value: &str,
    foreground: Color,
    background: Color,
) {
    if rect.is_empty() {
        return;
    }
    ui.fill(rect, background);
    ui.text(rect, value, TextStyle::new(foreground));
}

/// Text on whatever is there.
fn ink<E: CellEncoder>(ui: &mut Ui<'_, E>, rect: Rect, value: &str, foreground: Color) {
    if !rect.is_empty() {
        ui.text(rect, value, TextStyle::new(foreground));
    }
}

/// Text on a colour of its own, without filling the rest of the row.
fn on<E: CellEncoder>(
    ui: &mut Ui<'_, E>,
    x: u16,
    y: u16,
    value: &str,
    foreground: Color,
    background: Color,
) {
    ui.text_at(
        i32::from(x),
        i32::from(y),
        value,
        TextStyle::new(foreground).with_background(TextBackground::Color(background)),
    );
}

/// A time as minutes and seconds, or hours, minutes and seconds when long.
fn clock(time: std::time::Duration) -> String {
    let seconds = time.as_secs();
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

/// How a box's corners are drawn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Corners {
    Round,
    Square,
    /// For terminals without box-drawing characters.
    Ascii,
}

impl Corners {
    /// The four corners (top left, top right, bottom left, bottom right), then the line
    /// across and the line down.
    const fn glyphs(self) -> ([char; 4], char, char) {
        match self {
            Self::Round => (['╭', '╮', '╰', '╯'], '─', '│'),
            Self::Square => (['┌', '┐', '└', '┘'], '─', '│'),
            Self::Ascii => (['+', '+', '+', '+'], '-', '|'),
        }
    }
}

/// The corners of a box again in a brighter `color`, each with a stub of its two lines: the
/// brackets round a target.
fn brackets<E: CellEncoder>(ui: &mut Ui<'_, E>, rect: Rect, color: Color, corners: Corners) {
    if rect.width < 6 || rect.height < 3 {
        return;
    }
    let (corner, across, _) = corners.glyphs();
    let style = TextStyle::new(color);
    let (top, bottom) = (i32::from(rect.y), i32::from(rect.bottom() - 1));
    let (left, right) = (i32::from(rect.x), i32::from(rect.right() - 1));
    for (row, start, end) in [(top, corner[0], corner[1]), (bottom, corner[2], corner[3])] {
        ui.text_at(left, row, &format!("{start}{across}"), style);
        ui.text_at(right - 1, row, &format!("{across}{end}"), style);
    }
}

/// A box's edge in `color`.
fn border<E: CellEncoder>(ui: &mut Ui<'_, E>, rect: Rect, color: Color, corners: Corners) {
    if rect.width < 2 || rect.height < 2 {
        return;
    }
    let (corners, across, down) = corners.glyphs();
    let style = TextStyle::new(color);
    let line: String = std::iter::repeat_n(across, usize::from(rect.width - 2)).collect();
    let (top, bottom) = (i32::from(rect.y), i32::from(rect.bottom() - 1));
    let (left, right) = (i32::from(rect.x), i32::from(rect.right() - 1));
    ui.text_at(
        left,
        top,
        &format!("{}{line}{}", corners[0], corners[1]),
        style,
    );
    ui.text_at(
        left,
        bottom,
        &format!("{}{line}{}", corners[2], corners[3]),
        style,
    );
    let mut one = [0; 4];
    let side = down.encode_utf8(&mut one);
    for row in rect.y + 1..rect.bottom() - 1 {
        ui.text_at(left, i32::from(row), side, style);
        ui.text_at(right, i32::from(row), side, style);
    }
}

/// Dots over a page, heavier towards its edges. Each row is written as runs of one weight, so
/// a page costs a handful of pieces of text a row and not one a dot.
fn halftone<E: CellEncoder>(ui: &mut Ui<'_, E>, p: Palette, area: Rect, unicode: bool) {
    let dot = if unicode { '·' } else { '.' };
    for row in 0..area.height {
        let mut run = String::new();
        let (mut start, mut weight) = (0_u16, 0_u8);
        for column in 0..=area.width {
            let level = if column < area.width {
                p.halftone_at(column, row, area.width, area.height)
            } else {
                0
            };
            // A run ends where the next dot is of another weight, or at the end of the row.
            if level != 0 && level != weight || column == area.width {
                if weight != 0 {
                    ui.text_at(
                        i32::from(area.x + start),
                        i32::from(area.y + row),
                        run.trim_end(),
                        TextStyle::new(p.halftone_color(weight)),
                    );
                }
                run.clear();
                start = column;
                weight = level;
            }
            if weight != 0 {
                run.push(if level != 0 { dot } else { ' ' });
            }
        }
    }
}

/// The line under the toolbar: from one colour into another, fading out to the right, or a
/// groove. With `glint` (the interface's time) a light runs along it every few seconds.
fn draw_toolbar_line<E: CellEncoder>(
    ui: &mut Ui<'_, E>,
    p: Palette,
    ground: Color,
    y: u16,
    width: u16,
    glint: Option<f32>,
) {
    let (from, to) = match p.rule {
        Rule::Glint(from, to) => (from, to),
        Rule::Etched => {
            // A dark line with a light one under it.
            let line: String = "▁".repeat(usize::from(width));
            let (light, shadow) = p.edges();
            ui.text_at(
                0,
                i32::from(y),
                &line,
                TextStyle::new(shadow).with_background(TextBackground::Color(light)),
            );
            return;
        }
    };
    let wide = f32::from(width.max(1));
    let at = glint.map(|time| (time % 7.0) / 7.0 * (wide + 40.0) - 20.0);
    for column in 0..width {
        let along = f32::from(column) / wide;
        let mut color = blend(from, to, f32::from(column) / (wide - 1.0).max(1.0));
        // Fades into the toolbar over its last half.
        let fade = ((along - 0.45) / 0.55).clamp(0.0, 1.0);
        color = blend(color, ground, fade * 0.92);
        if let Some(at) = at {
            let near = (1.0 - (f32::from(column) - at).abs() / 10.0).clamp(0.0, 1.0);
            color = blend(
                color,
                Color::rgb(255, 250, 225),
                near * 0.85 * (1.0 - fade * 0.5),
            );
        }
        ui.text_at(
            i32::from(column),
            i32::from(y),
            "▀",
            TextStyle::new(color).with_background(TextBackground::Color(ground)),
        );
    }
}

/// A window's title bar over the top edge of its frame, when the look has one: from one colour
/// to another across, with the title in bold.
fn title_bar<E: CellEncoder>(ui: &mut Ui<'_, E>, p: Palette, inside: Rect, title: &str) {
    let Some((from, to, ink_color)) = p.title else {
        return;
    };
    if inside.y == 0 {
        return;
    }
    let bar = Rect::new(
        inside.x.saturating_sub(1),
        inside.y - 1,
        inside.width + 2,
        1,
    );
    let wide = f32::from(bar.width.max(2) - 1);
    for column in 0..bar.width {
        ui.fill(
            Rect::new(bar.x + column, bar.y, 1, 1),
            blend(from, to, f32::from(column) / wide),
        );
    }
    let style = TextStyle::new(ink_color).with_attributes(Cell::BOLD);
    ui.text(bar.inset_by(1, 0), title.trim(), style);
}

/// A 1998-style raised (or sunken) edge round `inner`, drawn as thin lines in the cells around
/// it: light above and to the left, shadow below and to the right (the other way round when
/// sunken).
fn edge_around<E: CellEncoder>(ui: &mut Ui<'_, E>, p: Palette, inner: Rect, raised: bool) {
    let (light, shadow) = p.edges();
    let (first, second) = if raised {
        (light, shadow)
    } else {
        (shadow, light)
    };
    let across = |glyph: &str| glyph.repeat(usize::from(inner.width));
    if inner.y > 0 {
        ui.text_at(
            i32::from(inner.x),
            i32::from(inner.y) - 1,
            &across("▁"),
            TextStyle::new(first),
        );
    }
    ui.text_at(
        i32::from(inner.x),
        i32::from(inner.bottom()),
        &across("▔"),
        TextStyle::new(second),
    );
    for row in inner.y..inner.bottom() {
        if inner.x > 0 {
            ui.text_at(
                i32::from(inner.x) - 1,
                i32::from(row),
                "▕",
                TextStyle::new(first),
            );
        }
        ui.text_at(
            i32::from(inner.right()),
            i32::from(row),
            "▏",
            TextStyle::new(second),
        );
    }
}

fn group_thousands(value: usize) -> String {
    let digits = value.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

fn load_text_lines(path: &Path, lines: &mut Vec<String>) -> Result<(), String> {
    const LIMIT: u64 = 2 * 1024 * 1024;
    let metadata = fs::metadata(path).map_err(|error| error.to_string())?;
    if metadata.len() > LIMIT {
        return Err("Text file is larger than the 2 MB integrated viewer limit".into());
    }
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    let value = String::from_utf8_lossy(&bytes);
    lines.extend(value.lines().map(|line| line.replace('\t', "    ")));
    Ok(())
}

fn format_modified(modified: Option<SystemTime>) -> String {
    let Some(modified) = modified else {
        return "-".into();
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let timestamp = modified
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let days = now.saturating_sub(timestamp) / 86_400;
    match days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        _ => format!("{days} days ago"),
    }
}

/// The folders a path is in, from the top, with the names to show for them.
fn path_parts(path: &Path) -> Vec<(String, PathBuf)> {
    let mut parts: Vec<(String, PathBuf)> = path
        .ancestors()
        .map(|folder| {
            let name = folder.file_name().map_or_else(
                || folder.display().to_string(),
                |name| name.to_string_lossy().into_owned(),
            );
            (name, folder.to_path_buf())
        })
        .filter(|(name, _)| !name.is_empty())
        .collect();
    parts.reverse();
    parts
}

fn empty_state<E: CellEncoder>(ui: &mut Ui<'_, E>, p: Palette, area: Rect, query: &str) {
    if area.is_empty() {
        return;
    }
    let message = if query.is_empty() {
        "This folder is empty"
    } else {
        "No matching items"
    };
    ui.text_aligned(
        area.row(area.height / 2),
        message,
        TextStyle::new(p.muted),
        trend_ui::Align::Center,
    );
}

fn scaled_rows(big: &BigText, rows: u16) -> u16 {
    if big.mode() == ScaledText::Off || rows < BigText::min_rows() {
        1
    } else {
        rows
    }
}

// ---------------------------------------------------------------------------------------------
// The menu bar: its titles, and the menu that drops from one. Both grow with the terminal: on a
// large one, with scaled text on, the bar is three rows tall and its words are drawn large.

const MENU_TITLES: [&str; 4] = ["File", "View", "Go", "Help"];

/// One item of a menu: its words, its shortcut, and what it does. `None` for a line between.
struct MenuItem {
    label: String,
    keys: &'static str,
    action: Option<MenuAction>,
}

#[derive(Clone, Copy)]
enum MenuAction {
    Command(ExplorerCommand),
    OpenWithSystem,
    CopyPath,
    Properties,
    Settings,
    Quit,
    Step(usize, i8),
    Keys,
    About,
}

impl MenuItem {
    fn new(label: impl Into<String>, keys: &'static str, action: MenuAction) -> Self {
        Self {
            label: label.into(),
            keys,
            action: Some(action),
        }
    }

    fn line() -> Self {
        Self {
            label: String::new(),
            keys: "",
            action: None,
        }
    }
}

/// The items of menu `menu`, with ticks and current values filled in.
fn menu_items(menu: usize, state: &ExplorerState, unicode: bool) -> Vec<MenuItem> {
    let settings = &state.settings;
    let (tick, none) = if unicode {
        ("✓ ", "  ")
    } else {
        ("* ", "  ")
    };
    let mark = |on: bool| if on { tick } else { none };
    match menu {
        0 => vec![
            MenuItem::new(
                "Open",
                "Enter",
                MenuAction::Command(ExplorerCommand::Activate),
            ),
            MenuItem::new("Open in system app", "", MenuAction::OpenWithSystem),
            MenuItem::new("Copy path", "", MenuAction::CopyPath),
            MenuItem::new("Properties", "", MenuAction::Properties),
            MenuItem::line(),
            MenuItem::new("Settings", "Ctrl+,", MenuAction::Settings),
            MenuItem::line(),
            MenuItem::new("Quit", "Ctrl+Q", MenuAction::Quit),
        ],
        1 => vec![
            MenuItem::new(
                format!("{}Grid", mark(state.view_mode == ViewMode::Grid)),
                "Ctrl+1",
                MenuAction::Command(ExplorerCommand::SetView(ViewMode::Grid)),
            ),
            MenuItem::new(
                format!("{}List", mark(state.view_mode == ViewMode::List)),
                "Ctrl+2",
                MenuAction::Command(ExplorerCommand::SetView(ViewMode::List)),
            ),
            MenuItem::line(),
            MenuItem::new(
                format!("{}Thumbnails", mark(settings.thumbnails)),
                "",
                MenuAction::Step(1, 1),
            ),
            MenuItem::new(format!("{}Bigger cards", none), "", MenuAction::Step(2, 1)),
            MenuItem::new(
                format!("{}Smaller cards", none),
                "",
                MenuAction::Step(2, -1),
            ),
            MenuItem::line(),
            MenuItem::new(
                format!("{}Theme: {}", none, settings.skin.label()),
                "",
                MenuAction::Step(13, 1),
            ),
            MenuItem::new(
                format!("{}Motion: {}", none, settings.motion.label()),
                "",
                MenuAction::Step(12, 1),
            ),
        ],
        2 => vec![
            MenuItem::new(
                "Back",
                "Alt+Left",
                MenuAction::Command(ExplorerCommand::Back),
            ),
            MenuItem::new(
                "Forward",
                "Alt+Right",
                MenuAction::Command(ExplorerCommand::Forward),
            ),
            MenuItem::new(
                "Up a folder",
                "Alt+Up",
                MenuAction::Command(ExplorerCommand::Parent),
            ),
            MenuItem::new("Home", "", MenuAction::Command(ExplorerCommand::Home)),
            MenuItem::line(),
            MenuItem::new(
                "Go to a path",
                "Ctrl+L",
                MenuAction::Command(ExplorerCommand::FocusAddress),
            ),
            MenuItem::new(
                "Search",
                "Ctrl+F",
                MenuAction::Command(ExplorerCommand::FocusSearch),
            ),
            MenuItem::new(
                "Refresh",
                "F5",
                MenuAction::Command(ExplorerCommand::Refresh),
            ),
        ],
        _ => vec![
            MenuItem::new("Keys", "", MenuAction::Keys),
            MenuItem::new("About ExploreMinal", "", MenuAction::About),
        ],
    }
}

impl ExplorerUi {
    /// Where each title of the menu bar is.
    fn menu_titles(bar: Rect) -> Vec<Rect> {
        let mut left = bar;
        left.take_left(1.min(left.width));
        MENU_TITLES
            .iter()
            .map(|title| {
                let rect = left.take_left((line_width(title, bar.height) + 2).min(left.width));
                left.take_left(1.min(left.width));
                rect
            })
            .collect()
    }

    /// The bar and its titles. A click on a title opens its menu, or closes it if open; with
    /// one open, moving over another title opens that one. F10 opens the first.
    fn menu_bar<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        bar: Rect,
        _state: &ExplorerState,
        _actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        ui.fill(bar, p.menu_bar);
        if ui
            .take_key(|press| press.key == KitKey::Function(10))
            .is_some()
        {
            self.menu_open = if self.menu_open.is_some() {
                None
            } else {
                Some(0)
            };
            self.menu_item = 0;
        }
        for (menu, rect) in Self::menu_titles(bar).into_iter().enumerate() {
            if rect.is_empty() {
                continue;
            }
            let open = self.menu_open == Some(menu);
            let hovered = ui.hovered(rect);
            if hovered && self.menu_open.is_some() && !open {
                self.menu_open = Some(menu);
                self.menu_item = 0;
            }
            if ui.clicked(rect) {
                self.menu_open = if open { None } else { Some(menu) };
                self.menu_item = 0;
            }
            let open = self.menu_open == Some(menu);
            let (fill, text) = if open {
                (p.selected, p.selected_text)
            } else if hovered {
                (p.hover, p.text)
            } else {
                (p.menu_bar, p.text)
            };
            ui.fill(rect, fill);
            self.line(ui, rect, MENU_TITLES[menu], text, fill, Align::Center);
            self.hit(rect, HitTarget::MenuArea);
        }
    }

    /// The open menu, over everything else. Items are as tall as the bar; a click, or Enter,
    /// chooses one. A click elsewhere, or Esc, closes it.
    fn menu_drop<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        bar: Rect,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let Some(menu) = self.menu_open else {
            return;
        };
        let p = self.p;
        let area = ui.area();
        let tall = bar.height;
        // The large pixel font has no tick, so large menus mark with a star.
        let items = menu_items(menu, state, self.unicode && tall == 1);
        let labels = items
            .iter()
            .map(|item| line_width(&item.label, tall))
            .max()
            .unwrap_or(8);
        let keys = items
            .iter()
            .map(|item| width_of(item.keys) as u16)
            .max()
            .unwrap_or(0);
        let width = (labels + keys + 6).min(area.width);
        let height: u16 = items
            .iter()
            .map(|item| if item.action.is_some() { tall } else { 1 })
            .sum::<u16>()
            + 2;
        let title = Self::menu_titles(bar)[menu];
        let x = title.x.min(area.width.saturating_sub(width));
        let drop = Rect::new(
            x,
            bar.bottom(),
            width,
            height.min(area.height.saturating_sub(bar.bottom())),
        );
        let choosable: Vec<usize> = (0..items.len())
            .filter(|&i| items[i].action.is_some())
            .collect();

        // The keys: Up and Down move, Left and Right go to the next menu, Enter chooses, Esc
        // closes.
        let mut chosen = None;
        while let Some(press) = ui.take_key_anywhere(|press| {
            matches!(
                press.key,
                KitKey::Up
                    | KitKey::Down
                    | KitKey::Left
                    | KitKey::Right
                    | KitKey::Enter
                    | KitKey::Esc
            )
        }) {
            let at = choosable
                .iter()
                .position(|&i| i == self.menu_item)
                .unwrap_or(0);
            match press.key {
                KitKey::Up => self.menu_item = choosable[at.saturating_sub(1)],
                KitKey::Down => self.menu_item = choosable[(at + 1).min(choosable.len() - 1)],
                KitKey::Left | KitKey::Right => {
                    let step = if press.key == KitKey::Left {
                        MENU_TITLES.len() - 1
                    } else {
                        1
                    };
                    self.menu_open = Some((menu + step) % MENU_TITLES.len());
                    self.menu_item = 0;
                    return;
                }
                KitKey::Enter => chosen = Some(choosable[at]),
                _ => {
                    self.menu_open = None;
                    return;
                }
            }
        }

        ui.overlay(drop, false, |ui| {
            ui.fill(drop, p.panel);
            let frame = ui.panel(drop, "");
            let mut rows = frame;
            for (index, item) in items.iter().enumerate() {
                if rows.is_empty() {
                    break;
                }
                let Some(_) = item.action else {
                    let rule = rows.take_top(1);
                    ink(
                        ui,
                        rule,
                        &(if self.unicode { "─" } else { "-" }).repeat(usize::from(rule.width)),
                        p.border,
                    );
                    continue;
                };
                let rect = rows.take_top(tall.min(rows.height));
                let hovered = ui.hovered(rect);
                if hovered {
                    self.menu_item = index;
                }
                let lit = hovered || self.menu_item == index;
                let (fill, text) = if lit {
                    (p.selected, p.selected_text)
                } else {
                    (p.panel, p.text)
                };
                ui.fill(rect, fill);
                let mut words = rect;
                words.take_left(1);
                let shortcut = words.take_right(keys + 1);
                self.line(ui, words, &item.label, text, fill, Align::Left);
                ui.text_aligned(
                    shortcut.row(shortcut.height / 2),
                    item.keys,
                    TextStyle::new(if lit { text } else { p.muted })
                        .with_background(TextBackground::Color(fill)),
                    trend_ui::Align::Left,
                );
                if ui.clicked(rect) {
                    chosen = Some(index);
                }
            }
        });
        self.hit(drop, HitTarget::MenuArea);
        if let Some(index) = chosen {
            self.menu_open = None;
            if let Some(action) = items[index].action {
                self.menu_action(action, state, actions);
            }
        } else if ui.clicked(area) && !ui.clicked(drop) && !ui.clicked(bar) {
            self.menu_open = None;
        }
    }

    fn menu_action(
        &mut self,
        action: MenuAction,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let selected = state.selection.selected;
        let action = match action {
            MenuAction::Command(command) => Some(Action::Command(command)),
            MenuAction::OpenWithSystem => selected.map(Action::OpenWithSystem),
            MenuAction::CopyPath => Some(Action::Copy(
                state
                    .selected_entry()
                    .map_or(&state.current_directory, |entry| &entry.path)
                    .display()
                    .to_string(),
            )),
            MenuAction::Properties => {
                if let Some(index) = selected {
                    self.note = Some(Note::Properties(index));
                }
                None
            }
            MenuAction::Settings => Some(Action::Hit(HitTarget::Settings)),
            MenuAction::Quit => Some(Action::Command(ExplorerCommand::Quit)),
            MenuAction::Step(row, step) => Some(Action::Hit(HitTarget::SettingStep(row, step))),
            MenuAction::Keys => {
                self.note = Some(Note::Keys);
                None
            }
            MenuAction::About => {
                self.note = Some(Note::About);
                None
            }
        };
        actions.extend(action);
    }
}

// ---------------------------------------------------------------------------------------------
// The toolbar: buttons, the address, the search box, the logo.

impl ExplorerUi {
    fn toolbar<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        layout: ExplorerLayout,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) -> Result<(), RenderError> {
        let p = self.p;
        let bar = layout.toolbar;
        if bar.is_empty() {
            return Ok(());
        }
        // Row by row: a glossy look steps from light to deep halfway down.
        let rows = p.toolbar_rows(bar.height);
        for (row, &color) in rows.iter().enumerate() {
            ui.fill(bar.row(row as u16), color);
        }
        let unicode = self.unicode;
        let buttons = [
            (
                Some(UiIcon::Back),
                if unicode { '←' } else { '<' },
                HitTarget::Back,
                "Back (Alt+Left)",
                state.history.can_go_back(),
            ),
            (
                Some(UiIcon::Forward),
                if unicode { '→' } else { '>' },
                HitTarget::Forward,
                "Forward (Alt+Right)",
                state.history.can_go_forward(),
            ),
            (
                Some(UiIcon::Up),
                if unicode { '↑' } else { '^' },
                HitTarget::Parent,
                "Up a folder (Alt+Up)",
                state.current_directory.parent().is_some(),
            ),
            (
                Some(UiIcon::Refresh),
                if unicode { '↻' } else { 'R' },
                HitTarget::Refresh,
                "Refresh (F5)",
                true,
            ),
            (
                Some(UiIcon::Settings),
                '*',
                HitTarget::Settings,
                "Settings (Ctrl+,)",
                true,
            ),
        ];
        let scale = layout.scale;
        let control_height = bar
            .height
            .min(ExplorerLayout::toolbar_controls(layout.profile, scale));
        // Icons are twice as wide as tall in cells, which is square on screen. A look with
        // edges needs a column each side of the icon for them, so its buttons are one wider;
        // without that the icon fell below its smallest size and only a small glyph showed.
        let button_width: u16 = if layout.profile == LayoutProfile::Minimal {
            3
        } else {
            control_height * 2 + if p.bevels { 2 } else { 1 }
        };
        let control_y = bar.y + bar.height.saturating_sub(control_height) / 2;
        let input_y = bar.y + bar.height.saturating_sub(1) / 2;
        for (index, (icon, glyph, target, tip, enabled)) in buttons.into_iter().enumerate() {
            let x = index as u16 * button_width;
            let rect = Rect::new(
                x,
                control_y,
                button_width.min(bar.width.saturating_sub(x)),
                control_height,
            );
            if rect.is_empty() {
                break;
            }
            let hovered = enabled && ui.hovered(rect);
            let held = hovered && ui.pressed_in(rect);
            if p.bevels {
                // A flat button that stands out when the pointer is over it, and sinks when
                // pressed, as on a 1998 toolbar.
                if hovered {
                    let inner = Rect::new(
                        rect.x + 1,
                        rect.y,
                        rect.width.saturating_sub(2),
                        rect.height,
                    );
                    edge_around(ui, p, inner, !held);
                }
            } else if held || hovered {
                ui.fill(rect, if held { p.selected } else { p.hover });
            }
            // Icons grow with the scale but are never drawn below their minimum size, where
            // they would lose their shape; a smaller button shows its glyph instead. With
            // edges they leave a column each side for them.
            let spare = if p.bevels { 2 } else { 1 };
            let icon_width = rect.width.saturating_sub(spare).min(rect.height * 2);
            let fade = if enabled { 1.0 } else { 0.35 };
            if let Some(icon) = icon
                && icon_width >= MIN_TOOLBAR_ICON.0
                && rect.height >= MIN_TOOLBAR_ICON.1
            {
                let x = rect.x + (rect.width - icon_width) / 2;
                // On Unicode terminals drawn hard edged in sextants, so they stay sharp.
                let crisp = if unicode {
                    self.logo
                        .icon(icon, p.icons, icon_width, rect.height, Some(p.button_ink))
                } else {
                    None
                };
                match crisp {
                    Some(cells) => ui.faded(fade, |ui| place(ui, x, rect.y, cells)),
                    None => {
                        let rendered =
                            self.icons
                                .render_ui(icon, IconTheme::Dark, icon_width, rect.height)?;
                        ui.faded(fade, |ui| place(ui, x, rect.y, rendered));
                    }
                }
            } else {
                let mut one = [0; 4];
                ui.faded(fade, |ui| {
                    ui.text_aligned(
                        rect.row(rect.height / 2),
                        glyph.encode_utf8(&mut one),
                        TextStyle::new(p.text),
                        trend_ui::Align::Center,
                    );
                });
            }
            self.hit(rect, target);
            if enabled && ui.clicked(rect) {
                actions.push(Action::Hit(target));
            }
            ui.tooltip(rect, tip);
        }

        // The fields, the logo at the right, and the line under them.
        let fields_x = button_width
            .saturating_mul(buttons.len() as u16)
            .saturating_add(1)
            .min(bar.width);
        let room = bar.right().saturating_sub(fields_x + 1);
        let logo_rows = control_height.min(8);
        // The logo may take what the fields leave: they want 64 cells beside it.
        let logo_room = room.saturating_sub(2 + 64);
        let logo = if !unicode || logo_rows < 2 {
            None
        } else if Logo::width(LogoKind::Full, logo_rows, logo_room) <= logo_room {
            Some(LogoKind::Full)
        } else if room >= Logo::width(LogoKind::Mark, logo_rows, 0) + 2 + 44 {
            Some(LogoKind::Mark)
        } else {
            None
        };
        let logo_width = logo.map_or(0, |kind| Logo::width(kind, logo_rows, logo_room) + 2);
        let end = bar.right().saturating_sub(1 + logo_width);
        let room = end.saturating_sub(fields_x);
        let search_width = if layout.profile != LayoutProfile::Minimal && room >= 40 {
            (room / 4).clamp(16, 30)
        } else {
            0
        };
        // Boxed fields three rows tall where the toolbar has the rows, else one row.
        let (field_y, field_rows) = if control_height >= 3 {
            (control_y + (control_height - 3) / 2, 3)
        } else {
            (input_y, 1.min(bar.height))
        };
        let address = Rect::new(
            fields_x,
            field_y,
            room.saturating_sub(if search_width > 0 {
                search_width + 1
            } else {
                0
            }),
            field_rows,
        );
        self.address(ui, address, state, actions);
        if search_width > 0 {
            let search = Rect::new(end - search_width, field_y, search_width, field_rows);
            self.search_box(ui, search, state, actions);
        }
        if let Some(kind) = logo {
            let x = bar.right().saturating_sub(logo_width - 1);
            // The prompt's cursor blinks, unless nothing is to move.
            let cursor = state.settings.motion == MotionLevel::Off || ui.time() % 1.1 < 0.6;
            if let Some(cells) = self
                .logo
                .cells(kind, logo_rows, logo_room, cursor, p.name_ink)
            {
                let spot = Rect::new(x, control_y, cells.width(), cells.height());
                place(ui, x, control_y, cells);
                if ui.clicked(spot) {
                    self.note = Some(Note::About);
                }
                ui.tooltip(spot, "About ExploreMinal");
            }
        }
        if layout.profile == LayoutProfile::Full && bar.height >= control_height + 3 && unicode {
            let glint = (state.settings.motion != MotionLevel::Off).then(|| ui.time());
            let line_y = bar.bottom().saturating_sub(2);
            let ground = rows[usize::from(line_y - bar.y)];
            draw_toolbar_line(ui, p, ground, line_y, bar.right(), glint);
        }
        Ok(())
    }

    /// A field's frame: a rounded box three rows tall, or nothing at one row. Returns the row
    /// inside, and whether the pointer is over the field.
    fn field_frame<E: CellEncoder>(
        &self,
        ui: &mut Ui<'_, E>,
        rect: Rect,
        active: bool,
    ) -> (Rect, bool) {
        let p = self.p;
        let hovered = ui.hovered(rect);
        if rect.height < 3 {
            ui.fill(rect, p.input);
            return (rect, hovered);
        }
        let color = if active {
            p.accent
        } else if hovered {
            p.muted
        } else {
            p.border
        };
        let inside = Rect::new(rect.x + 1, rect.y + 1, rect.width.saturating_sub(2), 1);
        ui.fill(inside, p.input);
        if p.bevels {
            // Sunk into the toolbar.
            edge_around(ui, p, inside, false);
        } else {
            border(ui, rect, color, self.corners());
            if p.brackets && !active {
                brackets(ui, rect, p.muted, self.corners());
            }
        }
        (inside, hovered)
    }

    /// The path, as parts to press, in a box. A part goes to its folder, the › after it lists
    /// the folders in it, and … lists the parts that did not fit. A click elsewhere in the box,
    /// or Ctrl+L, turns it into a field to type a path in.
    fn address<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        rect: Rect,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        if rect.width < 6 {
            return;
        }
        self.hit(rect, HitTarget::Address);
        let editing = state.address_input.is_some();
        let (inside, _) = self.field_frame(ui, rect, editing || self.crumb_menu.is_some());
        let field_theme = Theme {
            panel: p.input,
            hover: p.input,
            ..*ui.theme()
        };
        if let Some(typed) = state.address_input.as_ref() {
            self.crumb_menu = None;
            if !self.editing_address {
                self.editing_address = true;
                self.address = TextState::new(typed.clone());
                self.address.select_all();
                ui.focus_next();
            }
            let field = inside.inset_by(1, 0);
            let response = ui.with_theme(&field_theme, |ui| {
                ui.text_field(field, "address", &mut self.address, "Type a folder path")
            });
            if response.submitted {
                actions.push(Action::GoTo(PathBuf::from(self.address.text.trim())));
            } else if !response.focused {
                actions.push(Action::CancelAddress);
            }
            return;
        }
        self.editing_address = false;

        let parts = path_parts(&state.current_directory);
        let layout = crumb_layout(&parts, inside.inset_by(1, 0), self.unicode);
        let mut used = false;
        for crumb in &layout {
            let hovered = ui.hovered(crumb.rect);
            let open = matches!(&self.crumb_menu, Some(menu) if menu.from == crumb.kind);
            let (ground, ink_color, bold) = match crumb.kind {
                CrumbKind::Part(index) if index + 1 == parts.len() => {
                    (if hovered { p.hover } else { p.input }, p.text, true)
                }
                CrumbKind::Part(_) | CrumbKind::Hidden => (
                    if hovered || open { p.hover } else { p.input },
                    if hovered || open { p.text } else { p.muted },
                    false,
                ),
                CrumbKind::After(_) => (
                    if hovered || open { p.hover } else { p.input },
                    if hovered || open { p.accent } else { p.border },
                    false,
                ),
            };
            ui.fill(crumb.rect, ground);
            let style =
                TextStyle::new(ink_color).with_attributes(if bold { Cell::BOLD } else { 0 });
            ui.text_aligned(crumb.rect, &crumb.label, style, trend_ui::Align::Center);
            if !ui.clicked(crumb.rect) {
                continue;
            }
            used = true;
            match crumb.kind {
                CrumbKind::Part(index) => {
                    self.crumb_menu = None;
                    if index + 1 < parts.len() {
                        actions.push(Action::GoTo(parts[index].1.clone()));
                    }
                }
                CrumbKind::After(index) if open => {
                    let _ = index;
                    self.crumb_menu = None;
                }
                CrumbKind::After(index) => {
                    // The folder's folders come from the event loop, which reads them.
                    self.crumb_menu = Some(CrumbMenu {
                        from: crumb.kind,
                        anchor: crumb.rect,
                        current: parts.get(index + 1).map(|(name, _)| name.clone()),
                        folders: None,
                        first: 0,
                    });
                    actions.push(Action::ListFolders(parts[index].1.clone()));
                }
                CrumbKind::Hidden if open => self.crumb_menu = None,
                CrumbKind::Hidden => {
                    let hidden = layout
                        .iter()
                        .find_map(|crumb| match crumb.kind {
                            CrumbKind::Part(index) => Some(index),
                            _ => None,
                        })
                        .unwrap_or(0);
                    self.crumb_menu = Some(CrumbMenu {
                        from: crumb.kind,
                        anchor: crumb.rect,
                        current: None,
                        folders: Some(
                            parts[..hidden]
                                .iter()
                                .map(|(name, path)| (name.clone(), path.clone()))
                                .collect(),
                        ),
                        first: 0,
                    });
                }
            }
        }
        if !used && self.crumb_menu.is_none() && ui.clicked(rect) {
            actions.push(Action::Hit(HitTarget::Address));
        }
        let on_crumb = layout.iter().any(|crumb| ui.hovered(crumb.rect));
        if !used && !on_crumb && self.crumb_menu.is_none() {
            ui.tooltip(rect, "Click to type a path (Ctrl+L)");
        }
        self.crumb_menu(ui, actions);
    }

    /// The list that drops from the path: a folder's folders, or the parts that did not fit.
    fn crumb_menu<E: CellEncoder>(&mut self, ui: &mut Ui<'_, E>, actions: &mut Vec<Action>) {
        let p = self.p;
        let Some(menu) = self.crumb_menu.as_mut() else {
            return;
        };
        if ui.pressed(KitKey::Esc) {
            self.crumb_menu = None;
            return;
        }
        let area = ui.area();
        let rows: Vec<String> = match &menu.folders {
            None => vec!["Reading...".to_owned()],
            Some(folders) if folders.is_empty() => vec!["No folders here".to_owned()],
            Some(folders) => folders.iter().map(|(name, _)| name.clone()).collect(),
        };
        let shown = rows
            .len()
            .min(14)
            .min(usize::from(area.height.saturating_sub(6)).max(1));
        let wide = rows
            .iter()
            .map(|row| width_of(row))
            .max()
            .unwrap_or(0)
            .clamp(18, 48) as u16
            + 4;
        let anchor = menu.anchor;
        let mut chosen = None;
        // A press anywhere but on the list closes it.
        let outside = ui.pressed_in(area) && !ui.pressed_in(anchor);
        let unicode = self.unicode;
        ui.popup(anchor, (wide, shown as u16 + 2), |ui, inside| {
            let turned = ui.scrolled(inside);
            let last_first = rows.len().saturating_sub(shown);
            menu.first =
                (menu.first as i64 + i64::from(turned)).clamp(0, last_first as i64) as usize;
            for (line, row) in rows.iter().enumerate().skip(menu.first).take(shown) {
                let spot = inside.row((line - menu.first) as u16);
                let current = menu.current.as_deref() == Some(row.as_str());
                let mark = if current {
                    if unicode { "●" } else { "*" }
                } else {
                    ""
                };
                let label = if unicode && menu.folders.as_ref().is_some_and(|f| !f.is_empty()) {
                    format!("▸ {row}")
                } else {
                    row.clone()
                };
                if ui.option_row(spot, &label, mark, current).clicked {
                    chosen = menu
                        .folders
                        .as_ref()
                        .and_then(|folders| folders.get(line))
                        .map(|(_, path)| path.clone());
                }
            }
            if rows.len() > shown {
                let more = format!(
                    " {}-{} of {} ",
                    menu.first + 1,
                    menu.first + shown,
                    rows.len()
                );
                let bottom = Rect::new(inside.x, inside.bottom(), inside.width, 1);
                ui.text_aligned(
                    bottom,
                    &more,
                    TextStyle::new(p.muted),
                    trend_ui::Align::Right,
                );
            }
        });
        if let Some(path) = chosen {
            self.crumb_menu = None;
            actions.push(Action::GoTo(path));
        } else if outside {
            self.crumb_menu = None;
        }
    }

    /// The folders in a folder the path's list asked for, from the event loop.
    pub fn show_folders(&mut self, folder: &Path, names: Vec<String>) {
        if let Some(menu) = self.crumb_menu.as_mut()
            && menu.folders.is_none()
        {
            menu.folders = Some(
                names
                    .into_iter()
                    .map(|name| {
                        let path = folder.join(&name);
                        (name, path)
                    })
                    .collect(),
            );
        }
    }

    /// The search box: it filters the folder as you type.
    fn search_box<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        rect: Rect,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        self.hit(rect, HitTarget::Search);
        let field_theme = Theme {
            panel: p.input,
            hover: p.input,
            ..*ui.theme()
        };
        let (inside, _) = self.field_frame(ui, rect, self.search_focused);
        if state.search_input.is_some() {
            // Ctrl+F: the box takes the keyboard.
            ui.focus_next();
            actions.push(Action::SearchFocused);
        }
        let hint = if self.unicode { "⌕ Search" } else { "Search" };
        let field = inside.inset_by(1, 0);
        let response = ui.with_theme(&field_theme, |ui| {
            ui.text_field(field, "search", &mut self.search, hint)
        });
        self.search_focused = response.focused;
        if response.changed {
            actions.push(Action::Search(self.search.text.clone()));
        }
        if response.submitted {
            actions.push(Action::SearchDone);
            ui.clear_focus();
        } else if response.focused && ui.pressed(KitKey::Esc) {
            self.search.clear();
            actions.push(Action::Search(String::new()));
            ui.clear_focus();
        } else if !response.focused && self.search.text != state.search_query {
            // The folder changed, which empties the search.
            self.search = TextState::new(state.search_query.clone());
        }
    }
}

/// What one piece of the path is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CrumbKind {
    /// The path's part at this index.
    Part(usize),
    /// The › after the part at this index.
    After(usize),
    /// The … standing for the parts that did not fit.
    Hidden,
}

#[derive(Clone, Debug)]
struct Crumb {
    kind: CrumbKind,
    label: String,
    rect: Rect,
}

/// The list dropped from the path.
#[derive(Clone, Debug)]
struct CrumbMenu {
    from: CrumbKind,
    anchor: Rect,
    /// The folder on the path among those listed, to mark.
    current: Option<String>,
    /// `None` while the event loop reads them.
    folders: Option<Vec<(String, PathBuf)>>,
    first: usize,
}

/// Lays the path's parts out in `row`, from the end: as many as fit, after a … for the rest.
fn crumb_layout(parts: &[(String, PathBuf)], row: Rect, unicode: bool) -> Vec<Crumb> {
    let after = if unicode { "›" } else { ">" };
    let label = |name: &str| {
        // A drive's root shows as "C:", not "C:\".
        let name = if name.len() > 1 {
            name.trim_end_matches(['\\', '/'])
        } else {
            name
        };
        format!(" {name} ")
    };
    // Widest first: each part with the › after it (none after the last).
    let mut kept: Vec<(usize, String)> = Vec::new();
    let mut used = 0_u16;
    let ellipsis = 3_u16 + 3;
    for (index, (name, _)) in parts.iter().enumerate().rev() {
        let text = label(name);
        let wide = width_of(&text) as u16 + if index + 1 < parts.len() { 3 } else { 0 };
        let room = row
            .width
            .saturating_sub(if index > 0 { ellipsis } else { 0 });
        if used + wide > room && !kept.is_empty() {
            break;
        }
        used += wide;
        kept.push((index, text));
    }
    kept.reverse();
    let mut crumbs = Vec::new();
    let mut x = row.x;
    let take = |x: &mut u16, wide: u16| {
        let rect = Rect::new(*x, row.y, wide.min(row.right().saturating_sub(*x)), 1);
        *x = rect.right();
        rect
    };
    if kept.first().is_some_and(|(index, _)| *index > 0) {
        crumbs.push(Crumb {
            kind: CrumbKind::Hidden,
            label: if unicode { "…".into() } else { "...".into() },
            rect: take(&mut x, 3),
        });
        crumbs.push(Crumb {
            kind: CrumbKind::After(kept[0].0 - 1),
            label: after.into(),
            rect: take(&mut x, 3),
        });
    }
    for (index, text) in kept {
        let wide = width_of(&text) as u16;
        crumbs.push(Crumb {
            kind: CrumbKind::Part(index),
            label: text,
            rect: take(&mut x, wide),
        });
        if index + 1 < parts.len() {
            crumbs.push(Crumb {
                kind: CrumbKind::After(index),
                label: after.into(),
                rect: take(&mut x, 3),
            });
        }
    }
    crumbs.retain(|crumb| !crumb.rect.is_empty());
    crumbs
}

// ---------------------------------------------------------------------------------------------
// The navigation pane.

impl ExplorerUi {
    fn navigation<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        layout: ExplorerLayout,
        volumes: &[Volume],
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) -> Result<(), RenderError> {
        let p = self.p;
        let Some(area) = layout.navigation else {
            return Ok(());
        };
        ui.fill(area, p.panel);
        // On big terminals the section headings get rows of their own, for scaled text.
        let heading_rows = scaled_rows(&self.big, layout.scale.cells(1));
        // Entries grow with the scale, so icons keep their on-screen size and gain detail on
        // terminals with more cells. They are at least 3 rows (a 6x3-cell icon) in the Full
        // layout and 2 rows in Compact.
        let item_height = match layout.profile {
            LayoutProfile::Full => layout.scale.cells(3),
            _ => 2,
        };
        let icon_width = item_height * 2;
        let label_rows = scaled_rows(&self.big, (item_height * 2 / 3).min(layout.scale.cells(2)));
        let mut y = area.y;
        let bottom = area.bottom();
        let heading = |this: &mut Self, ui: &mut Ui<'_, E>, y: u16, title: &str| {
            let rect = Rect::new(
                area.x + 1,
                y,
                area.width.saturating_sub(2),
                heading_rows.min(bottom.saturating_sub(y)),
            );
            let tag = format!("[ {} ]", title.to_uppercase());
            let (title, ink_color) = if p.tags {
                (tag.as_str(), p.accent)
            } else {
                (title, p.muted)
            };
            if !this.big_label(ui, rect, title, ink_color, p.panel, Align::Left) {
                let style = TextStyle::new(ink_color).with_attributes(Cell::BOLD);
                ui.text(rect.row(0), title, style);
            }
        };
        heading(self, ui, y, "Quick access");
        y += heading_rows + 1;
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from);
        let mut rows: Vec<(Rect, IconKind, String, HitTarget, bool, String)> = Vec::new();
        if y < bottom {
            let current = home
                .as_ref()
                .is_some_and(|home| state.current_directory == *home);
            rows.push((
                Rect::new(area.x, y, area.width, item_height.min(bottom - y)),
                IconKind::Folder,
                "Home".to_owned(),
                HitTarget::Home,
                current,
                home.as_ref()
                    .map_or_else(String::new, |home| home.display().to_string()),
            ));
            y += item_height + 1;
        }
        if y + heading_rows < bottom && !volumes.is_empty() {
            heading(self, ui, y, "This PC");
            y += heading_rows + 1;
        }
        for (index, volume) in volumes.iter().enumerate() {
            if y >= bottom {
                break;
            }
            rows.push((
                Rect::new(area.x, y, area.width, item_height.min(bottom - y)),
                volume.icon_kind,
                volume.name.clone(),
                HitTarget::Navigation(index),
                state.current_directory.starts_with(&volume.path),
                volume.path.display().to_string(),
            ));
            y += item_height;
        }
        for (rect, icon, name, target, current, tip) in rows {
            let hovered = ui.hovered(rect);
            let ground = if current {
                p.selected
            } else if hovered {
                p.hover
            } else {
                p.panel
            };
            ui.fill(rect, ground);
            if current {
                // A bar at the left edge marks where you are.
                for row in rect.y..rect.bottom() {
                    on(
                        ui,
                        rect.x,
                        row,
                        if self.unicode { "▌" } else { "|" },
                        p.accent,
                        ground,
                    );
                }
            }
            let rendered = self
                .icons
                .render(icon, IconTheme::Dark, icon_width, rect.height)?;
            place(ui, rect.x + 1, rect.y, rendered);
            let text_x = icon_width + 2;
            let scaled = Rect::new(
                rect.x + text_x,
                rect.y + rect.height.saturating_sub(label_rows) / 2,
                rect.width.saturating_sub(text_x),
                label_rows.min(rect.height),
            );
            let name_ink = if current { p.selected_text } else { p.text };
            if !self.big_label(ui, scaled, &name, name_ink, ground, Align::Left) {
                ink(
                    ui,
                    Rect::new(
                        rect.x + text_x,
                        rect.y + rect.height.saturating_sub(1) / 2,
                        rect.width.saturating_sub(text_x),
                        1,
                    ),
                    &name,
                    name_ink,
                );
            }
            self.hit(rect, target);
            if ui.clicked(rect) {
                actions.push(Action::Hit(target));
            }
            if !tip.is_empty() {
                ui.tooltip(rect, &tip);
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// The folder's contents.

const ENTRY_MENU: [&str; 5] = ["Open", "Open in system app", "Copy path", "-", "Properties"];

impl ExplorerUi {
    fn content<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        layout: ExplorerLayout,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) -> Result<(), RenderError> {
        if layout.breadcrumb.height > 0 {
            self.content_header(ui, layout.breadcrumb, state, actions);
        }
        let area = layout.content;
        if area.is_empty() {
            return Ok(());
        }
        let p = self.p;
        for (row, color) in p.page_rows(area.height).into_iter().enumerate() {
            ui.fill(area.row(row as u16), color);
        }
        if p.halftone {
            halftone(ui, p, area, self.unicode);
        }
        // The wheel moves the selection, as the arrows do.
        let wheel = ui.scrolled(area);
        if wheel != 0 {
            actions.push(Action::Command(ExplorerCommand::SelectDelta(
                wheel.signum() as isize,
            )));
        }
        // A new folder arrives with the Motion setting's motion.
        let motion = match state.settings.motion {
            MotionLevel::Off => Motion::none(),
            MotionLevel::Gentle => Motion::fade().lasting(160),
            MotionLevel::Lively => Motion::bounce(Side::Bottom).with_fade().lasting(560),
        };
        let name = format!("folder {}", self.folders);
        ui.clipped(area, |ui| {
            ui.entering(&name, motion, area, |ui| match state.view_mode {
                ViewMode::Grid => self.grid(ui, layout, state, actions),
                ViewMode::List => self.list(ui, area, state, actions),
            })
        })
    }

    /// The row over the contents: how many items, and the view buttons.
    fn content_header<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        row: Rect,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        ui.fill(row, p.background);
        let shown = FileViewModel::with_filter(
            &state.listing,
            state.selection.selected,
            None,
            &state.search_query,
        )
        .entries()
        .count();
        let total = state.listing.entries.len();
        let count = if state.search_query.is_empty() {
            format!(" {total} items")
        } else {
            format!(" {shown} of {total} items match \"{}\"", state.search_query)
        };
        let (grid, list) = if self.unicode {
            (" ▦ Grid ", " ≡ List ")
        } else {
            (" Grid ", " List ")
        };
        let buttons_width = (width_of(grid) + width_of(list) + 1) as u16;
        ink(
            ui,
            Rect::new(row.x, row.y, row.width.saturating_sub(buttons_width + 1), 1),
            &count,
            p.muted,
        );
        if row.width < buttons_width + 8 {
            return;
        }
        let mut x = row.right() - buttons_width;
        for (label, mode, target) in [
            (grid, ViewMode::Grid, HitTarget::GridView),
            (list, ViewMode::List, HitTarget::ListView),
        ] {
            let rect = Rect::new(x, row.y, width_of(label) as u16, 1);
            let chosen = state.view_mode == mode;
            let (ground, color) = if chosen {
                (p.accent, p.on_accent)
            } else if ui.hovered(rect) {
                (p.hover, p.text)
            } else {
                (p.panel, p.muted)
            };
            write(ui, rect, label, color, ground);
            self.hit(rect, target);
            if ui.clicked(rect) {
                actions.push(Action::Hit(target));
            }
            x += rect.width + 1;
        }
    }

    /// Clicks, double clicks and the right-click menu on one entry.
    fn entry_input<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        rect: Rect,
        index: usize,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        self.hit(rect, HitTarget::Entry(index));
        if ui.double_clicked(rect) {
            actions.push(Action::Open(index));
        } else if ui.clicked(rect) || ui.right_clicked(rect) {
            actions.push(Action::Hit(HitTarget::Entry(index)));
        }
        if let Some(choice) = ui.context_menu(rect, &format!("entry {index}"), &ENTRY_MENU) {
            match choice {
                0 => actions.push(Action::Open(index)),
                1 => actions.push(Action::OpenWithSystem(index)),
                2 => {
                    if let Some(entry) = state.listing.entries.get(index) {
                        actions.push(Action::Copy(entry.path.display().to_string()));
                    }
                }
                4 => self.note = Some(Note::Properties(index)),
                _ => {}
            }
        }
    }

    fn grid<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        layout: ExplorerLayout,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) -> Result<(), RenderError> {
        let p = self.p;
        let area = layout.content;
        let metrics = GridMetrics::for_pane(
            area.width,
            area.height,
            state.settings.card_size,
            layout.scale,
            state.settings.cards_per_row,
            state.settings.rows_on_screen,
        );
        let page = p.page_rows(area.height);
        let model = FileViewModel::with_filter(
            &state.listing,
            state.selection.selected,
            None,
            &state.search_query,
        );
        if model.entries().next().is_none() {
            empty_state(ui, p, area, &state.search_query);
            return Ok(());
        }
        let visible_rows = usize::from((area.height / metrics.card_height).max(1));
        let selected_position = model
            .entries()
            .position(|entry| entry.selected)
            .unwrap_or(0);
        let selected_row = selected_position / metrics.columns;
        let start_row = selected_row.saturating_add(1).saturating_sub(visible_rows);
        let start_index = start_row * metrics.columns;
        // File names take more rows on big terminals, drawn as scaled text.
        let label_rows = scaled_rows(&self.big, layout.scale.quarters() * 5 / 12)
            .min(metrics.card_height.saturating_sub(6) / 3)
            .max(1);
        for entry in model.entries().skip(start_index) {
            let visible_index = entry.display_index - start_index;
            let column = visible_index % metrics.columns;
            let row = visible_index / metrics.columns;
            let x = area.x.saturating_add(column as u16 * metrics.card_width);
            let y = area.y.saturating_add(row as u16 * metrics.card_height);
            if y >= area.bottom() {
                break;
            }
            let card = Rect::new(
                x,
                y,
                metrics
                    .card_width
                    .saturating_sub(1)
                    .min(area.right().saturating_sub(x)),
                metrics
                    .card_height
                    .saturating_sub(1)
                    .min(area.bottom().saturating_sub(y)),
            );
            let hovered = ui.hovered(card);
            let plain = p.cards == Cards::Plain;
            let background = if plain {
                // The icon stands on the page; only its name is marked.
                page[usize::from(card.y.saturating_sub(area.y)).min(page.len() - 1)]
            } else if entry.selected {
                p.selected
            } else if hovered {
                p.hover
            } else {
                p.background
            };
            if !plain {
                // The colour goes inside the border, which is drawn through the middle of its
                // cells.
                ui.fill(card.inset(1), background);
                border(
                    ui,
                    card,
                    if entry.selected {
                        p.accent
                    } else if hovered {
                        p.muted
                    } else {
                        p.border
                    },
                    self.corners(),
                );
                if p.brackets && !entry.selected {
                    brackets(ui, card, p.muted, self.corners());
                }
            }
            if card.width >= 3 && card.height >= 3 {
                // Previews are always rendered for the whole card, even when the card is cut
                // off at the pane's edge, so scrolling never re-renders them smaller.
                let icon_width = metrics.card_width.saturating_sub(3);
                let icon_height = metrics.card_height.saturating_sub(3 + label_rows);
                let icon_clip = Rect::new(
                    card.x + 1,
                    card.y + 1,
                    card.width.saturating_sub(2),
                    card.height.saturating_sub(2 + label_rows),
                );
                if icon_width > 0 && icon_height > 0 && icon_clip.height > 0 {
                    let file_entry = &state.listing.entries[entry.index];
                    let thumbnail = if state.settings.thumbnails {
                        self.thumbnails.thumbnail(
                            file_entry,
                            icon_width,
                            icon_height,
                            state.settings.sampling,
                            state.settings.dithering,
                            state.settings.cell_style,
                        )?
                    } else {
                        None
                    };
                    match thumbnail {
                        Some(thumbnail) => {
                            place_clipped(ui, card.x + 1, card.y + 1, thumbnail, icon_clip);
                        }
                        None => {
                            let icon = self.icons.render(
                                entry.icon,
                                IconTheme::Dark,
                                icon_width,
                                icon_height,
                            )?;
                            place_clipped(ui, card.x + 1, card.y + 1, icon, icon_clip);
                        }
                    }
                }
            }
            let label_area = Rect::new(
                card.x.saturating_add(1),
                card.bottom().saturating_sub(1 + label_rows),
                card.width.saturating_sub(2),
                label_rows.min(card.height.saturating_sub(2)),
            );
            let (label_ground, label_ink) = if plain && entry.selected {
                (p.selected, p.selected_text)
            } else if plain && hovered {
                (background, p.accent)
            } else if entry.selected {
                (background, p.selected_text)
            } else {
                (background, p.text)
            };
            if plain && entry.selected {
                // The name highlighted, as wide as it is.
                let wide = (width_of(entry.name) as u16 + 2).min(label_area.width);
                let row = label_area.row(label_area.height.saturating_sub(1) / 2);
                ui.fill(Rect::new(row.x, row.y, wide, 1), label_ground);
            }
            if !self.big_label(
                ui,
                label_area,
                entry.name,
                label_ink,
                label_ground,
                Align::Left,
            ) {
                let row = label_area.row(label_area.height.saturating_sub(1) / 2);
                ink(
                    ui,
                    Rect::new(row.x + u16::from(plain), row.y, row.width, 1),
                    entry.name,
                    label_ink,
                );
            }
            self.entry_input(ui, card, entry.index, state, actions);
        }
        Ok(())
    }

    fn list<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        area: Rect,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) -> Result<(), RenderError> {
        let p = self.p;
        let columns = ListColumns::for_width(area.width);
        let header = area.row(0);
        ui.fill(header, p.panel);
        let mut x = area.x;
        for (label, width) in [
            ("Name", columns.name),
            ("Type", columns.kind),
            ("Size", columns.size),
            ("Modified", columns.modified),
        ] {
            let style = TextStyle::new(p.muted).with_attributes(Cell::BOLD);
            ui.text(
                Rect::new(x + 1, area.y, width.saturating_sub(1), 1),
                label,
                style,
            );
            x = x.saturating_add(width);
        }
        let model = FileViewModel::with_filter(
            &state.listing,
            state.selection.selected,
            None,
            &state.search_query,
        );
        let below = Rect::new(
            area.x,
            area.y + 1,
            area.width,
            area.height.saturating_sub(1),
        );
        if model.entries().next().is_none() {
            empty_state(ui, p, below, &state.search_query);
            return Ok(());
        }
        let visible_rows = usize::from(below.height).max(1);
        let selected_position = model
            .entries()
            .position(|entry| entry.selected)
            .unwrap_or(0);
        let start_index = selected_position
            .saturating_add(1)
            .saturating_sub(visible_rows);
        for entry in model.entries().skip(start_index).take(visible_rows) {
            let y = below.y + (entry.display_index - start_index) as u16;
            let row = Rect::new(area.x, y, area.width, 1);
            let hovered = ui.hovered(row);
            let background = if entry.selected {
                p.selected
            } else if hovered {
                p.hover
            } else if entry.display_index % 2 == 1 {
                p.stripe
            } else {
                p.background
            };
            ui.fill(row, background);
            if entry.selected && self.unicode {
                on(ui, row.x, y, "▌", p.accent, background);
            }
            let icon_width = columns.name.min(2);
            if icon_width > 0 {
                let icon = self
                    .icons
                    .render(entry.icon, IconTheme::Dark, icon_width, 1)?;
                place(ui, area.x + 1, y, icon);
            }
            let name_x = area.x + 1 + icon_width + 1;
            let row_ink = if entry.selected {
                p.selected_text
            } else {
                p.text
            };
            ink(
                ui,
                Rect::new(name_x, y, columns.name.saturating_sub(icon_width + 3), 1),
                entry.name,
                row_ink,
            );
            let mut column_x = area.x + columns.name;
            for (value, width) in [
                (kind_label(entry.kind).to_owned(), columns.kind),
                (format_size(entry.size, entry.kind), columns.size),
                (format_modified(entry.modified), columns.modified),
            ] {
                ink(
                    ui,
                    Rect::new(column_x + 1, y, width.saturating_sub(1), 1),
                    &value,
                    if entry.selected {
                        p.selected_text
                    } else {
                        p.muted
                    },
                );
                column_x += width;
            }
            self.entry_input(ui, row, entry.index, state, actions);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------
// The status bar.

impl ExplorerUi {
    fn status_bar<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        layout: ExplorerLayout,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        let bar = layout.status;
        if bar.is_empty() {
            return;
        }
        ui.fill(bar, p.status);
        let dot = if self.unicode { " · " } else { " | " };
        let unreadable = state.listing.unreadable_entries;
        let warning = if unreadable > 0 {
            format!("{dot}{unreadable} unavailable")
        } else {
            String::new()
        };
        let message = if let Some(entry) = state.selected_entry() {
            format!(
                " {}{dot}{}{dot}{}{dot}{}{warning}",
                entry.name,
                kind_label(entry.kind),
                format_size(entry.size, entry.kind),
                format_modified(entry.modified),
            )
        } else {
            let total: u64 = state
                .listing
                .entries
                .iter()
                .filter(|entry| entry.icon_kind != IconKind::Folder)
                .map(|entry| entry.size)
                .sum();
            format!(
                " {} items{dot}{}{warning}",
                state.listing.entries.len(),
                format_size(total, FileType::File)
            )
        };
        let hints: [(&str, &str); 4] = [
            ("Enter", "open"),
            ("Ctrl+F", "search"),
            ("Ctrl+,", "settings"),
            ("Ctrl+Q", "quit"),
        ];
        let hints_width: u16 = hints
            .iter()
            .map(|(key, does)| (width_of(key) + width_of(does) + 3) as u16)
            .sum();
        let show_hints = bar.width >= hints_width + 30;
        let message_width = if show_hints {
            bar.width - hints_width - 1
        } else {
            bar.width
        };
        ink(
            ui,
            Rect::new(bar.x, bar.y, message_width, 1),
            &message,
            p.muted,
        );
        if show_hints {
            let rect = Rect::new(bar.right() - hints_width, bar.y, hints_width, 1);
            match ui.key_hints(rect, &hints) {
                Some(0) => actions.push(Action::Command(ExplorerCommand::Activate)),
                Some(1) => actions.push(Action::Command(ExplorerCommand::FocusSearch)),
                Some(2) => actions.push(Action::Hit(HitTarget::Settings)),
                Some(3) => actions.push(Action::Command(ExplorerCommand::Quit)),
                _ => {}
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The settings window.

/// How tall one line of a window is, and whether its words are drawn large: three rows of
/// large text on a large terminal with scaled text on, else one row.
fn line_height(big: &BigText, scale: UiScale) -> u16 {
    if big.mode() != ScaledText::Off && scale.quarters() >= 6 {
        BigText::min_rows().max(3)
    } else {
        1
    }
}

/// How many columns `text` takes as a line `height` rows tall: large text is about three
/// columns a character at three rows.
fn line_width(text: &str, height: u16) -> u16 {
    let count = width_of(text) as u16;
    if height > 1 { count * 3 + 2 } else { count }
}

impl ExplorerUi {
    /// `text` in `rect`: large when `rect` is more than a row tall and there is room, else one
    /// row of terminal text in its middle.
    fn line<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        rect: Rect,
        text: &str,
        foreground: Color,
        background: Color,
        align: Align,
    ) {
        if rect.height > 1 && self.big_label(ui, rect, text, foreground, background, align) {
            return;
        }
        let row = rect.row(rect.height / 2);
        let align = match align {
            Align::Left => trend_ui::Align::Left,
            Align::Center => trend_ui::Align::Center,
        };
        ui.text_aligned(
            row,
            text,
            TextStyle::new(foreground).with_background(TextBackground::Color(background)),
            align,
        );
    }

    /// The settings: a window most of the terminal's size, its sections down the left and the
    /// chosen section's settings on the right, each with every one of its choices shown.
    fn settings<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        let area = ui.area();
        let developer = state.settings.developer;
        let selected = state
            .settings_panel
            .map_or(SETTING_GROUPS[0].1[0], |panel| panel.selected)
            .min(SETTINGS_ROWS - 1);
        let group = group_of(selected);
        let scale = UiScale::for_terminal(area.width, area.height);
        let tall = line_height(&self.big, scale);
        let width = area
            .width
            .saturating_sub(6)
            .min(scale.cells(112))
            .max(area.width.saturating_sub(2).min(36));
        // Clear of the menu bar above and the status line below.
        let menu = menu_rows(self.big.mode(), area.width, area.height);
        let height = area
            .height
            .saturating_sub(2 * (menu + 2))
            .min(scale.cells(34))
            .max(area.height.saturating_sub(2).min(14));
        let fresh = !self.settings_open;
        self.settings_open = true;
        let unicode = self.unicode;
        ui.modal("Settings", (width, height), |ui, inside| {
            title_bar(ui, p, inside, "Settings");
            self.hit(inside, HitTarget::SettingsPanel);
            let mut body = inside.inset_by(1, 0);
            let footer = if body.height >= 6 {
                body.take_bottom(1)
            } else {
                Rect::new(body.x, body.y, 0, 0)
            };
            body.take_bottom(1.min(body.height.saturating_sub(4)));

            // The sections, down the left; on a narrow terminal, across the top.
            let groups: Vec<usize> = visible_groups(developer).collect();
            let side = groups
                .iter()
                .map(|&g| line_width(SETTING_GROUPS[g].0, tall))
                .max()
                .unwrap_or(10)
                + 4;
            let beside = body.width >= side + 36;
            let mut tabs = if beside {
                body.take_left(side)
            } else {
                body.take_top(tall)
            };
            if beside {
                body.take_left(2);
            } else {
                body.take_top(1);
            }
            for &g in &groups {
                let (title, rows) = SETTING_GROUPS[g];
                let rect = if beside {
                    let rect = tabs.take_top(tall);
                    tabs.take_top(if tall > 1 { 1 } else { 0 });
                    rect
                } else {
                    let rect = tabs.take_left((line_width(title, tall) + 4).min(tabs.width));
                    tabs.take_left(1);
                    rect
                };
                if rect.is_empty() {
                    continue;
                }
                let chosen = g == group;
                let hovered = ui.hovered(rect);
                let (fill, text) = if chosen {
                    (p.selected, p.selected_text)
                } else if hovered {
                    (p.hover, p.text)
                } else {
                    (p.panel, p.muted)
                };
                ui.fill(rect, fill);
                let mut label = rect;
                label.take_left(2);
                self.line(ui, label, title, text, fill, Align::Left);
                if ui.clicked(rect) {
                    actions.push(Action::Hit(HitTarget::SettingFocus(rows[0])));
                }
                self.hit(rect, HitTarget::SettingFocus(rows[0]));
            }
            if beside {
                let rule = Rect::new(body.x.saturating_sub(2), body.y, 1, body.height);
                for row in rule.y..rule.bottom() {
                    ink(
                        ui,
                        Rect::new(rule.x, row, 1, 1),
                        if unicode { "│" } else { "|" },
                        p.border,
                    );
                }
            }

            // The section's settings: a name, its choices, and for the selected one what it
            // does.
            let (title, rows) = SETTING_GROUPS[group];
            if !p.tags || body.height < 8 {
                ui.heading(body.take_top(1), title);
            } else {
                ink(
                    ui,
                    body.take_top(1),
                    &format!("[ {} ]", title.to_uppercase()),
                    p.accent,
                );
            }
            body.take_top(1);
            // How tall each setting is: its name, its choices (wrapped to the width), and a
            // line for what it does or a gap. When they do not all fit, the list starts late
            // enough for the selected one to show.
            let chip = tall;
            let row_height = |row: usize| -> u16 {
                let room = body.width.saturating_sub(2).max(1);
                let (choices, _) = state.setting_choices(row);
                let (mut lines, mut used) = (1_u16, 0_u16);
                for name in &choices {
                    let wide = (line_width(name, chip) + 4).min(room);
                    if used > 0 && used + wide > room {
                        lines += 1;
                        used = 0;
                    }
                    used += wide + 1;
                }
                let gap = if chip > 1 { lines - 1 } else { 0 };
                tall + lines * chip + gap + if row == selected { 3 } else { 1 }
            };
            let at = rows.iter().position(|&row| row == selected).unwrap_or(0);
            let mut start = 0;
            while start < at
                && rows[start..=at]
                    .iter()
                    .map(|&row| row_height(row))
                    .sum::<u16>()
                    > body.height
            {
                start += 1;
            }
            for &row in &rows[start..] {
                if body.height < 2 {
                    break;
                }
                let chosen = row == selected;
                let label = body.take_top(tall);
                let mark = Rect::new(label.x, label.y, 1, label.height);
                if chosen {
                    ui.fill(mark, p.accent);
                }
                let mut words = label;
                words.take_left(2);
                self.line(
                    ui,
                    words,
                    SETTING_LABELS[row],
                    if chosen { p.text } else { p.muted },
                    p.panel,
                    Align::Left,
                );
                if ui.clicked(label) {
                    actions.push(Action::Hit(HitTarget::SettingFocus(row)));
                }
                self.hit(label, HitTarget::Setting(row));

                // Every choice, as a button; the current one filled. They wrap onto more
                // lines when they do not fit on one.
                let (choices, current) = state.setting_choices(row);
                let mut line = body.take_top(chip.min(body.height));
                line.take_left(2);
                for (choice, name) in choices.iter().enumerate() {
                    let wide = (line_width(name, chip) + 4).min(line.width.max(1));
                    if wide > line.width && body.height > chip {
                        body.take_top(if chip > 1 { 1 } else { 0 });
                        line = body.take_top(chip.min(body.height));
                        line.take_left(2);
                    }
                    if line.is_empty() {
                        break;
                    }
                    let rect = line.take_left(wide.min(line.width));
                    line.take_left(1);
                    let on = choice == current;
                    let hovered = ui.hovered(rect);
                    let (fill, text) = if on {
                        (p.accent, p.on_accent)
                    } else if hovered {
                        (p.hover, p.text)
                    } else {
                        (p.input, p.text)
                    };
                    ui.fill(rect, fill);
                    self.line(ui, rect, name, text, fill, Align::Center);
                    if ui.clicked(rect) {
                        actions.push(Action::Hit(HitTarget::SettingChoice(row, choice)));
                    }
                    self.hit(rect, HitTarget::SettingChoice(row, choice));
                }
                if chosen && body.height >= 3 {
                    // What it does, on up to two lines, then a gap.
                    let mut about = body.take_top(3.min(body.height));
                    about.take_left(2);
                    about.take_bottom(1);
                    ui.paragraph(about, SETTING_DESCRIPTIONS[row]);
                } else {
                    body.take_top(1.min(body.height));
                }
            }

            if !footer.is_empty() {
                let arrows = if unicode {
                    [
                        ("↑↓", "setting"),
                        ("←→", "change"),
                        ("Tab", "section"),
                        ("Esc", "close"),
                    ]
                } else {
                    [
                        ("Up/Down", "setting"),
                        ("Left/Right", "change"),
                        ("Tab", "section"),
                        ("Esc", "close"),
                    ]
                };
                if ui.key_hints(footer, &arrows) == Some(3) {
                    actions.push(Action::Hit(HitTarget::CloseSettings));
                }
                let close = Rect::new(footer.right().saturating_sub(9), footer.y, 9, 1);
                if footer.width > 60 && ui.button(close, "Close").clicked {
                    actions.push(Action::Hit(HitTarget::CloseSettings));
                }
            }
        });
        if fresh {
            // The arrows and Enter are the settings' own keys, not the Close button's.
            ui.clear_focus();
        }
    }
}

// ---------------------------------------------------------------------------------------------
// The viewer window: media, text, models.

impl ExplorerUi {
    fn viewer<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        let Some(viewer) = state.viewer.as_ref() else {
            return;
        };
        let area = ui.area();
        let size = (
            area.width.saturating_sub(2 * u16::from(area.width > 44)),
            area.height.saturating_sub(2 * u16::from(area.height > 14)),
        );
        let fresh = !self.viewer_open;
        self.viewer_open = true;
        let title = format!(" {} ", viewer.entry.name);
        ui.modal(&title, size, |ui, inside| {
            if inside.is_empty() {
                return;
            }
            title_bar(ui, p, inside, &title);
            let mut body = inside;
            let top = body.take_top(1);
            let close = Rect::new(top.right().saturating_sub(5), top.y, 5, 1);
            if ui
                .button(close, if self.unicode { "✕" } else { "X" })
                .clicked
            {
                actions.push(Action::Hit(HitTarget::ViewerClose));
            }
            self.hit(close, HitTarget::ViewerClose);
            ui.tooltip(close, "Close (Esc)");
            // Previous and next picture in the folder, with where this one is among them.
            let mut right = close.x.saturating_sub(1);
            if viewer.kind == ViewerKind::Media {
                let (media, at) = state.media_neighbours();
                if let (Some(at), true) = (at, media.len() > 1) {
                    let (back, on) = if self.unicode {
                        ("‹", "›")
                    } else {
                        ("<", ">")
                    };
                    let next = Rect::new(right.saturating_sub(3), top.y, 3, 1);
                    let count = format!("{} / {}", at + 1, media.len());
                    let counted = width_of(&count) as u16 + 2;
                    let counter = Rect::new(next.x.saturating_sub(counted), top.y, counted, 1);
                    let previous = Rect::new(counter.x.saturating_sub(3), top.y, 3, 1);
                    if previous.x > top.x + 20 {
                        for (rect, label, step, tip) in [
                            (previous, back, -1, "Previous ([)"),
                            (next, on, 1, "Next (])"),
                        ] {
                            if ui.button(rect, label).clicked {
                                actions.push(Action::Hit(HitTarget::ViewerStep(step)));
                            }
                            self.hit(rect, HitTarget::ViewerStep(step));
                            ui.tooltip(rect, tip);
                        }
                        ink(ui, counter.inset_by(1, 0), &count, p.muted);
                        right = previous.x.saturating_sub(1);
                    }
                }
            }
            // What it is: the kind, the picture's size, and the file's.
            let mut about = vec![kind_label(viewer.entry.kind).to_owned()];
            if viewer.kind == ViewerKind::Media
                && let Some(info) = self.media_viewer.info()
            {
                about.push(format!(
                    "{} {} {}",
                    info.width,
                    if self.unicode { "×" } else { "x" },
                    info.height
                ));
            }
            about.push(format_size(viewer.entry.size, viewer.entry.kind));
            let about = about.join(if self.unicode { " · " } else { " - " });
            ink(
                ui,
                Rect::new(top.x + 1, top.y, right.saturating_sub(top.x + 2), 1),
                &about,
                p.muted,
            );
            let content = body;
            match viewer.kind {
                ViewerKind::Media => self.media(ui, content, state, actions),
                ViewerKind::Text => self.text(ui, content, viewer, actions),
                ViewerKind::Model => self.model(ui, content, state, actions),
            }
        });
        if fresh {
            // Space and Enter are the viewer's own keys, not the close button's.
            ui.clear_focus();
        }
    }

    /// A row of buttons from the left of `row`; returns where they end.
    fn buttons<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        row: Rect,
        buttons: &[(&str, HitTarget)],
        actions: &mut Vec<Action>,
    ) -> u16 {
        let mut x = row.x;
        for &(label, target) in buttons {
            let wide = (width_of(label) as u16 + 2).min(row.right().saturating_sub(x));
            if wide < 3 {
                break;
            }
            let rect = Rect::new(x, row.y, wide, 1);
            if ui.button(rect, label).clicked {
                actions.push(Action::Hit(target));
            }
            self.hit(rect, target);
            x = rect.right() + 1;
        }
        x
    }

    fn media<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        content: Rect,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        let still = self.media_viewer.is_static_image();
        let duration = self
            .media_viewer
            .info()
            .and_then(|info| info.duration)
            .filter(|duration| !duration.is_zero());
        // The picture on a darker stage, the controls on a bar below it: one row for a photo,
        // two (the timeline, then the buttons) for anything that plays.
        let mut visual = content;
        let bar_rows = if duration.is_some() && !still { 2 } else { 1 };
        let bar = visual.take_bottom(if visual.height > 4 { bar_rows } else { 0 });
        let stage = blend(p.background, Color::rgb(0, 0, 0), 0.55);
        ui.fill(visual, stage);
        let path = &state.viewer.as_ref().expect("viewer exists").entry.path;
        let rendered = self.media_viewer.update(
            path,
            visual.width,
            visual.height,
            state.settings.sampling,
            state.settings.dithering,
            state.settings.cell_style,
        );
        match rendered {
            Some(cells) => place(ui, visual.x, visual.y, cells),
            None => {
                let middle = visual.row(visual.height / 2);
                match self.media_viewer.error() {
                    Some(error) => {
                        let wide = (width_of(error) as u16).min(middle.width);
                        ink(
                            ui,
                            Rect::new(middle.x + (middle.width - wide) / 2, middle.y, wide, 1),
                            error,
                            p.warning,
                        );
                    }
                    None => {
                        let wide = 14.min(middle.width);
                        ui.spinner(
                            Rect::new(middle.x + (middle.width - wide) / 2, middle.y, wide, 1),
                            "Loading",
                        );
                    }
                }
            }
        }
        // Where the view is on a zoomed photo, in the corner.
        if let Some(window) = self.media_viewer.photo_window() {
            self.photo_overview(ui, visual, window, stage);
        }
        self.media_mouse(ui, visual, still, actions);
        if bar.is_empty() {
            return;
        }
        ui.fill(bar, p.toolbar);
        let mut buttons_row = bar;
        let buttons_row = buttons_row.take_bottom(1);
        if still {
            self.photo_controls(ui, buttons_row, actions);
        } else {
            if let Some(duration) = duration {
                self.timeline(ui, bar.row(0), duration, actions);
            }
            self.playback_controls(ui, buttons_row, duration.is_some(), actions);
        }
    }

    /// Drag a photo about (the photo follows the pointer), the wheel zooms it about the pointer;
    /// on a video the wheel seeks and a click plays or pauses. A double click on a photo zooms in
    /// to twice its size, or back to fit.
    fn media_mouse<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        visual: Rect,
        still: bool,
        actions: &mut Vec<Action>,
    ) {
        let double = still && ui.double_clicked(visual);
        let centre = (
            f32::from(visual.x) + f32::from(visual.width) / 2.0,
            f32::from(visual.y) + f32::from(visual.height) / 2.0,
        );
        for input in ui.mouse(visual, "media view") {
            match input.action {
                MouseAction::Down(_) => {
                    self.drag = Some((input.x, input.y));
                    self.dragged = false;
                }
                MouseAction::Drag(_) if still => {
                    if let Some((x, y)) = self.drag {
                        let (across, down) = ((input.x - x).trunc(), (input.y - y).trunc());
                        if across != 0.0 || down != 0.0 {
                            self.media_viewer
                                .pan_photo(-(across as i32), -(down as i32));
                            self.drag = Some((x + across, y + down));
                            self.dragged = true;
                        }
                    }
                }
                MouseAction::Up(_) => {
                    if !still && self.drag.is_some() && !self.dragged {
                        actions.push(Action::Hit(HitTarget::ViewerPlayPause));
                    }
                    self.drag = None;
                }
                MouseAction::ScrollUp | MouseAction::ScrollDown => {
                    let up = input.action == MouseAction::ScrollUp;
                    if still {
                        self.media_viewer.zoom_photo_about(
                            if up { 10 } else { -10 },
                            input.x - centre.0,
                            input.y - centre.1,
                        );
                    } else {
                        self.media_viewer.seek_by(if up { 1 } else { -1 });
                    }
                }
                _ => {}
            }
        }
        if double {
            if self.media_viewer.photo_zoom() == 100 {
                self.media_viewer.zoom_photo(100);
            } else {
                self.media_viewer.reset_photo_view();
            }
        }
    }

    /// A small picture of the whole photo with the part out of view darkened, at the bottom
    /// right, in a frame.
    fn photo_overview<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        visual: Rect,
        window: crate::media::PhotoWindow,
        stage: Color,
    ) {
        let p = self.p;
        let (canvas_w, canvas_h) = (f32::from(window.canvas.0), f32::from(window.canvas.1));
        let across = 22.0_f32.min(f32::from(visual.width) / 5.0).floor();
        let down = (across * canvas_h / canvas_w)
            .round()
            .clamp(2.0, (f32::from(visual.height) / 4.0).max(2.0));
        if across < 8.0 || visual.height < 10 {
            return;
        }
        let map = Rect::new(
            visual.right().saturating_sub(across as u16 + 2),
            visual.bottom().saturating_sub(down as u16 + 1),
            across as u16,
            down as u16,
        );
        let Some(picture) = self
            .media_viewer
            .photo_overview(map.width, map.height, stage)
        else {
            return;
        };
        let frame = Rect::new(map.x - 1, map.y - 1, map.width + 2, map.height + 2);
        ui.fill(frame, p.panel);
        border(ui, frame, p.border, self.corners());
        place(ui, map.x, map.y, &picture);
    }

    /// Fit, zoom and reset for a photo, with a hint for the mouse.
    fn photo_controls<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        row: Rect,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        let fit = match self.media_viewer.photo_fit() {
            FitMode::Contain => "Fit",
            FitMode::Cover => "Fill",
            FitMode::Stretch => "Stretch",
        };
        let row = row.inset_by(1, 0);
        let mut x = self.buttons(ui, row, &[(fit, HitTarget::ViewerPhotoFit)], actions);
        x += 1;
        let minus = if self.unicode { "−" } else { "-" };
        x = self.buttons(
            ui,
            Rect::new(x, row.y, row.right().saturating_sub(x), 1),
            &[(minus, HitTarget::ViewerPhotoZoomOut)],
            actions,
        );
        let zoom = format!("{:>4}%", self.media_viewer.photo_zoom());
        ink(
            ui,
            Rect::new(x, row.y, 6.min(row.right().saturating_sub(x)), 1),
            &zoom,
            p.text,
        );
        x += 6;
        x = self.buttons(
            ui,
            Rect::new(x, row.y, row.right().saturating_sub(x), 1),
            &[
                ("+", HitTarget::ViewerPhotoZoomIn),
                ("Reset", HitTarget::ViewerPhotoReset),
            ],
            actions,
        );
        let pixel = self.pixel_view_button(ui, row, actions);
        let hint = if self.unicode {
            "drag to move · wheel to zoom · double-click for 2×"
        } else {
            "drag to move - wheel to zoom - double-click for 2x"
        };
        let room = pixel.saturating_sub(x + 3);
        if usize::from(room) >= width_of(hint) {
            let wide = width_of(hint) as u16;
            ink(
                ui,
                Rect::new(x + 1 + (room - wide) / 2, row.y, wide, 1),
                hint,
                p.muted,
            );
        }
    }

    /// The pixel view switch at the right of `row`; returns where it starts.
    fn pixel_view_button<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        row: Rect,
        actions: &mut Vec<Action>,
    ) -> u16 {
        if !self.developer {
            return row.right();
        }
        let label = if self.media_viewer.pixel_view_active() {
            "Pixel view: on"
        } else {
            "Pixel view"
        };
        let wide = width_of(label) as u16 + 2;
        if row.width < wide + 30 {
            return row.right();
        }
        let rect = Rect::new(row.right() - wide, row.y, wide, 1);
        if ui.button(rect, label).clicked {
            actions.push(Action::Key(Key::Character('p'), Modifiers::default()));
        }
        ui.tooltip(rect, "Show it at full detail in a browser (P)");
        rect.x
    }

    /// The time so far, the timeline, and the length.
    fn timeline<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        row: Rect,
        duration: std::time::Duration,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        let position = self.media_viewer.position().min(duration);
        let now = clock(position);
        let length = clock(duration);
        let left = width_of(&now) as u16 + 2;
        let right = width_of(&length) as u16 + 2;
        if row.width < left + right + 6 {
            return;
        }
        ink(ui, Rect::new(row.x + 1, row.y, left, 1), &now, p.text);
        ink(
            ui,
            Rect::new(row.right() - right + 1, row.y, right - 1, 1),
            &length,
            p.muted,
        );
        let track = Rect::new(row.x + left, row.y, row.width - left - right, 1);
        let mut along = position.as_secs_f32() / duration.as_secs_f32();
        if ui.seek_bar(track, "timeline", &mut along, &[]).changed {
            let fraction = (along.clamp(0.0, 1.0) * 1000.0) as u16;
            actions.push(Action::Hit(HitTarget::ViewerSeekTo(fraction, 1000)));
        }
    }

    /// Play or pause in the middle, with skips either side; the volume at the right.
    fn playback_controls<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        row: Rect,
        timed: bool,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        let row = row.inset_by(1, 0);
        let paused = self.media_viewer.is_paused();
        let play = match (paused, self.unicode) {
            (true, true) => "▶ Play",
            (false, true) => "❚❚ Pause",
            (true, false) => "Play",
            (false, false) => "Pause",
        };
        let group: Vec<(&str, HitTarget)> = if timed {
            if self.unicode {
                vec![
                    ("|◀", HitTarget::ViewerSeekTo(0, 1000)),
                    ("« 5s", HitTarget::ViewerSeekBack),
                    (play, HitTarget::ViewerPlayPause),
                    ("5s »", HitTarget::ViewerSeekForward),
                ]
            } else {
                vec![
                    ("|<", HitTarget::ViewerSeekTo(0, 1000)),
                    ("<< 5s", HitTarget::ViewerSeekBack),
                    (play, HitTarget::ViewerPlayPause),
                    ("5s >>", HitTarget::ViewerSeekForward),
                ]
            }
        } else {
            vec![(play, HitTarget::ViewerPlayPause)]
        };
        let wide: u16 = group
            .iter()
            .map(|(label, _)| width_of(label) as u16 + 3)
            .sum::<u16>()
            .saturating_sub(1);
        // The volume, or why there is none.
        let pixel = self.pixel_view_button(ui, row, actions);
        let info = self.media_viewer.info();
        let sound_end = pixel.saturating_sub(2);
        if let Some(info) = info {
            if !info.audio_present {
                let label = "no sound";
                let at = sound_end.saturating_sub(width_of(label) as u16);
                ink(ui, Rect::new(at, row.y, sound_end - at, 1), label, p.muted);
            } else if !self.media_viewer.has_external_audio() {
                let label = "sound needs ffplay";
                let at = sound_end.saturating_sub(width_of(label) as u16);
                ink(ui, Rect::new(at, row.y, sound_end - at, 1), label, p.muted);
            } else if row.width > wide + 40 {
                let percent = format!("{:>3}%", self.media_viewer.volume());
                let slider = Rect::new(sound_end.saturating_sub(16), row.y, 10, 1);
                ink(
                    ui,
                    Rect::new(slider.right() + 1, row.y, 5, 1),
                    &percent,
                    p.muted,
                );
                let mut level = f32::from(self.media_viewer.volume()) / 100.0;
                if ui.slider(slider, "volume", &mut level).changed {
                    let target = (level * 100.0).round() as i16;
                    self.media_viewer
                        .adjust_volume(target - i16::from(self.media_viewer.volume()));
                }
                ui.tooltip(slider, "Volume (T / Y)");
                let label = "Vol";
                let label_wide = width_of(label) as u16;
                ink(
                    ui,
                    Rect::new(
                        slider.x.saturating_sub(label_wide + 1),
                        row.y,
                        label_wide,
                        1,
                    ),
                    label,
                    p.muted,
                );
            }
        }
        let start = row.x + row.width.saturating_sub(wide) / 2;
        self.buttons(
            ui,
            Rect::new(start, row.y, row.right().saturating_sub(start), 1),
            &group,
            actions,
        );
    }

    fn text<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        content: Rect,
        viewer: &crate::state::ViewerState,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        if self.text_path.as_ref() != Some(&viewer.entry.path) {
            self.text_path = Some(viewer.entry.path.clone());
            self.text_lines.clear();
            self.text_error = load_text_lines(&viewer.entry.path, &mut self.text_lines).err();
        }
        let wheel = ui.scrolled(content);
        if wheel != 0 {
            actions.push(Action::ScrollText(wheel as isize * 3));
        }
        if let Some(error) = self.text_error.as_deref() {
            ink(ui, content.row(0).inset_by(1, 0), error, p.muted);
            return;
        }
        let page = content.inset_by(1, 0);
        for (row, line) in self
            .text_lines
            .iter()
            .skip(viewer.text_scroll)
            .take(usize::from(page.height))
            .enumerate()
        {
            ink(ui, page.row(row as u16), line, p.text);
        }
    }

    fn model<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        content: Rect,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        let mut visual = content;
        let controls = visual.take_bottom(1.min(visual.height));
        // Options (skins, parts, body groups) slide in at the right when the model has any.
        let has_options = !self.model_viewer.options().is_empty();
        let panel_width = if has_options && visual.width >= 60 {
            (visual.width / 3).clamp(28, 52)
        } else {
            0
        };
        let options_shown = self.model_viewer.options_visible() && panel_width > 0;
        let picture = Rect {
            width: visual
                .width
                .saturating_sub(if options_shown { panel_width + 1 } else { 0 }),
            ..visual
        };
        let path = &state.viewer.as_ref().expect("viewer exists").entry.path;
        match self.model_viewer.update(
            path,
            picture.width,
            picture.height,
            state.settings.cell_style,
            state.settings.dithering,
        ) {
            Ok(Some(cells)) => place(ui, picture.x, picture.y, cells),
            Ok(None) => {
                let message = self.model_viewer.error().unwrap_or("Loading model...");
                ink(ui, picture.row(picture.height / 2), message, p.muted);
            }
            Err(error) => ink(ui, picture.row(0), &error.to_string(), p.warning),
        }
        // Drag to turn, the wheel to zoom.
        for input in ui.mouse(picture, "model view") {
            match input.action {
                MouseAction::Down(_) => self.drag = Some((input.x, input.y)),
                MouseAction::Drag(_) => {
                    if let Some((x, y)) = self.drag {
                        self.model_viewer
                            .orbit((input.x - x) * 0.06, (input.y - y) * 0.12);
                    }
                    self.drag = Some((input.x, input.y));
                }
                MouseAction::Up(_) => self.drag = None,
                MouseAction::ScrollUp => self.model_viewer.zoom(1),
                MouseAction::ScrollDown => self.model_viewer.zoom(-1),
                _ => {}
            }
        }
        if panel_width > 0 {
            let panel = Rect::new(
                visual.right() - panel_width,
                visual.y,
                panel_width,
                visual.height,
            );
            let motion = Motion::slide(Side::Right).within().with_fade().lasting(220);
            let motion = if state.settings.motion == MotionLevel::Off {
                Motion::none()
            } else {
                motion
            };
            ui.clipped(panel, |ui| {
                ui.animated("model options", options_shown, motion, panel, |ui| {
                    self.model_options(ui, panel, actions);
                });
            });
        }
        if controls.is_empty() || self.model_viewer.info().is_none() {
            return;
        }
        let up = match self.model_viewer.up_axis() {
            trend_3d::UpAxis::Y => "Y-up",
            trend_3d::UpAxis::Z => "Z-up",
        };
        let mode = self.model_viewer.mode().label().to_owned();
        let shading = match self.model_viewer.shading() {
            trend_3d::Shading::Smooth => "Smooth",
            trend_3d::Shading::Flat => "Flat",
        };
        let light = format!("Exposure {:.1}x", self.model_viewer.exposure());
        let spin = if self.model_viewer.auto_rotate() {
            "Pause"
        } else {
            "Spin"
        };
        let mut buttons = vec![
            (spin, HitTarget::ViewerModelSpin),
            (mode.as_str(), HitTarget::ViewerModelMode),
            (shading, HitTarget::ViewerModelShading),
            (up, HitTarget::ViewerModelUp),
            ("-", HitTarget::ViewerModelZoom(-1)),
            ("+", HitTarget::ViewerModelZoom(1)),
            ("Reset", HitTarget::ViewerModelReset),
            (light.as_str(), HitTarget::ViewerModelLight(1)),
        ];
        if has_options {
            buttons.push(("Options", HitTarget::ViewerModelOptions));
        }
        let end = self.buttons(ui, controls, &buttons, actions);
        if let Some(info) = self.model_viewer.info() {
            let separator = if self.unicode { " · " } else { " | " };
            let details = format!(
                "{}{separator}{} triangles{separator}{:.1} ms ",
                info.format,
                group_thousands(info.triangles),
                info.render_time.as_secs_f64() * 1000.0
            );
            let wide = width_of(&details) as u16;
            if controls.right() > end + wide + 1 {
                ink(
                    ui,
                    Rect::new(controls.right() - wide, controls.y, wide, 1),
                    &details,
                    p.muted,
                );
            }
        }
    }

    /// The model's options, grouped, with the selected one marked; scrolls to keep it in view.
    fn model_options<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        area: Rect,
        actions: &mut Vec<Action>,
    ) {
        let p = self.p;
        ui.fill(area, p.input);
        self.hit(area, HitTarget::ViewerModelPanel);
        let mut inner = area.inset_by(1, 0);
        ui.heading(inner.take_top(1), "Options");
        let hint = if self.unicode {
            "Tab select · [ ] change · O hide"
        } else {
            "Tab select, [ ] change, O hide"
        };
        ink(ui, inner.take_top(1), hint, p.muted);
        inner.take_top(1);
        let footer = match (self.model_viewer.error(), self.model_viewer.info()) {
            (Some(error), _) => Some((error.to_owned(), p.warning)),
            (None, Some(info)) if !info.summary.is_empty() => Some((info.summary, p.muted)),
            _ => None,
        };
        if let Some((message, color)) = footer
            && inner.height > 5
        {
            let rect = inner.take_bottom(2);
            for (line, value) in trend_ui::wrap(&message, rect.width)
                .iter()
                .take(2)
                .enumerate()
            {
                ink(ui, rect.row(line as u16), value, color);
            }
        }
        // Lines: a heading whenever the group changes, then one row per option.
        let mut lines: Vec<(Option<usize>, String)> = Vec::new();
        let mut group = None;
        for (index, option) in self.model_viewer.options().iter().enumerate() {
            if group != Some(option.group.as_str()) {
                if !lines.is_empty() {
                    lines.push((None, String::new()));
                }
                lines.push((None, option.group.clone()));
                group = Some(option.group.as_str());
            }
            lines.push((Some(index), option.label.clone()));
        }
        let rows = usize::from(inner.height);
        if rows == 0 {
            return;
        }
        let selected = self.model_viewer.selected_option();
        let selected_line = lines
            .iter()
            .position(|(index, _)| *index == Some(selected))
            .unwrap_or(0);
        let first = selected_line
            .saturating_sub(rows.saturating_sub(1))
            .min(lines.len().saturating_sub(rows));
        let (left, right) = if self.unicode {
            ("‹", "›")
        } else {
            ("<", ">")
        };
        for (offset, (index, label)) in lines.iter().enumerate().skip(first).take(rows) {
            let row = inner.row((offset - first) as u16);
            let Some(index) = *index else {
                ui.heading(row, label);
                continue;
            };
            let option = &self.model_viewer.options()[index];
            let value = option
                .choices
                .get(option.current)
                .map_or("", String::as_str);
            let shown = format!("{left} {value} {right}");
            let response = ui.option_row(row, label, &shown, index == selected);
            // Colour rows show the colour as a small swatch before the value.
            if let Some([r, g, b]) = self.model_viewer.option_swatch(index) {
                let x = row.right().saturating_sub(width_of(&shown) as u16 + 4);
                if x > row.x + 8 {
                    on(ui, x, row.y, "  ", p.text, Color::rgb(r, g, b));
                }
            }
            self.hit(row, HitTarget::ViewerModelOption(index));
            if response.clicked {
                let wide = width_of(&shown) as u16;
                let value_x = row.right().saturating_sub(wide + 1);
                let target = if ui.clicked(Rect::new(value_x, row.y, 2, 1)) {
                    HitTarget::ViewerModelOptionStep(index, -1)
                } else if ui.clicked(Rect::new(value_x + wide.saturating_sub(2), row.y, 3, 1)) {
                    HitTarget::ViewerModelOptionStep(index, 1)
                } else {
                    HitTarget::ViewerModelOption(index)
                };
                actions.push(Action::Hit(target));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Windows of words: the keys, about, properties.

const KEYS: &str = "Enter  open        Backspace  up a folder\n\
Alt+Left / Alt+Right  back and forward\n\
Arrows  move        Home / End  first and last\n\
Ctrl+L  type a path        Ctrl+F  search\n\
Ctrl+1 / Ctrl+2  grid or list        F5  refresh\n\
Ctrl+,  settings        Ctrl+Q  quit\n\
\n\
In a viewer: Esc closes; Space plays or pauses; arrows seek,\n\
pan or turn; + and - zoom; P opens the pixel view.";

impl ExplorerUi {
    fn notes<E: CellEncoder>(
        &mut self,
        ui: &mut Ui<'_, E>,
        state: &ExplorerState,
        actions: &mut Vec<Action>,
    ) {
        let Some(note) = self.note else {
            return;
        };
        match note {
            Note::Keys => {
                if ui.dialog("Keys", KEYS, &["Close"]).is_some() {
                    self.note = None;
                }
            }
            Note::About => {
                let font = crate::logo::font_name()
                    .map_or_else(String::new, |name| format!("\n\nToday's logo font: {name}"));
                let message = format!(
                    "ExploreMinal: a file explorer in the terminal.\n\
                     Rendered by TRend, with its interface kit.{font}"
                );
                if ui.dialog("About", &message, &["Close"]).is_some() {
                    self.note = None;
                }
            }
            Note::Properties(index) => {
                let Some(entry) = state.listing.entries.get(index) else {
                    self.note = None;
                    return;
                };
                let message = format!(
                    "{}\n\nType: {}\nSize: {}\nModified: {}\nWhere: {}",
                    entry.name,
                    kind_label(entry.kind),
                    format_size(entry.size, entry.kind),
                    format_modified(entry.modified),
                    entry
                        .path
                        .parent()
                        .map_or_else(String::new, |folder| folder.display().to_string()),
                );
                match ui.dialog("Properties", &message, &["Copy path", "Close"]) {
                    Some(0) => {
                        actions.push(Action::Copy(entry.path.display().to_string()));
                        self.note = None;
                    }
                    Some(_) => self.note = None,
                    None => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs::File;
    use std::thread;
    use std::time::{Duration, Instant};

    use tempfile::tempdir;
    use trend::{HalfBlock, Surface, TerminalCapabilities, TerminalColorMode, Viewport};
    use trend_term::{Event, KeyState, MouseButton};
    use trend_ui::UiState;

    use super::*;
    use crate::filesystem::{
        DirectoryListing, FileEntry, FileType, Filesystem, LocalFilesystem, Permissions,
    };
    use crate::state::{NavigationHistory, SelectionState};

    /// The interface drawn with no terminal behind it.
    struct Screen {
        surface: Surface<HalfBlock>,
        kit: UiState,
        ui: ExplorerUi,
    }

    impl Screen {
        fn new(width: u16, height: u16, unicode: bool) -> Self {
            let capabilities = TerminalCapabilities {
                color: TerminalColorMode::TrueColor,
                unicode,
            };
            let surface =
                Surface::new(HalfBlock, Viewport { width, height }, capabilities).unwrap();
            let mut kit = UiState::new();
            kit.set_tab_focus(false);
            Self {
                surface,
                kit,
                ui: ExplorerUi::new(unicode),
            }
        }

        fn resize(&mut self, width: u16, height: u16) {
            self.surface.resize(Viewport { width, height }).unwrap();
        }

        fn draw(&mut self, state: &ExplorerState, volumes: &[Volume]) -> Vec<Action> {
            let theme = theme(self.ui.unicode, MotionLevel::Off, state.settings.skin);
            let mut frame = self.kit.frame(&mut self.surface, &theme);
            let actions = self.ui.frame(&mut frame, state, volumes);
            frame.finish().unwrap();
            actions
        }

        fn text(&mut self) -> String {
            let cells = self.surface.cells();
            cells
                .cells()
                .chunks(usize::from(cells.width()))
                .map(|row| {
                    row.iter()
                        .filter_map(|cell| char::from_u32(cell.glyph))
                        .collect::<String>()
                })
                .collect::<Vec<_>>()
                .join("\n")
        }

        fn mouse(&mut self, action: MouseAction, x: u16, y: u16) {
            self.kit.handle(&Event::Mouse {
                action,
                column: x,
                row: y,
                modifiers: trend_term::Modifiers::default(),
            });
        }

        fn click(&mut self, x: u16, y: u16) {
            self.mouse(MouseAction::Down(MouseButton::Left), x, y);
            self.mouse(MouseAction::Up(MouseButton::Left), x, y);
        }

        fn key(&mut self, key: KitKey) {
            self.kit.handle(&Event::Key {
                key,
                modifiers: trend_term::Modifiers::default(),
                state: KeyState::Press,
            });
        }

        fn target(&self, target: HitTarget) -> Rect {
            self.ui
                .hits
                .iter()
                .find(|hit| hit.target == target)
                .unwrap_or_else(|| panic!("{target:?} is not on the screen"))
                .rect
        }
    }

    fn state_with(entries: Vec<FileEntry>) -> ExplorerState {
        ExplorerState {
            current_directory: PathBuf::from("large"),
            listing: DirectoryListing {
                path: PathBuf::from("large"),
                entries,
                unreadable_entries: 0,
            },
            history: NavigationHistory::default(),
            selection: SelectionState::default(),
            view_mode: ViewMode::Grid,
            address_input: None,
            search_input: None,
            search_query: String::new(),
            // Nothing moves, so a click lands where the last frame drew.
            settings: crate::settings::ExplorerSettings {
                motion: MotionLevel::Off,
                ..crate::settings::ExplorerSettings::default()
            },
            settings_panel: None,
            viewer: None,
            status_message: None,
            pending_archive: None,
        }
    }

    fn text_entry(index: usize) -> FileEntry {
        FileEntry {
            name: format!("item {index:05}.txt"),
            path: PathBuf::from(format!("item {index:05}.txt")),
            kind: FileType::Text,
            size: index as u64,
            modified: None,
            permissions: Permissions::default(),
            hidden: false,
            extension: Some("txt".into()),
            icon_kind: IconKind::Text,
        }
    }

    #[test]
    fn every_size_draws_a_whole_screen() {
        let directory = tempdir().unwrap();
        File::create(directory.path().join("résumé.txt")).unwrap();
        let mut state = ExplorerState::load(&LocalFilesystem, directory.path()).unwrap();
        state.settings.motion = MotionLevel::Off;
        let volumes = LocalFilesystem.volumes().unwrap();
        let mut screen = Screen::new(120, 40, true);
        for &(width, height) in &[(120, 40), (40, 12), (80, 24), (20, 6), (240, 72), (3, 2)] {
            screen.resize(width, height);
            for open in [false, true] {
                state.settings_panel = open.then(Default::default);
                screen.draw(&state, &volumes);
                let cells = screen.surface.cells();
                assert_eq!((cells.width(), cells.height()), (width, height));
                if width >= 4 {
                    let bad: Vec<(usize, u32)> = cells
                        .cells()
                        .iter()
                        .enumerate()
                        .filter(|(_, cell)| cell.background == Color::DEFAULT)
                        .map(|(at, cell)| (at, cell.glyph))
                        .take(5)
                        .collect();
                    assert!(
                        bad.is_empty(),
                        "{width}x{height} open {open}: {bad:?} of {}",
                        cells.width()
                    );
                }
            }
        }
        state.settings_panel = None;
        screen.resize(120, 40);
        screen.draw(&state, &volumes);
        assert!(screen.text().contains("résumé.txt"));
        assert!(screen.text().contains("File"));
    }

    #[test]
    fn an_entry_is_selected_by_a_click_and_opened_by_a_double_click() {
        let state = state_with((0..3).map(text_entry).collect());
        let mut screen = Screen::new(120, 40, true);
        screen.draw(&state, &[]);
        let card = screen.target(HitTarget::Entry(1));
        screen.click(card.x + 2, card.y + 2);
        let actions = screen.draw(&state, &[]);
        assert!(actions.contains(&Action::Hit(HitTarget::Entry(1))));
        screen.click(card.x + 2, card.y + 2);
        let actions = screen.draw(&state, &[]);
        assert!(actions.contains(&Action::Open(1)), "{actions:?}");
    }

    #[test]
    fn the_settings_window_takes_every_click_and_key() {
        let mut state = state_with((0..3).map(text_entry).collect());
        let mut screen = Screen::new(120, 40, true);
        screen.draw(&state, &[]);
        let card = screen.target(HitTarget::Entry(0));
        state.open_settings();
        screen.draw(&state, &[]);
        assert!(screen.text().contains("Settings"));
        assert!(screen.text().contains("Theme"));
        assert!(
            screen.text().contains("Pictures"),
            "the sections are listed"
        );
        assert!(
            !screen.text().contains("Developer\n"),
            "not without developer options"
        );
        // Under the window nothing hears the click.
        screen.click(card.x + 1, card.y + 1);
        let actions = screen.draw(&state, &[]);
        assert!(
            !actions
                .iter()
                .any(|action| matches!(action, Action::Hit(HitTarget::Entry(_)))),
            "{actions:?}"
        );
        // A section's name shows its settings; a setting's name selects it; a choice picks
        // it; the arrows are the app's.
        let folders = screen.target(HitTarget::SettingFocus(1));
        screen.click(folders.x + 1, folders.y);
        let actions = screen.draw(&state, &[]);
        assert!(
            actions.contains(&Action::Hit(HitTarget::SettingFocus(1))),
            "{actions:?}"
        );
        state.select_setting(2);
        screen.draw(&state, &[]);
        let row = screen.target(HitTarget::Setting(2));
        screen.click(row.x + 3, row.y);
        screen.key(KitKey::Down);
        let actions = screen.draw(&state, &[]);
        assert!(
            actions.contains(&Action::Hit(HitTarget::SettingFocus(2))),
            "{actions:?}"
        );
        assert!(actions.contains(&Action::Key(Key::Down, Modifiers::default())));
        let spacious = screen.target(HitTarget::SettingChoice(2, 2));
        screen.click(spacious.x + 1, spacious.y);
        let actions = screen.draw(&state, &[]);
        assert!(
            actions.contains(&Action::Hit(HitTarget::SettingChoice(2, 2))),
            "{actions:?}"
        );
        // Every row shown can be reached at any size, the developer ones with them on.
        for developer in [false, true] {
            state.settings.developer = developer;
            for (width, height) in [(40, 14), (80, 24), (240, 72)] {
                screen.resize(width, height);
                for selected in crate::settings::visible_rows(developer) {
                    state.select_setting(selected);
                    screen.draw(&state, &[]);
                    screen.target(HitTarget::Setting(selected));
                }
            }
        }
    }

    #[test]
    fn the_menu_bar_opens_and_chooses() {
        let state = state_with((0..3).map(text_entry).collect());
        let mut screen = Screen::new(100, 30, true);
        screen.draw(&state, &[]);
        // "View" is the second title.
        screen.click(10, 0);
        screen.draw(&state, &[]);
        assert!(screen.text().contains("Thumbnails"));
        assert!(screen.text().contains("Bigger cards"));
        let lines = screen.text();
        let row = lines
            .lines()
            .position(|line| line.contains("List") && line.contains("Ctrl+2"))
            .unwrap() as u16;
        screen.click(11, row);
        let actions = screen.draw(&state, &[]);
        assert!(
            actions.contains(&Action::Command(ExplorerCommand::SetView(ViewMode::List))),
            "{actions:?}"
        );
    }

    #[test]
    fn the_search_box_filters_as_you_type() {
        let mut state = state_with((0..3).map(text_entry).collect());
        let mut screen = Screen::new(120, 40, true);
        state.focus_search();
        let actions = screen.draw(&state, &[]);
        assert!(actions.contains(&Action::SearchFocused));
        state.search_input = None;
        screen.key(KitKey::Char('1'));
        let actions = screen.draw(&state, &[]);
        assert!(actions.contains(&Action::Search("1".into())), "{actions:?}");
        screen.key(KitKey::Enter);
        let actions = screen.draw(&state, &[]);
        assert!(actions.contains(&Action::SearchDone), "{actions:?}");
    }

    #[test]
    fn a_typed_path_is_gone_to() {
        let mut state = state_with((0..3).map(text_entry).collect());
        let mut screen = Screen::new(120, 40, true);
        state.focus_address();
        screen.draw(&state, &[]);
        // The whole path is selected, so typing replaces it.
        for letter in "elsewhere".chars() {
            screen.key(KitKey::Char(letter));
        }
        screen.key(KitKey::Enter);
        let actions = screen.draw(&state, &[]);
        assert!(
            actions.contains(&Action::GoTo(PathBuf::from("elsewhere"))),
            "{actions:?}"
        );
    }

    #[test]
    fn integrated_text_viewer_renders_utf8_and_is_modal() {
        let directory = tempdir().unwrap();
        fs::write(directory.path().join("notes.txt"), "alpha\nbéta\ngamma").unwrap();
        let mut state = ExplorerState::load(&LocalFilesystem, directory.path()).unwrap();
        let entry = state.listing.entries[0].clone();
        assert!(state.open_integrated_viewer(entry));
        let mut screen = Screen::new(80, 24, false);
        screen.draw(&state, &[]);
        let text = screen.text();
        assert!(text.contains("alpha") && text.contains("béta"));
        let close = screen.target(HitTarget::ViewerClose);
        screen.key(KitKey::Char(' '));
        let actions = screen.draw(&state, &[]);
        // Space is the viewer's own key, not the close button's.
        assert!(!actions.contains(&Action::Hit(HitTarget::ViewerClose)));
        assert!(actions.contains(&Action::Key(Key::Character(' '), Modifiers::default())));
        screen.click(close.x + 1, close.y);
        let actions = screen.draw(&state, &[]);
        assert!(
            actions.contains(&Action::Hit(HitTarget::ViewerClose)),
            "{actions:?}"
        );
    }

    #[test]
    fn static_photo_viewer_exposes_transform_controls() {
        let directory = tempdir().unwrap();
        let path = directory.path().join("photo.png");
        fs::copy("test-media/ColorTest.png", &path).unwrap();
        let mut state = ExplorerState::load(&LocalFilesystem, directory.path()).unwrap();
        assert!(state.open_integrated_viewer(state.listing.entries[0].clone()));
        let mut screen = Screen::new(80, 24, false);
        let started = Instant::now();
        loop {
            screen.draw(&state, &[]);
            if screen.ui.viewer_is_static_image() {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::yield_now();
        }
        screen.draw(&state, &[]);
        for target in [
            HitTarget::ViewerPhotoFit,
            HitTarget::ViewerPhotoZoomOut,
            HitTarget::ViewerPhotoZoomIn,
            HitTarget::ViewerPhotoReset,
        ] {
            screen.target(target);
        }
        let ui = &mut screen.ui;
        ui.zoom_photo(25);
        ui.pan_photo(2, -1);
        ui.cycle_photo_fit();
        assert_eq!(ui.media_viewer.photo_zoom(), 125);
        assert_eq!(ui.media_viewer.photo_fit(), FitMode::Cover);
        ui.reset_photo_view();
        assert_eq!(ui.media_viewer.photo_zoom(), 100);
        assert_eq!(ui.media_viewer.photo_fit(), FitMode::Contain);
    }

    #[test]
    fn very_large_directory_draws_only_visible_cards_and_reveals_selection() {
        let mut state = state_with((0..10_000).map(text_entry).collect());
        state.selection.selected = Some(9_999);
        let mut screen = Screen::new(120, 40, true);
        screen.draw(&state, &[]);
        screen.target(HitTarget::Entry(9_999));
        assert!(screen.ui.hits.len() < 100);
    }

    #[test]
    fn material_directory_replaces_fallback_cells_with_real_thumbnails() {
        let path = Path::new("test-media/ColorTest.png");
        let entry = LocalFilesystem.stat(path).unwrap();
        let mut state = state_with(vec![entry]);
        state.current_directory = path.parent().unwrap().to_path_buf();
        state.listing.path = state.current_directory.clone();
        let mut screen = Screen::new(120, 40, true);
        screen.draw(&state, &[]);
        let initial = screen.surface.cells().cells().to_vec();
        let started = Instant::now();
        loop {
            screen.draw(&state, &[]);
            if screen.surface.cells().cells() != initial {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn the_right_click_menu_offers_an_entrys_properties() {
        let state = state_with((0..3).map(text_entry).collect());
        let mut screen = Screen::new(120, 40, true);
        screen.draw(&state, &[]);
        let card = screen.target(HitTarget::Entry(2));
        screen.mouse(
            MouseAction::Down(MouseButton::Right),
            card.x + 2,
            card.y + 2,
        );
        screen.mouse(MouseAction::Up(MouseButton::Right), card.x + 2, card.y + 2);
        let actions = screen.draw(&state, &[]);
        assert!(actions.contains(&Action::Hit(HitTarget::Entry(2))));
        let text = screen.text();
        let row = text
            .lines()
            .position(|line| line.contains("Properties"))
            .expect("the menu is open") as u16;
        let column = text
            .lines()
            .nth(usize::from(row))
            .unwrap()
            .find("Properties")
            .unwrap();
        let column = text.lines().nth(usize::from(row)).unwrap()[..column]
            .chars()
            .count() as u16;
        screen.click(column + 1, row);
        screen.draw(&state, &[]);
        screen.draw(&state, &[]);
        assert!(screen.text().contains("Modified:"), "{}", screen.text());
    }

    #[test]
    fn the_path_lists_a_folders_folders_and_goes_to_the_one_chosen() {
        let mut state = state_with((0..3).map(text_entry).collect());
        state.current_directory = PathBuf::from("/home/someone/pictures");
        let mut screen = Screen::new(140, 36, true);
        screen.draw(&state, &[]);
        let row = screen.text();
        let line = row
            .lines()
            .position(|line| line.contains("someone") && line.contains("pictures"))
            .expect("the path is shown");
        let text: Vec<char> = row.lines().nth(line).unwrap().chars().collect();
        // The › after "someone".
        let name = text
            .windows(7)
            .position(|window| window.iter().collect::<String>() == "someone")
            .unwrap();
        let after = (name..text.len()).find(|&at| text[at] == '›').unwrap() as u16;
        screen.click(after, line as u16);
        let actions = screen.draw(&state, &[]);
        assert!(
            actions.contains(&Action::ListFolders(PathBuf::from("/home/someone"))),
            "{actions:?}"
        );
        screen.ui.show_folders(
            Path::new("/home/someone"),
            vec!["music".into(), "pictures".into()],
        );
        screen.draw(&state, &[]);
        let shown = screen.text();
        let music = shown
            .lines()
            .position(|line| line.contains("music"))
            .expect("the list is open");
        let column = shown
            .lines()
            .nth(music)
            .unwrap()
            .chars()
            .position(|c| c == 'm')
            .unwrap();
        screen.click(column as u16 + 1, music as u16);
        let actions = screen.draw(&state, &[]);
        assert!(
            actions.contains(&Action::GoTo(PathBuf::from("/home/someone/music"))),
            "{actions:?}"
        );
        assert!(screen.ui.crumb_menu.is_none());
    }

    #[test]
    fn a_long_path_keeps_its_end_behind_a_list_of_the_rest() {
        let parts = path_parts(Path::new("/a/bb/ccc/dddd/eeeee/ffffff"));
        let crumbs = crumb_layout(&parts, Rect::new(0, 0, 30, 1), true);
        assert_eq!(crumbs[0].kind, CrumbKind::Hidden);
        assert_eq!(
            crumbs.last().unwrap().kind,
            CrumbKind::Part(parts.len() - 1)
        );
        assert!(crumbs.iter().all(|crumb| crumb.rect.right() <= 30));
        // With room, every part shows and none is hidden.
        let crumbs = crumb_layout(&parts, Rect::new(0, 0, 80, 1), true);
        assert!(crumbs.iter().all(|crumb| crumb.kind != CrumbKind::Hidden));
        assert_eq!(crumbs[0].label.trim(), "/");
    }

    #[test]
    fn times_read_as_minutes_and_seconds_or_hours() {
        use std::time::Duration;
        assert_eq!(clock(Duration::from_secs(7)), "0:07");
        assert_eq!(clock(Duration::from_secs(125)), "2:05");
        assert_eq!(clock(Duration::from_secs(3725)), "1:02:05");
    }

    #[test]
    fn path_parts_run_from_the_top() {
        let parts = path_parts(Path::new("/home/someone/pictures"));
        let names: Vec<&str> = parts.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["/", "home", "someone", "pictures"]);
        assert_eq!(parts[1].1, PathBuf::from("/home"));
    }

    #[test]
    fn one_card_per_row_draws_at_any_size() {
        for columns in 1..=3_u8 {
            let mut state = state_with((0..12).map(text_entry).collect());
            state.settings.cards_per_row = columns;
            for (width, height) in [
                (120, 34),
                (80, 24),
                (240, 72),
                (40, 12),
                (320, 90),
                (400, 120),
            ] {
                let mut screen = Screen::new(width, height, true);
                screen.draw(&state, &[]);
                for selected in [0, 5, 11] {
                    state.selection.selected = Some(selected);
                    screen.draw(&state, &[]);
                }
            }
        }
    }
}
