//! Video frames for TRend: timestamped RGBA frames from a file, decoded by what the platform
//! already has.
//!
//! - **Windows:** MP4 through Media Foundation. MKV, WebM, AVI and MOV are behind the `mkv`,
//!   `webm`, `avi` and `mov` features.
//! - **Linux:** WebM and MKV with VP8 or VP9 through the system's libvpx (`linux-webm`,
//!   `linux-mkv`), and MKV with H.264 through the system's OpenH264 (`linux-h264`).
//! - **Android:** MP4, MKV, WebM and MOV with H.264, HEVC, VP8 or VP9 through the phone's own
//!   decoders (`android`), Android 5.0 and newer.
//! - **Elsewhere:** there is no backend, and [`VideoDecoder::open`] says so.
//!
//! ```no_run
//! use std::path::Path;
//! use std::time::Duration;
//! use trend_video::{DecodeLimits, VideoDecoder};
//!
//! let mut video = VideoDecoder::open(Path::new("clip.mp4"), DecodeLimits::default())?;
//! println!("{} x {}", video.info().width, video.info().height);
//! // Ask for the frame due at a moment of media time; `None` means there is nothing new.
//! if let Some(frame) = video.frame_for_time(Duration::from_millis(500))? {
//!     let pixels = frame.view()?;
//!     # let _ = pixels;
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! Decoding is synchronous: the crate starts no threads or timers, so your program decides
//! when to ask for a frame. Sound is not decoded; [`VideoInfo::audio_present`] tells you whether
//! the file has any, so you can play it yourself and follow its clock.

use core::fmt;
use core::time::Duration;

use trend::{FrameError, PixelFormat, PixelFrameView};

/// Bounds on what a decoder will accept and how many decoded frames it keeps.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DecodeLimits {
    /// The widest video accepted, in pixels.
    pub max_width: u32,
    /// The tallest video accepted, in pixels.
    pub max_height: u32,
    /// The most pixels one frame may have.
    pub max_pixels: u64,
    /// The most decoded frames kept at once. At least 1.
    pub max_buffered_frames: usize,
    /// The most bytes the buffered frames may take in all.
    pub max_decoded_bytes: usize,
}

impl Default for DecodeLimits {
    fn default() -> Self {
        Self {
            max_width: 8_192,
            max_height: 8_192,
            max_pixels: 16 * 1024 * 1024,
            max_buffered_frames: 2,
            max_decoded_bytes: 128 * 1024 * 1024,
        }
    }
}

/// How exact a seek is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SeekAccuracy {
    /// A seek goes to a keyframe and decodes forward to the time asked for.
    KeyframeThenForward,
}

/// A video file format.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Container {
    /// WebM.
    WebM,
    /// Matroska (`.mkv`).
    Mkv,
    /// MPEG-4 (`.mp4`).
    Mp4,
    /// AVI.
    Avi,
    /// QuickTime (`.mov`).
    Mov,
}

impl Container {
    /// The container a file extension names, in any case and with or without its dot.
    pub fn from_extension(extension: &str) -> Option<Self> {
        match extension.trim_start_matches('.') {
            value if value.eq_ignore_ascii_case("webm") => Some(Self::WebM),
            value if value.eq_ignore_ascii_case("mkv") => Some(Self::Mkv),
            value if value.eq_ignore_ascii_case("mp4") => Some(Self::Mp4),
            value if value.eq_ignore_ascii_case("avi") => Some(Self::Avi),
            value if value.eq_ignore_ascii_case("mov") => Some(Self::Mov),
            _ => None,
        }
    }

    /// The container a path's extension names.
    pub fn from_path(path: &std::path::Path) -> Option<Self> {
        path.extension()
            .and_then(|extension| extension.to_str())
            .and_then(Self::from_extension)
    }
}

/// How the pictures inside a video file are compressed.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum VideoCodec {
    /// VP8.
    Vp8,
    /// VP9.
    Vp9,
    /// Motion JPEG.
    Mjpeg,
    /// H.264, also called AVC.
    H264,
    /// H.265, also called HEVC.
    Hevc,
    /// AV1.
    Av1,
}

impl VideoCodec {
    #[cfg(all(
        target_os = "linux",
        any(feature = "linux-webm", feature = "linux-mkv", feature = "linux-h264")
    ))]
    pub(crate) fn from_matroska_id(codec_id: &str) -> Option<Self> {
        match codec_id {
            "V_VP8" => Some(Self::Vp8),
            "V_VP9" => Some(Self::Vp9),
            "V_MPEG4/ISO/AVC" => Some(Self::H264),
            "V_MPEGH/ISO/HEVC" => Some(Self::Hevc),
            "V_AV1" => Some(Self::Av1),
            _ => None,
        }
    }
}

/// One container and the codecs a backend can decode in it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ContainerSupport {
    container: Container,
    codecs: &'static [VideoCodec],
}

impl ContainerSupport {
    /// A container and the codecs that can be decoded in it.
    pub const fn new(container: Container, codecs: &'static [VideoCodec]) -> Self {
        Self { container, codecs }
    }

    /// The container.
    pub const fn container(self) -> Container {
        self.container
    }

    /// The codecs that can be decoded in it.
    pub const fn codecs(self) -> &'static [VideoCodec] {
        self.codecs
    }
}

/// What this build's decoder can open: its name, and the containers and codecs it supports.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BackendCapabilities {
    backend: &'static str,
    containers: &'static [ContainerSupport],
}

impl BackendCapabilities {
    /// A backend's name and what it supports.
    pub const fn new(backend: &'static str, containers: &'static [ContainerSupport]) -> Self {
        Self {
            backend,
            containers,
        }
    }

    /// The backend's name.
    pub const fn backend(self) -> &'static str {
        self.backend
    }

    /// Every container the backend opens, with its codecs.
    pub const fn containers(self) -> &'static [ContainerSupport] {
        self.containers
    }

    /// The codecs the backend decodes in `container`; empty if it does not open that container.
    pub fn codecs_for(self, container: Container) -> &'static [VideoCodec] {
        self.containers
            .iter()
            .find(|support| support.container == container)
            .map_or(&[], |support| support.codecs)
    }

    /// Whether the backend decodes `codec` in `container`.
    pub fn supports(self, container: Container, codec: VideoCodec) -> bool {
        self.codecs_for(container).contains(&codec)
    }

    /// Whether the backend opens `container` at all.
    pub fn supports_container(self, container: Container) -> bool {
        !self.codecs_for(container).is_empty()
    }
}

/// What is known about an opened video: its size, length, frame rate and whether it has sound.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VideoInfo {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// How long the video lasts.
    pub duration: Duration,
    /// The frame rate the file states, as frames over seconds (for example 30000 over 1001), when it states one.
    pub nominal_frame_rate: Option<(u32, u32)>,
    /// Whether the file has a sound track. This crate does not decode it.
    pub audio_present: bool,
    /// The name of the backend decoding the file.
    pub decoder: &'static str,
    /// How exact seeking is.
    pub seek_accuracy: SeekAccuracy,
}

/// Why a video could not be opened or decoded.
#[derive(Debug)]
pub enum VideoError {
    /// This platform or build has no video backend.
    UnsupportedPlatform,
    /// The backend does not open this kind of file.
    UnsupportedContainer {
        /// The kind of file.
        container: Container,
    },
    /// The backend opens the container but does not decode the codec inside it.
    UnsupportedCombination {
        /// The kind of file.
        container: Container,
        /// The codec inside it.
        codec: VideoCodec,
    },
    /// The limits leave room for no frames or no bytes, so there is nothing to decode into.
    InvalidLimits,
    /// The video is wider, taller or has more pixels than the limits allow.
    DimensionLimit,
    /// The buffered frames need more bytes than the limits allow.
    ByteLimit,
    /// A frame's size multiplies out to more bytes than the machine can count.
    SizeOverflow,
    /// The video changes size or format part-way through.
    DynamicFormatUnsupported,
    /// The decoder returned a frame of the wrong size.
    InvalidDecodedBuffer,
    /// The platform's decoder reported an error; this is its message.
    Platform(String),
    /// The decoded pixels do not add up to a frame; the error inside says how.
    Frame(FrameError),
}

impl fmt::Display for VideoError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedPlatform => {
                formatter.write_str("no video backend is available on this platform")
            }
            Self::UnsupportedContainer { container } => {
                write!(formatter, "unsupported video container: {container:?}")
            }
            Self::UnsupportedCombination { container, codec } => {
                write!(
                    formatter,
                    "unsupported video combination: {container:?} / {codec:?}"
                )
            }
            Self::InvalidLimits => formatter.write_str("video decode limits are invalid"),
            Self::DimensionLimit => formatter.write_str("video dimensions exceed decode limits"),
            Self::ByteLimit => formatter.write_str("video frame buffer exceeds decode limits"),
            Self::SizeOverflow => formatter.write_str("video frame dimensions overflowed"),
            Self::DynamicFormatUnsupported => {
                formatter.write_str("mid-stream video format changes are not supported")
            }
            Self::InvalidDecodedBuffer => {
                formatter.write_str("decoder returned an invalid RGB32 frame")
            }
            Self::Platform(message) => formatter.write_str(message),
            Self::Frame(error) => error.fmt(formatter),
        }
    }
}

impl std::error::Error for VideoError {}

impl From<FrameError> for VideoError {
    fn from(value: FrameError) -> Self {
        Self::Frame(value)
    }
}

/// One decoded frame: top-down RGBA pixels with a timestamp and a duration.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VideoFrame {
    pixels: Vec<u8>,
    width: u32,
    height: u32,
    timestamp: Duration,
    duration: Duration,
    epoch: u64,
}

impl VideoFrame {
    /// When the frame is due, measured from the start of the video.
    pub const fn timestamp(&self) -> Duration {
        self.timestamp
    }

    /// How long the frame is shown.
    pub const fn duration(&self) -> Duration {
        self.duration
    }

    /// A number that changes each time the decoder seeks, so a frame from before a seek can be told from one after it.
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The frame's pixels, borrowed for rendering.
    pub fn view(&self) -> Result<PixelFrameView<'_>, FrameError> {
        let stride = usize::try_from(self.width)
            .ok()
            .and_then(|width| width.checked_mul(4))
            .ok_or(FrameError::SizeOverflow)?;
        PixelFrameView::new(
            &self.pixels,
            self.width,
            self.height,
            stride,
            PixelFormat::Rgba8,
            self.timestamp,
        )
    }
}

#[cfg(windows)]
mod windows_backend;

#[cfg(windows)]
pub use windows_backend::VideoDecoder;

#[cfg(all(target_os = "linux", feature = "linux-h264"))]
mod linux_h264_decoder;

#[cfg(all(
    target_os = "linux",
    any(feature = "linux-webm", feature = "linux-mkv", feature = "linux-h264")
))]
#[allow(unsafe_code)]
mod linux_webm_backend;

#[cfg(all(
    target_os = "linux",
    any(feature = "linux-webm", feature = "linux-mkv", feature = "linux-h264")
))]
pub use linux_webm_backend::VideoDecoder;

// Built on Linux too when testing, so its pixel conversion is tested on every machine.
#[cfg(any(
    all(target_os = "android", feature = "android"),
    all(test, target_os = "linux")
))]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
#[allow(unsafe_code)]
mod android_backend;

#[cfg(all(target_os = "android", feature = "android"))]
pub use android_backend::VideoDecoder;

#[cfg(not(any(
    windows,
    all(
        target_os = "linux",
        any(feature = "linux-webm", feature = "linux-mkv", feature = "linux-h264")
    ),
    all(target_os = "android", feature = "android")
)))]
/// A video file being decoded. On a platform or build with no backend, `open` returns
/// [`VideoError::UnsupportedPlatform`].
pub struct VideoDecoder {
    info: VideoInfo,
}

#[cfg(not(any(
    windows,
    all(
        target_os = "linux",
        any(feature = "linux-webm", feature = "linux-mkv", feature = "linux-h264")
    ),
    all(target_os = "android", feature = "android")
)))]
impl VideoDecoder {
    /// The containers and codecs this build's decoder supports.
    pub const fn capabilities() -> BackendCapabilities {
        BackendCapabilities::new("Unsupported platform", &[])
    }

    /// Opens a video file. Fails if the limits are unusable, or the file is of a kind or size this decoder does not accept.
    pub fn open(_path: &std::path::Path, _limits: DecodeLimits) -> Result<Self, VideoError> {
        Err(VideoError::UnsupportedPlatform)
    }

    /// The video's size, length and frame rate.
    pub const fn info(&self) -> &VideoInfo {
        &self.info
    }

    /// How many decoded frames are held at the moment.
    pub const fn buffered_frames(&self) -> usize {
        0
    }

    /// How many decoded frames were skipped without being returned, because playback had moved past them.
    pub const fn dropped_frames(&self) -> u64 {
        0
    }

    /// How many frames have been decoded since the file was opened.
    pub const fn decoded_frames(&self) -> u64 {
        0
    }

    /// How many frames were decoded and thrown away while seeking forward to a target time.
    pub const fn seek_discarded_frames(&self) -> u64 {
        0
    }

    /// The bytes held for decoded frames.
    pub const fn retained_bytes(&self) -> usize {
        0
    }

    /// The timestamp of the oldest frame held, which after a seek is the frame the seek landed on.
    pub const fn seek_frame_timestamp(&self) -> Option<Duration> {
        None
    }

    /// The frame to show at `target`: decodes forward as far as needed and returns the newest frame that is not later than it. `None` when there is no frame left.
    pub fn frame_for_time(&mut self, _target: Duration) -> Result<Option<&VideoFrame>, VideoError> {
        Err(VideoError::UnsupportedPlatform)
    }

    /// Moves to `target`. The next frame returned is the first one at or after it.
    pub fn seek(&mut self, _target: Duration) -> Result<(), VideoError> {
        Err(VideoError::UnsupportedPlatform)
    }

    /// Goes back to the start of the video.
    pub fn restart(&mut self) -> Result<(), VideoError> {
        Err(VideoError::UnsupportedPlatform)
    }
}

#[cfg(test)]
mod capability_tests {
    use super::*;

    #[test]
    fn recognizes_all_planned_container_extensions() {
        assert_eq!(Container::from_extension("webm"), Some(Container::WebM));
        assert_eq!(Container::from_extension(".MKV"), Some(Container::Mkv));
        assert_eq!(Container::from_extension("mp4"), Some(Container::Mp4));
        assert_eq!(Container::from_extension("AVI"), Some(Container::Avi));
        assert_eq!(Container::from_extension("mov"), Some(Container::Mov));
        assert_eq!(Container::from_extension("gif"), None);
    }
}
