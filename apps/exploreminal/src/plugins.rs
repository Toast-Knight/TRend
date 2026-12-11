//! The plug-ins in use. ExploreMinal has none of its own; a program that builds on it adds
//! its plug-ins with [`install`] before it calls [`crate::app::run`]:
//!
//! ```no_run
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     exploreminal::plugins::install(|plugins| {
//!         // plugins.add_model(...), plugins.add_archive(...)
//!         let _ = plugins;
//!     });
//!     exploreminal::app::run()
//! }
//! ```

use std::path::Path;
use std::sync::OnceLock;

use exploreminal_plugin::Plugins;

static INSTALL: OnceLock<fn(&mut Plugins)> = OnceLock::new();

/// Sets the function that registers this program's plug-ins. Call it once, before anything
/// looks at a file; later calls are ignored.
pub fn install(register: fn(&mut Plugins)) {
    let _ = INSTALL.set(register);
}

/// Every plug-in, registered once on first use.
pub fn registry() -> &'static Plugins {
    static PLUGINS: OnceLock<Plugins> = OnceLock::new();
    PLUGINS.get_or_init(|| {
        let mut plugins = Plugins::default();
        if let Some(register) = INSTALL.get() {
            register(&mut plugins);
        }
        plugins
    })
}

/// True when a model plug-in claims files with this (lower-case) extension.
pub fn is_model_extension(extension: &str) -> bool {
    registry().model_for_extension(extension).is_some()
}

/// True when an archive plug-in can unpack `path`.
pub fn is_archive(path: &Path) -> bool {
    registry().archive_for(path).is_some()
}
