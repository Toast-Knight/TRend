/// A rectangle of terminal cells: the interface kit's own.
pub use trend_ui::Rect;

/// How much bigger icons, previews and the controls around them are drawn, in quarter steps
/// (4 = 1.0×).
///
/// The scale follows the terminal's size in cells: a terminal with more cells (a bigger window, or a
/// smaller font) draws icons and previews across more cells, so they keep their on-screen size and gain
/// detail instead of shrinking. Below the reference size the scale stays at 1.0; smaller terminals are
/// handled by the layout profiles and the minimum sizes in `view::GridMetrics`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct UiScale(u16);

impl UiScale {
    /// The terminal size drawn at 1.0×.
    pub const REFERENCE: (u16, u16) = (120, 36);
    pub const ONE: Self = Self(4);
    pub const MAX: Self = Self(16);

    pub fn for_terminal(width: u16, height: u16) -> Self {
        let (reference_width, reference_height) = Self::REFERENCE;
        let by_width = u32::from(width) * 4 / u32::from(reference_width);
        let by_height = u32::from(height) * 4 / u32::from(reference_height);
        Self((by_width.min(by_height) as u16).clamp(Self::ONE.0, Self::MAX.0))
    }

    /// `base` cells at this scale, rounded to the nearest cell.
    pub const fn cells(self, base: u16) -> u16 {
        ((base as u32 * self.0 as u32 + 2) / 4) as u16
    }

    pub const fn quarters(self) -> u16 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayoutProfile {
    Full,
    Compact,
    Minimal,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExplorerLayout {
    pub viewport: Rect,
    pub profile: LayoutProfile,
    pub scale: UiScale,
    pub toolbar: Rect,
    pub navigation: Option<Rect>,
    pub breadcrumb: Rect,
    pub content: Rect,
    pub status: Rect,
}

impl ExplorerLayout {
    /// Toolbar buttons are 4 rows tall at 1.0x (8x4-cell icons, square on screen) and grow with the
    /// scale; the Minimal profile has a single row of glyph buttons.
    pub const fn toolbar_controls(profile: LayoutProfile, scale: UiScale) -> u16 {
        match profile {
            LayoutProfile::Full | LayoutProfile::Compact => scale.cells(4),
            LayoutProfile::Minimal => 1,
        }
    }

    pub fn calculate(width: u16, height: u16) -> Self {
        let viewport = Rect {
            x: 0,
            y: 0,
            width,
            height,
        };
        let profile = if width >= 100 && height >= 24 {
            LayoutProfile::Full
        } else if width >= 60 && height >= 16 {
            LayoutProfile::Compact
        } else {
            LayoutProfile::Minimal
        };
        let end_padding = if width >= 60 {
            2
        } else if width >= 12 {
            1
        } else {
            0
        };
        let scale = UiScale::for_terminal(width, height);
        let panel_width = width.saturating_sub(end_padding);
        let toolbar_height = match profile {
            // The extra 3 rows hold the logo and the divider.
            LayoutProfile::Full => Self::toolbar_controls(profile, scale) + 3,
            LayoutProfile::Compact | LayoutProfile::Minimal => {
                Self::toolbar_controls(profile, scale)
            }
        }
        .min(height);
        let status_height = u16::from(height > toolbar_height + 1);
        let main_y = toolbar_height;
        let main_height = height.saturating_sub(toolbar_height + status_height);
        let navigation_width = match profile {
            LayoutProfile::Full => (width / 5).clamp(scale.cells(18), scale.cells(28)),
            LayoutProfile::Compact => 15.min(width / 4),
            LayoutProfile::Minimal => 0,
        };
        let content_x = navigation_width;
        let content_width = panel_width.saturating_sub(content_x);
        let breadcrumb_height = u16::from(main_height >= 3);
        let breadcrumb = Rect {
            x: content_x,
            y: main_y,
            width: content_width,
            height: breadcrumb_height,
        };
        let content = Rect {
            x: content_x,
            y: main_y.saturating_add(breadcrumb_height),
            width: content_width,
            height: main_height.saturating_sub(breadcrumb_height),
        };
        Self {
            viewport,
            profile,
            scale,
            toolbar: Rect {
                x: 0,
                y: 0,
                width: panel_width,
                height: toolbar_height,
            },
            navigation: (navigation_width > 0).then_some(Rect {
                x: 0,
                y: main_y,
                width: navigation_width,
                height: main_height,
            }),
            breadcrumb,
            content,
            status: Rect {
                x: 0,
                y: height.saturating_sub(status_height),
                width: panel_width,
                height: status_height,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_terminal_sizes_choose_usable_profiles() {
        let small = ExplorerLayout::calculate(40, 12);
        assert_eq!(small.profile, LayoutProfile::Minimal);
        assert!(small.navigation.is_none());
        assert!(small.content.width > 0 && small.content.height > 0);

        let medium = ExplorerLayout::calculate(80, 24);
        assert_eq!(medium.profile, LayoutProfile::Compact);
        assert!(medium.navigation.is_some());

        let large = ExplorerLayout::calculate(120, 40);
        assert_eq!(large.profile, LayoutProfile::Full);
        assert_eq!(large.toolbar.height, 7);
        assert_eq!(medium.toolbar.height, 4);
        assert_eq!(small.toolbar.height, 1);
        assert!(large.content.width > medium.content.width);
    }

    #[test]
    fn scale_grows_with_cells_and_never_shrinks_below_one() {
        assert_eq!(UiScale::for_terminal(120, 40), UiScale::ONE);
        assert_eq!(UiScale::for_terminal(40, 12), UiScale::ONE);
        assert_eq!(UiScale::for_terminal(240, 72).quarters(), 8);
        // Wide but short: height limits the scale, so icons never outgrow the rows.
        assert_eq!(UiScale::for_terminal(480, 36), UiScale::ONE);
        assert_eq!(UiScale::for_terminal(400, 120).quarters(), 13);
        assert_eq!(UiScale::for_terminal(2000, 1000), UiScale::MAX);
        assert_eq!(UiScale(13).cells(24), 78);

        let large = ExplorerLayout::calculate(240, 72);
        assert_eq!(large.toolbar.height, 11);
        assert_eq!(large.navigation.unwrap().width, 48);
    }

    #[test]
    fn regions_never_overlap_or_escape_viewport_during_resize() {
        for &(width, height) in &[
            (120, 40),
            (80, 24),
            (40, 12),
            (1, 1),
            (200, 8),
            (20, 50),
            (400, 120),
            (1000, 300),
        ] {
            let layout = ExplorerLayout::calculate(width, height);
            for region in [
                Some(layout.toolbar),
                layout.navigation,
                Some(layout.breadcrumb),
                Some(layout.content),
                Some(layout.status),
            ]
            .into_iter()
            .flatten()
            {
                assert!(region.right() <= width);
                assert!(region.bottom() <= height);
            }
            assert!(layout.toolbar.bottom() <= layout.content.y);
            assert!(layout.content.bottom() <= layout.status.y || layout.status.height == 0);
            if let Some(navigation) = layout.navigation {
                assert!(navigation.right() <= layout.content.x);
            }
        }
    }

    #[test]
    fn panels_leave_responsive_trailing_space() {
        for (width, expected_padding) in [(120, 2), (80, 2), (40, 1), (11, 0), (1, 0)] {
            let layout = ExplorerLayout::calculate(width, 24);
            assert_eq!(width - layout.toolbar.right(), expected_padding);
            assert_eq!(width - layout.content.right(), expected_padding);
            assert_eq!(width - layout.status.right(), expected_padding);
        }
    }
}
