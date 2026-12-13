//! The Drawing setting: whether pictures are turned into cells on the CPU or on the graphics
//! card. One switch for the whole program; every encoder made by [`CellStyle::encoder`]
//! follows it, and the cells are the same either way.
//!
//! [`CellStyle::encoder`]: crate::settings::CellStyle::encoder

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// The switch every encoder shares.
pub fn switch() -> Arc<AtomicBool> {
    static SWITCH: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    Arc::clone(SWITCH.get_or_init(|| Arc::new(AtomicBool::new(false))))
}

/// Turns drawing on the graphics card on or off.
pub fn set_enabled(on: bool) {
    switch().store(on, Ordering::Relaxed);
}

/// Whether drawing on the graphics card is asked for.
pub fn enabled() -> bool {
    switch().load(Ordering::Relaxed)
}

/// The card's name once it has been found, or why there is none; `None` while the CPU draws.
pub fn status() -> Option<String> {
    if !enabled() {
        return None;
    }
    Some(match trend_gpu::shared() {
        Some(gpu) => gpu.name().to_string(),
        None => "no graphics card answered, so the CPU draws".to_string(),
    })
}
