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

#[cfg(feature = "3d")]
mod scene;
#[cfg(feature = "3d")]
pub use scene::GpuRenderer;
use std::sync::{Arc, Mutex, mpsc};

use trend::{
    AlphaMode, Braille, Cell, CellEncoder, CellViewMut, Color, Density, DensityRamp, EncodeError,
    EncoderRequirements, HalfBlock, ImageSource, PixelFormat, PixelFrameView, Quadrant, RasterSpec,
    RenderError, SamplingFilter, Sextant, SubcellGrid,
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
    scale_pipeline: wgpu::ComputePipeline,
    scale_layout: wgpu::BindGroupLayout,
    name: String,
    software: bool,
    /// Set when the card reports an error: from then on the CPU draws.
    failed: Arc<std::sync::atomic::AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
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
        // An error from the card is noted rather than ending the program; whatever was drawing
        // on it goes back to the CPU.
        let failed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let noted = Arc::clone(&failed);
        let error = Arc::new(Mutex::new(None));
        let said = Arc::clone(&error);
        device.on_uncaptured_error(Arc::new(move |reported: wgpu::Error| {
            noted.store(true, std::sync::atomic::Ordering::Relaxed);
            if let Ok(mut said) = said.lock() {
                said.get_or_insert_with(|| reported.to_string());
            }
        }));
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
        let scale_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("trend-gpu fitting"),
            source: wgpu::ShaderSource::Wgsl(include_str!("scale.wgsl").into()),
        });
        let scale_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("trend-gpu fitting"),
            layout: None,
            module: &scale_module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let scale_layout = scale_pipeline.get_bind_group_layout(0);
        Ok(Arc::new(Self {
            device,
            queue,
            pipeline,
            layout,
            scale_pipeline,
            scale_layout,
            name: format!("{} ({:?})", info.name, info.backend),
            software: info.device_type == wgpu::DeviceType::Cpu,
            failed,
            error,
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

    /// Whether the card has reported an error since it was opened.
    pub fn has_failed(&self) -> bool {
        self.failed.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The first error the card reported, if any: what to show in a log when drawing has gone
    /// back to the CPU.
    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|error| error.clone())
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

    /// About how many cells a frame needs before the card beats one CPU thread at this
    /// encoder: a round trip to the card costs most of a millisecond, whatever the frame. Half
    /// blocks and density are so quick on the CPU that the card never catches up. Measured on
    /// an RTX 3080 against an 11th-generation Core i7; other machines will differ a little.
    pub const fn worth_the_card_from(self) -> usize {
        match self {
            Self::HalfBlock | Self::Density(_) => usize::MAX,
            Self::Quadrant => 20_000,
            Self::Sextant => 10_000,
            Self::Braille => 9_000,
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
    // For pictures fitted on the card: the table of where each column and row reads, the fitted
    // pixels, and the flag that asks for the CPU.
    table: Option<wgpu::Buffer>,
    scaled: Option<wgpu::Buffer>,
    flag: wgpu::Buffer,
    scale_params: wgpu::Buffer,
}

/// A picture to fit on the card before encoding: see [`GpuEncoder::encode_image`].
struct Scale {
    table: Vec<u32>,
    width: u32,
    height: u32,
    mode: u32,
    background: Option<Color>,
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
        let small = |label: &str, usage: wgpu::BufferUsages| {
            gpu.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: 32,
                usage,
                mapped_at_creation: false,
            })
        };
        let uniform = wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST;
        let buffers = Buffers {
            pixels: Vec::new(),
            input: None,
            output: None,
            readback: None,
            params: small("trend-gpu params", uniform),
            table: None,
            scaled: None,
            flag: small(
                "trend-gpu fallback",
                wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
            ),
            scale_params: small("trend-gpu scale params", uniform),
        };
        Self {
            cpu: encoding.cpu(),
            gpu,
            encoding,
            cpu_below: 0,
            buffers: Mutex::new(buffers),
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

    /// Fits `image` to `spec` and encodes it into `cells`, both on the card: the picture (a
    /// video frame, a photo) goes up once at its own size and only the cells come back, so the
    /// CPU never resizes it. The cells are exactly those of `Surface::encode_image` with the
    /// CPU encoder of the same kind. `cells` must be the spec's size in cells.
    ///
    /// The few samples the card cannot give exactly (bilinear over see-through pixels, or an
    /// area box of more than 66,000 pixels) are made on the CPU instead, for that frame.
    pub fn encode_image(
        &self,
        image: &ImageSource<'_>,
        spec: &RasterSpec,
        mut cells: CellViewMut<'_>,
    ) -> Result<(), RenderError> {
        let grid = self.grid();
        let fits = u32::from(cells.width()) * u32::from(grid.columns) == spec.width()
            && u32::from(cells.height()) * u32::from(grid.rows) == spec.height();
        if !fits {
            return Err(RenderError::Encode(EncodeError::SizeMismatch {
                expected: (
                    u32::from(cells.width()) * u32::from(grid.columns),
                    u32::from(cells.height()) * u32::from(grid.rows),
                ),
                actual: (spec.width(), spec.height()),
            }));
        }
        let mapping = image.mapping(spec)?;
        let count = usize::from(cells.width()) * usize::from(cells.height());
        let source = image.pixels();
        let scale = (!self.is_lost() && count >= self.cpu_below)
            .then(|| scale_plan(image, &mapping))
            .flatten();
        if let (Some(scale), Some(decoder)) = (scale, decoder(&source)) {
            match self.run(&source, &mut cells, decoder, Some(scale)) {
                Ok(false) => return Ok(()),
                Ok(true) => {}
                Err(_) => self.lost.store(true, std::sync::atomic::Ordering::Relaxed),
            }
        }
        // On the CPU: exactly what a Surface does.
        let mut pixels = trend::PixelBuffer::new(1, 1)
            .map_err(|_| RenderError::CellBuffer("no room for the picture's pixels"))?;
        image.render_into(spec, &mut pixels)?;
        self.cpu.encode(pixels.view(), cells)?;
        Ok(())
    }

    // The long one. Most of what follows is not encoding at all: it is the paperwork wgpu asks
    // for before it will let the card look at a single pixel. Buffers are made (once, then kept,
    // because making them every frame is how you lose to the CPU), filled, bound, dispatched,
    // copied back and mapped. The lines that do the actual work are the `dispatch_workgroups`
    // calls. Everything else is the card's front desk.
    /// Runs the encoder (after the fitting stage, with `scale`) on the card. `Ok(true)` asks for
    /// the frame to be made on the CPU instead.
    fn run(
        &self,
        pixels: &PixelFrameView<'_>,
        cells: &mut CellViewMut<'_>,
        decoder: u32,
        scale: Option<Scale>,
    ) -> Result<bool, String> {
        let device = &self.gpu.device;
        let (columns, rows) = (u32::from(cells.width()), u32::from(cells.height()));
        let count = (columns * rows) as usize;
        let mut buffers = self.buffers.lock().map_err(|_| "poisoned".to_string())?;
        let buffers = &mut *buffers;

        // The shaders read the pixels top row first and packed. A frame already laid out that
        // way (most decoded pictures and video frames) goes up as it is; any other is copied
        // into that shape first.
        let row_bytes = pixels.width() as usize * 4;
        let input_bytes = row_bytes * pixels.height() as usize;
        if input_bytes == 0 || count == 0 {
            return Ok(false);
        }
        let packed = pixels.row_order() == trend::RowOrder::TopDown
            && pixels.stride() == row_bytes
            && pixels.pixels().len() >= input_bytes;
        if !packed {
            buffers.pixels.clear();
            for y in 0..pixels.height() {
                buffers
                    .pixels
                    .extend_from_slice(pixels.row(y).ok_or("short frame")?);
            }
        }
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
        let storage_in = wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST;
        let input_size = input_bytes as u64;
        let output_size = (count * 16) as u64;
        grow(
            &mut buffers.input,
            input_size,
            storage_in,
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
            output_size + 16,
            wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            "trend-gpu readback",
        );
        if let Some(scale) = &scale {
            grow(
                &mut buffers.table,
                (scale.table.len() * 4) as u64,
                storage_in,
                "trend-gpu table",
            );
            grow(
                &mut buffers.scaled,
                u64::from(scale.width) * u64::from(scale.height) * 4,
                wgpu::BufferUsages::STORAGE,
                "trend-gpu fitted pixels",
            );
        }
        let queue = &self.gpu.queue;
        let words = |values: &[u32]| -> Vec<u8> {
            values
                .iter()
                .flat_map(|value| value.to_le_bytes())
                .collect()
        };
        // Storage writes must be a multiple of four bytes, which whole pixels always are.
        let source: &[u8] = if packed {
            &pixels.pixels()[..input_bytes]
        } else {
            &buffers.pixels
        };
        queue.write_buffer(buffers.input.as_ref().ok_or("no input")?, 0, source);

        let mut commands = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("trend-gpu"),
        });
        // The encoder reads the source itself, or the fitted pixels.
        let (encode_input, encode_size, encode_width, encode_decoder) = match &scale {
            None => (
                buffers.input.as_ref().ok_or("no input")?,
                input_size,
                pixels.width(),
                decoder,
            ),
            Some(scale) => {
                let table = buffers.table.as_ref().ok_or("no table")?;
                let scaled = buffers.scaled.as_ref().ok_or("no fitted pixels")?;
                let scaled_size = u64::from(scale.width) * u64::from(scale.height) * 4;
                queue.write_buffer(table, 0, &words(&scale.table));
                queue.write_buffer(&buffers.flag, 0, &[0; 4]);
                let background = scale.background.map_or(0, |color| {
                    u32::from(color.red) << 16 | u32::from(color.green) << 8 | u32::from(color.blue)
                });
                queue.write_buffer(
                    &buffers.scale_params,
                    0,
                    &words(&[
                        scale.width,
                        scale.height,
                        pixels.width(),
                        scale.mode,
                        decoder,
                        u32::from(scale.background.is_some()),
                        background,
                        0,
                    ]),
                );
                let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("trend-gpu fit"),
                    layout: &self.gpu.scale_layout,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: buffers.scale_params.as_entire_binding(),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: binding(
                                buffers.input.as_ref().ok_or("no input")?,
                                input_size,
                            ),
                        },
                        wgpu::BindGroupEntry {
                            binding: 2,
                            resource: binding(table, (scale.table.len() * 4) as u64),
                        },
                        wgpu::BindGroupEntry {
                            binding: 3,
                            resource: binding(scaled, scaled_size),
                        },
                        wgpu::BindGroupEntry {
                            binding: 4,
                            resource: binding(&buffers.flag, 4),
                        },
                    ],
                });
                let mut pass = commands.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("trend-gpu fit"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(&self.gpu.scale_pipeline);
                pass.set_bind_group(0, &bind, &[]);
                let groups = (u64::from(scale.width) * u64::from(scale.height)).div_ceil(64) as u32;
                pass.dispatch_workgroups(groups.min(65_535), groups.div_ceil(65_535), 1);
                drop(pass);
                (scaled, scaled_size, scale.width, 0)
            }
        };
        let (ramp, colored) = match self.encoding {
            GpuEncoding::Density(density) => (
                u32::from(density.ramp() == DensityRamp::Shades),
                u32::from(density.is_colored()),
            ),
            _ => (0, 0),
        };
        queue.write_buffer(
            &buffers.params,
            0,
            &words(&[
                columns,
                rows,
                encode_width,
                self.encoding.kind(),
                encode_decoder,
                ramp,
                colored,
                0,
            ]),
        );
        let output = buffers.output.as_ref().ok_or("no output")?;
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
                    resource: binding(encode_input, encode_size),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: binding(output, output_size),
                },
            ],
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
        let readback = buffers.readback.as_ref().ok_or("no readback")?;
        commands.copy_buffer_to_buffer(output, 0, readback, 0, output_size);
        if scale.is_some() {
            commands.copy_buffer_to_buffer(&buffers.flag, 0, readback, output_size, 4);
        }
        queue.submit([commands.finish()]);

        let read_size = output_size + if scale.is_some() { 4 } else { 0 };
        let slice = readback.slice(0..read_size);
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
        if self.gpu.has_failed() {
            return Err("the graphics card reported an error".to_string());
        }
        let mut fallback = false;
        {
            let data = slice
                .get_mapped_range()
                .map_err(|error| error.to_string())?;
            if scale.is_some() {
                let at = output_size as usize;
                fallback =
                    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]) != 0;
            }
            if !fallback {
                let words = data[..output_size as usize].as_chunks::<16>().0;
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
                            u32::from_le_bytes([
                                bytes[at],
                                bytes[at + 1],
                                bytes[at + 2],
                                bytes[at + 3],
                            ])
                        };
                        let glyph = char::from_u32(word(0)).unwrap_or(' ');
                        *cell = Cell::with_glyph(glyph, color(word(4)), color(word(8)));
                    }
                }
            }
        }
        readback.unmap();
        Ok(fallback)
    }
}

/// Where each output column and row of `image` on its spec reads from, worked out exactly as
/// trend's own samplers do; `None` when the card cannot give the frame exactly.
fn scale_plan(image: &ImageSource<'_>, mapping: &trend::SourceMapping) -> Option<Scale> {
    let spec = mapping.spec();
    let geometry = mapping.geometry();
    let source = image.pixels();
    let (source_width, source_height) = (source.width(), source.height());
    let mode = match image.sampling() {
        SamplingFilter::Nearest => 0,
        SamplingFilter::Bilinear => 1,
        SamplingFilter::Area
            if geometry.sample_width >= source_width || geometry.sample_height >= source_height =>
        {
            1
        }
        SamplingFilter::Area => 2,
    };
    if mode == 2 {
        // The biggest box must keep its sums inside 32 bits.
        let across = u64::from(source_width).div_ceil(u64::from(geometry.sample_width)) + 1;
        let down = u64::from(source_height).div_ceil(u64::from(geometry.sample_height)) + 1;
        if across * down > 66_000 {
            return None;
        }
    }
    let mut table = Vec::with_capacity((spec.width() + spec.height()) as usize * 8);
    let mut axis = |count: u32, offset: i64, sample: u32, size: u32| {
        for position in 0..count {
            let render = i64::from(position) - offset;
            if render < 0 || render >= i64::from(sample) {
                table.extend([0; 8]);
                continue;
            }
            let render = render as u64;
            let nearest = (render * u64::from(size) / u64::from(sample)) as u32;
            let (low, high, fraction) = interpolation_axis(render as u32, size, sample);
            let start = (render * u64::from(size) / u64::from(sample)) as u32;
            let end = ((render + 1) * u64::from(size))
                .div_ceil(u64::from(sample))
                .min(u64::from(size)) as u32;
            table.extend([1, nearest, low, high, fraction, start, end, 0]);
        }
    };
    axis(
        spec.width(),
        geometry.offset_x,
        geometry.sample_width,
        source_width,
    );
    axis(
        spec.height(),
        geometry.offset_y,
        geometry.sample_height,
        source_height,
    );
    Some(Scale {
        table,
        width: spec.width(),
        height: spec.height(),
        mode,
        background: image.alpha_background(),
    })
}

/// trend's bilinear axis: the two source pixels either side of output pixel `destination`'s
/// centre and how far between them it lies, in 16-bit fixed point.
fn interpolation_axis(destination: u32, source_len: u32, destination_len: u32) -> (u32, u32, u32) {
    const ONE: i128 = 1 << 16;
    let centered = (i128::from(destination) * 2 + 1) * i128::from(source_len) * ONE
        / (i128::from(destination_len) * 2)
        - ONE / 2;
    let maximum = i128::from(source_len - 1) * ONE;
    let fixed = centered.clamp(0, maximum);
    let low = (fixed / ONE) as u32;
    (
        low,
        low.saturating_add(1).min(source_len - 1),
        (fixed & (ONE - 1)) as u32,
    )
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
        if count < self.cpu_below || self.is_lost() || self.gpu.has_failed() {
            return self.cpu.encode(pixels, cells);
        }
        let Some(decoder) = decoder(&pixels) else {
            // A pixel layout newer than this crate: the CPU knows it.
            return self.cpu.encode(pixels, cells);
        };
        if self.run(&pixels, &mut cells, decoder, None).is_err() {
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
    /// `encoding`, on the card while `on` is set, for frames big enough that the card is the
    /// quicker (see [`GpuEncoding::worth_the_card_from`]; [`Switchable::with_cpu_below`] sets
    /// another size).
    pub fn new(encoding: GpuEncoding, on: Arc<std::sync::atomic::AtomicBool>) -> Self {
        Self {
            encoding,
            cpu: encoding.cpu(),
            gpu: std::sync::OnceLock::new(),
            on,
            cpu_below: encoding.worth_the_card_from(),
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

    /// Fits `image` to `spec` and encodes it into `cells`: on the card when the switch is on
    /// (see [`GpuEncoder::encode_image`]), otherwise on the CPU exactly as a Surface does.
    pub fn encode_image(
        &self,
        image: &ImageSource<'_>,
        spec: &RasterSpec,
        cells: CellViewMut<'_>,
    ) -> Result<(), RenderError> {
        if let Some(encoder) = self.card() {
            return encoder.encode_image(image, spec, cells);
        }
        let mut pixels = trend::PixelBuffer::new(1, 1)
            .map_err(|_| RenderError::CellBuffer("no room for the picture's pixels"))?;
        image.render_into(spec, &mut pixels)?;
        self.cpu.encode(pixels.view(), cells)?;
        Ok(())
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

fn binding(buffer: &wgpu::Buffer, size: u64) -> wgpu::BindingResource<'_> {
    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
        buffer,
        offset: 0,
        size: wgpu::BufferSize::new(size),
    })
}
