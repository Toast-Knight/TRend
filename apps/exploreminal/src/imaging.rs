//! The one place ExploreMinal turns RGBA into terminal cells, through TRend's staged pipeline:
//!
//! ```text
//! ImageSource (fit, transform, sampling) → [ordered dither] → selected CellEncoder   (a TRend Surface)
//! ```
//!
//! This replaces the legacy `Renderer` facade. With the Half block encoder it produces the same cells as
//! `Renderer` (see the tests), so the default look is unchanged; Quadrant, Sextant, Braille and Density
//! come from the same path. The surface also keeps the encoder's subcell image (`Surface::pixels()`),
//! which the pixel host reads.

use trend::dither::ordered_4x4_region;
use trend::{
    CellEncoder, CellFrame, FitMode, ImageSource, PixelFrameView, PixelViewMut, RasterSpec,
    RenderError, RenderTransform, SamplingFilter, Surface, TerminalCapabilities, TerminalColorMode,
    Viewport,
};

use crate::settings::CellStyle;

/// The encoder type every imaging surface holds, so one surface can switch styles at run time.
pub type DynEncoder = Box<dyn CellEncoder + Send + Sync>;

/// One image to turn into cells.
#[derive(Clone, Copy, Debug)]
pub struct ImageJob<'a> {
    pub source: PixelFrameView<'a>,
    pub viewport: Viewport,
    pub fit: FitMode,
    pub sampling: SamplingFilter,
    pub dither_strength: u8,
    pub transform: RenderTransform,
    pub style: CellStyle,
}

impl<'a> ImageJob<'a> {
    /// A contain-fit job with no transform (icons and thumbnails).
    pub fn contain(
        source: PixelFrameView<'a>,
        viewport: Viewport,
        sampling: SamplingFilter,
        dither_strength: u8,
        style: CellStyle,
    ) -> Self {
        Self {
            source,
            viewport,
            fit: FitMode::Contain,
            sampling,
            dither_strength,
            transform: RenderTransform::default(),
            style,
        }
    }

    /// The TRend image source this job describes.
    pub fn image(&self) -> ImageSource<'a> {
        ImageSource::new(self.source)
            .with_fit(self.fit)
            .with_sampling(self.sampling)
            .with_transform(self.transform)
            .with_alpha_background(None)
    }
}

/// Encodes images into cells, keeping one TRend surface alive between calls.
pub struct CellImager {
    surface: Option<(CellStyle, Surface<DynEncoder>)>,
    /// The same encoder again, for pictures fitted on the graphics card (see [`crate::gpu`]).
    card: Option<(CellStyle, trend_gpu::Switchable)>,
    threads: usize,
}

impl std::fmt::Debug for CellImager {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CellImager")
            .field("style", &self.surface.as_ref().map(|(style, _)| *style))
            .field("threads", &self.threads)
            .finish()
    }
}

impl Default for CellImager {
    fn default() -> Self {
        Self::new()
    }
}

impl CellImager {
    /// Single-threaded: icons and thumbnails, which are small.
    pub const fn new() -> Self {
        Self {
            surface: None,
            card: None,
            threads: 1,
        }
    }

    /// Splits large encodes across cores with `Surface::encode_image_parallel` (the media viewer).
    pub fn parallel() -> Self {
        let threads = std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(8);
        Self {
            surface: None,
            card: None,
            threads,
        }
    }

    /// The surface of the last render: its `cells()`, `pixels()` and `spec()`.
    pub fn surface(&self) -> Option<&Surface<DynEncoder>> {
        self.surface.as_ref().map(|(_, surface)| surface)
    }

    fn surface_for(
        &mut self,
        style: CellStyle,
        viewport: Viewport,
    ) -> Result<&mut Surface<DynEncoder>, RenderError> {
        let reuse = matches!(&self.surface, Some((current, _)) if *current == style);
        if !reuse {
            // Presentation capabilities are irrelevant here: ExploreMinal composes the cells into its own
            // frame and presents that with its own presenter.
            let capabilities = TerminalCapabilities {
                color: TerminalColorMode::TrueColor,
                unicode: true,
            };
            self.surface = Some((
                style,
                Surface::new(style.encoder(), viewport, capabilities)?,
            ));
        }
        let (_, surface) = self.surface.as_mut().expect("surface exists");
        surface.resize(viewport)?;
        Ok(surface)
    }

    /// Renders `job` into `out` (resized to the viewport) and stamps it with `generation`.
    pub fn render(
        &mut self,
        job: &ImageJob<'_>,
        generation: u64,
        out: &mut CellFrame,
    ) -> Result<(), RenderError> {
        let image = job.image();
        let threads = self.threads;
        // On the graphics card a frame is one trip, not one per band of rows.
        let parallel = threads > 1
            && !crate::gpu::fits_pictures()
            && usize::from(job.viewport.width) * usize::from(job.viewport.height) >= 2_000;
        if job.dither_strength == 0 && crate::gpu::fits_pictures() {
            // The picture goes to the card at its own size and only the cells come back.
            let spec = *self.surface_for(job.style, job.viewport)?.spec();
            if self
                .card
                .as_ref()
                .is_none_or(|(style, _)| *style != job.style)
            {
                let encoder =
                    trend_gpu::Switchable::new(job.style.gpu_encoding(), crate::gpu::switch())
                        // GPU was chosen for pictures: every frame goes, whatever its size.
                        .with_cpu_below(0);
                self.card = Some((job.style, encoder));
            }
            let (_, encoder) = self.card.as_ref().expect("card encoder exists");
            out.resize(job.viewport.width, job.viewport.height)
                .map_err(RenderError::CellBuffer)?;
            encoder.encode_image(&image, &spec, out.view_mut())?;
            out.set_generation(generation);
            return Ok(());
        }
        let surface = self.surface_for(job.style, job.viewport)?;
        if job.dither_strength == 0 {
            if parallel {
                surface.encode_image_parallel(&image, threads)?;
            } else {
                surface.encode_image(&image)?;
            }
        } else {
            let strength = job.dither_strength;
            surface.draw(|mut target, spec| {
                image.render_region(spec, 0, 0, target.reborrow())?;
                // The legacy renderer dithers in surface pixel coordinates; so does this.
                ordered_4x4_region(&mut target, 0, 0, strength);
                Ok::<(), RenderError>(())
            })??;
        }
        out.resize(job.viewport.width, job.viewport.height)
            .map_err(RenderError::CellBuffer)?;
        out.cells_mut().copy_from_slice(surface.cells().cells());
        out.set_generation(generation);
        Ok(())
    }

    /// Lets `draw` paint the encoder's pixels directly, at the exact size and pixel aspect the
    /// style needs (native rendering, as the 3D viewer does), then dithers, encodes and copies the
    /// cells into `out`.
    pub fn draw_native(
        &mut self,
        style: CellStyle,
        viewport: Viewport,
        dither_strength: u8,
        generation: u64,
        out: &mut CellFrame,
        draw: impl FnOnce(PixelViewMut<'_>, &RasterSpec),
    ) -> Result<(), RenderError> {
        let surface = self.surface_for(style, viewport)?;
        surface.draw(|mut target, spec| {
            draw(target.reborrow(), spec);
            if dither_strength > 0 {
                ordered_4x4_region(&mut target, 0, 0, dither_strength);
            }
        })?;
        out.resize(viewport.width, viewport.height)
            .map_err(RenderError::CellBuffer)?;
        out.cells_mut().copy_from_slice(surface.cells().cells());
        out.set_generation(generation);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use trend::{PixelFormat, RenderOptions, RenderRequest, Renderer};

    use super::*;

    fn checker(width: u32, height: u32) -> Vec<u8> {
        let mut pixels = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            for x in 0..width {
                let alpha = if (x / 3 + y / 5) % 7 == 0 { 0 } else { 255 };
                pixels.extend_from_slice(&[
                    (x * 7) as u8,
                    (y * 11) as u8,
                    ((x + y) * 5) as u8,
                    alpha,
                ]);
            }
        }
        pixels
    }

    fn material(name: &str) -> (Vec<u8>, u32, u32) {
        let bytes = std::fs::read(Path::new("test-media").join(name)).unwrap();
        let image = image::load_from_memory(&bytes).unwrap().to_rgba8();
        let (width, height) = image.dimensions();
        (image.into_raw(), width, height)
    }

    /// With Half block, the Surface path reproduces the legacy Renderer cell for cell, across sampling,
    /// dithering, fit, zoom, pan and transparency: switching paths changes nothing on screen.
    #[test]
    fn half_block_surface_path_matches_legacy_renderer() {
        let mut sources = vec![(checker(97, 61), 97, 61)];
        sources.push(material("ColorTest.png"));
        let renderer = Renderer::new();
        let mut imager = CellImager::new();
        let mut parallel = CellImager::parallel();
        let mut compared = 0;
        for (pixels, width, height) in &sources {
            let view = PixelFrameView::new(
                pixels,
                *width,
                *height,
                *width as usize * 4,
                PixelFormat::Rgba8,
                Duration::ZERO,
            )
            .unwrap();
            for sampling in [
                SamplingFilter::Nearest,
                SamplingFilter::Bilinear,
                SamplingFilter::Area,
            ] {
                for dither in [0u8, 8, 20] {
                    for fit in [FitMode::Contain, FitMode::Cover, FitMode::Stretch] {
                        for (zoom, pan_x, pan_y) in [(100, 0, 0), (175, 3, -2)] {
                            for viewport in [
                                Viewport {
                                    width: 13,
                                    height: 5,
                                },
                                Viewport {
                                    width: 80,
                                    height: 30,
                                },
                            ] {
                                let transform = RenderTransform {
                                    zoom_percent: zoom,
                                    pan_x_cells: pan_x,
                                    pan_y_cells: pan_y,
                                    ..RenderTransform::default()
                                };
                                let mut legacy = CellFrame::default();
                                renderer
                                    .render_with_options_into(
                                        view,
                                        RenderRequest {
                                            viewport,
                                            fit,
                                            generation: 7,
                                        },
                                        RenderOptions {
                                            sampling,
                                            dither_strength: dither,
                                            transform,
                                            alpha_background: None,
                                        },
                                        &mut legacy,
                                    )
                                    .unwrap();
                                let job = ImageJob {
                                    source: view,
                                    viewport,
                                    fit,
                                    sampling,
                                    dither_strength: dither,
                                    transform,
                                    style: CellStyle::HalfBlock,
                                };
                                let mut ours = CellFrame::default();
                                imager.render(&job, 7, &mut ours).unwrap();
                                assert_eq!(
                                    ours.cells(),
                                    legacy.cells(),
                                    "{sampling:?} dither {dither} {fit:?} zoom {zoom} {viewport:?}"
                                );
                                assert_eq!(ours.generation(), 7);
                                let mut threaded = CellFrame::default();
                                parallel.render(&job, 7, &mut threaded).unwrap();
                                assert_eq!(threaded.cells(), legacy.cells());
                                compared += 1;
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(compared, 216);
    }

    #[test]
    fn every_style_renders_and_switches() {
        let (pixels, width, height) = material("ColorTest.png");
        let view = PixelFrameView::new(
            &pixels,
            width,
            height,
            width as usize * 4,
            PixelFormat::Rgba8,
            Duration::ZERO,
        )
        .unwrap();
        let mut imager = CellImager::parallel();
        for style in CellStyle::ALL {
            let job = ImageJob::contain(
                view,
                Viewport {
                    width: 120,
                    height: 40,
                },
                SamplingFilter::Area,
                0,
                style,
            );
            let mut frame = CellFrame::default();
            imager.render(&job, 1, &mut frame).unwrap();
            assert_eq!((frame.width(), frame.height()), (120, 40));
            let surface = imager.surface().unwrap();
            let grid = style.encoder().grid();
            assert_eq!(
                surface.spec().width(),
                120 * u32::from(grid.columns),
                "{style:?}"
            );
            assert!(
                frame
                    .cells()
                    .iter()
                    .any(|cell| cell.glyph != u32::from(' ')),
                "{style:?}"
            );
        }
    }
}
