use std::io;
use std::path::{Path, PathBuf};

use crate::filesystem::{DirectoryListing, Filesystem};
use crate::media::{ViewerKind, integrated_viewer_kind};
use crate::settings::{
    CardSize, CellStyle, ColorFidelity, DitherLevel, ExplorerSettings, MAX_CARDS_PER_ROW,
    MAX_ROWS_ON_SCREEN, MotionLevel, RenderSampling, SETTINGS_ROWS, ScaledText, SettingsPanelState,
    count_label, cycle_count,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ViewMode {
    #[default]
    Grid,
    List,
}

#[derive(Clone, Debug, Default)]
pub struct NavigationHistory {
    back: Vec<PathBuf>,
    forward: Vec<PathBuf>,
}

impl NavigationHistory {
    /// Whether there is a folder to go back to.
    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    /// Whether there is a folder to go forward to.
    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }
}

#[derive(Clone, Debug, Default)]
pub struct SelectionState {
    pub selected: Option<usize>,
    pub hovered: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct ViewerState {
    pub entry: crate::filesystem::FileEntry,
    pub kind: ViewerKind,
    pub text_scroll: usize,
}

#[derive(Clone, Debug)]
pub struct ExplorerState {
    pub current_directory: PathBuf,
    pub listing: DirectoryListing,
    pub history: NavigationHistory,
    pub selection: SelectionState,
    pub view_mode: ViewMode,
    pub address_input: Option<String>,
    pub search_input: Option<String>,
    pub search_query: String,
    pub settings: ExplorerSettings,
    pub settings_panel: Option<SettingsPanelState>,
    pub viewer: Option<ViewerState>,
    pub status_message: Option<String>,
    /// An archive the user opened; the event loop unpacks it and navigates into it.
    pub pending_archive: Option<PathBuf>,
}

impl ExplorerState {
    pub fn load(filesystem: &impl Filesystem, path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        Ok(Self {
            current_directory: path.to_path_buf(),
            listing: filesystem.list_directory(path)?,
            history: NavigationHistory::default(),
            selection: SelectionState::default(),
            view_mode: ViewMode::Grid,
            address_input: None,
            search_input: None,
            search_query: String::new(),
            settings: ExplorerSettings::default(),
            settings_panel: None,
            viewer: None,
            status_message: None,
            pending_archive: None,
        })
    }

    pub fn navigate(
        &mut self,
        filesystem: &impl Filesystem,
        path: impl AsRef<Path>,
    ) -> io::Result<()> {
        let path = path.as_ref();
        let listing = filesystem.list_directory(path)?;
        if path != self.current_directory {
            self.history.back.push(self.current_directory.clone());
            self.history.forward.clear();
        }
        self.accept_listing(path, listing);
        Ok(())
    }

    pub fn back(&mut self, filesystem: &impl Filesystem) -> io::Result<bool> {
        let Some(path) = self.history.back.last().cloned() else {
            return Ok(false);
        };
        let listing = filesystem.list_directory(&path)?;
        self.history.back.pop();
        self.history.forward.push(self.current_directory.clone());
        self.accept_listing(&path, listing);
        Ok(true)
    }

    pub fn forward(&mut self, filesystem: &impl Filesystem) -> io::Result<bool> {
        let Some(path) = self.history.forward.last().cloned() else {
            return Ok(false);
        };
        let listing = filesystem.list_directory(&path)?;
        self.history.forward.pop();
        self.history.back.push(self.current_directory.clone());
        self.accept_listing(&path, listing);
        Ok(true)
    }

    pub fn parent(&mut self, filesystem: &impl Filesystem) -> io::Result<bool> {
        let Some(parent) = filesystem.parent(&self.current_directory) else {
            return Ok(false);
        };
        self.navigate(filesystem, parent)?;
        Ok(true)
    }

    pub fn refresh(&mut self, filesystem: &impl Filesystem) -> io::Result<()> {
        let listing = filesystem.list_directory(&self.current_directory)?;
        let path = self.current_directory.clone();
        self.accept_listing(&path, listing);
        Ok(())
    }

    pub fn select_delta(&mut self, delta: isize) {
        let length = self.listing.entries.len();
        if length == 0 {
            self.selection.selected = None;
            return;
        }
        let current = self.selection.selected.unwrap_or(0);
        self.selection.selected = Some(current.saturating_add_signed(delta).min(length - 1));
    }

    pub fn select_grid(&mut self, columns: usize, rows: isize) {
        let columns = columns.max(1);
        let delta = rows.saturating_mul(columns as isize);
        self.select_delta(delta);
    }

    pub fn select(&mut self, index: usize) {
        self.selection.selected = (index < self.listing.entries.len()).then_some(index);
    }

    pub fn select_first(&mut self) {
        self.selection.selected = (!self.listing.entries.is_empty()).then_some(0);
    }

    pub fn select_last(&mut self) {
        self.selection.selected = self.listing.entries.len().checked_sub(1);
    }

    pub fn set_view_mode(&mut self, view_mode: ViewMode) {
        self.view_mode = view_mode;
    }

    pub fn focus_address(&mut self) {
        self.address_input = Some(self.current_directory.display().to_string());
    }

    pub fn cancel_address(&mut self) {
        self.address_input = None;
    }

    pub fn focus_search(&mut self) {
        self.search_input = Some(self.search_query.clone());
    }

    pub fn commit_search(&mut self) {
        if let Some(query) = self.search_input.take() {
            self.search_query = query;
            self.select_first_match();
        }
    }

    pub fn cancel_search(&mut self) {
        self.search_input = None;
    }

    pub fn clear_search(&mut self) {
        self.search_input = None;
        self.search_query.clear();
    }

    pub fn open_settings(&mut self) {
        self.settings_panel = Some(SettingsPanelState::default());
    }

    pub fn close_settings(&mut self) {
        self.settings_panel = None;
    }

    pub fn open_integrated_viewer(&mut self, entry: crate::filesystem::FileEntry) -> bool {
        let Some(kind) = integrated_viewer_kind(&entry) else {
            return false;
        };
        self.viewer = Some(ViewerState {
            entry,
            kind,
            text_scroll: 0,
        });
        true
    }

    pub fn close_viewer(&mut self) {
        self.viewer = None;
    }

    /// The pictures and videos in this folder the media viewer can show, as indices into the
    /// listing (only those the search lets through), and where the open one is among them.
    pub fn media_neighbours(&self) -> (Vec<usize>, Option<usize>) {
        let media: Vec<usize> = self
            .matching_indices()
            .filter(|&index| {
                integrated_viewer_kind(&self.listing.entries[index]) == Some(ViewerKind::Media)
            })
            .collect();
        let at = self.viewer.as_ref().and_then(|viewer| {
            media
                .iter()
                .position(|&index| self.listing.entries[index].path == viewer.entry.path)
        });
        (media, at)
    }

    /// Opens the next (`1`) or previous (`-1`) picture or video in the folder in the media
    /// viewer, going round at the ends, and selects it. Returns whether another one opened.
    pub fn step_media_viewer(&mut self, direction: isize) -> bool {
        let (media, at) = self.media_neighbours();
        let Some(at) = at else {
            return false;
        };
        if media.len() < 2 {
            return false;
        }
        let next = media[(at as isize + direction).rem_euclid(media.len() as isize) as usize];
        let entry = self.listing.entries[next].clone();
        self.selection.selected = Some(next);
        self.status_message = Some(format!("Viewing {}", entry.name));
        self.open_integrated_viewer(entry)
    }

    pub fn scroll_viewer(&mut self, delta: isize) {
        if let Some(viewer) = self.viewer.as_mut() {
            viewer.text_scroll = viewer.text_scroll.saturating_add_signed(delta);
        }
    }

    pub fn select_settings_delta(&mut self, delta: isize) {
        if let Some(panel) = self.settings_panel.as_mut() {
            panel.select_delta(delta, self.settings.developer);
        }
    }

    /// Moves to the next (`1`) or previous (`-1`) settings section.
    pub fn select_settings_group(&mut self, delta: isize) {
        if let Some(panel) = self.settings_panel.as_mut() {
            panel.select_group(delta, self.settings.developer);
        }
    }

    pub fn select_setting(&mut self, index: usize) {
        if let Some(panel) = self.settings_panel.as_mut() {
            panel.selected = index.min(SETTINGS_ROWS - 1);
        }
    }

    pub fn adjust_setting(&mut self, index: usize, direction: isize) {
        match index {
            0 => {
                self.view_mode = match self.view_mode {
                    ViewMode::Grid => ViewMode::List,
                    ViewMode::List => ViewMode::Grid,
                };
            }
            1 => self.settings.thumbnails = !self.settings.thumbnails,
            2 => self.settings.card_size = self.settings.card_size.cycle(direction),
            3 => {
                self.settings.cards_per_row =
                    cycle_count(self.settings.cards_per_row, MAX_CARDS_PER_ROW, direction);
            }
            4 => {
                self.settings.rows_on_screen =
                    cycle_count(self.settings.rows_on_screen, MAX_ROWS_ON_SCREEN, direction);
            }
            5 => self.settings.sampling = self.settings.sampling.cycle(direction),
            6 => {
                self.settings.color_fidelity = self.settings.color_fidelity.cycle(direction);
            }
            7 => self.settings.dithering = self.settings.dithering.cycle(direction),
            8 => self.settings.cell_style = self.settings.cell_style.cycle(direction),
            9 => self.settings.compact_colors = !self.settings.compact_colors,
            10 => self.settings.synchronized_updates = !self.settings.synchronized_updates,
            11 => self.settings.scaled_text = self.settings.scaled_text.cycle(direction),
            12 => self.settings.motion = self.settings.motion.cycle(direction),
            13 => self.settings.skin = self.settings.skin.cycle(direction),
            14 => self.settings.start_music = !self.settings.start_music,
            16 => self.settings.drawing = self.settings.drawing.cycle(direction),
            15 => {
                self.settings.developer = !self.settings.developer;
                // With the developer section put away, the selection stays on this row.
                if let Some(panel) = self.settings_panel.as_mut() {
                    panel.selected = 15;
                }
            }
            _ => {}
        }
    }

    /// The choices settings row `index` offers, as labels, and which one is current.
    pub fn setting_choices(&self, index: usize) -> (Vec<String>, usize) {
        fn labels<T: Copy + PartialEq>(
            all: &[T],
            current: T,
            label: impl Fn(T) -> &'static str,
        ) -> (Vec<String>, usize) {
            (
                all.iter().map(|&value| label(value).to_owned()).collect(),
                all.iter().position(|&value| value == current).unwrap_or(0),
            )
        }
        fn counts(max: u8, current: u8) -> (Vec<String>, usize) {
            (
                (0..=max).map(count_label).collect(),
                usize::from(current.min(max)),
            )
        }
        let on_off = |value: bool| (vec!["On".to_owned(), "Off".to_owned()], usize::from(!value));
        let settings = &self.settings;
        match index {
            0 => (
                vec!["Grid".to_owned(), "List".to_owned()],
                usize::from(self.view_mode == ViewMode::List),
            ),
            1 => on_off(settings.thumbnails),
            2 => labels(
                &[CardSize::Compact, CardSize::Comfortable, CardSize::Spacious],
                settings.card_size,
                CardSize::label,
            ),
            3 => counts(MAX_CARDS_PER_ROW, settings.cards_per_row),
            4 => counts(MAX_ROWS_ON_SCREEN, settings.rows_on_screen),
            5 => labels(
                &[
                    RenderSampling::Fast,
                    RenderSampling::Balanced,
                    RenderSampling::Quality,
                ],
                settings.sampling,
                RenderSampling::label,
            ),
            6 => labels(
                &[
                    ColorFidelity::FullColor,
                    ColorFidelity::Color256,
                    ColorFidelity::Color16,
                ],
                settings.color_fidelity,
                ColorFidelity::label,
            ),
            7 => labels(
                &[DitherLevel::Off, DitherLevel::Subtle, DitherLevel::Strong],
                settings.dithering,
                DitherLevel::label,
            ),
            8 => labels(&CellStyle::ALL, settings.cell_style, CellStyle::label),
            9 => on_off(settings.compact_colors),
            10 => on_off(settings.synchronized_updates),
            11 => labels(&ScaledText::ALL, settings.scaled_text, ScaledText::label),
            12 => labels(&MotionLevel::ALL, settings.motion, MotionLevel::label),
            13 => labels(
                &crate::skin::Skin::ALL,
                settings.skin,
                crate::skin::Skin::label,
            ),
            14 => on_off(settings.start_music),
            15 => on_off(settings.developer),
            16 => {
                let missing = settings.drawing != crate::settings::Drawing::Cpu
                    && crate::gpu::enabled()
                    && trend_gpu::shared().is_none();
                let mut choices = labels(
                    &crate::settings::Drawing::ALL,
                    settings.drawing,
                    crate::settings::Drawing::label,
                );
                if missing {
                    // No card answered: say so on the choice that asked for one.
                    choices.0[choices.1].push_str(" (no card)");
                }
                (choices.0, choices.1)
            }
            _ => (Vec::new(), 0),
        }
    }

    /// Sets settings row `index` to its `choice`-th choice (see [`Self::setting_choices`]).
    pub fn choose_setting(&mut self, index: usize, choice: usize) {
        let (choices, _) = self.setting_choices(index);
        if choice >= choices.len() {
            return;
        }
        for _ in 0..choices.len() {
            if self.setting_choices(index).1 == choice {
                break;
            }
            self.adjust_setting(index, 1);
        }
    }

    pub fn adjust_selected_setting(&mut self, direction: isize) {
        if let Some(panel) = self.settings_panel {
            self.adjust_setting(panel.selected, direction);
        }
    }

    pub fn select_matching_delta(&mut self, delta: isize) {
        let matches: Vec<_> = self.matching_indices().collect();
        if matches.is_empty() {
            self.selection.selected = None;
            return;
        }
        let position = self
            .selection
            .selected
            .and_then(|selected| matches.iter().position(|&index| index == selected))
            .unwrap_or(0);
        let next = position.saturating_add_signed(delta).min(matches.len() - 1);
        self.selection.selected = Some(matches[next]);
    }

    pub fn select_first_match(&mut self) {
        let selected = self.matching_indices().next();
        self.selection.selected = selected;
    }

    pub fn select_last_match(&mut self) {
        let selected = self.matching_indices().last();
        self.selection.selected = selected;
    }

    pub fn activate_selected(
        &mut self,
        filesystem: &impl Filesystem,
    ) -> io::Result<Option<crate::filesystem::FileEntry>> {
        let Some(entry) = self.selected_entry().cloned() else {
            return Ok(None);
        };
        if entry.is_directory() {
            self.navigate(filesystem, &entry.path)?;
            Ok(None)
        } else {
            Ok(Some(entry))
        }
    }

    pub fn clear_selection(&mut self) {
        self.selection.selected = None;
    }

    pub fn selected_entry(&self) -> Option<&crate::filesystem::FileEntry> {
        self.selection
            .selected
            .and_then(|index| self.listing.entries.get(index))
    }

    fn accept_listing(&mut self, path: &Path, listing: DirectoryListing) {
        self.current_directory = path.to_path_buf();
        self.listing = listing;
        self.selection = SelectionState::default();
        self.address_input = None;
        self.clear_search();
        self.status_message = None;
    }

    fn matching_indices(&self) -> impl DoubleEndedIterator<Item = usize> + '_ {
        self.listing
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| matches_query(&entry.name, &self.search_query))
            .map(|(index, _)| index)
    }
}

fn matches_query(name: &str, query: &str) -> bool {
    query.is_empty() || name.to_lowercase().contains(&query.to_lowercase())
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};

    use tempfile::tempdir;

    use super::*;
    use crate::filesystem::LocalFilesystem;

    #[test]
    fn navigation_preserves_back_forward_parent_and_refresh_semantics() {
        let root = tempdir().unwrap();
        let child = root.path().join("child");
        fs::create_dir(&child).unwrap();
        let mut state = ExplorerState::load(&LocalFilesystem, root.path()).unwrap();

        state.navigate(&LocalFilesystem, &child).unwrap();
        assert_eq!(state.current_directory, child);
        assert!(state.back(&LocalFilesystem).unwrap());
        assert_eq!(state.current_directory, root.path());
        assert!(state.forward(&LocalFilesystem).unwrap());
        assert!(state.parent(&LocalFilesystem).unwrap());
        File::create(root.path().join("new.txt")).unwrap();
        state.refresh(&LocalFilesystem).unwrap();
        assert_eq!(state.listing.entries.len(), 2);
    }

    #[test]
    fn selection_is_clamped_and_cleared_after_navigation() {
        let root = tempdir().unwrap();
        File::create(root.path().join("a")).unwrap();
        File::create(root.path().join("b")).unwrap();
        let mut state = ExplorerState::load(&LocalFilesystem, root.path()).unwrap();
        state.select_delta(10);
        assert_eq!(state.selection.selected, Some(1));
        state.select_delta(-10);
        assert_eq!(state.selection.selected, Some(0));
        state.refresh(&LocalFilesystem).unwrap();
        assert_eq!(state.selection.selected, None);
    }

    #[test]
    fn grid_selection_and_activation_use_shared_state() {
        let root = tempdir().unwrap();
        for name in ["a", "b", "c", "d", "e"] {
            File::create(root.path().join(name)).unwrap();
        }
        let child = root.path().join("folder");
        fs::create_dir(&child).unwrap();
        let mut state = ExplorerState::load(&LocalFilesystem, root.path()).unwrap();
        state.select_grid(3, 1);
        assert_eq!(state.selection.selected, Some(3));
        state.select_last();
        assert_eq!(state.selected_entry().unwrap().name, "e");
        state.select_first();
        assert_eq!(state.selected_entry().unwrap().name, "folder");
        assert!(state.activate_selected(&LocalFilesystem).unwrap().is_none());
        assert_eq!(state.current_directory, child);
    }

    #[test]
    fn search_filters_selection_without_changing_directory_listing() {
        let root = tempdir().unwrap();
        for name in ["alpha.txt", "beta.txt", "alphabet.md"] {
            File::create(root.path().join(name)).unwrap();
        }
        let mut state = ExplorerState::load(&LocalFilesystem, root.path()).unwrap();
        state.search_input = Some("ALPHA".into());
        state.commit_search();
        assert_eq!(state.listing.entries.len(), 3);
        assert_eq!(state.selected_entry().unwrap().name, "alpha.txt");
        state.select_matching_delta(1);
        assert_eq!(state.selected_entry().unwrap().name, "alphabet.md");
    }

    #[test]
    fn the_media_viewer_steps_through_the_folders_pictures_and_goes_round() {
        let root = tempdir().unwrap();
        let media = Path::new(env!("CARGO_MANIFEST_DIR")).join("test-media");
        for name in ["ColorTest.png", "ColorTest.gif", "ColorTest.jpg"] {
            std::fs::copy(media.join(name), root.path().join(name)).unwrap();
        }
        File::create(root.path().join("notes.txt")).unwrap();
        let mut state = ExplorerState::load(&LocalFilesystem, root.path()).unwrap();
        let first = state
            .listing
            .entries
            .iter()
            .find(|entry| entry.name == "ColorTest.gif")
            .unwrap()
            .clone();
        assert!(state.open_integrated_viewer(first));
        let (pictures, at) = state.media_neighbours();
        assert_eq!(pictures.len(), 3, "the text file is not one");
        assert_eq!(at, Some(0));
        let mut seen = Vec::new();
        for _ in 0..3 {
            assert!(state.step_media_viewer(1));
            seen.push(state.viewer.as_ref().unwrap().entry.name.clone());
        }
        assert_eq!(seen, ["ColorTest.jpg", "ColorTest.png", "ColorTest.gif"]);
        assert!(state.step_media_viewer(-1));
        assert_eq!(state.viewer.as_ref().unwrap().entry.name, "ColorTest.png");
        assert_eq!(state.selected_entry().unwrap().name, "ColorTest.png");
    }

    #[test]
    fn settings_panel_changes_rendering_and_view_preferences() {
        let root = tempdir().unwrap();
        let mut state = ExplorerState::load(&LocalFilesystem, root.path()).unwrap();
        state.open_settings();
        state.select_setting(0);
        state.adjust_selected_setting(1);
        assert_eq!(state.view_mode, ViewMode::List);
        state.select_setting(1);
        state.adjust_selected_setting(1);
        assert!(!state.settings.thumbnails);
        state.select_setting(3);
        state.adjust_selected_setting(1);
        state.adjust_selected_setting(1);
        assert_eq!(state.settings.cards_per_row, 2);
        state.select_setting(4);
        state.adjust_selected_setting(-1);
        assert_eq!(state.settings.rows_on_screen, MAX_ROWS_ON_SCREEN);
        state.select_setting(7);
        state.adjust_selected_setting(-1);
        assert_eq!(
            state.settings.dithering,
            crate::settings::DitherLevel::Strong
        );
        state.close_settings();
        assert!(state.settings_panel.is_none());
    }

    #[test]
    fn every_setting_lists_its_choices_and_any_choice_can_be_picked() {
        let root = tempdir().unwrap();
        let mut state = ExplorerState::load(&LocalFilesystem, root.path()).unwrap();
        for index in 0..SETTINGS_ROWS {
            let (choices, current) = state.setting_choices(index);
            assert!(choices.len() >= 2, "row {index}");
            assert!(current < choices.len());
            for choice in (0..choices.len()).rev() {
                state.choose_setting(index, choice);
                assert_eq!(state.setting_choices(index).1, choice, "row {index}");
            }
        }
        state.choose_setting(3, 4);
        assert_eq!(state.settings.cards_per_row, 4);
        state.choose_setting(8, 2);
        assert_eq!(state.settings.cell_style, CellStyle::Sextant);
    }
}
