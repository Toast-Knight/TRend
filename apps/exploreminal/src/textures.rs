//! Picture decoding for `trend-3d`, which has no image codecs of its own: model textures (PNG,
//! JPEG, TGA, BMP) and environment pictures for the model viewer.

use image::imageops::FilterType;
use trend_3d::Texture;

/// Model textures larger than this (on their longer side) are scaled down: a terminal shows far
/// fewer pixels, and it keeps big texture sets quick to load and light on memory.
pub const MAX_TEXTURE_SIZE: u32 = 1024;

/// Environment pictures keep more detail: sharp reflections and the sky box show it.
pub const MAX_ENVIRONMENT_WIDTH: u32 = 2048;

/// Decodes a picture into a texture no larger than `max_size` on its longer side.
pub fn decode_scaled(bytes: &[u8], max_size: u32) -> Option<Texture> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(512 * 1024 * 1024);
    reader.limits(limits);
    let mut picture = reader.decode().ok()?;
    if picture.width().max(picture.height()) > max_size {
        picture = picture.resize(max_size, max_size, FilterType::Triangle);
    }
    let rgba = picture.into_rgba8();
    let (width, height) = rgba.dimensions();
    Texture::new(width, height, rgba.into_raw())
}

/// The texture decoder handed to `trend-3d` loaders.
pub fn decode_texture(bytes: &[u8]) -> Option<Texture> {
    decode_scaled(bytes, MAX_TEXTURE_SIZE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([10, 20, 30, 255]))
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    #[test]
    fn pictures_decode_and_shrink() {
        let small = decode_texture(&png(4, 2)).unwrap();
        assert_eq!((small.width(), small.height()), (4, 2));
        assert_eq!(&small.pixels()[..4], &[10, 20, 30, 255]);
        let big = decode_scaled(&png(300, 100), 64).unwrap();
        assert_eq!((big.width(), big.height()), (64, 21));
        assert!(decode_texture(b"not a picture").is_none());
    }
}
