//! TRend draws pictures in a terminal.
//!
//! You hand it pixels (something you drew, a decoded photo, a frame from your own renderer). It
//! works out which characters and colours come closest in a grid of terminal cells, and writes
//! only the cells that changed since the last frame. This crate is the core: it has no
//! dependencies and never touches the terminal itself, so it produces bytes for you to write.
//!
//! ```no_run
//! use std::io::Write;
//! use trend::prelude::*;
//!
//! let viewport = Viewport { width: 80, height: 24 };
//! let mut surface = Surface::new(HalfBlock, viewport, TerminalCapabilities::detect())?;
//! surface.draw(|mut pixels, _spec| {
//!     pixels.clear([16, 18, 24, 255]);
//!     pixels.fill_circle(40, 20, 8, [240, 200, 40, 255]);
//! })?;
//! std::io::stdout().write_all(surface.present_bytes())?;
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Where to start:
//!
//! - [`Surface`] owns a pixel buffer the size of the terminal, encodes what changed with a
//!   [`CellEncoder`] ([`HalfBlock`], [`Quadrant`], [`Sextant`], [`Braille`] or [`Density`]) and
//!   presents the difference. Use it for anything you draw yourself.
//! - [`Renderer`] fits, scales and letterboxes a decoded picture into cells for an
//!   [`AnsiPresenter`]. The media crates and the C ABI use it.
//! - [`prelude`] brings in the names most programs need.
//!
//! The terminal session (raw mode, resize, keys, mouse) lives in the optional `trend-term`
//! crate; 3D, scaled text, an interface kit and media decoding are optional crates too.

#![deny(unsafe_code)]

/// A small cache of encoded cell frames, bounded by count and by bytes.
pub mod cache;
/// Cells, their colours, and the frames and views that hold them.
pub mod cell;
/// Mapping RGB colours onto the 256-colour and 16-colour palettes.
pub mod color;
pub mod compose;
/// Ordered (Bayer) dithering of colours and pixel regions.
pub mod dither;
pub mod draw;
pub mod encode;
/// The C ABI: the functions and types declared in `include/trend.h`.
#[allow(unsafe_code)]
pub mod ffi;
/// Borrowed pixel frames: layouts, row order, alpha, and views to read and write them.
pub mod framebuffer;
/// Sizes and fitting: viewports, cell and pixel aspect, raster specs, rectangles and transforms.
pub mod geometry;
/// Cells back into pixels: painting a frame as a picture, and the shapes of block characters.
pub mod paint;
/// An owned RGBA pixel buffer.
pub mod pixel_buffer;
/// [`ImageSource`]: fitting and resampling a picture into a raster of pixels.
pub mod raster;
/// [`Renderer`]: fits, scales and letterboxes a decoded frame into half-block cells.
pub mod renderer;
/// Keeping only the newest of a burst of terminal resizes.
pub mod resize;
/// The sampling filters used when a picture changes size.
pub mod scale;
pub mod surface;
/// Terminal capabilities, and the presenter that writes cells as ANSI bytes.
pub mod terminal;
pub mod text;
/// Playback clocks and animation timelines.
pub mod timing;

/// The names most programs need, to import in one line: `use trend::prelude::*;`.
pub mod prelude {
    pub use crate::{
        Braille, CellAspect, CellEncoder, Density, HalfBlock, OutputOptions, PixelAspect,
        PixelBuffer, PixelFrameView, PixelRect, PixelViewMut, Quadrant, RasterSpec, Sextant,
        Surface, TerminalCapabilities, Viewport,
    };
}

pub use cache::{CacheInsert, CellFrameCache};
pub use cell::{Cell, CellFrame, CellRowBands, CellView, CellViewMut, Color};
pub use encode::{
    Braille, CellEncoder, ColorUse, Density, DensityRamp, EncodeError, EncoderRequirements,
    GlyphRepertoire, HalfBlock, Quadrant, Sextant,
};
pub use framebuffer::{
    AlphaMode, FrameError, PixelFormat, PixelFrameView, PixelLayout, PixelRowBands, PixelViewMut,
    RowOrder,
};
pub use geometry::{
    Alignment, CellAspect, CellRect, FitMode, GeometryError, PixelAspect, PixelRect, RasterSpec,
    RegionError, RenderGeometry, RenderTransform, SubcellGrid, Viewport,
};
pub use paint::{BlockShape, CellPaint, Letter, block_shape, paint_cells, shade_quarters};
pub use pixel_buffer::PixelBuffer;
pub use raster::{ImageSource, SourceMapping};
pub use renderer::{RenderError, RenderOptions, RenderRequest, RenderStatus, Renderer};
pub use resize::ResizeCoalescer;
pub use scale::SamplingFilter;
pub use surface::Surface;
pub use terminal::{
    AnsiPresenter, OutputOptions, PositionedRenderOutput, PositionedRenderRequest, PresentStats,
    TerminalCapabilities, TerminalColorMode, TerminalEnvironment, ansi_text, plain_text,
    shown_cell, shown_cells,
};
pub use timing::{
    AnimationPosition, AnimationTimeline, FrameDecision, PlaybackClock, TimelineError,
};
