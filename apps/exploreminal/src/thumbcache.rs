//! Persistent preview cache.
//!
//! Decoding a photo or a video frame for a grid preview is the slow part of opening a folder: a
//! camera photo is tens of megapixels and a video needs its decoder started and a seek. The cache
//! keeps a small downscaled copy of each preview as a PNG file, keyed by the file's path, size and
//! modification time, so a folder that was opened before shows its previews almost at once, also
//! after the app restarts. A changed file has a new size or time and so a new key; its old entry is
//! never read again and ages out when the cache is pruned.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use image::{ImageBuffer, ImageFormat, Rgba, imageops};

use crate::media::PreviewFrame;

/// Longest edge, in pixels, of a cached preview. Large enough for the biggest card at the largest
/// UI scale with the densest cell style (Braille: 2x4 pixels per cell), small enough that a cached
/// preview is a few hundred KB in memory and usually tens of KB on disk.
pub const PREVIEW_MAX_EDGE: u32 = 384;

/// The cache is pruned when it grows past this size...
pub const DISK_LIMIT_BYTES: u64 = 256 * 1024 * 1024;
/// ...down to this size, oldest-used entries first.
pub const DISK_PRUNE_TARGET_BYTES: u64 = 192 * 1024 * 1024;

/// Bumped when the stored format or the downscaling changes, so old entries are never reused.
const FORMAT_VERSION: &[u8] = b"exploreminal-thumbnail-v1";

static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);

/// A directory of cached preview PNGs, or nothing when no cache directory is available.
#[derive(Clone, Debug, Default)]
pub struct ThumbnailStore {
    directory: Option<PathBuf>,
}

impl ThumbnailStore {
    /// The per-user cache directory: `%LOCALAPPDATA%\ExploreMinal-TRend\thumbnails` on Windows,
    /// `$XDG_CACHE_HOME/exploreminal-trend/thumbnails` or `~/.cache/exploreminal-trend/thumbnails`
    /// elsewhere. Pruning runs in the background.
    pub fn open_default() -> Self {
        let store = default_directory().map_or_else(Self::disabled, Self::at);
        store.prune_in_background();
        store
    }

    /// A cache in `directory`, created on first write.
    pub fn at(directory: impl Into<PathBuf>) -> Self {
        Self {
            directory: Some(directory.into()),
        }
    }

    /// A cache that stores nothing.
    pub const fn disabled() -> Self {
        Self { directory: None }
    }

    pub fn directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    /// Stable key for one version of one file.
    pub fn key(path: &Path, size: u64, modified: Option<SystemTime>) -> u64 {
        let mut hash = Fnv1a::new();
        hash.write(FORMAT_VERSION);
        hash.write(path.as_os_str().as_encoded_bytes());
        hash.write(&size.to_le_bytes());
        let modified = modified
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(u128::MAX, |since| since.as_nanos());
        hash.write(&modified.to_le_bytes());
        hash.finish()
    }

    fn entry_path(&self, key: u64) -> Option<PathBuf> {
        self.directory
            .as_ref()
            .map(|directory| directory.join(format!("{key:016x}.png")))
    }

    /// The cached preview for `key`, if there is a readable one. A hit marks the entry as recently
    /// used, so pruning keeps it.
    pub fn load(&self, key: u64) -> Option<PreviewFrame> {
        let path = self.entry_path(key)?;
        let decoded = image::open(&path).ok()?.into_rgba8();
        if let Ok(file) = File::options().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        let (width, height) = decoded.dimensions();
        Some(PreviewFrame {
            pixels: decoded.into_raw(),
            width,
            height,
            stride: width as usize * 4,
        })
    }

    /// Stores `frame` (already downscaled) under `key`. The file appears atomically, so a reader
    /// never sees a half-written entry.
    pub fn store(&self, key: u64, frame: &PreviewFrame) -> io::Result<()> {
        let Some(path) = self.entry_path(key) else {
            return Ok(());
        };
        let directory = path
            .parent()
            .expect("cache entries live in the cache directory");
        fs::create_dir_all(directory)?;
        let buffer = packed_rgba(frame).ok_or_else(|| io::Error::other("invalid preview frame"))?;
        // Unique per process and per write, so concurrent writers never share a temporary file.
        let unique = NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed);
        let temporary = path.with_extension(format!("{}-{unique}.tmp", std::process::id()));
        buffer
            .save_with_format(&temporary, ImageFormat::Png)
            .map_err(io::Error::other)?;
        fs::rename(&temporary, &path).inspect_err(|_| {
            let _ = fs::remove_file(&temporary);
        })
    }

    /// Total size of the cached previews.
    pub fn size_on_disk(&self) -> u64 {
        self.entries().iter().map(|entry| entry.bytes).sum()
    }

    /// Deletes least recently used entries until the cache is under `target` bytes, if it is over
    /// `limit` bytes. Also removes temporary files left by an interrupted write.
    pub fn prune(&self, limit: u64, target: u64) {
        let mut entries = self.entries();
        let mut total: u64 = entries.iter().map(|entry| entry.bytes).sum();
        for entry in entries.iter().filter(|entry| entry.temporary) {
            if entry.used.elapsed().is_ok_and(|age| age.as_secs() > 3600) {
                let _ = fs::remove_file(&entry.path);
            }
        }
        if total <= limit {
            return;
        }
        entries.retain(|entry| !entry.temporary);
        entries.sort_by_key(|entry| entry.used);
        for entry in entries {
            if total <= target {
                break;
            }
            if fs::remove_file(&entry.path).is_ok() {
                total = total.saturating_sub(entry.bytes);
            }
        }
    }

    fn prune_in_background(&self) {
        if self.directory.is_none() {
            return;
        }
        let store = self.clone();
        let _ = thread::Builder::new()
            .name("exploreminal-thumbnail-prune".into())
            .spawn(move || store.prune(DISK_LIMIT_BYTES, DISK_PRUNE_TARGET_BYTES));
    }

    fn entries(&self) -> Vec<CacheEntry> {
        let Some(directory) = &self.directory else {
            return Vec::new();
        };
        let Ok(listing) = fs::read_dir(directory) else {
            return Vec::new();
        };
        listing
            .flatten()
            .filter_map(|item| {
                let metadata = item.metadata().ok()?;
                if !metadata.is_file() {
                    return None;
                }
                let name = item.file_name();
                let name = name.to_string_lossy();
                let temporary = name.ends_with(".tmp");
                if !temporary && !name.ends_with(".png") {
                    return None;
                }
                Some(CacheEntry {
                    path: item.path(),
                    bytes: metadata.len(),
                    used: metadata.modified().unwrap_or(UNIX_EPOCH),
                    temporary,
                })
            })
            .collect()
    }
}

struct CacheEntry {
    path: PathBuf,
    bytes: u64,
    used: SystemTime,
    temporary: bool,
}

/// Shrinks `frame` so its longest edge is at most `max_edge` pixels, keeping its aspect ratio.
/// Frames already that small are returned repacked but not resampled.
pub fn downscale(frame: &PreviewFrame, max_edge: u32) -> Option<PreviewFrame> {
    let row = frame.width as usize * 4;
    if frame.width == 0
        || frame.height == 0
        || frame.stride < row
        || frame.pixels.len() < frame.stride * (frame.height as usize - 1) + row
    {
        return None;
    }
    // A large frame (a camera photo) is first averaged down by a whole factor straight from its
    // pixels, to between two and four times the final size; only that small copy is resampled.
    // This avoids copying and filtering the full frame, which dominated preview decode time.
    let factor = (frame.width.max(frame.height) / max_edge.max(1) / 2).max(1);
    let buffer = if factor >= 2 {
        box_reduce(frame, factor)
    } else {
        packed_rgba(frame)?
    };
    let (width, height) = buffer.dimensions();
    let longest = width.max(height);
    let buffer = if longest > max_edge {
        let scaled_width = (u64::from(width) * u64::from(max_edge) / u64::from(longest)).max(1);
        let scaled_height = (u64::from(height) * u64::from(max_edge) / u64::from(longest)).max(1);
        imageops::thumbnail(&buffer, scaled_width as u32, scaled_height as u32)
    } else {
        buffer
    };
    let (width, height) = buffer.dimensions();
    Some(PreviewFrame {
        pixels: buffer.into_raw(),
        width,
        height,
        stride: width as usize * 4,
    })
}

/// Averages each `factor` x `factor` block of `frame` into one pixel (partial blocks at the right
/// and bottom edges are dropped).
fn box_reduce(frame: &PreviewFrame, factor: u32) -> ImageBuffer<Rgba<u8>, Vec<u8>> {
    let factor_usize = factor as usize;
    let width = (frame.width / factor).max(1);
    let height = (frame.height / factor).max(1);
    let samples = (factor_usize * factor_usize) as u32;
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    let mut sums = vec![0_u32; width as usize * 4];
    for block_y in 0..height as usize {
        sums.fill(0);
        for y in block_y * factor_usize..(block_y + 1) * factor_usize {
            let line = &frame.pixels[y * frame.stride..];
            for (block_x, sum) in sums.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let start = block_x * factor_usize * 4;
                for pixel in line[start..start + factor_usize * 4].as_chunks::<4>().0 {
                    sum[0] += u32::from(pixel[0]);
                    sum[1] += u32::from(pixel[1]);
                    sum[2] += u32::from(pixel[2]);
                    sum[3] += u32::from(pixel[3]);
                }
            }
        }
        pixels.extend(
            sums.iter()
                .map(|&sum| ((sum + samples / 2) / samples) as u8),
        );
    }
    ImageBuffer::from_raw(width, height, pixels).expect("buffer matches its dimensions")
}

fn packed_rgba(frame: &PreviewFrame) -> Option<ImageBuffer<Rgba<u8>, Vec<u8>>> {
    let row = frame.width as usize * 4;
    if frame.width == 0 || frame.height == 0 || frame.stride < row {
        return None;
    }
    let pixels = if frame.stride == row {
        frame.pixels.get(..row * frame.height as usize)?.to_vec()
    } else {
        let mut packed = Vec::with_capacity(row * frame.height as usize);
        for y in 0..frame.height as usize {
            packed.extend_from_slice(frame.pixels.get(y * frame.stride..y * frame.stride + row)?);
        }
        packed
    };
    ImageBuffer::from_raw(frame.width, frame.height, pixels)
}

fn default_directory() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|base| PathBuf::from(base).join("ExploreMinal-TRend"))
        .or_else(|| {
            std::env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
                .map(|base| base.join("exploreminal-trend"))
        })
        .map(|base| base.join("thumbnails"))
}

struct Fnv1a(u64);

impl Fnv1a {
    const fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 ^= u64::from(byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
        // Separate fields so ("ab", "c") and ("a", "bc") hash differently.
        self.0 ^= 0xff;
        self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
    }

    const fn finish(&self) -> u64 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn gradient(width: u32, height: u32, stride_padding: usize) -> PreviewFrame {
        let stride = width as usize * 4 + stride_padding;
        let mut pixels = vec![0; stride * height as usize];
        for y in 0..height as usize {
            for x in 0..width as usize {
                let offset = y * stride + x * 4;
                pixels[offset..offset + 4].copy_from_slice(&[x as u8, y as u8, 128, 255]);
            }
        }
        PreviewFrame {
            pixels,
            width,
            height,
            stride,
        }
    }

    #[test]
    fn downscale_keeps_aspect_and_leaves_small_frames_alone() {
        let large = downscale(&gradient(1600, 900, 8), PREVIEW_MAX_EDGE).unwrap();
        assert_eq!((large.width, large.height), (384, 216));
        assert_eq!(large.stride, 384 * 4);
        assert_eq!(large.pixels.len(), 384 * 216 * 4);

        let tall = downscale(&gradient(100, 1000, 0), 384).unwrap();
        assert_eq!((tall.width, tall.height), (38, 384));

        // The box-reduced path averages blocks; a flat colour stays exactly that colour.
        let flat = PreviewFrame {
            pixels: [10, 200, 30, 255].repeat(4000 * 3000),
            width: 4000,
            height: 3000,
            stride: 4000 * 4,
        };
        let flat = downscale(&flat, PREVIEW_MAX_EDGE).unwrap();
        assert_eq!((flat.width, flat.height), (384, 288));
        assert!(
            flat.pixels
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [10, 200, 30, 255])
        );

        let small = downscale(&gradient(40, 30, 12), 384).unwrap();
        assert_eq!((small.width, small.height), (40, 30));
        assert_eq!(small.pixels[..8], [0, 0, 128, 255, 1, 0, 128, 255]);
    }

    #[test]
    fn keys_change_with_path_size_and_time() {
        let time = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let base = ThumbnailStore::key(Path::new("a/b.png"), 10, Some(time));
        assert_eq!(
            base,
            ThumbnailStore::key(Path::new("a/b.png"), 10, Some(time))
        );
        assert_ne!(
            base,
            ThumbnailStore::key(Path::new("a/c.png"), 10, Some(time))
        );
        assert_ne!(
            base,
            ThumbnailStore::key(Path::new("a/b.png"), 11, Some(time))
        );
        // A millisecond, not a nanosecond: Windows keeps file times in 100 ns steps, so a
        // nanosecond added there rounds away and the two times are equal.
        let later = time + Duration::from_millis(1);
        assert_ne!(
            base,
            ThumbnailStore::key(Path::new("a/b.png"), 10, Some(later))
        );
        assert_ne!(base, ThumbnailStore::key(Path::new("a/b.png"), 10, None));
    }

    #[test]
    fn stored_previews_round_trip_exactly() {
        let directory = tempfile::tempdir().unwrap();
        let store = ThumbnailStore::at(directory.path().join("thumbnails"));
        let frame = downscale(&gradient(64, 48, 4), PREVIEW_MAX_EDGE).unwrap();
        assert!(store.load(7).is_none());
        store.store(7, &frame).unwrap();
        assert_eq!(store.load(7).unwrap(), frame);
        assert!(store.load(8).is_none());

        let disabled = ThumbnailStore::disabled();
        disabled.store(7, &frame).unwrap();
        assert!(disabled.load(7).is_none());
    }

    #[test]
    fn prune_removes_least_recently_used_entries_first() {
        let directory = tempfile::tempdir().unwrap();
        let store = ThumbnailStore::at(directory.path());
        let frame = gradient(32, 32, 0);
        for key in 0..4 {
            store.store(key, &frame).unwrap();
            let path = store.entry_path(key).unwrap();
            let used = UNIX_EPOCH + Duration::from_secs(1_000_000 + key * 60);
            File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(used)
                .unwrap();
        }
        // Reading entry 0 makes it the most recently used.
        assert!(store.load(0).is_some());
        let each = store.size_on_disk() / 4;
        store.prune(each * 3, each * 2);
        assert!(store.load(0).is_some());
        assert!(store.entry_path(1).is_some_and(|path| !path.exists()));
        assert!(store.entry_path(2).is_some_and(|path| !path.exists()));
        assert!(store.load(3).is_some());
    }
}
