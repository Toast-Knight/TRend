use core::slice;
use core::time::Duration;

use crate::{
    Alignment, Cell, FitMode, PixelFormat, PixelFrameView, RenderOptions, RenderRequest,
    RenderTransform, Renderer, SamplingFilter, Viewport,
};

/// The call succeeded.
pub const TREND_OK: i32 = 0;
/// A required pointer was null.
pub const TREND_ERROR_NULL_POINTER: i32 = 1;
/// The frame's size, stride or length is not valid.
pub const TREND_ERROR_INVALID_FRAME: i32 = 2;
/// The viewport is not valid.
pub const TREND_ERROR_INVALID_VIEWPORT: i32 = 3;
/// The output buffer is too small for the viewport.
pub const TREND_ERROR_OUTPUT_TOO_SMALL: i32 = 4;
/// Rendering failed.
pub const TREND_ERROR_RENDER: i32 = 5;
/// The options are not valid.
pub const TREND_ERROR_INVALID_OPTIONS: i32 = 6;

/// Options for `trend_render_rgba8_ex`, laid out for C (`TrendRenderOptions` in `trend.h`).
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct TrendRenderOptions {
    /// The size of this struct in bytes, set by the caller so the library can tell versions apart.
    pub struct_size: u32,
    /// The sampling filter: 0 nearest, 1 bilinear, 2 area.
    pub sampling: u8,
    /// How strongly to dither, from 0 (off) upwards.
    pub dither_strength: u8,
    /// Horizontal alignment: 0 start, 1 centre, 2 end.
    pub horizontal_alignment: u8,
    /// Vertical alignment: 0 start, 1 centre, 2 end.
    pub vertical_alignment: u8,
    /// Zoom in percent; 100 is no zoom.
    pub zoom_percent: u16,
    /// Unused; set it to 0.
    pub reserved: u16,
    /// How far to pan sideways, in cells.
    pub pan_x_cells: i32,
    /// How far to pan up or down, in cells.
    pub pan_y_cells: i32,
}

/// The version of the C ABI, as major << 16 | minor. It versions the C interface on its own,
/// apart from the crate. 1.1 reads `TrendRenderOptions` from older and newer headers by their
/// `struct_size`; 1.0 accepted only an exact match.
#[unsafe(no_mangle)]
pub extern "C" fn trend_version() -> u32 {
    0x0001_0001
}

/// The size of one cell in bytes, to check against the header at run time.
#[unsafe(no_mangle)]
pub extern "C" fn trend_cell_size() -> usize {
    size_of::<Cell>()
}

/// Renders an RGBA8 frame directly into caller-owned cells.
///
/// # Safety
///
/// `pixels` must reference `pixels_len` readable bytes. `output_cells` must
/// reference `output_capacity` writable, properly aligned `Cell` values. The
/// two regions must remain valid and must not overlap for the duration of the
/// call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trend_render_rgba8(
    pixels: *const u8,
    pixels_len: usize,
    source_width: u32,
    source_height: u32,
    source_stride: usize,
    viewport_width: u16,
    viewport_height: u16,
    fit_mode: u8,
    generation: u64,
    output_cells: *mut Cell,
    output_capacity: usize,
) -> i32 {
    unsafe {
        render_rgba8(
            pixels,
            pixels_len,
            source_width,
            source_height,
            source_stride,
            viewport_width,
            viewport_height,
            fit_mode,
            generation,
            RenderOptions::default(),
            output_cells,
            output_capacity,
        )
    }
}

/// Renders an RGBA8 frame with explicit quality and transform options.
///
/// # Safety
///
/// The pointer requirements from [`trend_render_rgba8`] apply. `options` must
/// point to at least `struct_size` readable bytes, starting with a `u32`
/// `struct_size` field. Callers built against an older or newer `trend.h` are
/// accepted; see `read_render_options`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn trend_render_rgba8_ex(
    pixels: *const u8,
    pixels_len: usize,
    source_width: u32,
    source_height: u32,
    source_stride: usize,
    viewport_width: u16,
    viewport_height: u16,
    fit_mode: u8,
    generation: u64,
    options: *const TrendRenderOptions,
    output_cells: *mut Cell,
    output_capacity: usize,
) -> i32 {
    if options.is_null() {
        return TREND_ERROR_NULL_POINTER;
    }
    // SAFETY: the caller guarantees `options` points to readable options that begin with
    // `struct_size`. Only those first four bytes are read here, never the whole struct.
    let options = match unsafe { read_render_options(options) } {
        Some(options) if options.zoom_percent != 0 => options,
        _ => return TREND_ERROR_INVALID_OPTIONS,
    };
    let sampling = match options.sampling {
        0 => SamplingFilter::Nearest,
        1 => SamplingFilter::Bilinear,
        2 => SamplingFilter::Area,
        _ => return TREND_ERROR_INVALID_OPTIONS,
    };
    let horizontal_alignment = match parse_alignment(options.horizontal_alignment) {
        Some(value) => value,
        None => return TREND_ERROR_INVALID_OPTIONS,
    };
    let vertical_alignment = match parse_alignment(options.vertical_alignment) {
        Some(value) => value,
        None => return TREND_ERROR_INVALID_OPTIONS,
    };

    unsafe {
        render_rgba8(
            pixels,
            pixels_len,
            source_width,
            source_height,
            source_stride,
            viewport_width,
            viewport_height,
            fit_mode,
            generation,
            RenderOptions {
                sampling,
                dither_strength: options.dither_strength,
                transform: RenderTransform {
                    zoom_percent: options.zoom_percent,
                    pan_x_cells: options.pan_x_cells,
                    pan_y_cells: options.pan_y_cells,
                    horizontal_alignment,
                    vertical_alignment,
                },
                ..RenderOptions::default()
            },
            output_cells,
            output_capacity,
        )
    }
}

/// The size of the first published `TrendRenderOptions`: everything up to and including
/// `pan_y_cells`. Callers may never pass less than this. When a field is added, this stays the
/// same and `size_of::<TrendRenderOptions>()` grows.
const RENDER_OPTIONS_V1_SIZE: usize =
    core::mem::offset_of!(TrendRenderOptions, pan_y_cells) + size_of::<i32>();

/// Reads caller options of any size without reading past `struct_size` bytes.
///
/// - Smaller than the first version: rejected.
/// - Older but valid (smaller than today's struct): the missing fields stay zero.
/// - Newer (larger than today's struct): accepted only if every byte this library does not know
///   about is zero, so a caller asking for a feature we lack gets an error, not silence.
///
/// # Safety
///
/// `options` must be non-null, aligned for `u32`, and point to at least `struct_size`
/// readable bytes, where `struct_size` is the value in its first field.
unsafe fn read_render_options(options: *const TrendRenderOptions) -> Option<TrendRenderOptions> {
    // SAFETY: `struct_size` is the first field, so this reads only bytes 0..4.
    let declared = unsafe { (&raw const (*options).struct_size).read() } as usize;
    if declared < RENDER_OPTIONS_V1_SIZE {
        return None;
    }
    let known = size_of::<TrendRenderOptions>();
    let source = options.cast::<u8>();
    if declared > known {
        // SAFETY: the caller guarantees `declared` readable bytes.
        let extra = unsafe { slice::from_raw_parts(source.add(known), declared - known) };
        if extra.iter().any(|&byte| byte != 0) {
            return None;
        }
    }
    let mut copy = TrendRenderOptions {
        struct_size: 0,
        sampling: 0,
        dither_strength: 0,
        horizontal_alignment: 0,
        vertical_alignment: 0,
        zoom_percent: 0,
        reserved: 0,
        pan_x_cells: 0,
        pan_y_cells: 0,
    };
    // SAFETY: at most `declared` bytes are read from the caller and at most `known` bytes are
    // written into `copy`. Every field is a plain integer, so any byte pattern is valid.
    unsafe {
        core::ptr::copy_nonoverlapping(source, (&raw mut copy).cast::<u8>(), declared.min(known));
    }
    Some(copy)
}

fn parse_alignment(value: u8) -> Option<Alignment> {
    match value {
        0 => Some(Alignment::Start),
        1 => Some(Alignment::Center),
        2 => Some(Alignment::End),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn render_rgba8(
    pixels: *const u8,
    pixels_len: usize,
    source_width: u32,
    source_height: u32,
    source_stride: usize,
    viewport_width: u16,
    viewport_height: u16,
    fit_mode: u8,
    generation: u64,
    options: RenderOptions,
    output_cells: *mut Cell,
    output_capacity: usize,
) -> i32 {
    if pixels.is_null() || output_cells.is_null() {
        return TREND_ERROR_NULL_POINTER;
    }
    if viewport_width == 0 || viewport_height == 0 {
        return TREND_ERROR_INVALID_VIEWPORT;
    }
    let required = usize::from(viewport_width) * usize::from(viewport_height);
    if output_capacity < required {
        return TREND_ERROR_OUTPUT_TOO_SMALL;
    }

    let fit = match fit_mode {
        0 => FitMode::Contain,
        1 => FitMode::Cover,
        2 => FitMode::Stretch,
        _ => return TREND_ERROR_INVALID_VIEWPORT,
    };
    let pixel_slice = unsafe { slice::from_raw_parts(pixels, pixels_len) };
    let source = match PixelFrameView::new(
        pixel_slice,
        source_width,
        source_height,
        source_stride,
        PixelFormat::Rgba8,
        Duration::ZERO,
    ) {
        Ok(source) => source,
        Err(_) => return TREND_ERROR_INVALID_FRAME,
    };

    let output = unsafe { slice::from_raw_parts_mut(output_cells, required) };
    if Renderer::new()
        .render_to_slice_with_options(
            source,
            RenderRequest {
                viewport: Viewport {
                    width: viewport_width,
                    height: viewport_height,
                },
                fit,
                generation,
            },
            options,
            output,
        )
        .is_err()
    {
        return TREND_ERROR_RENDER;
    }

    TREND_OK
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;

    #[test]
    fn c_api_renders_into_caller_buffer() {
        let pixels = [255, 0, 0, 255, 0, 0, 255, 255];
        let mut cells = [Cell::default(); 1];
        let result = unsafe {
            trend_render_rgba8(
                pixels.as_ptr(),
                pixels.len(),
                1,
                2,
                4,
                1,
                1,
                0,
                4,
                cells.as_mut_ptr(),
                cells.len(),
            )
        };

        assert_eq!(result, TREND_OK);
        assert_eq!(cells[0].glyph, '▀' as u32);
        assert_eq!(cells[0].foreground.red, 255);
        assert_eq!(cells[0].background.blue, 255);
    }

    #[test]
    fn c_api_distinguishes_transparent_pixels_from_opaque_black() {
        let transparent = [0, 0, 0, 0, 255, 0, 0, 0];
        let opaque_black = [0, 0, 0, 255, 0, 0, 0, 255];
        let mut transparent_cell = Cell::half_block(Color::rgb(1, 2, 3), Color::rgb(4, 5, 6));
        let mut black_cell = Cell::default();

        for (pixels, output) in [
            (&transparent[..], &mut transparent_cell),
            (&opaque_black[..], &mut black_cell),
        ] {
            let result = unsafe {
                trend_render_rgba8(
                    pixels.as_ptr(),
                    pixels.len(),
                    1,
                    2,
                    4,
                    1,
                    1,
                    0,
                    1,
                    output,
                    1,
                )
            };
            assert_eq!(result, TREND_OK);
        }

        assert_eq!(transparent_cell, Cell::default());
        assert_eq!(black_cell.foreground, Color::rgb(0, 0, 0));
        assert_eq!(black_cell.background, Color::rgb(0, 0, 0));
        assert_ne!(transparent_cell, black_cell);
    }

    #[test]
    fn c_api_rejects_small_output_without_writing() {
        let pixels = [0_u8; 8];
        let mut cell = Cell::default();
        let result = unsafe {
            trend_render_rgba8(
                pixels.as_ptr(),
                pixels.len(),
                1,
                2,
                4,
                2,
                1,
                0,
                0,
                &mut cell,
                1,
            )
        };

        assert_eq!(result, TREND_ERROR_OUTPUT_TOO_SMALL);
        assert_eq!(cell, Cell::default());
    }

    #[test]
    fn extended_c_api_validates_and_applies_options() {
        let pixels = [
            64, 64, 64, 255, 192, 64, 64, 255, 64, 192, 64, 255, 192, 192, 192, 255,
        ];
        let mut cells = [Cell::default(); 6];
        let options = TrendRenderOptions {
            struct_size: size_of::<TrendRenderOptions>() as u32,
            sampling: 1,
            dither_strength: 16,
            horizontal_alignment: 1,
            vertical_alignment: 1,
            zoom_percent: 100,
            reserved: 0,
            pan_x_cells: 0,
            pan_y_cells: 0,
        };
        let result = unsafe {
            trend_render_rgba8_ex(
                pixels.as_ptr(),
                pixels.len(),
                2,
                2,
                8,
                3,
                2,
                2,
                1,
                &options,
                cells.as_mut_ptr(),
                cells.len(),
            )
        };

        assert_eq!(result, TREND_OK);
        assert_ne!(cells[0], Cell::default());
    }

    fn render_with_options(options: *const TrendRenderOptions) -> i32 {
        let pixels = [
            64, 64, 64, 255, 192, 64, 64, 255, 64, 192, 64, 255, 192, 192, 192, 255,
        ];
        let mut cells = [Cell::default(); 6];
        unsafe {
            trend_render_rgba8_ex(
                pixels.as_ptr(),
                pixels.len(),
                2,
                2,
                8,
                3,
                2,
                2,
                1,
                options,
                cells.as_mut_ptr(),
                cells.len(),
            )
        }
    }

    fn valid_options() -> TrendRenderOptions {
        TrendRenderOptions {
            struct_size: size_of::<TrendRenderOptions>() as u32,
            sampling: 1,
            dither_strength: 0,
            horizontal_alignment: 1,
            vertical_alignment: 1,
            zoom_percent: 100,
            reserved: 0,
            pan_x_cells: 0,
            pan_y_cells: 0,
        }
    }

    #[test]
    fn too_small_options_are_rejected_without_reading_past_them() {
        // A caller that only owns four bytes: just `struct_size`. Before the fix this read 20.
        let only_size: u32 = 4;
        let result = render_with_options((&raw const only_size).cast());
        assert_eq!(result, TREND_ERROR_INVALID_OPTIONS);
    }

    #[test]
    fn newer_options_with_zero_extra_bytes_are_accepted() {
        #[repr(C)]
        struct Newer {
            base: TrendRenderOptions,
            future_field: u32,
        }
        let mut newer = Newer {
            base: valid_options(),
            future_field: 0,
        };
        newer.base.struct_size = size_of::<Newer>() as u32;
        assert_eq!(render_with_options((&raw const newer).cast()), TREND_OK);

        newer.future_field = 7;
        assert_eq!(
            render_with_options((&raw const newer).cast()),
            TREND_ERROR_INVALID_OPTIONS
        );
    }

    #[test]
    fn zero_zoom_is_still_rejected() {
        let mut options = valid_options();
        options.zoom_percent = 0;
        assert_eq!(render_with_options(&options), TREND_ERROR_INVALID_OPTIONS);
    }
}
