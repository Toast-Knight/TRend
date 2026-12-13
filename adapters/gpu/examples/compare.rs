//! Times each encoder on the CPU and on the graphics card at a few terminal sizes, and checks
//! the cells match. Run it on your own machine:
//!
//! ```text
//! cargo run --release --example compare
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
}
