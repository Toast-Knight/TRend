//! One way to open any picture, animation or video for TRend.
//!
//! [`MediaSource::open`] works out what a file is from its first bytes (falling back to its
//! extension), decodes it with `trend-image`, `trend-animation` or `trend-video`, and hands
//! back RGBA frames the same way for all three.
//!
//! ```no_run
//! use std::path::Path;
//! use std::time::Duration;
//! use trend_media::{MediaLimits, MediaSource};
//!
//! let mut source = MediaSource::open(Path::new("holiday.gif"), MediaLimits::default())?;
//! let info = source.info();
//! println!("{:?}, {} x {}", info.kind, info.width, info.height);
//! // The frame due two seconds in (for a still picture, always the picture).
//! if let Some(frame) = source.frame_at(Duration::from_secs(2))? {
//!     # let _ = frame;
//! }
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```
//!
//! [`PreviewSession`] adds playback over a source: a range to play, looping, pause, resume and
//! seek, all driven by a clock you pass in. Nothing here starts a thread or a timer, and sound
//! is not decoded.

use core::fmt;
use core::time::Duration;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use trend::{FrameError, PixelFrameView, PlaybackClock};
use trend_animation::{
    AnimationDecoder, DecodeError as AnimationError, DecodeLimits as AnimationLimits,
    decode_gif_streaming,
};
#[cfg(feature = "webp")]
use trend_animation::{WebPAnimationDecoder, decode_webp_streaming};
#[cfg(feature = "webp")]
use trend_image::decode_webp as decode_static_webp;
use trend_image::{
    DecodeError as ImageError, DecodeLimits as ImageLimits, DecodedImage, decode_bmp, decode_jpeg,
    decode_png, decode_tiff,
};
pub use trend_video::SeekAccuracy;
use trend_video::{Container, DecodeLimits as VideoLimits, VideoDecoder, VideoError};

mod detection;

pub use detection::{DetectionEvidence, MediaCategory, MediaDetection, MediaFormat, detect};

const DETECTION_BYTES: usize = 4 * 1024;

/// Whether a source is a still picture, an animation or a video.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaKind {
    /// A still picture.
    Image,
    /// A picture that moves: a GIF or an animated WebP.
    Animation,
    /// A video.
    Video,
}

/// What this build can do with a format: recognise it, decode it, animate it, and so on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AdapterCapabilities {
    /// The format can be recognised.
    pub can_detect: bool,
    /// The format can be decoded.
    pub can_decode: bool,
    /// Its frames can be rendered.
    pub can_render: bool,
    /// A still frame can be taken from it for a thumbnail.
    pub can_thumbnail: bool,
    /// It is an animation that can be played.
    pub can_animate: bool,
    /// Its size and length can be read.
    pub can_extract_metadata: bool,
    /// It is a video, decoded as it plays and never held whole in memory.
    pub can_stream: bool,
}

impl AdapterCapabilities {
    /// What this build can do with `format`, given the features it was built with.
    pub fn for_format(format: MediaFormat) -> Self {
        let decoded = match format {
            MediaFormat::Png
            | MediaFormat::Jpeg
            | MediaFormat::Gif
            | MediaFormat::Bmp
            | MediaFormat::Tiff => true,
            MediaFormat::WebP => cfg!(feature = "webp"),
            MediaFormat::Mp4 => video_supported(Container::Mp4),
            MediaFormat::Mkv => video_supported(Container::Mkv),
            MediaFormat::Avi => video_supported(Container::Avi),
            MediaFormat::Mov => video_supported(Container::Mov),
            MediaFormat::WebM => video_supported(Container::WebM),
            _ => false,
        };
        let animation = decoded && matches!(format, MediaFormat::Gif | MediaFormat::WebP);
        let stream = decoded
            && matches!(
                format,
                MediaFormat::Mp4
                    | MediaFormat::Mkv
                    | MediaFormat::Avi
                    | MediaFormat::Mov
                    | MediaFormat::WebM
            );
        Self {
            can_detect: format != MediaFormat::Unknown,
            can_decode: decoded,
            can_render: decoded,
            can_thumbnail: decoded,
            can_animate: animation,
            can_extract_metadata: decoded,
            can_stream: stream,
        }
    }
}

/// What is known about an opened source: its kind, size, length and frame rate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MediaInfo {
    /// Whether it is a picture, an animation or a video.
    pub kind: MediaKind,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// How long it lasts; `None` for a still picture.
    pub duration: Option<Duration>,
    /// The frame rate the file states, as frames over seconds, when it states one.
    pub nominal_frame_rate: Option<(u32, u32)>,
    /// Whether the file has a sound track. Sound is not decoded.
    pub audio_present: bool,
    /// How exact seeking is; `None` when the source is not a video.
    pub seek_accuracy: Option<SeekAccuracy>,
}

/// A frame with its timing: the time that was asked for, the time the frame belongs to, and how
/// long it lasts.
#[derive(Clone, Copy, Debug)]
pub struct MediaFrame<'a> {
    /// The frame's pixels.
    pub view: PixelFrameView<'a>,
    /// The time that was asked for.
    pub requested_timestamp: Duration,
    /// The time the frame belongs to.
    pub presentation_timestamp: Duration,
    /// How long the frame is shown; `None` for a still picture.
    pub duration: Option<Duration>,
}

/// What a seek did: the time asked for, the first frame after it, and how exact it was.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SeekResult {
    /// The time that was asked for.
    pub requested_timestamp: Duration,
    /// The time of the frame the seek landed on, when there is one.
    pub first_frame_timestamp: Option<Duration>,
    /// How exact the seek was; `None` when the source is not a video.
    pub accuracy: Option<SeekAccuracy>,
}

/// Decoding limits for pictures, animations and video together.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MediaLimits {
    /// Limits for still pictures.
    pub image: ImageLimits,
    /// Limits for animations.
    pub animation: AnimationLimits,
    /// Limits for video.
    pub video: VideoLimits,
}

/// Why a source could not be opened, decoded or played.
#[derive(Debug)]
pub enum MediaError {
    /// The file could not be read.
    Io(std::io::Error),
    /// A still picture could not be decoded.
    Image(ImageError),
    /// An animation could not be decoded.
    Animation(AnimationError),
    /// A video could not be opened or decoded.
    Video(VideoError),
    /// Decoded pixels do not add up to a frame; the error inside says how.
    Frame(FrameError),
    /// The file's extension is not one this crate opens.
    UnsupportedExtension(String),
    /// The format was recognised, but this build has no decoder for it.
    UnsupportedFormat(MediaFormat),
    /// Playback was asked of a still picture, which has no timeline.
    StaticSource,
    /// The range to play is empty or starts past the end of the source.
    InvalidRange,
}

impl fmt::Display for MediaError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(formatter),
            Self::Image(error) => error.fmt(formatter),
            Self::Animation(error) => error.fmt(formatter),
            Self::Video(error) => error.fmt(formatter),
            Self::Frame(error) => error.fmt(formatter),
            Self::UnsupportedExtension(extension) => {
                write!(formatter, "unsupported media extension: {extension}")
            }
            Self::UnsupportedFormat(format) => {
                write!(
                    formatter,
                    "detected media format has no enabled decoder: {format:?}"
                )
            }
            Self::StaticSource => formatter.write_str("static media has no playback timeline"),
            Self::InvalidRange => {
                formatter.write_str("preview range is empty or outside the media")
            }
        }
    }
}

impl std::error::Error for MediaError {}

impl From<std::io::Error> for MediaError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<ImageError> for MediaError {
    fn from(value: ImageError) -> Self {
        Self::Image(value)
    }
}

impl From<AnimationError> for MediaError {
    fn from(value: AnimationError) -> Self {
        Self::Animation(value)
    }
}

impl From<VideoError> for MediaError {
    fn from(value: VideoError) -> Self {
        Self::Video(value)
    }
}

impl From<FrameError> for MediaError {
    fn from(value: FrameError) -> Self {
        Self::Frame(value)
    }
}

enum DecodedMedia {
    Image(DecodedImage),
    StreamingAnimation(Box<AnimationDecoder>),
    #[cfg(feature = "webp")]
    StreamingWebP(Box<WebPAnimationDecoder>),
    Video {
        decoder: Box<VideoDecoder>,
        last_target: Option<Duration>,
    },
}

/// A picture, animation or video opened from a file, behind one interface.
pub struct MediaSource {
    media: DecodedMedia,
    info: MediaInfo,
}

impl MediaSource {
    /// Opens a file, working out its format from its contents. Pictures are decoded at once; animations and videos are decoded as frames are asked for.
    pub fn open(path: &Path, limits: MediaLimits) -> Result<Self, MediaError> {
        let detection = Self::detect(path, None)?;
        match detection.format {
            MediaFormat::Png => Self::from_image(decode_png(&fs::read(path)?, limits.image)?),
            MediaFormat::Jpeg => Self::from_image(decode_jpeg(&fs::read(path)?, limits.image)?),
            MediaFormat::Bmp => Self::from_image(decode_bmp(&fs::read(path)?, limits.image)?),
            MediaFormat::Tiff => Self::from_image(decode_tiff(&fs::read(path)?, limits.image)?),
            MediaFormat::Gif => Self::from_streaming_animation(decode_gif_streaming(
                &fs::read(path)?,
                limits.animation,
                Duration::ZERO,
            )?),
            #[cfg(feature = "webp")]
            MediaFormat::WebP => {
                let bytes = fs::read(path)?;
                match decode_static_webp(&bytes, limits.image) {
                    Ok(image) => Self::from_image(image),
                    Err(ImageError::UnsupportedAnimation) => Self::from_streaming_webp(
                        decode_webp_streaming(&bytes, limits.animation, Duration::ZERO)?,
                    ),
                    Err(error) => Err(error.into()),
                }
            }
            MediaFormat::Mp4
            | MediaFormat::Mkv
            | MediaFormat::Avi
            | MediaFormat::Mov
            | MediaFormat::WebM => {
                let container = container_for_format(detection.format).expect("video format");
                if !video_container_enabled(container) {
                    return Err(MediaError::UnsupportedFormat(detection.format));
                }
                if !VideoDecoder::capabilities().supports_container(container) {
                    return Err(VideoError::UnsupportedContainer { container }.into());
                }
                Self::from_video(VideoDecoder::open(path, limits.video)?)
            }
            _ => Err(MediaError::UnsupportedFormat(detection.format)),
        }
    }

    /// Works out what a file is from its first bytes, then `mime` if given, then its extension.
    pub fn detect(path: &Path, mime: Option<&str>) -> Result<MediaDetection, MediaError> {
        let mut file = File::open(path)?;
        let mut bytes = [0_u8; DETECTION_BYTES];
        let length = file.read(&mut bytes)?;
        Ok(detect(path, mime, &bytes[..length]))
    }

    /// What this build can do with the file at `path`.
    pub fn capabilities(
        path: &Path,
        mime: Option<&str>,
    ) -> Result<AdapterCapabilities, MediaError> {
        Ok(AdapterCapabilities::for_format(
            Self::detect(path, mime)?.format,
        ))
    }

    /// The source's kind, size, length and frame rate.
    pub const fn info(&self) -> MediaInfo {
        self.info
    }

    /// A frame that stands for the whole source: its first.
    pub fn representative_frame(&mut self) -> Result<Option<PixelFrameView<'_>>, MediaError> {
        self.frame_at(Duration::ZERO)
    }

    /// The frame to show at `media_time`. `None` when a video has no frame left.
    pub fn frame_at(
        &mut self,
        media_time: Duration,
    ) -> Result<Option<PixelFrameView<'_>>, MediaError> {
        Ok(self
            .frame_at_with_timing(media_time)?
            .map(|frame| frame.view))
    }

    /// As [`MediaSource::frame_at`], with the time the frame belongs to and how long it lasts.
    pub fn frame_at_with_timing(
        &mut self,
        media_time: Duration,
    ) -> Result<Option<MediaFrame<'_>>, MediaError> {
        match &mut self.media {
            DecodedMedia::Image(image) => {
                let view = image.view(Duration::ZERO)?;
                Ok(Some(MediaFrame {
                    view,
                    requested_timestamp: media_time,
                    presentation_timestamp: view.timestamp(),
                    duration: None,
                }))
            }
            DecodedMedia::StreamingAnimation(animation) => {
                let position = animation.position(media_time);
                let duration = animation.frame_duration(position.frame_index)?;
                let view = animation.frame_at(position.frame_index)?;
                Ok(Some(MediaFrame {
                    view,
                    requested_timestamp: media_time,
                    presentation_timestamp: view.timestamp(),
                    duration: Some(duration),
                }))
            }
            #[cfg(feature = "webp")]
            DecodedMedia::StreamingWebP(animation) => {
                let position = animation.position(media_time);
                let duration = animation.frame_duration(position.frame_index)?;
                let view = animation.frame_at(position.frame_index)?;
                Ok(Some(MediaFrame {
                    view,
                    requested_timestamp: media_time,
                    presentation_timestamp: view.timestamp(),
                    duration: Some(duration),
                }))
            }
            DecodedMedia::Video {
                decoder,
                last_target,
            } => {
                if last_target.is_some_and(|previous| media_time < previous) {
                    decoder.seek(media_time)?;
                }
                let frame = decoder.frame_for_time(media_time)?;
                *last_target = Some(media_time);
                match frame {
                    Some(frame) => {
                        let duration = frame.duration();
                        let view = frame.view()?;
                        Ok(Some(MediaFrame {
                            view,
                            requested_timestamp: media_time,
                            presentation_timestamp: view.timestamp(),
                            duration: Some(duration),
                        }))
                    }
                    None => Ok(None),
                }
            }
        }
    }

    /// Moves a video to `media_time`. Pictures and animations need no seek, and this does nothing for them.
    pub fn seek(&mut self, media_time: Duration) -> Result<(), MediaError> {
        self.seek_with_timing(media_time).map(|_| ())
    }

    /// As [`MediaSource::seek`], reporting the frame the seek landed on.
    pub fn seek_with_timing(&mut self, media_time: Duration) -> Result<SeekResult, MediaError> {
        let mut first_frame_timestamp = None;
        if let DecodedMedia::Video {
            decoder,
            last_target,
        } = &mut self.media
        {
            decoder.seek(media_time)?;
            *last_target = Some(media_time);
            first_frame_timestamp = decoder.seek_frame_timestamp();
        } else if let DecodedMedia::StreamingAnimation(animation) = &self.media {
            let position = animation.position(media_time);
            first_frame_timestamp = Some(animation.frame_timestamp(position.frame_index)?);
        }
        #[cfg(feature = "webp")]
        if let DecodedMedia::StreamingWebP(animation) = &self.media {
            let position = animation.position(media_time);
            first_frame_timestamp = Some(animation.frame_timestamp(position.frame_index)?);
        }
        if matches!(self.media, DecodedMedia::Image(_)) {
            first_frame_timestamp = Some(Duration::ZERO);
        }
        Ok(SeekResult {
            requested_timestamp: media_time,
            first_frame_timestamp,
            accuracy: self.info.seek_accuracy,
        })
    }

    /// The bytes held for decoded pixels.
    pub fn retained_bytes(&self) -> usize {
        match &self.media {
            DecodedMedia::Image(image) => image.pixels().len(),
            DecodedMedia::StreamingAnimation(animation) => animation.retained_bytes(),
            #[cfg(feature = "webp")]
            DecodedMedia::StreamingWebP(animation) => animation.retained_bytes(),
            DecodedMedia::Video { decoder, .. } => decoder.retained_bytes(),
        }
    }

    /// How many frames have been decoded: for a video, the count so far; for an animation, its number of frames; for a picture, 1.
    pub fn decoded_frames(&self) -> u64 {
        match &self.media {
            DecodedMedia::Image(_) => 1,
            DecodedMedia::StreamingAnimation(animation) => animation.frame_count() as u64,
            #[cfg(feature = "webp")]
            DecodedMedia::StreamingWebP(animation) => animation.frame_count() as u64,
            DecodedMedia::Video { decoder, .. } => decoder.decoded_frames(),
        }
    }

    /// How many video frames were skipped because playback had moved past them. Always 0 for pictures and animations.
    pub fn dropped_frames(&self) -> u64 {
        match &self.media {
            DecodedMedia::Video { decoder, .. } => decoder.dropped_frames(),
            DecodedMedia::Image(_) | DecodedMedia::StreamingAnimation(_) => 0,
            #[cfg(feature = "webp")]
            DecodedMedia::StreamingWebP(_) => 0,
        }
    }

    /// How many video frames were decoded and thrown away while seeking. Always 0 for pictures and animations.
    pub fn seek_discarded_frames(&self) -> u64 {
        match &self.media {
            DecodedMedia::Video { decoder, .. } => decoder.seek_discarded_frames(),
            DecodedMedia::Image(_) | DecodedMedia::StreamingAnimation(_) => 0,
            #[cfg(feature = "webp")]
            DecodedMedia::StreamingWebP(_) => 0,
        }
    }

    /// How many frames' worth of pixels are held at the moment.
    pub fn buffered_frames(&self) -> usize {
        match &self.media {
            DecodedMedia::Image(_) => 1,
            DecodedMedia::StreamingAnimation(animation) => animation.buffered_frames(),
            #[cfg(feature = "webp")]
            DecodedMedia::StreamingWebP(animation) => animation.buffered_frames(),
            DecodedMedia::Video { decoder, .. } => decoder.buffered_frames(),
        }
    }

    fn from_image(image: DecodedImage) -> Result<Self, MediaError> {
        let info = MediaInfo {
            kind: MediaKind::Image,
            width: image.width(),
            height: image.height(),
            duration: None,
            nominal_frame_rate: None,
            audio_present: false,
            seek_accuracy: None,
        };
        Ok(Self {
            media: DecodedMedia::Image(image),
            info,
        })
    }

    fn from_streaming_animation(animation: AnimationDecoder) -> Result<Self, MediaError> {
        let info = MediaInfo {
            kind: MediaKind::Animation,
            width: animation.width(),
            height: animation.height(),
            duration: Some(animation.duration()),
            nominal_frame_rate: None,
            audio_present: false,
            seek_accuracy: None,
        };
        Ok(Self {
            media: DecodedMedia::StreamingAnimation(Box::new(animation)),
            info,
        })
    }

    #[cfg(feature = "webp")]
    fn from_streaming_webp(animation: WebPAnimationDecoder) -> Result<Self, MediaError> {
        let info = MediaInfo {
            kind: MediaKind::Animation,
            width: animation.width(),
            height: animation.height(),
            duration: Some(animation.duration()),
            nominal_frame_rate: None,
            audio_present: false,
            seek_accuracy: None,
        };
        Ok(Self {
            media: DecodedMedia::StreamingWebP(Box::new(animation)),
            info,
        })
    }

    fn from_video(decoder: VideoDecoder) -> Result<Self, MediaError> {
        let info = MediaInfo {
            kind: MediaKind::Video,
            width: decoder.info().width,
            height: decoder.info().height,
            duration: Some(decoder.info().duration),
            nominal_frame_rate: decoder.info().nominal_frame_rate,
            audio_present: decoder.info().audio_present,
            seek_accuracy: Some(decoder.info().seek_accuracy),
        };
        Ok(Self {
            media: DecodedMedia::Video {
                decoder: Box::new(decoder),
                last_target: None,
            },
            info,
        })
    }
}

/// The part of a source to play: where it starts, how long it runs, and whether it loops.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PreviewRange {
    /// Where in the source playback begins.
    pub start: Duration,
    /// How long to play from there. It is cut short at the end of the source.
    pub duration: Duration,
    /// Whether playback goes back to `start` on reaching the end of the range.
    pub looping: bool,
}

/// Where a [`PreviewSession`] is in its life.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SessionState {
    /// Not started, or stopped.
    Stopped,
    /// Playing.
    Playing,
    /// Paused.
    Paused,
    /// It played to the end of its range and is not looping.
    Completed,
    /// It was cancelled.
    Cancelled,
}

/// Plays a [`MediaSource`] against a clock you supply: start, pause, resume, seek and stop.
/// It has no timer or thread of its own.
pub struct PreviewSession {
    source: MediaSource,
    clock: PlaybackClock,
    range: Option<PreviewRange>,
    state: SessionState,
}

impl PreviewSession {
    /// A stopped session over `source`. `wall_now` is the current time on your own clock.
    pub fn new(source: MediaSource, wall_now: Duration) -> Self {
        Self {
            source,
            clock: PlaybackClock::new(wall_now),
            range: None,
            state: SessionState::Stopped,
        }
    }

    /// The source being played.
    pub const fn source(&self) -> &MediaSource {
        &self.source
    }

    /// Where the session is in its life.
    pub const fn state(&self) -> SessionState {
        self.state
    }

    /// The source's kind, size, length and frame rate.
    pub const fn info(&self) -> MediaInfo {
        self.source.info()
    }

    /// The source's first frame.
    pub fn representative_frame(&mut self) -> Result<Option<PixelFrameView<'_>>, MediaError> {
        self.source.representative_frame()
    }

    /// The frame at `media_time` in the source, whatever the session is doing.
    pub fn frame_at_media_time(
        &mut self,
        media_time: Duration,
    ) -> Result<Option<MediaFrame<'_>>, MediaError> {
        self.source.frame_at_with_timing(media_time)
    }

    /// Moves the source to `media_time`, without changing the session's clock or range.
    pub fn seek_media_time(&mut self, media_time: Duration) -> Result<SeekResult, MediaError> {
        self.source.seek_with_timing(media_time)
    }

    /// Starts playing `range` from its beginning. Fails for a still picture and for a range that is empty or starts past the end.
    pub fn start(&mut self, range: PreviewRange, wall_now: Duration) -> Result<(), MediaError> {
        let source_duration = self.source.info.duration.ok_or(MediaError::StaticSource)?;
        if range.duration.is_zero() || range.start >= source_duration {
            return Err(MediaError::InvalidRange);
        }
        let duration = range.duration.min(source_duration - range.start);
        self.range = Some(PreviewRange { duration, ..range });
        self.clock.seek(Duration::ZERO, wall_now);
        self.clock.play(wall_now);
        self.source.seek(range.start)?;
        self.state = SessionState::Playing;
        Ok(())
    }

    /// The frame due at `wall_now`. `None` when the session is not playing or paused, or once it has reached the end of a range that does not loop.
    pub fn frame_for_time(
        &mut self,
        wall_now: Duration,
    ) -> Result<Option<PixelFrameView<'_>>, MediaError> {
        if matches!(
            self.state,
            SessionState::Stopped | SessionState::Completed | SessionState::Cancelled
        ) {
            return Ok(None);
        }
        let range = self.range.ok_or(MediaError::InvalidRange)?;
        let elapsed = self.clock.media_time(wall_now);
        if !range.looping && elapsed >= range.duration {
            self.state = SessionState::Completed;
            return Ok(None);
        }
        let offset = if range.looping {
            duration_from_nanos(elapsed.as_nanos() % range.duration.as_nanos())
        } else {
            elapsed
        };
        self.source.frame_at(range.start.saturating_add(offset))
    }

    /// Pauses playback, if it is playing.
    pub fn pause(&mut self, wall_now: Duration) {
        if self.state == SessionState::Playing {
            self.clock.pause(wall_now);
            self.state = SessionState::Paused;
        }
    }

    /// Resumes playback, if it is paused.
    pub fn resume(&mut self, wall_now: Duration) {
        if self.state == SessionState::Paused {
            self.clock.play(wall_now);
            self.state = SessionState::Playing;
        }
    }

    /// Moves playback to `offset` from the start of the range.
    pub fn seek(&mut self, offset: Duration, wall_now: Duration) -> Result<(), MediaError> {
        let range = self.range.ok_or(MediaError::InvalidRange)?;
        if offset >= range.duration {
            return Err(MediaError::InvalidRange);
        }
        self.clock.seek(offset, wall_now);
        self.source.seek(range.start.saturating_add(offset))?;
        Ok(())
    }

    /// Plays the range again from its beginning.
    pub fn restart(&mut self, wall_now: Duration) -> Result<(), MediaError> {
        let range = self.range.ok_or(MediaError::InvalidRange)?;
        self.start(range, wall_now)
    }

    /// Stops playback; no more frames are returned until it is started again.
    pub fn stop(&mut self) {
        self.state = SessionState::Stopped;
    }

    /// Marks the session as cancelled; no more frames are returned until it is started again.
    pub fn cancel(&mut self) {
        self.state = SessionState::Cancelled;
    }

    /// Ends the session and gives the source back.
    pub fn into_source(self) -> MediaSource {
        self.source
    }
}

fn duration_from_nanos(value: u128) -> Duration {
    Duration::new(
        u64::try_from(value / 1_000_000_000).unwrap_or(u64::MAX),
        (value % 1_000_000_000) as u32,
    )
}

fn video_container_enabled(container: Container) -> bool {
    match container {
        Container::Mp4 => true,
        Container::WebM => cfg!(feature = "webm"),
        Container::Mkv => cfg!(feature = "mkv"),
        Container::Avi => cfg!(feature = "avi"),
        Container::Mov => cfg!(feature = "mov"),
    }
}

fn container_for_format(format: MediaFormat) -> Option<Container> {
    match format {
        MediaFormat::Mp4 => Some(Container::Mp4),
        MediaFormat::Mkv => Some(Container::Mkv),
        MediaFormat::Avi => Some(Container::Avi),
        MediaFormat::Mov => Some(Container::Mov),
        MediaFormat::WebM => Some(Container::WebM),
        _ => None,
    }
}

fn video_supported(container: Container) -> bool {
    video_container_enabled(container) && VideoDecoder::capabilities().supports_container(container)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    use trend::{CellFrame, FitMode, RenderRequest, Renderer, Viewport};

    fn fixture(name: &str) -> std::path::PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join("tests/fixtures/media")
            .join(name)
    }

    #[test]
    fn content_signature_overrides_a_wrong_extension_when_opening() {
        let suffix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("trend-mislabeled-{suffix}.jpg"));
        fs::copy(fixture("ColorTest.png"), &path).unwrap();

        let source = MediaSource::open(&path, MediaLimits::default()).unwrap();
        fs::remove_file(path).unwrap();
        assert_eq!(source.info().kind, MediaKind::Image);
        assert_eq!((source.info().width, source.info().height), (258, 200));
    }

    #[test]
    fn detection_and_decode_capabilities_are_reported_separately() {
        let detected = detect(Path::new("picture.svg"), Some("image/svg+xml"), b"<svg/>");
        let capabilities = AdapterCapabilities::for_format(detected.format);
        assert!(capabilities.can_detect);
        assert!(!capabilities.can_decode);
        assert!(!capabilities.can_render);
        assert!(!capabilities.can_thumbnail);
    }

    #[cfg(feature = "webp")]
    #[test]
    fn opens_static_and_animated_webp_through_unified_media_api() {
        let mut image =
            MediaSource::open(&fixture("webp/WebPAlpha.webp"), MediaLimits::default()).unwrap();
        assert_eq!(image.info().kind, MediaKind::Image);
        assert!(image.representative_frame().unwrap().is_some());

        let mut animation = MediaSource::open(
            &fixture("webp/WebPAnimatedRejected.webp"),
            MediaLimits::default(),
        )
        .unwrap();
        assert_eq!(animation.info().kind, MediaKind::Animation);
        assert_eq!(animation.buffered_frames(), 1);
        let frame = animation
            .frame_at_with_timing(Duration::from_millis(1))
            .unwrap()
            .unwrap();
        assert_eq!(frame.requested_timestamp, Duration::from_millis(1));
        assert!(frame.duration.is_some_and(|duration| !duration.is_zero()));
    }

    #[cfg(any(
        all(windows, feature = "webm"),
        all(target_os = "linux", feature = "linux-webm")
    ))]
    #[test]
    fn opens_and_renders_webm_with_existing_media_timing_api() {
        let mut source =
            MediaSource::open(&fixture("webm/vp8-normal.webm"), MediaLimits::default()).unwrap();
        assert_eq!(source.info().kind, MediaKind::Video);
        let requested = Duration::from_millis(100);
        let frame = source.frame_at_with_timing(requested).unwrap().unwrap();
        assert_eq!(frame.requested_timestamp, requested);
        assert_eq!(frame.presentation_timestamp, frame.view.timestamp());
        assert!(frame.duration.is_some_and(|duration| !duration.is_zero()));

        let mut cells = CellFrame::default();
        Renderer::new()
            .render_into(
                frame.view,
                RenderRequest {
                    viewport: Viewport {
                        width: 20,
                        height: 10,
                    },
                    fit: FitMode::Contain,
                    generation: 1,
                },
                &mut cells,
            )
            .unwrap();
        assert!(cells.cells().iter().any(|cell| cell.glyph != ' ' as u32));
    }

    #[cfg(any(
        all(windows, feature = "mkv"),
        all(target_os = "linux", feature = "linux-mkv")
    ))]
    #[test]
    fn opens_and_renders_mkv_with_existing_media_timing_api() {
        let mut source =
            MediaSource::open(&fixture("mkv/vp9-large.mkv"), MediaLimits::default()).unwrap();
        assert_eq!(source.info().kind, MediaKind::Video);
        let requested = Duration::from_millis(100);
        let frame = source.frame_at_with_timing(requested).unwrap().unwrap();
        assert_eq!(frame.requested_timestamp, requested);
        assert_eq!(frame.presentation_timestamp, frame.view.timestamp());
        assert!(frame.duration.is_some_and(|duration| !duration.is_zero()));

        let mut cells = CellFrame::default();
        Renderer::new()
            .render_into(
                frame.view,
                RenderRequest {
                    viewport: Viewport {
                        width: 20,
                        height: 10,
                    },
                    fit: FitMode::Contain,
                    generation: 1,
                },
                &mut cells,
            )
            .unwrap();
        assert!(cells.cells().iter().any(|cell| cell.glyph != ' ' as u32));
    }

    #[cfg(all(target_os = "linux", feature = "linux-h264"))]
    #[test]
    fn opens_and_renders_h264_mkv_with_existing_media_timing_api() {
        let mut source = MediaSource::open(
            &fixture("mkv/h264-linux-normal.mkv"),
            MediaLimits::default(),
        )
        .unwrap();
        assert_eq!(source.info().kind, MediaKind::Video);
        assert_eq!((source.info().width, source.info().height), (320, 192));

        let requested = Duration::from_millis(250);
        let frame = source.frame_at_with_timing(requested).unwrap().unwrap();
        assert_eq!(frame.requested_timestamp, requested);
        assert_eq!(frame.presentation_timestamp, frame.view.timestamp());
        assert!(frame.duration.is_some_and(|duration| !duration.is_zero()));

        let mut cells = CellFrame::default();
        Renderer::new()
            .render_into(
                frame.view,
                RenderRequest {
                    viewport: Viewport {
                        width: 20,
                        height: 10,
                    },
                    fit: FitMode::Contain,
                    generation: 1,
                },
                &mut cells,
            )
            .unwrap();
        assert!(cells.cells().iter().any(|cell| cell.glyph != ' ' as u32));
    }

    #[cfg(all(windows, feature = "avi"))]
    #[test]
    fn opens_and_renders_avi_with_existing_media_timing_api() {
        let mut source =
            MediaSource::open(&fixture("avi/mjpeg-normal.avi"), MediaLimits::default()).unwrap();
        assert_eq!(source.info().kind, MediaKind::Video);
        assert_eq!((source.info().width, source.info().height), (320, 180));

        let requested = Duration::from_millis(250);
        let frame = source.frame_at_with_timing(requested).unwrap().unwrap();
        assert_eq!(frame.requested_timestamp, requested);
        assert_eq!(frame.presentation_timestamp, frame.view.timestamp());
        assert!(frame.duration.is_some_and(|duration| !duration.is_zero()));

        let mut cells = CellFrame::default();
        Renderer::new()
            .render_into(
                frame.view,
                RenderRequest {
                    viewport: Viewport {
                        width: 20,
                        height: 10,
                    },
                    fit: FitMode::Contain,
                    generation: 1,
                },
                &mut cells,
            )
            .unwrap();
        assert!(cells.cells().iter().any(|cell| cell.glyph != ' ' as u32));
    }

    #[cfg(all(windows, feature = "mov"))]
    #[test]
    fn opens_and_renders_mov_with_existing_media_timing_api() {
        let mut source =
            MediaSource::open(&fixture("mov/h264-normal.mov"), MediaLimits::default()).unwrap();
        assert_eq!(source.info().kind, MediaKind::Video);
        assert_eq!((source.info().width, source.info().height), (320, 192));

        let requested = Duration::from_millis(250);
        let frame = source.frame_at_with_timing(requested).unwrap().unwrap();
        assert_eq!(frame.requested_timestamp, requested);
        assert_eq!(frame.presentation_timestamp, frame.view.timestamp());
        assert!(frame.duration.is_some_and(|duration| !duration.is_zero()));

        let mut cells = CellFrame::default();
        Renderer::new()
            .render_into(
                frame.view,
                RenderRequest {
                    viewport: Viewport {
                        width: 20,
                        height: 10,
                    },
                    fit: FitMode::Contain,
                    generation: 1,
                },
                &mut cells,
            )
            .unwrap();
        assert!(cells.cells().iter().any(|cell| cell.glyph != ' ' as u32));
    }

    #[cfg(all(
        target_os = "linux",
        feature = "avi",
        any(feature = "linux-webm", feature = "linux-mkv", feature = "linux-h264")
    ))]
    #[test]
    fn reports_avi_as_unsupported_by_the_linux_backend() {
        let error = MediaSource::open(&fixture("avi/mjpeg-normal.avi"), MediaLimits::default())
            .err()
            .unwrap();
        assert!(matches!(
            error,
            MediaError::Video(VideoError::UnsupportedContainer {
                container: Container::Avi
            })
        ));
    }

    #[cfg(all(
        target_os = "linux",
        feature = "mov",
        any(feature = "linux-webm", feature = "linux-mkv", feature = "linux-h264")
    ))]
    #[test]
    fn reports_mov_as_unsupported_by_the_linux_backend() {
        let error = MediaSource::open(&fixture("mov/h264-normal.mov"), MediaLimits::default())
            .err()
            .unwrap();
        assert!(matches!(
            error,
            MediaError::Video(VideoError::UnsupportedContainer {
                container: Container::Mov
            })
        ));
    }

    #[test]
    fn representative_static_frame_is_borrowed_and_reused() {
        let mut source =
            MediaSource::open(&fixture("ColorTest.png"), MediaLimits::default()).unwrap();
        let first = source
            .representative_frame()
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();
        let second = source
            .representative_frame()
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();

        assert_eq!(first, second);
        assert_eq!(source.info.kind, MediaKind::Image);
    }

    #[test]
    fn representative_gif_frame_and_resize_reuse_decoded_storage() {
        let mut source =
            MediaSource::open(&fixture("ColorTest.gif"), MediaLimits::default()).unwrap();
        let retained = source.retained_bytes();
        let first = source
            .representative_frame()
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();
        let repeated = source
            .representative_frame()
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();
        assert_eq!(first, repeated);

        let renderer = Renderer::new();
        let mut cells = CellFrame::default();
        for (generation, viewport) in [(1, (20, 8)), (2, (80, 24)), (3, (40, 12))] {
            renderer
                .render_into(
                    source.representative_frame().unwrap().unwrap(),
                    RenderRequest {
                        viewport: Viewport {
                            width: viewport.0,
                            height: viewport.1,
                        },
                        fit: FitMode::Contain,
                        generation,
                    },
                    &mut cells,
                )
                .unwrap();
        }
        assert_eq!(source.retained_bytes(), retained);
        assert_eq!(
            source
                .representative_frame()
                .unwrap()
                .unwrap()
                .pixels()
                .as_ptr(),
            first
        );
    }

    #[test]
    fn gif_session_supports_pause_resume_seek_loop_completion_and_cancel() {
        let source = MediaSource::open(&fixture("ColorTest.gif"), MediaLimits::default()).unwrap();
        let mut session = PreviewSession::new(source, Duration::ZERO);
        session
            .start(
                PreviewRange {
                    start: Duration::ZERO,
                    duration: Duration::from_millis(100),
                    looping: true,
                },
                Duration::ZERO,
            )
            .unwrap();
        let looped = session
            .frame_for_time(Duration::from_millis(150))
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();
        session.restart(Duration::ZERO).unwrap();
        let direct = session
            .frame_for_time(Duration::from_millis(50))
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();
        assert_eq!(looped, direct);
        session.pause(Duration::from_millis(160));
        assert_eq!(session.state(), SessionState::Paused);
        let paused_at_anchor = session
            .frame_for_time(Duration::from_millis(160))
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();
        let paused = session
            .frame_for_time(Duration::from_secs(20))
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();
        assert_eq!(paused, paused_at_anchor);
        session.resume(Duration::from_millis(300));
        session
            .seek(Duration::from_millis(50), Duration::from_millis(310))
            .unwrap();
        session.restart(Duration::from_millis(320)).unwrap();
        session.stop();
        assert!(
            session
                .frame_for_time(Duration::from_secs(1))
                .unwrap()
                .is_none()
        );
        session.cancel();
        assert_eq!(session.state(), SessionState::Cancelled);
        assert!(
            session
                .frame_for_time(Duration::from_secs(2))
                .unwrap()
                .is_none()
        );

        session
            .start(
                PreviewRange {
                    start: Duration::ZERO,
                    duration: Duration::from_millis(50),
                    looping: false,
                },
                Duration::ZERO,
            )
            .unwrap();
        assert!(
            session
                .frame_for_time(Duration::from_millis(49))
                .unwrap()
                .is_some()
        );
        assert!(
            session
                .frame_for_time(Duration::from_millis(50))
                .unwrap()
                .is_none()
        );
        assert_eq!(session.state(), SessionState::Completed);
    }

    #[test]
    fn direct_media_time_reports_requested_and_actual_gif_frame_timing() {
        let source = MediaSource::open(&fixture("ColorTest.gif"), MediaLimits::default()).unwrap();
        let mut session = PreviewSession::new(source, Duration::ZERO);
        let requested = Duration::from_millis(55);

        let seek = session.seek_media_time(requested).unwrap();
        let frame = session.frame_at_media_time(requested).unwrap().unwrap();

        assert_eq!(seek.requested_timestamp, requested);
        assert_eq!(
            seek.first_frame_timestamp,
            Some(frame.presentation_timestamp)
        );
        assert_eq!(frame.requested_timestamp, requested);
        assert_eq!(frame.presentation_timestamp, frame.view.timestamp());
        assert!(frame.presentation_timestamp <= requested);
        assert!(frame.duration.is_some_and(|duration| !duration.is_zero()));
    }

    #[cfg(windows)]
    #[test]
    fn video_reuses_decoder_from_thumbnail_through_preview_and_full_range() {
        let source = MediaSource::open(&fixture("ColorTest.mp4"), MediaLimits::default()).unwrap();
        let mut session = PreviewSession::new(source, Duration::ZERO);
        let thumbnail = session
            .representative_frame()
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();
        let repeated_thumbnail = session
            .representative_frame()
            .unwrap()
            .unwrap()
            .pixels()
            .as_ptr();
        assert_eq!(thumbnail, repeated_thumbnail);
        session
            .start(
                PreviewRange {
                    start: Duration::ZERO,
                    duration: Duration::from_millis(200),
                    looping: true,
                },
                Duration::ZERO,
            )
            .unwrap();
        assert!(
            session
                .frame_for_time(Duration::from_millis(250))
                .unwrap()
                .is_some()
        );
        let decoded_after_preview = session.source().decoded_frames();
        let duration = session.source().info().duration.unwrap();
        session
            .start(
                PreviewRange {
                    start: Duration::ZERO,
                    duration,
                    looping: false,
                },
                Duration::from_secs(1),
            )
            .unwrap();
        assert!(
            session
                .frame_for_time(Duration::from_secs(1))
                .unwrap()
                .is_some()
        );

        assert!(session.source().decoded_frames() >= decoded_after_preview);
        assert!(session.source().buffered_frames() <= 2);
        assert!(
            session.source().retained_bytes() <= MediaLimits::default().video.max_decoded_bytes
        );
    }
}
