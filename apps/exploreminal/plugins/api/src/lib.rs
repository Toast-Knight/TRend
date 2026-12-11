//! The interface between ExploreMinal and its plug-ins.
//!
//! A plug-in adds file formats ExploreMinal can open without ExploreMinal knowing them:
//!
//! - a [`ModelPlugin`] opens 3D model files as a [`ModelDocument`]: a `trend_3d::Mesh` to draw plus
//!   the [`ModelOption`]s the viewer shows (skins, parts, body groups...);
//! - an [`ArchivePlugin`] unpacks archive files so ExploreMinal can browse them like folders.
//!
//! Plug-ins are compiled in (cargo features); [`Plugins`] is the list ExploreMinal asks.

#![forbid(unsafe_code)]

use std::fmt;
use std::path::Path;

pub use trend_3d;

/// One adjustable setting of an open model, shown by the viewer as a row with choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelOption {
    /// Heading the option is listed under, such as "Skin", "Parts" or "Body groups".
    pub group: String,
    pub label: String,
    pub choices: Vec<String>,
    pub current: usize,
}

/// A model a plug-in has opened.
pub trait ModelDocument: Send {
    /// The geometry to draw for the current options.
    fn mesh(&self) -> &trend_3d::Mesh;

    /// Which way is up in this format.
    fn up_axis(&self) -> trend_3d::UpAxis;

    /// Short format name for the viewer's status line, such as "OBJ".
    fn format_name(&self) -> &str;

    /// One line about what is loaded, such as "3 of 7 parts, 21 materials".
    fn summary(&self) -> String {
        String::new()
    }

    /// Settings the user can change. Their order is stable while the document is open.
    fn options(&self) -> Vec<ModelOption> {
        Vec::new()
    }

    /// Applies choice `choice` of option `index`. Returns whether the mesh changed.
    fn set_option(&mut self, index: usize, choice: usize) -> Result<bool, String> {
        let _ = (index, choice);
        Ok(false)
    }
}

/// Opens 3D model files of formats ExploreMinal does not know.
pub trait ModelPlugin: Send + Sync {
    fn name(&self) -> &'static str;

    /// Lower-case file extensions this plug-in opens, such as `["mdl"]`.
    fn extensions(&self) -> &'static [&'static str];

    /// Label for the file type column, such as "Game model".
    fn type_label(&self) -> &'static str;

    /// Whether `path` is a file this plug-in can open. It may read the file's first bytes.
    fn handles(&self, path: &Path) -> bool;

    /// Opens the model. Runs on a background thread; it may take a while for big files.
    fn open(&self, path: &Path) -> Result<Box<dyn ModelDocument>, String>;
}

/// Progress of an archive being unpacked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnpackProgress {
    pub files_done: usize,
    /// Known up front for some formats only.
    pub files_total: Option<usize>,
    pub bytes_done: u64,
}

/// What unpacking produced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnpackSummary {
    pub files: usize,
    pub bytes: u64,
    /// Entries left out because their names would escape the destination or were not regular files.
    pub skipped: usize,
}

/// Why unpacking stopped.
#[derive(Debug)]
pub enum UnpackError {
    /// The progress callback asked to stop.
    Cancelled,
    /// The archive is bigger than the unpack limits allow.
    TooLarge(String),
    Failed(String),
}

impl fmt::Display for UnpackError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("unpacking was cancelled"),
            Self::TooLarge(message) | Self::Failed(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for UnpackError {}

/// Bounds on unpacking, so a damaged or hostile archive cannot fill the disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnpackLimits {
    pub max_files: usize,
    pub max_total_bytes: u64,
}

impl Default for UnpackLimits {
    fn default() -> Self {
        Self {
            max_files: 100_000,
            max_total_bytes: 16 * 1024 * 1024 * 1024,
        }
    }
}

/// Unpacks archives so they can be browsed like folders.
pub trait ArchivePlugin: Send + Sync {
    fn name(&self) -> &'static str;

    /// Lower-case file extensions, such as `["zip"]`.
    fn extensions(&self) -> &'static [&'static str];

    /// Whether `path` is an archive this plug-in reads (by content).
    fn handles(&self, path: &Path) -> bool;

    /// Unpacks `archive` into the existing, empty folder `destination`. Entry names that would
    /// leave `destination` must be skipped. `progress` is called as files are written; returning
    /// false cancels.
    fn unpack(
        &self,
        archive: &Path,
        destination: &Path,
        limits: UnpackLimits,
        progress: &mut dyn FnMut(UnpackProgress) -> bool,
    ) -> Result<UnpackSummary, UnpackError>;
}

/// The plug-ins compiled into ExploreMinal.
#[derive(Default)]
pub struct Plugins {
    models: Vec<Box<dyn ModelPlugin>>,
    archives: Vec<Box<dyn ArchivePlugin>>,
}

impl fmt::Debug for Plugins {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Plugins")
            .field(
                "models",
                &self
                    .models
                    .iter()
                    .map(|plugin| plugin.name())
                    .collect::<Vec<_>>(),
            )
            .field(
                "archives",
                &self
                    .archives
                    .iter()
                    .map(|plugin| plugin.name())
                    .collect::<Vec<_>>(),
            )
            .finish()
    }
}

impl Plugins {
    pub fn add_model(&mut self, plugin: Box<dyn ModelPlugin>) {
        self.models.push(plugin);
    }

    pub fn add_archive(&mut self, plugin: Box<dyn ArchivePlugin>) {
        self.archives.push(plugin);
    }

    pub fn models(&self) -> &[Box<dyn ModelPlugin>] {
        &self.models
    }

    pub fn archives(&self) -> &[Box<dyn ArchivePlugin>] {
        &self.archives
    }

    /// The model plug-in for a (lower-case) extension, without reading the file.
    pub fn model_for_extension(&self, extension: &str) -> Option<&dyn ModelPlugin> {
        self.models
            .iter()
            .find(|plugin| plugin.extensions().contains(&extension))
            .map(Box::as_ref)
    }

    /// The model plug-in that opens `path`.
    pub fn model_for(&self, path: &Path) -> Option<&dyn ModelPlugin> {
        self.models
            .iter()
            .find(|plugin| plugin.handles(path))
            .map(Box::as_ref)
    }

    /// The archive plug-in that unpacks `path`.
    pub fn archive_for(&self, path: &Path) -> Option<&dyn ArchivePlugin> {
        self.archives
            .iter()
            .find(|plugin| plugin.handles(path))
            .map(Box::as_ref)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake;

    impl ModelPlugin for Fake {
        fn name(&self) -> &'static str {
            "fake"
        }
        fn extensions(&self) -> &'static [&'static str] {
            &["fake"]
        }
        fn type_label(&self) -> &'static str {
            "Fake model"
        }
        fn handles(&self, path: &Path) -> bool {
            path.extension()
                .is_some_and(|extension| extension == "fake")
        }
        fn open(&self, _: &Path) -> Result<Box<dyn ModelDocument>, String> {
            Err("not really".into())
        }
    }

    #[test]
    fn registry_finds_plugins_by_extension_and_path() {
        let mut plugins = Plugins::default();
        plugins.add_model(Box::new(Fake));
        assert_eq!(plugins.model_for_extension("fake").unwrap().name(), "fake");
        assert!(plugins.model_for_extension("obj").is_none());
        assert!(plugins.model_for(Path::new("a.fake")).is_some());
        assert!(plugins.archive_for(Path::new("a.zip")).is_none());
        assert!(format!("{plugins:?}").contains("fake"));
    }
}
