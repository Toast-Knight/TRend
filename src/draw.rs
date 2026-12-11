//! Drawing straight into pixels: fills, rectangles, lines, ellipses and images.
//!
//! These are methods on [`PixelViewMut`], the view a [`crate::Surface`] hands
//! to its `draw` closure, so a program can put shapes and pictures on screen
//! without writing pixel loops:
//!
//! ```
//! use trend::PixelBuffer;
//!
//! let mut buffer = PixelBuffer::new(80, 48)?;
//! let mut pixels = buffer.view_mut();
//! pixels.clear([16, 18, 24, 255]);
//! pixels.fill_rect(4, 4, 30, 12, [200, 60, 60, 255]);
//! pixels.fill_circle(60, 24, 10, [240, 200, 40, 255]);
//! pixels.line((0, 47), (79, 0), [255, 255, 255, 128]);
//! assert_eq!(pixels.get(5, 5), Some([200, 60, 60, 255]));
//! # Ok::<(), trend::FrameError>(())
//! ```
//!
//! Every colour is straight RGBA. A colour with alpha below 255 is blended
//! over what is there (the same exact blend as [`crate::compose::blend_over`]);
//! only [`PixelViewMut::clear`] replaces pixels outright. Coordinates are in
//! pixels from the top-left and may lie outside the view: everything is
//! clipped, nothing panics, and nothing is allocated.
//!
//! Pixels are not always square. With [`crate::HalfBlock`] they nearly are;
//! with [`crate::Quadrant`] or [`crate::Sextant`] they are taller than wide,
//! so a circle of equal radii looks like an upright oval. The
//! [`crate::RasterSpec`] passed to `draw` has the pixel's shape; use
//! [`PixelViewMut::fill_ellipse`] with radii scaled by it when roundness
//! matters.

use crate::compose::{blend_over, blend_pixel};
use crate::framebuffer::{PixelFrameView, PixelViewMut};
use crate::geometry::PixelRect;

impl PixelViewMut<'_> {
    /// Sets every pixel to `color`, replacing what was there (no blending).
    pub fn clear(&mut self, color: [u8; 4]) {
        for y in 0..self.height() {
            for pixel in self.row_mut(y).as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&color);
            }
        }
    }

    /// The colour at `(x, y)`, or `None` outside the view.
    pub fn get(&self, x: i32, y: i32) -> Option<[u8; 4]> {
        let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        self.as_view().rgba(x, y)
    }

    /// Draws one pixel. Outside the view, nothing happens.
    pub fn set(&mut self, x: i32, y: i32, color: [u8; 4]) {
        self.span(i64::from(y), i64::from(x), i64::from(x), color);
    }

    /// Fills the rectangle with its top-left at `(x, y)`.
    pub fn fill_rect(&mut self, x: i32, y: i32, width: u32, height: u32, color: [u8; 4]) {
        if width == 0 {
            return;
        }
        let right = i64::from(x) + i64::from(width) - 1;
        let top = i64::from(y).max(0);
        let bottom = (i64::from(y) + i64::from(height)).min(i64::from(self.height()));
        for row in top..bottom {
            self.span(row, i64::from(x), right, color);
        }
    }

    /// Draws the one-pixel outline of the rectangle with its top-left at `(x, y)`.
    pub fn stroke_rect(&mut self, x: i32, y: i32, width: u32, height: u32, color: [u8; 4]) {
        if width == 0 || height == 0 {
            return;
        }
        let (left, top) = (i64::from(x), i64::from(y));
        let (right, bottom) = (left + i64::from(width) - 1, top + i64::from(height) - 1);
        self.span(top, left, right, color);
        if bottom > top {
            self.span(bottom, left, right, color);
        }
        for row in (top + 1).max(0)..bottom.min(i64::from(self.height())) {
            self.span(row, left, left, color);
            if right > left {
                self.span(row, right, right, color);
            }
        }
    }

    /// Draws a one-pixel line between two points, both included.
    pub fn line(&mut self, from: (i32, i32), to: (i32, i32), color: [u8; 4]) {
        let (x0, y0, x1, y1) = (
            i64::from(from.0),
            i64::from(from.1),
            i64::from(to.0),
            i64::from(to.1),
        );
        let (dx, dy) = (x1 - x0, y1 - y0);
        // Step along the longer axis, only over the part inside the view, and
        // round the other coordinate: the pixels of a clipped line are the
        // same ones the whole line would have had.
        // (In 128 bits: the ends may be anywhere an `i32` reaches.)
        let along = |steps: i64, rise: i64, run: i64| {
            let numerator = i128::from(steps) * i128::from(rise) * i128::from(run.signum());
            let denominator = i128::from(run.abs());
            (2 * numerator + denominator).div_euclid(2 * denominator) as i64
        };
        if dx.abs() >= dy.abs() {
            if dx == 0 {
                self.span(y0, x0, x0, color);
                return;
            }
            let (start, end) = (
                x0.min(x1).max(0),
                x0.max(x1).min(i64::from(self.width()) - 1),
            );
            for x in start..=end {
                let y = y0 + along(x - x0, dy, dx);
                self.span(y, x, x, color);
            }
        } else {
            let (start, end) = (
                y0.min(y1).max(0),
                y0.max(y1).min(i64::from(self.height()) - 1),
            );
            for y in start..=end {
                let x = x0 + along(y - y0, dx, dy);
                self.span(y, x, x, color);
            }
        }
    }

    /// Fills the circle of `radius` pixels around `(center_x, center_y)`. See the
    /// [module notes](self) on pixels that are not square.
    pub fn fill_circle(&mut self, center_x: i32, center_y: i32, radius: u32, color: [u8; 4]) {
        self.fill_ellipse(center_x, center_y, radius, radius, color);
    }

    /// Draws the one-pixel outline of a circle.
    pub fn stroke_circle(&mut self, center_x: i32, center_y: i32, radius: u32, color: [u8; 4]) {
        self.stroke_ellipse(center_x, center_y, radius, radius, color);
    }

    /// Fills the ellipse around `(center_x, center_y)` that reaches `radius_x`
    /// pixels to each side and `radius_y` pixels up and down.
    pub fn fill_ellipse(
        &mut self,
        center_x: i32,
        center_y: i32,
        radius_x: u32,
        radius_y: u32,
        color: [u8; 4],
    ) {
        let (cx, cy) = (i64::from(center_x), i64::from(center_y));
        let rows = i64::from(radius_y);
        let top = (cy - rows).max(0);
        let bottom = (cy + rows).min(i64::from(self.height()) - 1);
        for row in top..=bottom {
            let half = half_width(row - cy, radius_x, radius_y);
            self.span(row, cx - half, cx + half, color);
        }
    }

    /// Draws the one-pixel outline of an ellipse.
    pub fn stroke_ellipse(
        &mut self,
        center_x: i32,
        center_y: i32,
        radius_x: u32,
        radius_y: u32,
        color: [u8; 4],
    ) {
        let (cx, cy) = (i64::from(center_x), i64::from(center_y));
        let rows = i64::from(radius_y);
        let top = (cy - rows).max(0);
        let bottom = (cy + rows).min(i64::from(self.height()) - 1);
        for row in top..=bottom {
            let offset = row - cy;
            let half = half_width(offset, radius_x, radius_y);
            // A pixel of the row is on the outline where the row above or
            // below is narrower: there, its neighbour is outside.
            let narrower = [offset - 1, offset + 1]
                .into_iter()
                .map(|other| {
                    if other.abs() > rows {
                        -1
                    } else {
                        half_width(other, radius_x, radius_y)
                    }
                })
                .min()
                .unwrap_or(-1);
            let inner = (narrower + 1).min(half);
            if inner <= 0 {
                self.span(row, cx - half, cx + half, color);
            } else {
                self.span(row, cx - half, cx - inner, color);
                self.span(row, cx + inner, cx + half, color);
            }
        }
    }

    /// Draws `image` with its top-left at `(x, y)`, blending by its alpha, and
    /// returns the rectangle of this view that was touched (`None` if the
    /// image lies entirely outside). The image may use any pixel layout.
    pub fn draw_image(&mut self, image: PixelFrameView<'_>, x: i32, y: i32) -> Option<PixelRect> {
        blend_over(image, self, x, y)
    }

    /// Draws `image` stretched or shrunk to `width` × `height` pixels with its
    /// top-left at `(x, y)`, blending by its alpha. Each pixel takes the
    /// nearest pixel of the image, which keeps pixel art crisp; for smooth
    /// scaling of photographs use [`crate::ImageSource`].
    pub fn draw_image_scaled(
        &mut self,
        image: PixelFrameView<'_>,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) {
        if width == 0 || height == 0 || image.width() == 0 || image.height() == 0 {
            return;
        }
        let (left, top) = (i64::from(x), i64::from(y));
        let first_row = top.max(0);
        let last_row = (top + i64::from(height)).min(i64::from(self.height()));
        let first_column = left.max(0);
        let last_column = (left + i64::from(width)).min(i64::from(self.width()));
        for row in first_row..last_row {
            let source_y = ((row - top) * i64::from(image.height()) / i64::from(height)) as u32;
            for column in first_column..last_column {
                let source_x =
                    ((column - left) * i64::from(image.width()) / i64::from(width)) as u32;
                if let Some(color) = image.rgba(source_x, source_y) {
                    self.span(row, column, column, color);
                }
            }
        }
    }

    /// Draws `image` stretched or shrunk to `width` × `height` pixels with its
    /// top-left at `(x, y)`, blending by its alpha. Where the image is made
    /// smaller, each pixel is the average of the part of the image it covers,
    /// so photographs, screenshots and text in pictures shrink without the
    /// speckle of [`Self::draw_image_scaled`]. Where it is made larger, each
    /// pixel takes the nearest pixel of the image.
    pub fn draw_image_smooth(
        &mut self,
        image: PixelFrameView<'_>,
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    ) {
        if width == 0 || height == 0 || image.width() == 0 || image.height() == 0 {
            return;
        }
        if width >= image.width() && height >= image.height() {
            return self.draw_image_scaled(image, x, y, width, height);
        }
        let (left, top) = (i64::from(x), i64::from(y));
        let first_row = top.max(0);
        let last_row = (top + i64::from(height)).min(i64::from(self.height()));
        let first_column = left.max(0);
        let last_column = (left + i64::from(width)).min(i64::from(self.width()));
        if first_column >= last_column {
            return;
        }
        let (source_width, source_height) = (u64::from(image.width()), u64::from(image.height()));
        let (width, height) = (u64::from(width), u64::from(height));
        // The image columns each pixel covers: from floor(c·S / D) up to
        // ceil((c + 1)·S / D), at least one.
        let spans: Vec<(u32, u32)> = (first_column..last_column)
            .map(|column| {
                let at = (column - left) as u64;
                let from = at * source_width / width;
                let to = ((at + 1) * source_width)
                    .div_ceil(width)
                    .clamp(from + 1, source_width);
                (from as u32, to as u32)
            })
            .collect();
        for row in first_row..last_row {
            let at = (row - top) as u64;
            let from = at * source_height / height;
            let to = ((at + 1) * source_height)
                .div_ceil(height)
                .clamp(from + 1, source_height);
            for (column, &(span_from, span_to)) in (first_column..).zip(&spans) {
                // Averaged with color weighted by alpha, so that transparent
                // pixels do not darken the edge of what is beside them.
                let (mut red, mut green, mut blue, mut alpha) = (0_u64, 0_u64, 0_u64, 0_u64);
                for source_y in from as u32..to as u32 {
                    for source_x in span_from..span_to {
                        if let Some(pixel) = image.rgba(source_x, source_y) {
                            let weight = u64::from(pixel[3]);
                            red += u64::from(pixel[0]) * weight;
                            green += u64::from(pixel[1]) * weight;
                            blue += u64::from(pixel[2]) * weight;
                            alpha += weight;
                        }
                    }
                }
                if alpha == 0 {
                    continue;
                }
                let count = (to - from) * u64::from(span_to - span_from);
                let color = [
                    ((red + alpha / 2) / alpha) as u8,
                    ((green + alpha / 2) / alpha) as u8,
                    ((blue + alpha / 2) / alpha) as u8,
                    ((alpha + count / 2) / count) as u8,
                ];
                self.span(row, column, column, color);
            }
        }
    }

    /// Draws the pixels of row `y` from `left` to `right`, both included,
    /// clipped to the view.
    fn span(&mut self, y: i64, left: i64, right: i64, color: [u8; 4]) {
        if color[3] == 0 || y < 0 || y >= i64::from(self.height()) {
            return;
        }
        let (left, right) = (left.max(0), right.min(i64::from(self.width()) - 1));
        if left > right {
            return;
        }
        let pixels = &mut self.row_mut(y as u32)[left as usize * 4..(right as usize + 1) * 4];
        if color[3] == 255 {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&color);
            }
        } else {
            for pixel in pixels.as_chunks_mut::<4>().0 {
                blend_pixel(color, pixel);
            }
        }
    }
}

/// How far an ellipse reaches to each side of its centre on the row `offset`
/// rows from it.
fn half_width(offset: i64, radius_x: u32, radius_y: u32) -> i64 {
    // The ellipse through the outer edges of its end pixels, half a pixel
    // beyond the radii: it gives small circles their familiar round shape.
    let across = offset as f64 / (f64::from(radius_y) + 0.5);
    ((f64::from(radius_x) + 0.5) * (1.0 - across * across).max(0.0).sqrt()).floor() as i64
}

#[cfg(test)]
mod tests {
    use crate::PixelBuffer;
    use crate::framebuffer::PixelViewMut;

    const INK: [u8; 4] = [255, 0, 0, 255];

    fn canvas(width: u32, height: u32) -> PixelBuffer {
        PixelBuffer::new(width, height).unwrap()
    }

    /// The picture as rows of `#` (opaque red) and `.` (anything else).
    fn picture(pixels: &PixelViewMut<'_>) -> Vec<String> {
        (0..pixels.height() as i32)
            .map(|y| {
                (0..pixels.width() as i32)
                    .map(|x| {
                        if pixels.get(x, y) == Some(INK) {
                            '#'
                        } else {
                            '.'
                        }
                    })
                    .collect()
            })
            .collect()
    }

    #[test]
    fn clear_replaces_and_everything_else_blends() {
        let mut buffer = canvas(4, 2);
        let mut pixels = buffer.view_mut();
        pixels.clear([0, 0, 0, 255]);
        pixels.clear([10, 20, 30, 0]);
        assert_eq!(pixels.get(3, 1), Some([10, 20, 30, 0]));
        pixels.clear([0, 0, 0, 255]);
        pixels.fill_rect(0, 0, 2, 1, [255, 255, 255, 128]);
        assert_eq!(pixels.get(0, 0), Some([128, 128, 128, 255]));
        assert_eq!(pixels.get(2, 0), Some([0, 0, 0, 255]));
        // Fully transparent ink leaves the picture alone.
        pixels.fill_rect(0, 0, 4, 2, [9, 9, 9, 0]);
        assert_eq!(pixels.get(0, 0), Some([128, 128, 128, 255]));
        assert_eq!(pixels.get(-1, 0), None);
        assert_eq!(pixels.get(0, 2), None);
    }

    #[test]
    fn rectangles_are_filled_outlined_and_clipped() {
        let mut buffer = canvas(6, 5);
        let mut pixels = buffer.view_mut();
        pixels.fill_rect(1, 1, 3, 2, INK);
        assert_eq!(
            picture(&pixels),
            ["......", ".###..", ".###..", "......", "......"]
        );
        pixels.clear([0; 4]);
        pixels.stroke_rect(0, 0, 5, 4, INK);
        assert_eq!(
            picture(&pixels),
            ["#####.", "#...#.", "#...#.", "#####.", "......"]
        );
        // Partly and wholly outside, zero-sized, and far too large: no panic.
        pixels.clear([0; 4]);
        pixels.fill_rect(-2, -2, 4, 4, INK);
        pixels.fill_rect(5, 4, u32::MAX, u32::MAX, INK);
        pixels.fill_rect(i32::MAX, i32::MAX, 10, 10, INK);
        pixels.fill_rect(i32::MIN, i32::MIN, 10, 10, INK);
        pixels.fill_rect(2, 2, 0, 3, INK);
        pixels.stroke_rect(3, 0, 0, 0, INK);
        pixels.stroke_rect(-1, 3, 3, 9, INK);
        assert_eq!(
            picture(&pixels),
            ["##....", "##....", "......", "##....", ".#...#"]
        );
        pixels.clear([0; 4]);
        pixels.stroke_rect(1, 1, 1, 3, INK);
        pixels.stroke_rect(3, 2, 3, 1, INK);
        assert_eq!(
            picture(&pixels),
            ["......", ".#....", ".#.###", ".#....", "......"]
        );
    }

    #[test]
    fn lines_include_both_ends_in_every_direction() {
        let mut buffer = canvas(7, 5);
        let mut pixels = buffer.view_mut();
        pixels.line((0, 0), (6, 3), INK);
        let down = picture(&pixels);
        assert_eq!(
            down,
            ["#......", ".##....", "...##..", ".....##", "......."]
        );
        // The same line drawn from the other end.
        pixels.clear([0; 4]);
        pixels.line((6, 3), (0, 0), INK);
        assert_eq!(picture(&pixels), down);
        pixels.clear([0; 4]);
        pixels.line((1, 4), (1, 0), INK);
        pixels.line((3, 2), (5, 2), INK);
        pixels.line((6, 4), (6, 4), INK);
        assert_eq!(
            picture(&pixels),
            [".#.....", ".#.....", ".#.###.", ".#.....", ".#....#"]
        );
        pixels.clear([0; 4]);
        pixels.line((0, 4), (4, 0), INK);
        assert_eq!(
            picture(&pixels),
            ["....#..", "...#...", "..#....", ".#.....", "#......"]
        );
    }

    #[test]
    fn a_clipped_line_keeps_the_pixels_of_the_whole_line() {
        let mut whole = canvas(40, 30);
        let mut pixels = whole.view_mut();
        pixels.line((-3, -7), (36, 27), INK);
        pixels.line((30, -4), (2, 33), INK);
        let expected: Vec<String> = picture(&pixels)[10..20]
            .iter()
            .map(|row| row[10..30].to_owned())
            .collect();
        let mut part = canvas(20, 10);
        let mut pixels = part.view_mut();
        pixels.line((-13, -17), (26, 17), INK);
        pixels.line((20, -14), (-8, 23), INK);
        assert_eq!(picture(&pixels), expected);
        // Lines that are enormous or nowhere near cost nothing and draw nothing wrong.
        pixels.clear([0; 4]);
        pixels.line((i32::MIN, 5), (i32::MAX, 5), INK);
        assert_eq!(picture(&pixels)[5], "#".repeat(20));
        pixels.clear([0; 4]);
        pixels.line((i32::MIN, i32::MIN), (i32::MIN + 9, i32::MAX), INK);
        pixels.line((500, -9), (900, -2), INK);
        assert!(picture(&pixels).iter().all(|row| !row.contains('#')));
        // From one end of the coordinates to the other, through the view.
        pixels.line((i32::MIN, i32::MAX), (i32::MAX, i32::MIN + 20), INK);
        let across = picture(&pixels);
        assert_eq!(across[9], format!("#{}", ".".repeat(19)));
        assert_eq!(across[0], format!("{}#{}", ".".repeat(9), ".".repeat(10)));
        pixels.line((i32::MAX, i32::MAX), (i32::MIN, i32::MIN + 1), INK);
    }

    #[test]
    fn ellipses_are_symmetric_filled_and_outlined() {
        let mut buffer = canvas(9, 7);
        let mut pixels = buffer.view_mut();
        pixels.fill_circle(4, 3, 3, INK);
        let disc = picture(&pixels);
        assert_eq!(
            disc,
            [
                "...###...",
                "..#####..",
                ".#######.",
                ".#######.",
                ".#######.",
                "..#####..",
                "...###..."
            ]
        );
        pixels.clear([0; 4]);
        pixels.stroke_circle(4, 3, 3, INK);
        let ring = picture(&pixels);
        assert_eq!(
            ring,
            [
                "...###...",
                "..#...#..",
                ".#.....#.",
                ".#.....#.",
                ".#.....#.",
                "..#...#..",
                "...###..."
            ]
        );
        // The outline is the edge of the disc: every ring pixel is in the disc.
        for (ring_row, disc_row) in ring.iter().zip(&disc) {
            for (a, b) in ring_row.chars().zip(disc_row.chars()) {
                assert!(a == '.' || b == '#');
            }
        }
        pixels.clear([0; 4]);
        pixels.fill_ellipse(4, 3, 4, 1, INK);
        assert_eq!(
            picture(&pixels)[1..6],
            [
                ".........",
                ".#######.",
                "#########",
                ".#######.",
                "........."
            ]
        );
        // A radius of nothing is one pixel; off the view, nothing.
        pixels.clear([0; 4]);
        pixels.fill_circle(8, 6, 0, INK);
        pixels.stroke_circle(0, 0, 0, INK);
        pixels.fill_circle(-50, 3, 10, INK);
        pixels.fill_ellipse(4, 3, u32::MAX, 0, [0, 0, 0, 0]);
        pixels.stroke_ellipse(i32::MAX, i32::MIN, u32::MAX, u32::MAX, INK);
        let dots = picture(&pixels);
        assert_eq!(
            dots.iter()
                .map(|row| row.matches('#').count())
                .sum::<usize>(),
            2
        );
        assert!(dots[6].ends_with('#') && dots[0].starts_with('#'));
    }

    #[test]
    fn images_are_placed_blended_and_scaled() {
        let mut stamp = canvas(2, 2);
        let mut ink = stamp.view_mut();
        ink.set(0, 0, INK);
        ink.set(1, 1, INK);
        ink.set(1, 0, [0, 0, 255, 128]);
        let mut buffer = canvas(6, 4);
        let mut pixels = buffer.view_mut();
        pixels.clear([0, 0, 0, 255]);
        let touched = pixels.draw_image(stamp.view(), 4, 1).unwrap();
        assert_eq!(
            (touched.x, touched.y, touched.width, touched.height),
            (4, 1, 2, 2)
        );
        assert_eq!(pixels.get(4, 1), Some(INK));
        assert_eq!(pixels.get(5, 1), Some([0, 0, 128, 255]));
        // The stamp's untouched corner is transparent: the background stays.
        assert_eq!(pixels.get(4, 2), Some([0, 0, 0, 255]));
        assert_eq!(pixels.draw_image(stamp.view(), 6, 0), None);
        assert!(pixels.draw_image(stamp.view(), -1, -1).is_some());
        assert_eq!(pixels.get(0, 0), Some(INK));
        // Scaled up, each pixel of the stamp becomes a block.
        pixels.clear([0, 0, 0, 255]);
        pixels.draw_image_scaled(stamp.view(), 0, 0, 4, 4);
        assert_eq!(picture(&pixels), ["##....", "##....", "..##..", "..##.."]);
        assert_eq!(pixels.get(2, 0), Some([0, 0, 128, 255]));
        // Scaled down, off the edge, or to nothing.
        pixels.clear([0, 0, 0, 255]);
        pixels.draw_image_scaled(stamp.view(), 5, 3, 1, 1);
        pixels.draw_image_scaled(stamp.view(), -3, -3, 4, 4);
        pixels.draw_image_scaled(stamp.view(), 0, 0, 0, 9);
        pixels.draw_image_scaled(stamp.view(), i32::MAX, 0, u32::MAX, u32::MAX);
        assert_eq!(picture(&pixels), ["#.....", "......", "......", ".....#"]);
    }

    #[test]
    fn shrinking_smoothly_averages_what_each_pixel_covers() {
        // A 4 × 2 picture: black and white stripes one pixel wide, and a
        // half that is transparent.
        let mut source = canvas(4, 2);
        let mut ink = source.view_mut();
        for x in 0..4 {
            let shade = if x % 2 == 0 { 0 } else { 255 };
            ink.set(x, 0, [shade, shade, shade, 255]);
        }
        ink.set(0, 1, [200, 0, 0, 255]);
        ink.set(1, 1, [200, 0, 0, 255]);
        let mut buffer = canvas(3, 2);
        let mut pixels = buffer.view_mut();
        pixels.draw_image_smooth(source.view(), 0, 0, 2, 2);
        // Nearest would give black or white; the average is mid grey.
        assert_eq!(pixels.get(0, 0), Some([128, 128, 128, 255]));
        assert_eq!(pixels.get(1, 0), Some([128, 128, 128, 255]));
        assert_eq!(pixels.get(0, 1), Some([200, 0, 0, 255]));
        // Nothing to average: nothing drawn.
        assert_eq!(pixels.get(1, 1), Some([0, 0, 0, 0]));
        assert_eq!(pixels.get(2, 0), Some([0, 0, 0, 0]));
        // Down to one pixel: transparent pixels thin the color, not darken it.
        let mut buffer = canvas(1, 1);
        let mut pixels = buffer.view_mut();
        pixels.clear([0, 0, 0, 255]);
        pixels.draw_image_smooth(source.view(), 0, 0, 1, 1);
        let mixed = pixels.get(0, 0).unwrap();
        assert!(
            mixed[0] > 100 && mixed[1] < mixed[0] && mixed[3] == 255,
            "{mixed:?}"
        );
        // Larger than the picture, it is the same as the crisp scaling.
        let (mut smooth, mut crisp) = (canvas(8, 4), canvas(8, 4));
        smooth
            .view_mut()
            .draw_image_smooth(source.view(), 0, 0, 8, 4);
        crisp
            .view_mut()
            .draw_image_scaled(source.view(), 0, 0, 8, 4);
        assert_eq!(smooth.pixels(), crisp.pixels());
        // Off the edge or to nothing.
        let mut pixels = buffer.view_mut();
        pixels.draw_image_smooth(source.view(), 5, 5, 2, 1);
        pixels.draw_image_smooth(source.view(), -9, 0, 2, 1);
        pixels.draw_image_smooth(source.view(), 0, 0, 0, 1);
    }
}
