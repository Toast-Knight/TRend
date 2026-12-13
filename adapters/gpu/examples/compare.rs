//! Times TRend's work on the CPU and on the graphics card, and checks the results match: each
//! encoder at a few terminal sizes, a 1080p video frame fitted to the terminal, and (with the
//! `3d` feature) a 3D model. Run it on your own machine:
//!
//! ```text
//! cargo run --release --all-features --example compare
//! ```

use std::time::Instant;

use trend::{
    AlphaMode, Braille, CellEncoder, CellFrame, HalfBlock, PixelFormat, PixelFrameView,
    PixelLayout, Quadrant, Sextant,
};
use trend_gpu::{Gpu, GpuEncoder, GpuEncoding};

fn main() {
    let gpu = match Gpu::new() {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("No graphics card to compare with: {error}");
            return;
        }
    };
    println!(
        "Graphics card: {}{}\n",
        gpu.name(),
        if gpu.is_software() { " (software)" } else { "" }
    );
    println!(
        "{:<11} {:>9} {:>10} {:>10}  same cells",
        "encoder", "cells", "CPU ms", "GPU ms"
    );
    let encoders: [(&str, &dyn CellEncoder, GpuEncoding); 4] = [
        ("half block", &HalfBlock, GpuEncoding::HalfBlock),
        ("quadrant", &Quadrant, GpuEncoding::Quadrant),
        ("sextant", &Sextant, GpuEncoding::Sextant),
        ("braille", &Braille, GpuEncoding::Braille),
    ];
    for (columns, rows) in [(120_u16, 34_u16), (240, 67), (400, 120)] {
        for (name, cpu, encoding) in encoders {
            let grid = cpu.grid();
            let (width, height) = (
                u32::from(columns) * u32::from(grid.columns),
                u32::from(rows) * u32::from(grid.rows),
            );
            // A busy picture: colour gradients with fine stripes, the hard case for fitting.
            let mut pixels = Vec::with_capacity((width * height * 4) as usize);
            for y in 0..height {
                for x in 0..width {
                    let stripe = if (x / 3 + y / 2) % 2 == 0 { 40 } else { 0 };
                    pixels.extend_from_slice(&[
                        (x * 255 / width) as u8,
                        (y * 255 / height) as u8,
                        (128 + stripe) as u8,
                        255,
                    ]);
                }
            }
            let layout = PixelLayout::new(width, height, PixelFormat::Rgba8, AlphaMode::Straight);
            let view = PixelFrameView::from_layout(&pixels, layout).expect("frame");
            let gpu_encoder = GpuEncoder::new(gpu.clone(), encoding);
            let (mut on_cpu, mut on_gpu) = (CellFrame::default(), CellFrame::default());
            on_cpu.resize(columns, rows).expect("cells");
            on_gpu.resize(columns, rows).expect("cells");
            // One untimed run each, so start-up costs are not counted.
            cpu.encode(view, on_cpu.view_mut()).expect("cpu");
            gpu_encoder.encode(view, on_gpu.view_mut()).expect("gpu");
            let runs = 20;
            let started = Instant::now();
            for _ in 0..runs {
                cpu.encode(view, on_cpu.view_mut()).expect("cpu");
            }
            let cpu_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
            let started = Instant::now();
            for _ in 0..runs {
                gpu_encoder.encode(view, on_gpu.view_mut()).expect("gpu");
            }
            let gpu_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
            let same = on_cpu.cells() == on_gpu.cells();
            println!(
                "{name:<11} {:>9} {cpu_ms:>10.2} {gpu_ms:>10.2}  {}",
                format!("{columns}x{rows}"),
                if same { "yes" } else { "NO" }
            );
        }
    }
    pictures(&gpu);
    #[cfg(feature = "3d")]
    models(&gpu);
}

/// A 1080p frame fitted to a large terminal, as a video player does each frame.
fn pictures(gpu: &std::sync::Arc<Gpu>) {
    use trend::{SamplingFilter, Surface, TerminalCapabilities, Viewport};
    println!("\nA 1920x1080 frame fitted to 240x67 sextant cells:");
    let (width, height) = (1920_u32, 1080_u32);
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&[
                (x * 255 / width) as u8,
                (y * 255 / height) as u8,
                ((x ^ y) & 255) as u8,
                255,
            ]);
        }
    }
    let layout = PixelLayout::new(width, height, PixelFormat::Rgba8, AlphaMode::Straight);
    let view = PixelFrameView::from_layout(&pixels, layout).expect("frame");
    for sampling in [
        SamplingFilter::Nearest,
        SamplingFilter::Bilinear,
        SamplingFilter::Area,
    ] {
        let image = trend::ImageSource::new(view).with_sampling(sampling);
        let viewport = Viewport {
            width: 240,
            height: 67,
        };
        let mut surface =
            Surface::new(Sextant, viewport, TerminalCapabilities::detect()).expect("surface");
        let encoder = GpuEncoder::new(gpu.clone(), GpuEncoding::Sextant);
        let mut cells = CellFrame::default();
        cells
            .resize(viewport.width, viewport.height)
            .expect("cells");
        surface.encode_image(&image).expect("cpu");
        encoder
            .encode_image(&image, surface.spec(), cells.view_mut())
            .expect("gpu");
        let runs = 10;
        let started = Instant::now();
        for _ in 0..runs {
            surface.encode_image(&image).expect("cpu");
        }
        let cpu_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
        let started = Instant::now();
        for _ in 0..runs {
            encoder
                .encode_image(&image, surface.spec(), cells.view_mut())
                .expect("gpu");
        }
        let gpu_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
        let same = surface.cells().cells() == cells.cells();
        println!(
            "  {:<9} CPU {cpu_ms:>7.2} ms   GPU {gpu_ms:>7.2} ms   same cells: {}",
            format!("{sampling:?}"),
            if same { "yes" } else { "NO" }
        );
    }
}

/// A model drawn at a large terminal's size.
#[cfg(feature = "3d")]
fn models(gpu: &std::sync::Arc<Gpu>) {
    use trend::{PixelAspect, PixelBuffer};
    use trend_3d::{OrbitCamera, RenderStyle, UpAxis};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/exploreminal/test-media/models/pbr-showcase.glb");
    let Ok(mesh) = trend_3d::load(&path, trend_3d::ModelLimits::default()) else {
        return;
    };
    println!("\nA textured model drawn at 480x268 pixels (240x67 sextant cells):");
    let camera = OrbitCamera::framing_mesh(&mesh, UpAxis::Y).expect("camera");
    let style = RenderStyle::default();
    let aspect = PixelAspect {
        width: 1,
        height: 1,
    };
    let threads = std::thread::available_parallelism()
        .map_or(1, |count| count.get())
        .min(8);
    let mut cpu = trend_3d::Renderer::with_threads(threads);
    let mut card = trend_gpu::GpuRenderer::new(gpu.clone());
    let mut buffer = PixelBuffer::new(480, 268).expect("pixels");
    cpu.render(&mesh, &camera, &style, buffer.view_mut(), aspect);
    card.render(&mesh, &camera, &style, buffer.view_mut(), aspect);
    let runs = 10;
    let started = Instant::now();
    for _ in 0..runs {
        cpu.render(&mesh, &camera, &style, buffer.view_mut(), aspect);
    }
    let cpu_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
    let started = Instant::now();
    for _ in 0..runs {
        card.render(&mesh, &camera, &style, buffer.view_mut(), aspect);
    }
    let gpu_ms = started.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
    println!("  CPU ({threads} threads) {cpu_ms:>7.2} ms   GPU {gpu_ms:>7.2} ms");
}
