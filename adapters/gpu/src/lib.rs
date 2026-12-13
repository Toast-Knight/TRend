//! Optional GPU encoders for [TRend](https://docs.rs/trend): pixels into cells on the graphics
//! card.
//!
//! [`GpuEncoder`] is a [`trend::CellEncoder`], so it goes wherever TRend's own encoders go: a
//! `Surface`, a `Renderer`, an app's own loop. It gives exactly the cells the CPU encoder of
//! the same kind gives, cell for cell, and falls back to that CPU encoder by itself if the
//! graphics card stops answering.
//!
//! ```no_run
//! use trend::{CellEncoder, CellFrame, PixelBuffer};
//! use trend_gpu::{Gpu, GpuEncoder, GpuEncoding};
//!
//! let gpu = Gpu::new().expect("a graphics card");
//! println!("drawing on {}", gpu.name());
//! let encoder = GpuEncoder::new(gpu, GpuEncoding::Sextant);
//!
//! let pixels = PixelBuffer::new(160, 96).unwrap();
//! let mut cells = CellFrame::default();
//! cells.resize(80, 32).unwrap();
//! encoder.encode(pixels.view(), cells.view_mut()).unwrap();
//! ```
//!
//! # When it helps
//!
//! Choosing characters is independent for every cell, which is what graphics cards are built
//! for. The cost is the trip: the pixels go to the card and the cells come back. For a few
//! thousand cells the CPU is often as quick, so [`GpuEncoder::with_cpu_below`] keeps small
//! frames on the CPU; large frames (big terminals, high-resolution sources) gain the most.
//! Nothing changes on screen either way: the cells are the same.

use std::fmt;
use std::sync::{Arc, Mutex, mpsc};

use trend::{
    AlphaMode, Braille, Cell, CellEncoder, CellViewMut, Color, Density, DensityRamp, EncodeError,
    EncoderRequirements, HalfBlock, PixelFormat, PixelFrameView, Quadrant, Sextant, SubcellGrid,
};

/// Why the graphics card could not be used.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum GpuError {
    /// No graphics adapter was found (or none that can run compute shaders).
    NoAdapter(String),
    /// The adapter was found but would not give a device.
    NoDevice(String),
}

impl fmt::Display for GpuError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAdapter(reason) => write!(formatter, "no graphics adapter: {reason}"),
            Self::NoDevice(reason) => {
                write!(formatter, "the graphics adapter gave no device: {reason}")
            }
        }
    }
}

impl std::error::Error for GpuError {}

/// A graphics card, ready to encode. Make one and share it ([`Gpu::new`] gives an [`Arc`]);
/// every [`GpuEncoder`] made from it uses the same device.
pub struct Gpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    name: String,
    software: bool,
}

impl fmt::Debug for Gpu {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Gpu")
            .field("name", &self.name)
            .field("software", &self.software)
            .finish_non_exhaustive()
    }
}

impl Gpu {
    /// The system's preferred graphics card (a discrete one where there is a choice).
    pub fn new() -> Result<Arc<Self>, GpuError> {
        Self::with_options(false)
    }

    /// Like [`Gpu::new`]; with `software` set, only a software adapter is accepted (one that
    /// runs on the CPU, such as Mesa's lavapipe or WARP), which is what tests and machines
    /// without a usable card get.
    pub fn with_options(software: bool) -> Result<Arc<Self>, GpuError> {
        let instance =
            wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: software,
            compatible_surface: None,
            ..Default::default()
        }))
        .map_err(|error| GpuError::NoAdapter(error.to_string()))?;
        let info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("trend-gpu"),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|error| GpuError::NoDevice(error.to_string()))?;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("trend-gpu encoders"),
            source: wgpu::ShaderSource::Wgsl(include_str!("encode.wgsl").into()),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("trend-gpu encoders"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let layout = pipeline.get_bind_group_layout(0);
        Ok(Arc::new(Self {
            device,
            queue,
            pipeline,
            layout,
            name: format!("{} ({:?})", info.name, info.backend),
            software: info.device_type == wgpu::DeviceType::Cpu,
        }))
    }

    /// The adapter's name and the API it is driven through, such as
    /// `"NVIDIA GeForce RTX 3060 (Vulkan)"`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether this is a software adapter, running on the CPU.
    pub fn is_software(&self) -> bool {
        self.software
    }
}

/// Which of TRend's encoders a [`GpuEncoder`] runs.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum GpuEncoding {
    /// [`trend::HalfBlock`].
    HalfBlock,
    /// [`trend::Quadrant`].
    Quadrant,
    /// [`trend::Sextant`].
    Sextant,
    /// [`trend::Braille`].
    Braille,
    /// [`trend::Density`], with its ramp and colour choice.
    Density(Density),
}

impl GpuEncoding {
    fn cpu(self) -> Box<dyn CellEncoder + Send + Sync> {
        match self {
            Self::HalfBlock => Box::new(HalfBlock),
            Self::Quadrant => Box::new(Quadrant),
            Self::Sextant => Box::new(Sextant),
            Self::Braille => Box::new(Braille),
            Self::Density(density) => Box::new(density),
        }
    }

    fn kind(self) -> u32 {
        match self {
            Self::HalfBlock => 0,
            Self::Quadrant => 1,
            Self::Sextant => 2,
            Self::Braille => 3,
            Self::Density(_) => 4,
        }
    }
}

/// The buffers one encoder keeps between frames, grown as frames grow.
struct Buffers {
    pixels: Vec<u8>,
    input: Option<wgpu::Buffer>,
    output: Option<wgpu::Buffer>,
    readback: Option<wgpu::Buffer>,
    params: wgpu::Buffer,
}

/// One of TRend's encoders, run on the graphics card. See the crate's introduction.
pub struct GpuEncoder {
    gpu: Arc<Gpu>,
    encoding: GpuEncoding,
    cpu: Box<dyn CellEncoder + Send + Sync>,
    cpu_below: usize,
    buffers: Mutex<Buffers>,
    lost: std::sync::atomic::AtomicBool,
}

impl fmt::Debug for GpuEncoder {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("GpuEncoder")
            .field("gpu", &self.gpu)
            .field("encoding", &self.encoding)
            .field("cpu_below", &self.cpu_below)
            .finish_non_exhaustive()
    }
}

impl GpuEncoder {
    /// `encoding` on `gpu`. Every frame goes to the card; see [`GpuEncoder::with_cpu_below`].
    pub fn new(gpu: Arc<Gpu>, encoding: GpuEncoding) -> Self {
        let params = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("trend-gpu params"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            cpu: encoding.cpu(),
            gpu,
            encoding,
            cpu_below: 0,
            buffers: Mutex::new(Buffers {
                pixels: Vec::new(),
                input: None,
                output: None,
                readback: None,
                params,
            }),
            lost: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Frames of fewer than `cells` cells are encoded on the CPU, where the trip to the card
    /// would cost more than it saves. The cells are the same either way.
    pub fn with_cpu_below(mut self, cells: usize) -> Self {
        self.cpu_below = cells;
        self
    }

    /// The card this encoder runs on.
    pub fn gpu(&self) -> &Arc<Gpu> {
        &self.gpu
    }

    /// Which encoder this is.
    pub fn encoding(&self) -> GpuEncoding {
        self.encoding
    }

    /// Whether the card has stopped answering, so that every frame now goes to the CPU.
    pub fn is_lost(&self) -> bool {
        self.lost.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn encode_on_gpu(
        &self,
        pixels: &PixelFrameView<'_>,
        cells: &mut CellViewMut<'_>,
        decoder: u32,
    ) -> Result<(), String> {
        let device = &self.gpu.device;
        let (columns, rows) = (u32::from(cells.width()), u32::from(cells.height()));
        let count = (columns * rows) as usize;
        let mut buffers = self.buffers.lock().map_err(|_| "poisoned".to_string())?;
        let buffers = &mut *buffers;

        // The pixels, top row first and packed, as the shader reads them.
        let row_bytes = pixels.width() as usize * 4;
        buffers.pixels.clear();
        for y in 0..pixels.height() {
            buffers
                .pixels
                .extend_from_slice(pixels.row(y).ok_or("short frame")?);
        }
        if buffers.pixels.is_empty() || count == 0 {
            return Ok(());
        }
        debug_assert_eq!(buffers.pixels.len(), row_bytes * pixels.height() as usize);
        let grow =
            |slot: &mut Option<wgpu::Buffer>, size: u64, usage: wgpu::BufferUsages, label: &str| {
                if slot.as_ref().is_none_or(|buffer| buffer.size() < size) {
                    *slot = Some(device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some(label),
                        size: size.next_power_of_two().max(256),
                        usage,
                        mapped_at_creation: false,
                    }));
                }
            };
        let input_size = buffers.pixels.len() as u64;
        let output_size = (count * 16) as u64;
        grow(
            &mut buffers.input,
            input_size,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            "trend-gpu pixels",
        );
        grow(
            &mut buffers.output,
            output_size,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            "trend-gpu cells",
        );
        grow(
            &mut buffers.readback,
            output_size,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            "trend-gpu readback",
        );
        let (input, output, readback) = (
            buffers.input.as_ref().ok_or("no input")?,
            buffers.output.as_ref().ok_or("no output")?,
            buffers.readback.as_ref().ok_or("no readback")?,
        );

        let (ramp, colored) = match self.encoding {
            GpuEncoding::Density(density) => (
                u32::from(density.ramp() == DensityRamp::Shades),
                u32::from(density.is_colored()),
            ),
            _ => (0, 0),
        };
        let params = [
            columns,
            rows,
            pixels.width(),
            self.encoding.kind(),
            decoder,
            ramp,
            colored,
            0,
        ];
        let params: Vec<u8> = params
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect();
        let queue = &self.gpu.queue;
        queue.write_buffer(&buffers.params, 0, &params);
        // Storage writes must be a multiple of four bytes, which whole pixels always are.
        queue.write_buffer(input, 0, &buffers.pixels);

        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("trend-gpu"),
            layout: &self.gpu.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffers.params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: input,
                        offset: 0,
                        size: wgpu::BufferSize::new(input_size),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: output,
                        offset: 0,
                        size: wgpu::BufferSize::new(output_size),
                    }),
                },
            ],
        });
        let mut commands = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("trend-gpu"),
        });
        {
            let mut pass = commands.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("trend-gpu"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.gpu.pipeline);
            pass.set_bind_group(0, &bind, &[]);
            let groups = count.div_ceil(64) as u32;
            pass.dispatch_workgroups(groups.min(65_535), groups.div_ceil(65_535), 1);
        }
        commands.copy_buffer_to_buffer(output, 0, readback, 0, output_size);
        queue.submit([commands.finish()]);

        let slice = readback.slice(0..output_size);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| error.to_string())?;
        receiver
            .recv()
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
        {
            let data = slice
                .get_mapped_range()
                .map_err(|error| error.to_string())?;
            let words = data.as_chunks::<16>().0;
            let color = |word: u32| {
                if word >> 24 == 0 {
                    Color::DEFAULT
                } else {
                    Color::rgb((word >> 16) as u8, (word >> 8) as u8, word as u8)
                }
            };
            let width = usize::from(cells.width());
            for row in 0..cells.height() {
                let start = usize::from(row) * width;
                for (cell, bytes) in cells
                    .row_mut(row)
                    .iter_mut()
                    .zip(&words[start..start + width])
                {
                    let word = |at: usize| {
                        u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
                    };
                    let glyph = char::from_u32(word(0)).unwrap_or(' ');
                    *cell = Cell::with_glyph(glyph, color(word(4)), color(word(8)));
                }
            }
        }
        readback.unmap();
        Ok(())
    }
}

impl CellEncoder for GpuEncoder {
    fn grid(&self) -> SubcellGrid {
        self.cpu.grid()
    }

    fn requirements(&self) -> EncoderRequirements {
        self.cpu.requirements()
    }

    fn encode(
        &self,
        pixels: PixelFrameView<'_>,
        mut cells: CellViewMut<'_>,
    ) -> Result<(), EncodeError> {
        let grid = self.grid();
        let expected = (
            u32::from(cells.width()) * u32::from(grid.columns),
            u32::from(cells.height()) * u32::from(grid.rows),
        );
        let actual = (pixels.width(), pixels.height());
        if expected != actual {
            return Err(EncodeError::SizeMismatch { expected, actual });
        }
        let count = usize::from(cells.width()) * usize::from(cells.height());
        if count < self.cpu_below || self.is_lost() {
            return self.cpu.encode(pixels, cells);
        }
        let Some(decoder) = decoder(&pixels) else {
            // A pixel layout newer than this crate: the CPU knows it.
            return self.cpu.encode(pixels, cells);
        };
        if self.encode_on_gpu(&pixels, &mut cells, decoder).is_err() {
            // The card stopped answering (a driver reset, a lost device): the CPU from now on.
            self.lost.store(true, std::sync::atomic::Ordering::Relaxed);
            return self.cpu.encode(pixels, cells);
        }
        Ok(())
    }
}

/// The shader's number for a frame's pixel layout: TRend's own decoders, in the same order.
fn decoder(pixels: &PixelFrameView<'_>) -> Option<u32> {
    match (pixels.format(), pixels.alpha_mode()) {
        (PixelFormat::Rgba8, AlphaMode::Straight) => Some(0),
        (PixelFormat::Bgra8, AlphaMode::Straight) => Some(1),
        (PixelFormat::Rgba8, AlphaMode::Ignore) => Some(2),
        (PixelFormat::Bgra8, AlphaMode::Ignore) => Some(3),
        (PixelFormat::Rgba8, AlphaMode::Premultiplied) => Some(4),
        (PixelFormat::Bgra8, AlphaMode::Premultiplied) => Some(5),
        _ => None,
    }
}

/// The graphics card every [`Switchable`] shares: the system's preferred one, found the first
/// time it is asked for. `None` if there is none.
pub fn shared() -> Option<Arc<Gpu>> {
    static SHARED: std::sync::OnceLock<Option<Arc<Gpu>>> = std::sync::OnceLock::new();
    SHARED.get_or_init(|| Gpu::new().ok()).clone()
}

/// An encoder an app can move between the CPU and the graphics card while it runs, with a
/// switch it keeps (`Arc<AtomicBool>`): on, frames go to the [`shared`] card; off, or with no
/// card, to the CPU. The cells are the same either way, so nothing has to be rebuilt.
///
/// ```no_run
/// use std::sync::Arc;
/// use std::sync::atomic::{AtomicBool, Ordering};
/// use trend_gpu::{GpuEncoding, Switchable};
///
/// let on = Arc::new(AtomicBool::new(false));
/// let encoder = Switchable::new(GpuEncoding::Sextant, Arc::clone(&on));
/// // ... later, from a setting:
/// on.store(true, Ordering::Relaxed);
/// println!("{}", encoder.drawn_by());
/// ```
pub struct Switchable {
    encoding: GpuEncoding,
    cpu: Box<dyn CellEncoder + Send + Sync>,
    gpu: std::sync::OnceLock<Option<GpuEncoder>>,
    on: Arc<std::sync::atomic::AtomicBool>,
    cpu_below: usize,
}

impl fmt::Debug for Switchable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Switchable")
            .field("encoding", &self.encoding)
            .field("on", &self.on)
            .finish_non_exhaustive()
    }
}

impl Switchable {
    /// `encoding`, on the card while `on` is set. Frames under 2,000 cells stay on the CPU
    /// (see [`Switchable::with_cpu_below`]).
    pub fn new(encoding: GpuEncoding, on: Arc<std::sync::atomic::AtomicBool>) -> Self {
        Self {
            encoding,
            cpu: encoding.cpu(),
            gpu: std::sync::OnceLock::new(),
            on,
            cpu_below: 2_000,
        }
    }

    /// Frames of fewer than `cells` cells stay on the CPU even with the switch on.
    pub fn with_cpu_below(mut self, cells: usize) -> Self {
        self.cpu_below = cells;
        self
    }

    fn card(&self) -> Option<&GpuEncoder> {
        if !self.on.load(std::sync::atomic::Ordering::Relaxed) {
            return None;
        }
        self.gpu
            .get_or_init(|| {
                shared()
                    .map(|gpu| GpuEncoder::new(gpu, self.encoding).with_cpu_below(self.cpu_below))
            })
            .as_ref()
            .filter(|encoder| !encoder.is_lost())
    }

    /// What is drawing now, for a status line: `"CPU"`, or `"GPU: "` and the card's name, or
    /// a note that no card answered.
    pub fn drawn_by(&self) -> String {
        if !self.on.load(std::sync::atomic::Ordering::Relaxed) {
            return "CPU".to_string();
        }
        match self.card() {
            Some(encoder) => format!("GPU: {}", encoder.gpu().name()),
            None => "CPU (no graphics card answered)".to_string(),
        }
    }
}

impl CellEncoder for Switchable {
    fn grid(&self) -> SubcellGrid {
        self.cpu.grid()
    }

    fn requirements(&self) -> EncoderRequirements {
        self.cpu.requirements()
    }

    fn encode(
        &self,
        pixels: PixelFrameView<'_>,
        cells: CellViewMut<'_>,
    ) -> Result<(), EncodeError> {
        match self.card() {
            Some(encoder) => encoder.encode(pixels, cells),
            None => self.cpu.encode(pixels, cells),
        }
    }
}
