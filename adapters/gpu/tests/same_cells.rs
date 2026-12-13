//! The graphics card gives exactly the cells the CPU gives, for every encoder, pixel layout and
//! kind of picture. Machines with no adapter at all (most CI runners) skip these with a note.

use std::sync::Arc;

use trend::{
    AlphaMode, Braille, CellEncoder, CellFrame, Density, DensityRamp, HalfBlock, PixelFormat,
    PixelFrameView, PixelLayout, Quadrant, RowOrder, Sextant,
};
use trend_gpu::{Gpu, GpuEncoder, GpuEncoding};

fn gpu() -> Option<Arc<Gpu>> {
    match Gpu::new() {
        Ok(gpu) => {
            eprintln!("testing on {}", gpu.name());
            Some(gpu)
        }
        Err(error) => {
            eprintln!("skipped: {error}");
            None
        }
    }
}

/// Pixels with flat areas, gradients, noise, a few-colour patch and see-through holes.
fn picture(width: u32, height: u32, seed: u32) -> Vec<u8> {
    let mut state = seed | 1;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    let palette: Vec<[u8; 4]> = (0..3)
        .map(|_| {
            let v = next();
            [v as u8, (v >> 8) as u8, (v >> 16) as u8, 255]
        })
        .collect();
    let mut out = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let noise = next();
            let pixel = match (x * 5 / width, y * 3 / height) {
                (0, _) => [40, 90, 200, 255],
                (1, _) => [(x * 255 / width) as u8, (y * 255 / height) as u8, 128, 255],
                (2, 0) => palette[noise as usize % 3],
                (3, _) => [
                    noise as u8,
                    (noise >> 8) as u8,
                    (noise >> 16) as u8,
                    if noise % 7 == 0 { 0 } else { 255 },
                ],
                _ => [
                    noise as u8,
                    (noise >> 8) as u8,
                    (noise >> 16) as u8,
                    (noise >> 24) as u8,
                ],
            };
            out.extend_from_slice(&pixel);
        }
    }
    out
}

fn compare(
    gpu: &Arc<Gpu>,
    cpu: &dyn CellEncoder,
    encoding: GpuEncoding,
    view: PixelFrameView<'_>,
    label: &str,
) {
    let grid = cpu.grid();
    let (columns, rows) = (
        (view.width() / u32::from(grid.columns)) as u16,
        (view.height() / u32::from(grid.rows)) as u16,
    );
    let mut expected = CellFrame::default();
    expected.resize(columns, rows).unwrap();
    cpu.encode(view, expected.view_mut()).unwrap();
    let encoder = GpuEncoder::new(Arc::clone(gpu), encoding);
    let mut got = CellFrame::default();
    got.resize(columns, rows).unwrap();
    encoder.encode(view, got.view_mut()).unwrap();
    assert!(!encoder.is_lost(), "{label}: the card gave up");
    for (index, (want, have)) in expected.cells().iter().zip(got.cells()).enumerate() {
        assert_eq!(want, have, "{label}: cell {} of {columns}x{rows}", index);
    }
}

fn encoders() -> Vec<(Box<dyn CellEncoder>, GpuEncoding, &'static str)> {
    vec![
        (Box::new(HalfBlock), GpuEncoding::HalfBlock, "half block"),
        (Box::new(Quadrant), GpuEncoding::Quadrant, "quadrant"),
        (Box::new(Sextant), GpuEncoding::Sextant, "sextant"),
        (Box::new(Braille), GpuEncoding::Braille, "braille"),
        (
            Box::new(Density::ASCII),
            GpuEncoding::Density(Density::ASCII),
            "density ascii",
        ),
        (
            Box::new(Density::new(DensityRamp::Shades, true)),
            GpuEncoding::Density(Density::new(DensityRamp::Shades, true)),
            "density shades in colour",
        ),
    ]
}

#[test]
fn every_encoder_gives_the_cpu_cells() {
    let Some(gpu) = gpu() else { return };
    for (cpu, encoding, name) in encoders() {
        let grid = cpu.grid();
        for (index, (columns, rows)) in [(1_u32, 1_u32), (7, 3), (80, 24), (213, 61)]
            .into_iter()
            .enumerate()
        {
            let (width, height) = (
                columns * u32::from(grid.columns),
                rows * u32::from(grid.rows),
            );
            let pixels = picture(width, height, 7 + index as u32);
            let view = PixelFrameView::from_layout(
                &pixels,
                PixelLayout::new(width, height, PixelFormat::Rgba8, AlphaMode::Straight),
            )
            .unwrap();
            compare(
                &gpu,
                cpu.as_ref(),
                encoding,
                view,
                &format!("{name} {columns}x{rows}"),
            );
        }
    }
}

#[test]
fn every_pixel_layout_gives_the_cpu_cells() {
    let Some(gpu) = gpu() else { return };
    let (columns, rows) = (40_u32, 12_u32);
    for (cpu, encoding, name) in encoders() {
        let grid = cpu.grid();
        let (width, height) = (
            columns * u32::from(grid.columns),
            rows * u32::from(grid.rows),
        );
        let pixels = picture(width, height, 99);
        for format in [PixelFormat::Rgba8, PixelFormat::Bgra8] {
            for alpha in [
                AlphaMode::Straight,
                AlphaMode::Ignore,
                AlphaMode::Premultiplied,
            ] {
                for order in [RowOrder::TopDown, RowOrder::BottomUp] {
                    // Rows padded to a wider stride, as GPU readbacks and bitmaps often are.
                    let stride = width as usize * 4 + 12;
                    let mut padded = vec![0x5A_u8; stride * height as usize];
                    for y in 0..height as usize {
                        let row = &pixels[y * width as usize * 4..(y + 1) * width as usize * 4];
                        padded[y * stride..y * stride + row.len()].copy_from_slice(row);
                    }
                    let layout = PixelLayout::new(width, height, format, alpha)
                        .with_stride(stride)
                        .with_row_order(order);
                    let view = PixelFrameView::from_layout(&padded, layout).unwrap();
                    compare(
                        &gpu,
                        cpu.as_ref(),
                        encoding,
                        view,
                        &format!("{name} {format:?} {alpha:?} {order:?}"),
                    );
                }
            }
        }
    }
}

#[test]
fn small_frames_can_stay_on_the_cpu_and_sizes_are_checked() {
    let Some(gpu) = gpu() else { return };
    let encoder = GpuEncoder::new(gpu, GpuEncoding::Quadrant).with_cpu_below(1_000);
    let pixels = picture(20, 10, 3);
    let view = PixelFrameView::from_layout(
        &pixels,
        PixelLayout::new(20, 10, PixelFormat::Rgba8, AlphaMode::Straight),
    )
    .unwrap();
    let mut cells = CellFrame::default();
    cells.resize(10, 5).unwrap();
    encoder.encode(view, cells.view_mut()).unwrap();
    let mut wrong = CellFrame::default();
    wrong.resize(11, 5).unwrap();
    assert!(encoder.encode(view, wrong.view_mut()).is_err());
}

#[test]
fn a_switchable_encoder_gives_the_same_cells_both_ways() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let on = Arc::new(AtomicBool::new(false));
    let encoder =
        trend_gpu::Switchable::new(GpuEncoding::Braille, Arc::clone(&on)).with_cpu_below(0);
    let (width, height) = (160_u32, 96_u32);
    let pixels = picture(width, height, 5);
    let view = PixelFrameView::from_layout(
        &pixels,
        PixelLayout::new(width, height, PixelFormat::Rgba8, AlphaMode::Straight),
    )
    .unwrap();
    let mut off_cells = CellFrame::default();
    off_cells.resize(80, 24).unwrap();
    encoder.encode(view, off_cells.view_mut()).unwrap();
    assert_eq!(encoder.drawn_by(), "CPU");
    on.store(true, Ordering::Relaxed);
    let mut on_cells = CellFrame::default();
    on_cells.resize(80, 24).unwrap();
    encoder.encode(view, on_cells.view_mut()).unwrap();
    eprintln!("drawn by {}", encoder.drawn_by());
    assert_eq!(off_cells.cells(), on_cells.cells());
}

#[test]
fn pictures_fitted_on_the_card_give_the_surface_cells() {
    use trend::{
        Color, FitMode, ImageSource, RenderTransform, SamplingFilter, Surface,
        TerminalCapabilities, Viewport,
    };
    let Some(gpu) = gpu() else { return };
    let capabilities = TerminalCapabilities::detect();
    // An opaque photo-like picture, and one with see-through parts.
    let (width, height) = (333_u32, 187_u32);
    let mut opaque = picture(width, height, 21);
    for pixel in opaque.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    let holes = picture(width, height, 22);
    let mut cases = 0;
    for (cpu, encoding, name) in encoders() {
        for (viewport, pixels, see_through) in [
            (
                Viewport {
                    width: 80,
                    height: 24,
                },
                &opaque,
                false,
            ),
            (
                Viewport {
                    width: 41,
                    height: 13,
                },
                &holes,
                true,
            ),
            (
                Viewport {
                    width: 200,
                    height: 60,
                },
                &opaque,
                false,
            ),
        ] {
            for sampling in [
                SamplingFilter::Nearest,
                SamplingFilter::Bilinear,
                SamplingFilter::Area,
            ] {
                for fit in [FitMode::Contain, FitMode::Cover, FitMode::Stretch] {
                    for background in [None, Some(Color::rgb(10, 200, 30))] {
                        let transform = RenderTransform {
                            zoom_percent: 140,
                            pan_x_cells: 3,
                            pan_y_cells: -2,
                            ..RenderTransform::default()
                        };
                        for transform in [RenderTransform::default(), transform] {
                            let layout = PixelLayout::new(
                                width,
                                height,
                                PixelFormat::Rgba8,
                                AlphaMode::Straight,
                            );
                            let view = PixelFrameView::from_layout(pixels, layout).unwrap();
                            let image = ImageSource::new(view)
                                .with_sampling(sampling)
                                .with_fit(fit)
                                .with_transform(transform)
                                .with_alpha_background(background);
                            let mut surface = Surface::new(
                                cpu_copy(cpu.as_ref(), encoding),
                                viewport,
                                capabilities,
                            )
                            .unwrap();
                            surface.encode_image(&image).unwrap();
                            let encoder = GpuEncoder::new(Arc::clone(&gpu), encoding);
                            let mut cells = CellFrame::default();
                            cells.resize(viewport.width, viewport.height).unwrap();
                            encoder
                                .encode_image(&image, surface.spec(), cells.view_mut())
                                .unwrap();
                            assert!(!encoder.is_lost());
                            let label = format!(
                                "{name} {viewport:?} {sampling:?} {fit:?} {background:?} see-through {see_through}"
                            );
                            for (index, (want, have)) in surface
                                .cells()
                                .cells()
                                .iter()
                                .zip(cells.cells())
                                .enumerate()
                            {
                                assert_eq!(want, have, "{label}: cell {index}");
                            }
                            cases += 1;
                        }
                    }
                }
            }
        }
    }
    eprintln!("{cases} pictures matched");
}

/// The CPU encoder for `encoding`, owned, for a Surface.
fn cpu_copy(_: &dyn CellEncoder, encoding: GpuEncoding) -> Box<dyn CellEncoder> {
    match encoding {
        GpuEncoding::HalfBlock => Box::new(HalfBlock),
        GpuEncoding::Quadrant => Box::new(Quadrant),
        GpuEncoding::Sextant => Box::new(Sextant),
        GpuEncoding::Braille => Box::new(Braille),
        GpuEncoding::Density(density) => Box::new(density),
        _ => unreachable!(),
    }
}
