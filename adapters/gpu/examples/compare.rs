//! Times TRend's work on the CPU and on the graphics card, and checks the results match: each
//! encoder at a few terminal sizes, a 1080p video frame fitted to the terminal, and (with the
//! `3d` feature) a 3D model. Run it on your own machine:
//!
//! ```text
//! cargo run --release --all-features --example compare
//! ```
//!
//! Each time is the median of several runs, after one untimed run. On Windows,
//! `scripts\gpu-compare.bat` runs this and saves the report with a note of the machine.

use std::sync::Arc;
use std::time::Instant;

use trend::{
    AlphaMode, Braille, CellEncoder, CellFrame, HalfBlock, PixelFormat, PixelFrameView,
    PixelLayout, Quadrant, Sextant,
};
use trend_gpu::{Gpu, GpuEncoder, GpuEncoding};

/// The median time of `run` in milliseconds: runs it until half a second has passed or 30 runs
/// are done, whichever comes first (at least 5).
fn time(mut run: impl FnMut()) -> f64 {
    run();
    let mut times = Vec::new();
    let started = Instant::now();
    while times.len() < 5 || (times.len() < 30 && started.elapsed().as_secs_f64() < 0.5) {
        let begun = Instant::now();
        run();
        times.push(begun.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

/// How many times faster the card is, or slower.
fn verdict(cpu: f64, gpu: f64) -> String {
    if gpu <= 0.0 || cpu <= 0.0 {
        return String::new();
    }
    let ratio = cpu / gpu;
    if ratio >= 1.0 {
        format!("GPU {ratio:.1}x faster")
    } else {
        format!("GPU {:.1}x slower", 1.0 / ratio)
    }
}

fn main() {
    let threads = std::thread::available_parallelism()
        .map_or(1, |count| count.get())
        .min(8);
    println!(
        "TRend CPU and GPU comparison (trend-gpu {})",
        env!("CARGO_PKG_VERSION")
    );
    println!(
        "System: {} {}, {} CPU threads used for the threaded runs",
        std::env::consts::OS,
        std::env::consts::ARCH,
        threads
    );
    let gpu = match Gpu::new() {
        Ok(gpu) => gpu,
        Err(error) => {
            println!("No graphics card to compare with: {error}");
            return;
        }
    };
    println!(
        "Graphics card: {}{}",
        gpu.name(),
        if gpu.is_software() {
            " (a software adapter: it runs on the CPU, so these numbers say nothing about a real card)"
        } else {
            ""
        }
    );
    encoders(&gpu);
    pictures(&gpu, threads);
    #[cfg(feature = "3d")]
    models(&gpu, threads);
    #[cfg(not(feature = "3d"))]
    println!("\n3D: left out (run with --all-features to include it).");
    match gpu.error() {
        Some(error) => println!(
            "\nThe graphics card reported an error, so some runs fell back to the CPU: {error}"
        ),
        None => println!("\nThe graphics card reported no errors."),
    }
}

/// Pixels into cells, one CPU thread against the card, at three terminal sizes.
fn encoders(gpu: &Arc<Gpu>) {
    println!("\n1. Pixels into cells (one CPU thread against the card)");
    println!(
        "   {:<11} {:>9} {:>10} {:>10}  {:<18} same cells",
        "encoder", "cells", "CPU ms", "GPU ms", "result"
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
            let card = GpuEncoder::new(gpu.clone(), encoding);
            let (mut on_cpu, mut on_gpu) = (CellFrame::default(), CellFrame::default());
            on_cpu.resize(columns, rows).expect("cells");
            on_gpu.resize(columns, rows).expect("cells");
            let cpu_ms = time(|| cpu.encode(view, on_cpu.view_mut()).expect("cpu"));
            let gpu_ms = time(|| card.encode(view, on_gpu.view_mut()).expect("gpu"));
            let same = on_cpu.cells() == on_gpu.cells();
            println!(
                "   {name:<11} {:>9} {cpu_ms:>10.2} {gpu_ms:>10.2}  {:<18} {}",
                format!("{columns}x{rows}"),
                verdict(cpu_ms, gpu_ms),
                if same { "yes" } else { "NO" }
            );
        }
    }
}

/// A 1080p frame fitted to a large terminal, as a video player does each frame.
fn pictures(gpu: &Arc<Gpu>, threads: usize) {
    use trend::{SamplingFilter, Surface, TerminalCapabilities, Viewport};
    println!("\n2. A 1920x1080 video frame fitted to 240x67 sextant cells, then encoded");
    println!(
        "   {:<9} {:>12} {:>14} {:>10}  {:<18} same cells",
        "filter",
        "CPU 1 ms",
        format!("CPU {threads} thr ms"),
        "GPU ms",
        "result (vs threads)"
    );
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
        let card = GpuEncoder::new(gpu.clone(), GpuEncoding::Sextant);
        let mut cells = CellFrame::default();
        cells
            .resize(viewport.width, viewport.height)
            .expect("cells");
        let one = time(|| surface.encode_image(&image).expect("cpu"));
        let many = time(|| surface.encode_image_parallel(&image, threads).expect("cpu"));
        let spec = *surface.spec();
        let gpu_ms = time(|| {
            card.encode_image(&image, &spec, cells.view_mut())
                .expect("gpu")
        });
        let same = surface.cells().cells() == cells.cells();
        println!(
            "   {:<9} {one:>12.2} {many:>14.2} {gpu_ms:>10.2}  {:<18} {}",
            format!("{sampling:?}"),
            verdict(many, gpu_ms),
            if same { "yes" } else { "NO" }
        );
    }
}

/// A textured model drawn at two terminal sizes.
#[cfg(feature = "3d")]
fn models(gpu: &Arc<Gpu>, threads: usize) {
    use trend::{PixelAspect, PixelBuffer};
    use trend_3d::{Environment, EnvironmentPreset, OrbitCamera, RenderStyle, UpAxis};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/exploreminal/test-media/models/pbr-showcase.glb");
    let Ok(mesh) = trend_3d::load(&path, trend_3d::ModelLimits::default()) else {
        println!("\n3. 3D: left out (the test model was not found).");
        return;
    };
    println!(
        "\n3. A textured 3D model with reflections ({} triangles)",
        mesh.triangles.len()
    );
    println!(
        "   {:<10} {:>14} {:>10}  {:<18} pixels that differ",
        "pixels",
        format!("CPU {threads} thr ms"),
        "GPU ms",
        "result"
    );
    let camera = OrbitCamera::framing_mesh(&mesh, UpAxis::Y).expect("camera");
    let style = RenderStyle {
        environment: Some(Arc::new(Environment::preset(EnvironmentPreset::Sky))),
        ..RenderStyle::default()
    };
    let aspect = PixelAspect {
        width: 1,
        height: 1,
    };
    let mut cpu = trend_3d::Renderer::with_threads(threads);
    let mut card = trend_gpu::GpuRenderer::new(gpu.clone());
    for (width, height) in [(480_u32, 268_u32), (960, 540)] {
        let mut on_cpu = PixelBuffer::new(width, height).expect("pixels");
        let mut on_gpu = PixelBuffer::new(width, height).expect("pixels");
        let cpu_ms = time(|| {
            cpu.render(&mesh, &camera, &style, on_cpu.view_mut(), aspect);
        });
        let gpu_ms = time(|| {
            card.render(&mesh, &camera, &style, on_gpu.view_mut(), aspect);
        });
        let differ = on_cpu
            .view()
            .pixels()
            .as_chunks::<4>()
            .0
            .iter()
            .zip(on_gpu.view().pixels().as_chunks::<4>().0)
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 12))
            .count();
        let share = differ as f64 * 100.0 / f64::from(width * height);
        println!(
            "   {:<10} {cpu_ms:>14.2} {gpu_ms:>10.2}  {:<18} {share:.2}%{}",
            format!("{width}x{height}"),
            verdict(cpu_ms, gpu_ms),
            if card.is_lost() {
                " (the card gave up; this run was the CPU)"
            } else {
                ""
            }
        );
    }
}
