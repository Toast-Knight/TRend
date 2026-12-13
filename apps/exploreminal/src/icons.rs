use std::sync::OnceLock;
use std::time::Duration;

use trend::{
    CacheInsert, CellFrame, CellFrameCache, PixelFormat, PixelFrameView, RenderError, Viewport,
};

use crate::filesystem::IconKind;
use crate::imaging::{CellImager, ImageJob};
use crate::settings::{CellStyle, DitherLevel, RenderSampling};

const ICON_KINDS: [IconKind; 15] = [
    IconKind::Folder,
    IconKind::File,
    IconKind::Image,
    IconKind::Video,
    IconKind::Audio,
    IconKind::Archive,
    IconKind::Executable,
    IconKind::Code,
    IconKind::Text,
    IconKind::Pdf,
    IconKind::Model,
    IconKind::Unknown,
    IconKind::Drive,
    IconKind::Network,
    IconKind::Device,
];

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum UiIcon {
    Logo,
    Back,
    Forward,
    Up,
    Refresh,
    Settings,
}

/// Which drawing of each icon is used. A look chooses one.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum IconFamily {
    /// Soft shapes with a fall of light, in colour.
    #[default]
    Classic,
    /// Hard-edged plates in white and grey with one bright mark each, for the TRend look.
    Hud,
}

/// The icons drawn in code (`iconset`), one for every kind, and the drawings of each UI icon,
/// in each family.
static DRAWN_FILES: [OnceLock<IconAsset>; 15] = [const { OnceLock::new() }; 15];
static DRAWN_UI: [OnceLock<IconAsset>; 6] = [const { OnceLock::new() }; 6];
static HUD_FILES: [OnceLock<IconAsset>; 15] = [const { OnceLock::new() }; 15];
static HUD_UI: [OnceLock<IconAsset>; 6] = [const { OnceLock::new() }; 6];

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum IconTheme {
    Light,
    Dark,
    Monochrome,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IconAsset {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct IconRegistry;

impl IconRegistry {
    pub const fn kinds(&self) -> &'static [IconKind] {
        &ICON_KINDS
    }

    pub fn asset(&self, kind: IconKind, family: IconFamily) -> &'static IconAsset {
        let index = ICON_KINDS
            .iter()
            .position(|&known| known == kind)
            .unwrap_or(ICON_KINDS.len() - 1);
        match family {
            IconFamily::Classic => {
                DRAWN_FILES[index].get_or_init(|| crate::iconset::file_icon(kind))
            }
            IconFamily::Hud => HUD_FILES[index].get_or_init(|| crate::iconset::hud_file_icon(kind)),
        }
    }

    pub fn ui_asset(&self, icon: UiIcon, family: IconFamily) -> &'static IconAsset {
        let index = match icon {
            UiIcon::Logo => 0,
            UiIcon::Back => 1,
            UiIcon::Forward => 2,
            UiIcon::Up => 3,
            UiIcon::Refresh => 4,
            UiIcon::Settings => 5,
        };
        match family {
            IconFamily::Classic => DRAWN_UI[index].get_or_init(|| crate::iconset::ui_icon(icon)),
            IconFamily::Hud => HUD_UI[index].get_or_init(|| crate::iconset::hud_ui_icon(icon)),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
enum IconSource {
    File(IconKind),
    Ui(UiIcon),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct IconCacheKey {
    source: IconSource,
    family: IconFamily,
    theme: IconTheme,
    width: u16,
    height: u16,
    sampling: RenderSampling,
    dithering: DitherLevel,
    style: CellStyle,
}

#[derive(Debug)]
pub struct IconRenderer {
    registry: IconRegistry,
    imager: CellImager,
    cache: CellFrameCache<IconCacheKey>,
    /// The last icon too large for the cache (a card filling a large terminal), kept here so
    /// it can still be drawn.
    oversized: Option<(IconCacheKey, CellFrame)>,
    /// Drawn when the cache is turned off (a budget of zero) and so keeps nothing.
    empty: CellFrame,
    generation: u64,
    sampling: RenderSampling,
    dithering: DitherLevel,
    style: CellStyle,
    family: IconFamily,
}

impl Default for IconRenderer {
    fn default() -> Self {
        Self::new(64, 256 * 1024)
    }
}

impl IconRenderer {
    pub fn new(max_cached_icons: usize, max_cache_bytes: usize) -> Self {
        Self {
            registry: IconRegistry,
            imager: CellImager::new(),
            cache: CellFrameCache::new(max_cached_icons, max_cache_bytes),
            oversized: None,
            empty: CellFrame::default(),
            generation: 0,
            sampling: RenderSampling::Quality,
            dithering: DitherLevel::Off,
            style: CellStyle::HalfBlock,
            family: IconFamily::Classic,
        }
    }

    /// Which drawing of each icon to use from now on.
    pub fn set_family(&mut self, family: IconFamily) {
        self.family = family;
    }

    pub fn configure(
        &mut self,
        sampling: RenderSampling,
        dithering: DitherLevel,
        style: CellStyle,
    ) {
        self.sampling = sampling;
        self.dithering = dithering;
        self.style = style;
    }

    pub fn render(
        &mut self,
        kind: IconKind,
        theme: IconTheme,
        width: u16,
        height: u16,
    ) -> Result<&CellFrame, RenderError> {
        self.render_source(IconSource::File(kind), theme, width, height)
    }

    pub fn render_ui(
        &mut self,
        icon: UiIcon,
        theme: IconTheme,
        width: u16,
        height: u16,
    ) -> Result<&CellFrame, RenderError> {
        self.render_source(IconSource::Ui(icon), theme, width, height)
    }

    fn render_source(
        &mut self,
        source_kind: IconSource,
        theme: IconTheme,
        width: u16,
        height: u16,
    ) -> Result<&CellFrame, RenderError> {
        let key = IconCacheKey {
            source: source_kind,
            family: self.family,
            theme,
            width,
            height,
            sampling: self.sampling,
            dithering: self.dithering,
            style: self.style,
        };
        let kept = self
            .oversized
            .as_ref()
            .is_some_and(|(held, _)| *held == key);
        if !kept && self.cache.get(&key).is_none() {
            let asset = match source_kind {
                IconSource::File(kind) => self.registry.asset(kind, self.family),
                IconSource::Ui(icon) => self.registry.ui_asset(icon, self.family),
            };
            let source = PixelFrameView::new(
                &asset.pixels,
                asset.width,
                asset.height,
                asset.width as usize * 4,
                PixelFormat::Rgba8,
                Duration::ZERO,
            )
            .expect("registry produces valid RGBA assets");
            self.generation = self.generation.saturating_add(1);
            let mut frame = CellFrame::default();
            let job = ImageJob::contain(
                source,
                Viewport { width, height },
                self.sampling.filter(),
                self.dithering.strength(),
                self.style,
            );
            self.imager.render(&job, self.generation, &mut frame)?;
            // The cache refuses a frame larger than its whole budget; that one is kept aside.
            if self.cache.insert(key, frame.clone()) == CacheInsert::RejectedTooLarge {
                self.oversized = Some((key, frame));
            }
        }
        match &self.oversized {
            Some((held, frame)) if *held == key => Ok(frame),
            _ => Ok(self.cache.get(&key).unwrap_or(&self.empty)),
        }
    }

    pub fn clear(&mut self) {
        self.cache.clear();
        self.oversized = None;
    }

    pub fn cached_icons(&self) -> usize {
        self.cache.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use trend::Color;

    #[test]
    fn every_registered_kind_and_button_has_its_own_picture() {
        let registry = IconRegistry;
        assert_eq!(registry.kinds().len(), 15);
        for &kind in registry.kinds() {
            let asset = registry.asset(kind, IconFamily::Classic);
            assert_eq!(
                asset.pixels.len(),
                (asset.width * asset.height * 4) as usize
            );
            assert!(
                asset
                    .pixels
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .any(|pixel| pixel[3] != 0),
                "{kind:?}"
            );
        }
        let folder = registry.asset(IconKind::Folder, IconFamily::Classic);
        for kind in [
            IconKind::Text,
            IconKind::Drive,
            IconKind::Video,
            IconKind::Audio,
        ] {
            assert_ne!(
                folder.pixels,
                registry.asset(kind, IconFamily::Classic).pixels,
                "{kind:?}"
            );
        }
        assert_ne!(
            registry.ui_asset(UiIcon::Back, IconFamily::Classic).pixels,
            registry
                .ui_asset(UiIcon::Forward, IconFamily::Classic)
                .pixels
        );
    }

    #[test]
    fn icons_render_through_trend_and_are_cached() {
        let mut renderer = IconRenderer::default();
        for &kind in IconRegistry.kinds() {
            let frame = renderer.render(kind, IconTheme::Dark, 8, 4).unwrap();
            assert_eq!((frame.width(), frame.height()), (8, 4));
            assert!(
                frame
                    .cells()
                    .iter()
                    .any(|cell| cell.foreground != Color::DEFAULT)
            );
        }
        assert_eq!(renderer.cached_icons(), 15);
        let generation = renderer
            .render(IconKind::Folder, IconTheme::Dark, 8, 4)
            .unwrap()
            .generation();
        assert_eq!(
            renderer
                .render(IconKind::Folder, IconTheme::Dark, 8, 4)
                .unwrap()
                .generation(),
            generation
        );
        assert_eq!(
            renderer
                .render_ui(UiIcon::Back, IconTheme::Dark, 3, 1)
                .unwrap()
                .width(),
            3
        );
    }

    #[test]
    fn icon_quality_changes_use_distinct_cache_entries() {
        let mut renderer = IconRenderer::default();
        assert_eq!(renderer.sampling, RenderSampling::Quality);
        renderer
            .render(IconKind::Folder, IconTheme::Dark, 12, 6)
            .unwrap();
        assert_eq!(renderer.cached_icons(), 1);
        renderer.configure(
            RenderSampling::Balanced,
            DitherLevel::Off,
            CellStyle::HalfBlock,
        );
        renderer
            .render(IconKind::Folder, IconTheme::Dark, 12, 6)
            .unwrap();
        assert_eq!(renderer.cached_icons(), 2);
        renderer.configure(
            RenderSampling::Quality,
            DitherLevel::Off,
            CellStyle::HalfBlock,
        );
        renderer
            .render(IconKind::Folder, IconTheme::Dark, 12, 6)
            .unwrap();
        assert_eq!(renderer.cached_icons(), 2);
        renderer.configure(
            RenderSampling::Quality,
            DitherLevel::Off,
            CellStyle::Sextant,
        );
        let sextant = renderer
            .render(IconKind::Folder, IconTheme::Dark, 12, 6)
            .unwrap()
            .clone();
        assert_eq!(renderer.cached_icons(), 3);
        assert!(
            sextant
                .cells()
                .iter()
                .any(|cell| (0x1FB00..=0x1FB3B).contains(&cell.glyph))
        );
    }
}
