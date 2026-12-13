//! The Drawing setting: what draws on the CPU and what on the graphics card. One switch for
//! the whole program; every encoder made by [`CellStyle::encoder`] follows it (taking the card
//! only for frames big enough to gain), the model viewer draws on the card, and with GPU chosen
//! photos and video are fitted there too. The picture is the same either way.
//!
//! [`CellStyle::encoder`]: crate::settings::CellStyle::encoder

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

/// The switch every encoder shares.
pub fn switch() -> Arc<AtomicBool> {
    static SWITCH: OnceLock<Arc<AtomicBool>> = OnceLock::new();
    Arc::clone(SWITCH.get_or_init(|| Arc::new(AtomicBool::new(false))))
}

/// Follows the Drawing setting.
pub fn set_drawing(drawing: crate::settings::Drawing) {
    use crate::settings::Drawing;
    switch().store(drawing != Drawing::Cpu, Ordering::Relaxed);
    pictures_flag().store(drawing == Drawing::Gpu, Ordering::Relaxed);
}

fn pictures_flag() -> &'static AtomicBool {
    static PICTURES: AtomicBool = AtomicBool::new(false);
    &PICTURES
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

/// Whether the pixel view is open. It shows the CPU's copy of the picture, so pictures are
/// fitted on the CPU while it is.
pub fn set_pixel_view(open: bool) {
    pixel_view_flag().store(open, Ordering::Relaxed);
}

fn pixel_view_flag() -> &'static AtomicBool {
    static OPEN: AtomicBool = AtomicBool::new(false);
    &OPEN
}

/// Whether pictures (photos, video frames) are fitted and encoded on the graphics card: only
/// with GPU chosen, since the CPU's threads fit them faster than a trip to the card.
pub fn fits_pictures() -> bool {
    enabled()
        && pictures_flag().load(Ordering::Relaxed)
        && !pixel_view_flag().load(Ordering::Relaxed)
}
