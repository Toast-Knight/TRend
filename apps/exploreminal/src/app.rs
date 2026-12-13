//! The program itself: the event loop, and what keys, clicks and menu commands do.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::archives::{ArchiveBrowser, ArchiveEvent};
use crate::commands::{ExplorerCommand, command_for};
use crate::filesystem::{FileType, Filesystem, LocalFilesystem, Volume};
use crate::input::{InputEvent, Key, Modifiers};
use crate::layout::ExplorerLayout;
use crate::media::{ApplicationDispatcher, SystemDispatcher, ViewerKind};
use crate::pixel_host::{self, PixelHost};
use crate::settings::ExplorerSettings;
use crate::state::{ExplorerState, ViewMode};
use crate::terminal::capabilities;
use crate::ui::{self, Action, ExplorerUi, HitTarget};
use crate::view::GridMetrics;
use trend::{HalfBlock, Surface, TerminalCapabilities, Viewport};
use trend_term::{Event, Session, SessionOptions};
use trend_ui::UiState;

/// The surface the interface is drawn on, for these settings' colours and output.
fn surface_for(
    viewport: Viewport,
    detected: TerminalCapabilities,
    session: &Session,
    settings: &ExplorerSettings,
) -> Result<Surface<HalfBlock>, trend::RenderError> {
    let mut surface = Surface::new(
        HalfBlock,
        viewport,
        TerminalCapabilities {
            color: settings.color_fidelity.mode(),
            unicode: detected.unicode,
        },
    )?;
    surface.set_cell_aspect(session.info().cell_aspect())?;
    surface.set_output_options(settings.output_options());
    Ok(surface)
}

/// Runs ExploreMinal: opens the folder named on the command line (or the current one) and
/// shows it until the user quits. Plug-ins added with [`crate::plugins::install`] before this
/// are in use.
pub fn run() -> Result<(), Box<dyn std::error::Error>> {
    let initial = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or(std::env::current_dir()?);
    let filesystem = LocalFilesystem;
    let mut state = ExplorerState::load(&filesystem, &initial)?;
    let mut notice = None;
    match ExplorerSettings::load() {
        Ok(settings) => state.settings = settings,
        Err(error) => notice = Some(format!("Settings could not be loaded: {error}")),
    }
    let mut persisted_settings = state.settings;
    let volumes = filesystem.volumes().unwrap_or_default();
    let detected = capabilities();
    let mut session = Session::enter(
        SessionOptions::new()
            .with_mouse(true)
            .with_key_releases(false)
            .with_title("ExploreMinal"),
    )?;
    if state.settings.start_music {
        crate::startup::play_in_background();
    }
    let mut viewport = session.info().viewport;
    let mut surface = surface_for(viewport, detected, &session, &state.settings)?;
    let mut drawn_for = (
        state.settings.color_fidelity,
        state.settings.output_options(),
    );
    let mut kit = UiState::new();
    // Tab is the settings' and the model viewer's own key.
    kit.set_tab_focus(false);
    if let Some(notice) = notice {
        kit.toast(notice);
    }
    // Started on the first P in the media viewer.
    let mut pixel_host: Option<PixelHost> = None;
    let mut ui = ExplorerUi::new(detected.unicode);
    let mut dispatcher = SystemDispatcher;
    let mut running = true;
    let mut archives = ArchiveBrowser::default();

    while running {
        // Wait a little for something to happen, then take everything that did.
        if let Some(event) = session.poll(Duration::from_millis(30))? {
            let mut next = Some(event);
            while let Some(event) = next {
                if let Event::Resize(size) = event {
                    viewport = size;
                    surface.resize(size)?;
                }
                kit.handle(&event);
                next = session.poll_now()?;
            }
        }
        let wanted = (
            state.settings.color_fidelity,
            state.settings.output_options(),
        );
        if wanted != drawn_for {
            drawn_for = wanted;
            surface = surface_for(viewport, detected, &session, &state.settings)?;
            session.clear()?;
        }
        let theme = ui::theme(detected.unicode, state.settings.motion, state.settings.skin);
        let actions = {
            let mut frame = kit.frame(&mut surface, &theme);
            let actions = ui.frame(&mut frame, &state, &volumes);
            frame.finish()?;
            actions
        };
        session.present(&mut surface)?;

        for action in actions {
            if !apply_action(
                action,
                &mut ui,
                &filesystem,
                &volumes,
                &mut state,
                &mut dispatcher,
                &mut pixel_host,
                viewport,
            ) {
                running = false;
            }
        }
        crate::gpu::set_drawing(state.settings.drawing);
        crate::gpu::set_pixel_view(ui.pixel_view_active());
        // The pixel view is a developer option: turned off, it stops.
        if !state.settings.developer && ui.pixel_view_active() {
            toggle_pixel_view(&mut ui, &mut state, &mut pixel_host);
        }
        if let Some(archive) = state.pending_archive.take() {
            let event = archives.open(&archive);
            apply_archive_event(event, &filesystem, &mut state);
        }
        if let Some(event) = archives.poll() {
            apply_archive_event(event, &filesystem, &mut state);
        }
        if let Some(text) = kit.take_copied() {
            copy_to_clipboard(&text)?;
        }
        if let Some(message) = state.status_message.take() {
            kit.toast(message);
        }
        persist_settings_if_changed(&mut persisted_settings, &mut state);
    }
    persist_settings_if_changed(&mut persisted_settings, &mut state);
    Ok(())
}

/// Hands text to the terminal's clipboard (OSC 52), which most terminals take.
fn copy_to_clipboard(text: &str) -> io::Result<()> {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = text.as_bytes();
    let mut encoded = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let value = chunk
            .iter()
            .enumerate()
            .fold(0_u32, |value, (index, &byte)| {
                value | u32::from(byte) << (16 - 8 * index)
            });
        for index in 0..4 {
            if index <= chunk.len() {
                encoded.push(char::from(TABLE[(value >> (18 - 6 * index) & 63) as usize]));
            } else {
                encoded.push('=');
            }
        }
    }
    let mut out = io::stdout().lock();
    write!(out, "\x1b]52;c;{encoded}\x07")?;
    out.flush()
}

/// Carries out one thing the person did. Returns `false` to quit.
#[allow(clippy::too_many_arguments)]
fn apply_action(
    action: Action,
    ui: &mut ExplorerUi,
    filesystem: &LocalFilesystem,
    volumes: &[Volume],
    state: &mut ExplorerState,
    dispatcher: &mut impl ApplicationDispatcher,
    pixel_host: &mut Option<PixelHost>,
    viewport: Viewport,
) -> bool {
    match action {
        Action::Hit(target) => {
            handle_hit(
                Some(target),
                ui,
                filesystem,
                volumes,
                state,
                false,
                dispatcher,
            );
        }
        Action::Open(index) => {
            handle_hit(
                Some(HitTarget::Entry(index)),
                ui,
                filesystem,
                volumes,
                state,
                true,
                dispatcher,
            );
        }
        Action::Command(command) => {
            return apply_command(command, filesystem, state, dispatcher);
        }
        Action::GoTo(path) => {
            if let Err(error) = state.navigate(filesystem, &path) {
                state.status_message = Some(error.to_string());
            }
        }
        Action::CancelAddress => state.cancel_address(),
        Action::Search(text) => {
            state.search_query = text;
            if !state.search_query.is_empty() {
                state.select_first_match();
            }
        }
        Action::SearchDone => state.select_first_match(),
        Action::SearchFocused => state.search_input = None,
        Action::OpenWithSystem(index) => {
            if let Some(entry) = state.listing.entries.get(index).cloned() {
                state.status_message = Some(match dispatcher.open(&entry) {
                    Ok(()) => format!("Opened {}", entry.name),
                    Err(error) => error.to_string(),
                });
            }
        }
        Action::Copy(text) => {
            state.status_message = Some(match copy_to_clipboard(&text) {
                Ok(()) => "Path copied".to_owned(),
                Err(error) => error.to_string(),
            });
        }
        Action::ScrollText(lines) => state.scroll_viewer(lines),
        Action::ListFolders(folder) => {
            let names = filesystem
                .list_directory(&folder)
                .map(|listing| {
                    listing
                        .entries
                        .into_iter()
                        .filter(|entry| entry.is_directory() && !entry.hidden)
                        .map(|entry| entry.name)
                        .collect()
                })
                .unwrap_or_default();
            ui.show_folders(&folder, names);
        }
        Action::Key(key, modifiers) => {
            return handle_key(
                key, modifiers, ui, filesystem, state, dispatcher, pixel_host, viewport,
            );
        }
    }
    true
}

/// A key no part of the interface used. Returns `false` to quit.
#[allow(clippy::too_many_arguments)]
fn handle_key(
    key: Key,
    modifiers: Modifiers,
    ui: &mut ExplorerUi,
    filesystem: &LocalFilesystem,
    state: &mut ExplorerState,
    dispatcher: &mut impl ApplicationDispatcher,
    pixel_host: &mut Option<PixelHost>,
    viewport: Viewport,
) -> bool {
    if modifiers.control && matches!(key, Key::Character('q' | 'Q')) {
        return false;
    }
    if state.settings_panel.is_some() {
        if modifiers.control && matches!(key, Key::Character(',')) {
            state.close_settings();
        } else {
            handle_settings_key(key, state);
        }
        return true;
    }
    if state.viewer.is_some() {
        if modifiers.control && matches!(key, Key::Character(',')) {
            state.open_settings();
        } else {
            handle_viewer_key(key, modifiers, ui, state, pixel_host);
        }
        return true;
    }
    if state.address_input.is_some() {
        // The address field has every key it wants; Esc leaves it.
        if key == Key::Escape {
            state.cancel_address();
        }
        return true;
    }
    // The menu bar takes rows from the top.
    let menu = ui.menu_height(viewport.width, viewport.height);
    let layout = ExplorerLayout::calculate(viewport.width, viewport.height.saturating_sub(menu));
    let columns = GridMetrics::for_pane(
        layout.content.width,
        layout.content.height,
        state.settings.card_size,
        layout.scale,
        state.settings.cards_per_row,
        state.settings.rows_on_screen,
    )
    .columns;
    match command_for(InputEvent::KeyDown { key, modifiers }, columns) {
        Some(command) => apply_command(command, filesystem, state, dispatcher),
        None => true,
    }
}

fn persist_settings_if_changed(
    persisted_settings: &mut ExplorerSettings,
    state: &mut ExplorerState,
) {
    if let Err(error) = persist_settings(persisted_settings, state.settings, ExplorerSettings::save)
    {
        state.status_message = Some(format!("Settings could not be saved: {error}"));
    }
}

fn persist_settings<F>(
    persisted_settings: &mut ExplorerSettings,
    current: ExplorerSettings,
    save: F,
) -> io::Result<()>
where
    F: FnOnce(ExplorerSettings) -> io::Result<()>,
{
    if *persisted_settings == current {
        return Ok(());
    }
    save(current)?;
    *persisted_settings = current;
    Ok(())
}

fn apply_command(
    command: ExplorerCommand,
    filesystem: &LocalFilesystem,
    state: &mut ExplorerState,
    dispatcher: &mut impl ApplicationDispatcher,
) -> bool {
    let result = match command {
        ExplorerCommand::Back => state.back(filesystem).map(|_| ()),
        ExplorerCommand::Forward => state.forward(filesystem).map(|_| ()),
        ExplorerCommand::Parent => state.parent(filesystem).map(|_| ()),
        ExplorerCommand::Refresh => state.refresh(filesystem),
        ExplorerCommand::Home => navigate_home(filesystem, state),
        ExplorerCommand::Activate => activate(filesystem, state, dispatcher),
        ExplorerCommand::ClearSelection => {
            state.clear_selection();
            state.cancel_address();
            Ok(())
        }
        ExplorerCommand::SelectFirst => {
            if state.search_query.is_empty() {
                state.select_first()
            } else {
                state.select_first_match()
            }
            Ok(())
        }
        ExplorerCommand::SelectLast => {
            if state.search_query.is_empty() {
                state.select_last()
            } else {
                state.select_last_match()
            }
            Ok(())
        }
        ExplorerCommand::SelectDelta(delta) => {
            if state.search_query.is_empty() {
                state.select_delta(delta)
            } else {
                state.select_matching_delta(delta)
            }
            Ok(())
        }
        ExplorerCommand::SelectGrid { columns, rows } => {
            let delta_columns = if state.view_mode == ViewMode::List {
                1
            } else {
                columns
            };
            if state.search_query.is_empty() {
                state.select_grid(delta_columns, rows);
            } else {
                state.select_matching_delta(rows.saturating_mul(delta_columns as isize));
            }
            Ok(())
        }
        ExplorerCommand::SetView(mode) => {
            state.set_view_mode(mode);
            Ok(())
        }
        ExplorerCommand::FocusAddress => {
            state.focus_address();
            Ok(())
        }
        ExplorerCommand::FocusSearch => {
            state.focus_search();
            Ok(())
        }
        ExplorerCommand::ToggleSettings => {
            if state.settings_panel.is_some() {
                state.close_settings();
            } else {
                state.open_settings();
            }
            Ok(())
        }
        ExplorerCommand::Quit => return false,
    };
    if let Err(error) = result {
        state.status_message = Some(error.to_string());
    }
    true
}

fn handle_hit(
    hit: Option<HitTarget>,
    ui: &mut ExplorerUi,
    filesystem: &LocalFilesystem,
    volumes: &[Volume],
    state: &mut ExplorerState,
    activate_entry: bool,
    dispatcher: &mut impl ApplicationDispatcher,
) {
    let result = match hit {
        Some(HitTarget::Back) => state.back(filesystem).map(|_| ()),
        Some(HitTarget::Forward) => state.forward(filesystem).map(|_| ()),
        Some(HitTarget::Parent) => state.parent(filesystem).map(|_| ()),
        Some(HitTarget::Refresh) => state.refresh(filesystem),
        Some(HitTarget::Home) => navigate_home(filesystem, state),
        Some(HitTarget::Address) => {
            state.focus_address();
            Ok(())
        }
        Some(HitTarget::Navigation(index)) => volumes
            .get(index)
            .map_or(Ok(()), |volume| state.navigate(filesystem, &volume.path)),
        Some(HitTarget::Entry(index)) => {
            state.select(index);
            if activate_entry {
                activate(filesystem, state, dispatcher)
            } else {
                Ok(())
            }
        }
        Some(HitTarget::GridView) => {
            state.set_view_mode(ViewMode::Grid);
            Ok(())
        }
        Some(HitTarget::ListView) => {
            state.set_view_mode(ViewMode::List);
            Ok(())
        }
        Some(HitTarget::Settings) => {
            state.open_settings();
            Ok(())
        }
        Some(HitTarget::Setting(index)) => {
            state.select_setting(index);
            state.adjust_setting(index, 1);
            Ok(())
        }
        Some(HitTarget::SettingStep(index, direction)) => {
            state.select_setting(index);
            state.adjust_setting(index, isize::from(direction));
            Ok(())
        }
        Some(HitTarget::SettingChoice(index, choice)) => {
            state.select_setting(index);
            state.choose_setting(index, choice);
            Ok(())
        }
        Some(HitTarget::SettingsPanel | HitTarget::MenuArea) => Ok(()),
        Some(HitTarget::SettingFocus(index)) => {
            state.select_setting(index);
            Ok(())
        }
        Some(HitTarget::CloseSettings) => {
            state.close_settings();
            Ok(())
        }
        Some(HitTarget::ViewerClose) => {
            state.close_viewer();
            ui.close_viewer();
            Ok(())
        }
        Some(HitTarget::ViewerStep(direction)) => {
            state.step_media_viewer(isize::from(direction));
            Ok(())
        }
        Some(HitTarget::ViewerPlayPause) => {
            ui.toggle_viewer_playback();
            Ok(())
        }
        Some(HitTarget::ViewerSeekBack) => {
            ui.seek_viewer(-5);
            Ok(())
        }
        Some(HitTarget::ViewerSeekForward) => {
            ui.seek_viewer(5);
            Ok(())
        }
        Some(HitTarget::ViewerSeekTo(numerator, denominator)) => {
            ui.seek_viewer_to_fraction(numerator, denominator);
            Ok(())
        }
        Some(HitTarget::ViewerPhotoFit) => {
            ui.cycle_photo_fit();
            Ok(())
        }
        Some(HitTarget::ViewerPhotoZoomOut) => {
            ui.zoom_photo(-25);
            Ok(())
        }
        Some(HitTarget::ViewerPhotoZoomIn) => {
            ui.zoom_photo(25);
            Ok(())
        }
        Some(HitTarget::ViewerPhotoReset) => {
            ui.reset_photo_view();
            Ok(())
        }
        Some(HitTarget::Search) => {
            state.focus_search();
            Ok(())
        }
        Some(HitTarget::ViewerModelSpin) => {
            ui.model_viewer().toggle_auto_rotate();
            Ok(())
        }
        Some(HitTarget::ViewerModelMode) => {
            ui.model_viewer().cycle_mode();
            Ok(())
        }
        Some(HitTarget::ViewerModelShading) => {
            ui.model_viewer().toggle_shading();
            Ok(())
        }
        Some(HitTarget::ViewerModelUp) => {
            ui.model_viewer().toggle_up_axis();
            Ok(())
        }
        Some(HitTarget::ViewerModelZoom(direction)) => {
            ui.model_viewer().zoom(i32::from(direction));
            Ok(())
        }
        Some(HitTarget::ViewerModelReset) => {
            ui.model_viewer().reset();
            Ok(())
        }
        Some(HitTarget::ViewerModelLight(direction)) => {
            let model = ui.model_viewer();
            if direction > 0 && model.exposure() >= 7.9 {
                // Back to dark from the brightest step.
                model.adjust_exposure(-15);
            } else {
                model.adjust_exposure(i32::from(direction));
            }
            Ok(())
        }
        Some(HitTarget::ViewerModelOptions) => {
            ui.model_viewer().toggle_options();
            Ok(())
        }
        Some(HitTarget::ViewerModelPanel) => Ok(()),
        Some(HitTarget::ViewerModelOption(index)) => {
            ui.model_viewer().step_option(index, 1);
            Ok(())
        }
        Some(HitTarget::ViewerModelOptionStep(index, direction)) => {
            ui.model_viewer().step_option(index, isize::from(direction));
            Ok(())
        }
        None => Ok(()),
    };
    if let Err(error) = result {
        state.status_message = Some(error.to_string());
    }
}

fn activate(
    filesystem: &LocalFilesystem,
    state: &mut ExplorerState,
    dispatcher: &mut impl ApplicationDispatcher,
) -> io::Result<()> {
    if let Some(entry) = state.activate_selected(filesystem)? {
        if entry.kind == FileType::Archive && crate::plugins::is_archive(&entry.path) {
            // Browsed like a folder: the event loop unpacks it (once) and goes in.
            state.status_message = Some(format!("Opening {}...", entry.name));
            state.pending_archive = Some(entry.path);
        } else if state.open_integrated_viewer(entry.clone()) {
            state.status_message = Some(format!("Viewing {}", entry.name));
        } else {
            dispatcher.open(&entry)?;
            state.status_message = Some(format!("Opened {}", entry.name));
        }
    }
    Ok(())
}

fn navigate_home(filesystem: &LocalFilesystem, state: &mut ExplorerState) -> io::Result<()> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(".").to_path_buf());
    state.navigate(filesystem, home)
}

fn handle_settings_key(key: Key, state: &mut ExplorerState) {
    match key {
        Key::Escape => state.close_settings(),
        Key::Up => state.select_settings_delta(-1),
        Key::Down => state.select_settings_delta(1),
        Key::Tab | Key::PageDown => state.select_settings_group(1),
        Key::PageUp => state.select_settings_group(-1),
        Key::Left => state.adjust_selected_setting(-1),
        Key::Right | Key::Enter => state.adjust_selected_setting(1),
        _ => {}
    }
}

/// P in the media viewer: the pixel view. The first press starts the local pixel host and opens it in the
/// browser; later presses pause and resume it. The terminal output is not affected either way.
fn toggle_pixel_view(
    ui: &mut ExplorerUi,
    state: &mut ExplorerState,
    pixel_host: &mut Option<PixelHost>,
) {
    if ui.pixel_view_active() {
        ui.set_pixel_sink(None);
        if let Some(host) = pixel_host.as_ref() {
            host.set_active(false);
        }
        state.status_message = Some("Pixel view paused (P to resume)".into());
        return;
    }
    let first = pixel_host.is_none();
    if first {
        match PixelHost::start() {
            Ok(host) => *pixel_host = Some(host),
            Err(error) => {
                state.status_message = Some(format!("Pixel view could not start: {error}"));
                return;
            }
        }
    }
    let host = pixel_host.as_ref().expect("pixel host started");
    host.set_active(true);
    ui.set_pixel_sink(Some(host.sink()));
    if first && pixel_host::open_browser(host.url()).is_err() {
        state.status_message = Some(format!("Pixel view: open {} in a browser", host.url()));
    } else {
        state.status_message = Some(format!("Pixel view: {}", host.url()));
    }
}

fn handle_viewer_key(
    key: Key,
    modifiers: Modifiers,
    ui: &mut ExplorerUi,
    state: &mut ExplorerState,
    pixel_host: &mut Option<PixelHost>,
) {
    let media_viewer = matches!(
        state.viewer.as_ref().map(|viewer| viewer.kind),
        Some(ViewerKind::Media)
    );
    if media_viewer && state.settings.developer && matches!(key, Key::Character('p' | 'P')) {
        toggle_pixel_view(ui, state, pixel_host);
        return;
    }
    if viewer_kind(state) == Some(ViewerKind::Model) {
        handle_model_key(key, modifiers, ui, state);
        return;
    }
    // [ and ] go to the previous and next picture or video in the folder.
    if media_viewer && matches!(key, Key::Character('[' | ']')) {
        state.step_media_viewer(if key == Key::Character('[') { -1 } else { 1 });
        return;
    }
    if ui.viewer_is_static_image() {
        // Shift moves four times as far.
        let far = if modifiers.shift { 4 } else { 1 };
        match key {
            Key::Escape => {
                state.close_viewer();
                ui.close_viewer();
            }
            Key::Enter | Key::Character('f' | 'F') => ui.cycle_photo_fit(),
            Key::Character('+' | '=') => ui.zoom_photo(25),
            Key::Character('-' | '_') => ui.zoom_photo(-25),
            Key::Left => ui.pan_photo(-4 * far, 0),
            Key::Right => ui.pan_photo(4 * far, 0),
            Key::Up => ui.pan_photo(0, -2 * far),
            Key::Down => ui.pan_photo(0, 2 * far),
            Key::PageUp => {
                state.step_media_viewer(-1);
            }
            Key::PageDown => {
                state.step_media_viewer(1);
            }
            Key::Home | Key::Character('0') => ui.reset_photo_view(),
            _ => {}
        }
        return;
    }
    if matches!(
        state.viewer.as_ref().map(|viewer| viewer.kind),
        Some(ViewerKind::Text)
    ) {
        match key {
            Key::Escape => {
                state.close_viewer();
                ui.close_viewer();
            }
            Key::Up => state.scroll_viewer(-1),
            Key::Down => state.scroll_viewer(1),
            Key::PageUp => state.scroll_viewer(-10),
            Key::PageDown => state.scroll_viewer(10),
            Key::Home => {
                if let Some(viewer) = state.viewer.as_mut() {
                    viewer.text_scroll = 0;
                }
            }
            _ => {}
        }
        return;
    }
    match key {
        Key::Escape => {
            state.close_viewer();
            ui.close_viewer();
        }
        Key::Character(' ') | Key::Enter => ui.toggle_viewer_playback(),
        Key::Left => ui.seek_viewer(if modifiers.shift { -30 } else { -5 }),
        Key::Right => ui.seek_viewer(if modifiers.shift { 30 } else { 5 }),
        Key::PageUp => ui.seek_viewer(-30),
        Key::PageDown => ui.seek_viewer(30),
        Key::Home | Key::Character('r' | 'R') => ui.seek_viewer_to_start(),
        Key::End => ui.seek_viewer_to_end(),
        Key::Character('t' | 'T') => ui.adjust_viewer_volume(-5),
        Key::Character('y' | 'Y') => ui.adjust_viewer_volume(5),
        _ => {}
    }
}

/// Shows unpacking progress, or goes into an unpacked archive.
fn apply_archive_event(
    event: ArchiveEvent,
    filesystem: &LocalFilesystem,
    state: &mut ExplorerState,
) {
    match event {
        ArchiveEvent::Status(message) | ArchiveEvent::Failed(message) => {
            state.status_message = Some(message);
        }
        ArchiveEvent::Open { folder, archive } => {
            state.status_message = Some(match state.navigate(filesystem, &folder) {
                Ok(()) => format!("{archive} (unpacked copy; your archive is unchanged)"),
                Err(error) => format!("{archive}: {error}"),
            });
        }
    }
}

fn viewer_kind(state: &ExplorerState) -> Option<ViewerKind> {
    state.viewer.as_ref().map(|viewer| viewer.kind)
}

/// 3D model viewer keys: arrows turn (with Shift they pan), + and - zoom, Space spins, M changes
/// the render mode, F flat or smooth shading, U the up axis, 0 or Home resets the view.
fn handle_model_key(
    key: Key,
    modifiers: Modifiers,
    ui: &mut ExplorerUi,
    state: &mut ExplorerState,
) {
    let model = ui.model_viewer();
    let step = 0.15;
    match key {
        Key::Escape => {
            state.close_viewer();
            ui.close_viewer();
        }
        Key::Left if modifiers.shift => model.pan(-0.05, 0.0),
        Key::Right if modifiers.shift => model.pan(0.05, 0.0),
        Key::Up if modifiers.shift => model.pan(0.0, 0.05),
        Key::Down if modifiers.shift => model.pan(0.0, -0.05),
        Key::Left => model.orbit(-step, 0.0),
        Key::Right => model.orbit(step, 0.0),
        Key::Up => model.orbit(0.0, step),
        Key::Down => model.orbit(0.0, -step),
        Key::Character('+' | '=') | Key::PageUp => model.zoom(1),
        Key::Character('-' | '_') | Key::PageDown => model.zoom(-1),
        Key::Character(' ') | Key::Enter => model.toggle_auto_rotate(),
        Key::Character('m' | 'M') => model.cycle_mode(),
        Key::Character('f' | 'F') => model.toggle_shading(),
        Key::Character('u' | 'U') => model.toggle_up_axis(),
        Key::Character('0' | 'r' | 'R') | Key::Home => model.reset(),
        Key::Tab if modifiers.shift => model.select_option(-1),
        Key::Tab => model.select_option(1),
        Key::Character('[') => model.step_option(model.selected_option(), -1),
        Key::Character(']') => model.step_option(model.selected_option(), 1),
        Key::Character('o' | 'O') => model.toggle_options(),
        Key::Character('l') => model.adjust_exposure(1),
        Key::Character('L') => model.adjust_exposure(-1),
        Key::Character('s' | 'S') => {
            // Next skin: the first option of a model with skins.
            if let Some(index) = model
                .options()
                .iter()
                .position(|option| option.group == "Skin")
            {
                model.step_option(index, 1);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn persistence_updates_only_after_successful_save() {
        let mut persisted = ExplorerSettings::default();
        let current = ExplorerSettings {
            thumbnails: false,
            ..ExplorerSettings::default()
        };

        let failed = persist_settings(&mut persisted, current, |_| Err(io::Error::other("nope")));
        assert!(failed.is_err());
        assert_ne!(persisted, current);

        persist_settings(&mut persisted, current, |_| Ok(())).unwrap();
        assert_eq!(persisted, current);
    }
}
