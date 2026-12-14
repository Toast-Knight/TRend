//! Video on Android, through the phone's own decoders: the Media NDK's extractor finds the
//! video track, and MediaCodec decodes it, on the phone's hardware when it can.
//!
//! The Media NDK is loaded when a video is first opened rather than linked, so a program built
//! with this backend still starts on a phone that lacks it, and simply gets an error there.
//!
//! Every phone's hardware decoder hands frames back in its own pixel layout. The common ones
//! (planar and semi-planar 4:2:0) are read here; anything more exotic, and there are some
//! truly creative ones out there, makes the backend switch to Android's own software decoder,
//! which always speaks plain planar 4:2:0.
//!
//! Set `TREND_VIDEO_DEBUG=1` to have it say on stderr which decoder it picked and what the
//! frames look like, and `TREND_ANDROID_DECODER=software` to skip the hardware decoder.

use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::fs::File;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use crate::{
    BackendCapabilities, Container, ContainerSupport, DecodeLimits, SeekAccuracy, VideoCodec,
    VideoError, VideoFrame, VideoInfo,
};

const CAPABILITIES: BackendCapabilities = BackendCapabilities::new(
    "Android MediaCodec",
    &[
        ContainerSupport::new(Container::Mp4, &[VideoCodec::H264, VideoCodec::Hevc]),
        ContainerSupport::new(
            Container::Mkv,
            &[
                VideoCodec::H264,
                VideoCodec::Hevc,
                VideoCodec::Vp8,
                VideoCodec::Vp9,
            ],
        ),
        ContainerSupport::new(Container::WebM, &[VideoCodec::Vp8, VideoCodec::Vp9]),
        ContainerSupport::new(Container::Mov, &[VideoCodec::H264, VideoCodec::Hevc]),
    ],
);

// Media NDK values, from <media/NdkMediaCodec.h> and <media/NdkMediaExtractor.h>.
const BUFFER_FLAG_END_OF_STREAM: u32 = 4;
const INFO_TRY_AGAIN_LATER: isize = -1;
const INFO_OUTPUT_FORMAT_CHANGED: isize = -2;
const INFO_OUTPUT_BUFFERS_CHANGED: isize = -3;
const SEEK_PREVIOUS_SYNC: c_int = 0;
// Colour formats from MediaCodecInfo.CodecCapabilities.
const COLOR_YUV420_PLANAR: i32 = 19;
const COLOR_YUV420_SEMI_PLANAR: i32 = 21;
const COLOR_YUV420_PACKED_SEMI_PLANAR: i32 = 39;
const COLOR_TI_YUV420_PACKED_SEMI_PLANAR: i32 = 0x7F00_0100;
// How long to wait for the decoder before deciding it is stuck.
const STALL_LIMIT: Duration = Duration::from_secs(5);
const DEQUEUE_TIMEOUT_US: i64 = 5_000;

#[repr(C)]
#[derive(Default)]
struct BufferInfo {
    offset: i32,
    size: i32,
    presentation_time_us: i64,
    flags: u32,
}

type Extractor = c_void;
type Format = c_void;
type Codec = c_void;

/// The Media NDK, looked up by name when first needed. The signatures are copied from the NDK
/// headers by hand, because the alternative was a dependency the size of a small moon.
struct MediaNdk {
    extractor_new: unsafe extern "C" fn() -> *mut Extractor,
    extractor_delete: unsafe extern "C" fn(*mut Extractor) -> c_int,
    extractor_set_data_source_fd: unsafe extern "C" fn(*mut Extractor, c_int, i64, i64) -> c_int,
    extractor_get_track_count: unsafe extern "C" fn(*mut Extractor) -> usize,
    extractor_get_track_format: unsafe extern "C" fn(*mut Extractor, usize) -> *mut Format,
    extractor_select_track: unsafe extern "C" fn(*mut Extractor, usize) -> c_int,
    extractor_read_sample_data: unsafe extern "C" fn(*mut Extractor, *mut u8, usize) -> isize,
    extractor_get_sample_time: unsafe extern "C" fn(*mut Extractor) -> i64,
    extractor_advance: unsafe extern "C" fn(*mut Extractor) -> bool,
    extractor_seek_to: unsafe extern "C" fn(*mut Extractor, i64, c_int) -> c_int,
    format_delete: unsafe extern "C" fn(*mut Format) -> c_int,
    format_to_string: unsafe extern "C" fn(*mut Format) -> *const c_char,
    format_get_int32: unsafe extern "C" fn(*mut Format, *const c_char, *mut i32) -> bool,
    format_get_int64: unsafe extern "C" fn(*mut Format, *const c_char, *mut i64) -> bool,
    format_get_string: unsafe extern "C" fn(*mut Format, *const c_char, *mut *const c_char) -> bool,
    codec_create_decoder_by_type: unsafe extern "C" fn(*const c_char) -> *mut Codec,
    codec_create_codec_by_name: unsafe extern "C" fn(*const c_char) -> *mut Codec,
    codec_delete: unsafe extern "C" fn(*mut Codec) -> c_int,
    codec_configure:
        unsafe extern "C" fn(*mut Codec, *const Format, *mut c_void, *mut c_void, u32) -> c_int,
    codec_start: unsafe extern "C" fn(*mut Codec) -> c_int,
    codec_stop: unsafe extern "C" fn(*mut Codec) -> c_int,
    codec_flush: unsafe extern "C" fn(*mut Codec) -> c_int,
    codec_get_input_buffer: unsafe extern "C" fn(*mut Codec, usize, *mut usize) -> *mut u8,
    codec_get_output_buffer: unsafe extern "C" fn(*mut Codec, usize, *mut usize) -> *mut u8,
    codec_dequeue_input_buffer: unsafe extern "C" fn(*mut Codec, i64) -> isize,
    codec_queue_input_buffer:
        unsafe extern "C" fn(*mut Codec, usize, i64, usize, u64, u32) -> c_int,
    codec_dequeue_output_buffer: unsafe extern "C" fn(*mut Codec, *mut BufferInfo, i64) -> isize,
    codec_get_output_format: unsafe extern "C" fn(*mut Codec) -> *mut Format,
    codec_release_output_buffer: unsafe extern "C" fn(*mut Codec, usize, bool) -> c_int,
    /// Android 9 and newer only, so optional: just for saying which decoder is in use.
    codec_get_name: Option<unsafe extern "C" fn(*mut Codec, *mut *mut c_char) -> c_int>,
    codec_release_name: Option<unsafe extern "C" fn(*mut Codec, *mut c_char)>,
}

unsafe extern "C" {
    fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

const RTLD_NOW: c_int = 2;

impl MediaNdk {
    fn get() -> Result<&'static Self, VideoError> {
        static NDK: OnceLock<Result<MediaNdk, String>> = OnceLock::new();
        NDK.get_or_init(Self::load)
            .as_ref()
            .map_err(|message| VideoError::Platform(message.clone()))
    }

    fn load() -> Result<Self, String> {
        // SAFETY: dlopen with a valid, NUL-terminated name; the handle is never closed, so the
        // function pointers below stay valid for the life of the program.
        let handle = unsafe { dlopen(c"libmediandk.so".as_ptr(), RTLD_NOW) };
        if handle.is_null() {
            return Err("this device has no Media NDK (libmediandk.so)".into());
        }
        macro_rules! symbol {
            ($name:literal) => {{
                // SAFETY: the name is NUL-terminated, and the pointer is only turned into the
                // function type the NDK header gives for that name.
                let pointer = unsafe { dlsym(handle, concat!($name, "\0").as_ptr().cast()) };
                if pointer.is_null() {
                    return Err(format!("this Android version lacks {}", $name));
                }
                // SAFETY: as above.
                #[allow(clippy::missing_transmute_annotations)]
                let function = unsafe { std::mem::transmute::<*mut c_void, _>(pointer) };
                function
            }};
        }
        Ok(Self {
            extractor_new: symbol!("AMediaExtractor_new"),
            extractor_delete: symbol!("AMediaExtractor_delete"),
            extractor_set_data_source_fd: symbol!("AMediaExtractor_setDataSourceFd"),
            extractor_get_track_count: symbol!("AMediaExtractor_getTrackCount"),
            extractor_get_track_format: symbol!("AMediaExtractor_getTrackFormat"),
            extractor_select_track: symbol!("AMediaExtractor_selectTrack"),
            extractor_read_sample_data: symbol!("AMediaExtractor_readSampleData"),
            extractor_get_sample_time: symbol!("AMediaExtractor_getSampleTime"),
            extractor_advance: symbol!("AMediaExtractor_advance"),
            extractor_seek_to: symbol!("AMediaExtractor_seekTo"),
            format_delete: symbol!("AMediaFormat_delete"),
            format_to_string: symbol!("AMediaFormat_toString"),
            format_get_int32: symbol!("AMediaFormat_getInt32"),
            format_get_int64: symbol!("AMediaFormat_getInt64"),
            format_get_string: symbol!("AMediaFormat_getString"),
            codec_create_decoder_by_type: symbol!("AMediaCodec_createDecoderByType"),
            codec_create_codec_by_name: symbol!("AMediaCodec_createCodecByName"),
            codec_delete: symbol!("AMediaCodec_delete"),
            codec_configure: symbol!("AMediaCodec_configure"),
            codec_start: symbol!("AMediaCodec_start"),
            codec_stop: symbol!("AMediaCodec_stop"),
            codec_flush: symbol!("AMediaCodec_flush"),
            codec_get_input_buffer: symbol!("AMediaCodec_getInputBuffer"),
            codec_get_output_buffer: symbol!("AMediaCodec_getOutputBuffer"),
            codec_dequeue_input_buffer: symbol!("AMediaCodec_dequeueInputBuffer"),
            codec_queue_input_buffer: symbol!("AMediaCodec_queueInputBuffer"),
            codec_dequeue_output_buffer: symbol!("AMediaCodec_dequeueOutputBuffer"),
            codec_get_output_format: symbol!("AMediaCodec_getOutputFormat"),
            codec_release_output_buffer: symbol!("AMediaCodec_releaseOutputBuffer"),
            // SAFETY: as for `symbol!`, except that a missing name is allowed.
            codec_get_name: unsafe { optional(handle, c"AMediaCodec_getName") },
            // SAFETY: as above.
            codec_release_name: unsafe { optional(handle, c"AMediaCodec_releaseName") },
        })
    }

    /// The decoder's own name, such as `c2.android.avc.decoder`, where Android says.
    fn codec_name(&self, codec: *mut Codec) -> Option<String> {
        let (get, release) = (self.codec_get_name?, self.codec_release_name?);
        let mut name: *mut c_char = std::ptr::null_mut();
        // SAFETY: a live codec; the name is copied and then handed back to the NDK.
        if unsafe { get(codec, &mut name) } != 0 || name.is_null() {
            return None;
        }
        let text = unsafe { CStr::from_ptr(name) }
            .to_string_lossy()
            .into_owned();
        unsafe { release(codec, name) };
        Some(text)
    }
}

/// Looks up `name`, as a function of type `T`, if it is there.
///
/// # Safety
///
/// `handle` must come from `dlopen`, and `T` must be the function type the NDK gives `name`.
unsafe fn optional<T>(handle: *mut c_void, name: &CStr) -> Option<T> {
    // SAFETY: the caller's promise.
    let pointer = unsafe { dlsym(handle, name.as_ptr()) };
    (!pointer.is_null()).then(|| unsafe { std::mem::transmute_copy::<*mut c_void, T>(&pointer) })
}

/// An `AMediaFormat` that is deleted when dropped.
struct OwnedFormat {
    ndk: &'static MediaNdk,
    raw: *mut Format,
}

impl OwnedFormat {
    fn int32(&self, key: &CStr) -> Option<i32> {
        let mut value = 0;
        // SAFETY: `raw` is a live format and `key` is NUL-terminated.
        unsafe { (self.ndk.format_get_int32)(self.raw, key.as_ptr(), &mut value) }.then_some(value)
    }

    fn int64(&self, key: &CStr) -> Option<i64> {
        let mut value = 0;
        // SAFETY: as above.
        unsafe { (self.ndk.format_get_int64)(self.raw, key.as_ptr(), &mut value) }.then_some(value)
    }

    fn string(&self, key: &CStr) -> Option<String> {
        let mut value: *const c_char = std::ptr::null();
        // SAFETY: as above; the returned string belongs to the format and is copied at once.
        let found = unsafe { (self.ndk.format_get_string)(self.raw, key.as_ptr(), &mut value) };
        (found && !value.is_null()).then(|| {
            unsafe { CStr::from_ptr(value) }
                .to_string_lossy()
                .into_owned()
        })
    }

    fn describe(&self) -> String {
        // SAFETY: `raw` is live; the string belongs to the format and is copied at once.
        let text = unsafe { (self.ndk.format_to_string)(self.raw) };
        if text.is_null() {
            String::new()
        } else {
            unsafe { CStr::from_ptr(text) }
                .to_string_lossy()
                .into_owned()
        }
    }
}

impl Drop for OwnedFormat {
    fn drop(&mut self) {
        // SAFETY: `raw` came from the NDK and is deleted once.
        unsafe { (self.ndk.format_delete)(self.raw) };
    }
}

/// How the decoder lays out a frame's bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Layout {
    planar: bool,
    stride: usize,
    slice_height: usize,
    left: usize,
    top: usize,
    width: usize,
    height: usize,
}

impl Layout {
    /// Reads the layout from the decoder's output format. `None` for a colour format that is
    /// not plain planar or semi-planar 4:2:0, which is the cue to use the software decoder.
    fn from_format(format: &OwnedFormat, width: u32, height: u32) -> Option<Self> {
        let planar = match format.int32(c"color-format")? {
            COLOR_YUV420_PLANAR => true,
            COLOR_YUV420_SEMI_PLANAR
            | COLOR_YUV420_PACKED_SEMI_PLANAR
            | COLOR_TI_YUV420_PACKED_SEMI_PLANAR => false,
            _ => return None,
        };
        let full_width = format.int32(c"width").and_then(positive)?;
        let full_height = format.int32(c"height").and_then(positive)?;
        let stride = format
            .int32(c"stride")
            .and_then(positive)
            .unwrap_or(full_width)
            .max(full_width);
        let slice_height = format
            .int32(c"slice-height")
            .and_then(positive)
            .unwrap_or(full_height)
            .max(full_height);
        let left = format
            .int32(c"crop-left")
            .and_then(non_negative)
            .unwrap_or(0);
        let top = format
            .int32(c"crop-top")
            .and_then(non_negative)
            .unwrap_or(0);
        // The crop is inclusive at both ends, because why would two ends agree.
        let crop_width = format
            .int32(c"crop-right")
            .and_then(non_negative)
            .map(|right| right + 1 - left);
        let crop_height = format
            .int32(c"crop-bottom")
            .and_then(non_negative)
            .map(|bottom| bottom + 1 - top);
        let width = crop_width
            .unwrap_or(full_width)
            .min(usize::try_from(width).ok()?);
        let height = crop_height
            .unwrap_or(full_height)
            .min(usize::try_from(height).ok()?);
        (left + width <= stride && top + height <= slice_height).then_some(Self {
            planar,
            stride,
            slice_height,
            left: left & !1,
            top: top & !1,
            width,
            height,
        })
    }
}

fn positive(value: i32) -> Option<usize> {
    usize::try_from(value).ok().filter(|value| *value > 0)
}

fn non_negative(value: i32) -> Option<usize> {
    usize::try_from(value).ok()
}

/// Which YUV to RGB rule a video uses.
#[derive(Clone, Copy, Debug)]
struct Colours {
    bt709: bool,
    full_range: bool,
}

/// A video file being decoded, a frame at a time.
pub struct VideoDecoder {
    inner: Box<Inner>,
}

struct Inner {
    ndk: &'static MediaNdk,
    // Kept open: the extractor reads through its descriptor.
    _file: File,
    path: PathBuf,
    extractor: *mut Extractor,
    track_format: OwnedFormat,
    mime: CString,
    codec: *mut Codec,
    software: bool,
    layout: Option<Layout>,
    colours: Colours,
    info: VideoInfo,
    limits: DecodeLimits,
    frame_duration: Duration,
    frames: VecDeque<VideoFrame>,
    spare_pixels: Vec<u8>,
    epoch: u64,
    decoded_frames: u64,
    dropped_frames: u64,
    seek_discarded_frames: u64,
    last_returned_timestamp: Option<Duration>,
    input_done: bool,
    output_done: bool,
    end_of_stream: bool,
    debug: bool,
}

impl VideoDecoder {
    /// The containers and codecs this build's decoder supports.
    pub const fn capabilities() -> BackendCapabilities {
        CAPABILITIES
    }

    /// Opens a video file. Fails if the limits are unusable, or the file is of a kind or size this decoder does not accept.
    pub fn open(path: &Path, limits: DecodeLimits) -> Result<Self, VideoError> {
        if limits.max_buffered_frames == 0 || limits.max_decoded_bytes == 0 {
            return Err(VideoError::InvalidLimits);
        }
        let container = Container::from_path(path);
        if let Some(container) = container
            && !Self::capabilities().supports_container(container)
        {
            return Err(VideoError::UnsupportedContainer { container });
        }
        let ndk = MediaNdk::get()?;
        let file = File::open(path).map_err(platform_error)?;
        let length = file.metadata().map_err(platform_error)?.len();
        let length = i64::try_from(length).map_err(|_| VideoError::SizeOverflow)?;

        // SAFETY: a fresh extractor, deleted by `Inner::drop` or just below on failure.
        let extractor = unsafe { (ndk.extractor_new)() };
        if extractor.is_null() {
            return Err(VideoError::Platform(
                "could not make a media extractor".into(),
            ));
        }
        let guard = ExtractorGuard { ndk, extractor };
        // SAFETY: the descriptor stays open for as long as the extractor lives.
        check(
            unsafe { (ndk.extractor_set_data_source_fd)(extractor, file.as_raw_fd(), 0, length) },
            "the extractor could not read the file",
        )?;

        let mut video = None;
        let mut audio_present = false;
        // SAFETY: `extractor` is live.
        let tracks = unsafe { (ndk.extractor_get_track_count)(extractor) };
        for index in 0..tracks {
            // SAFETY: `index` is below the track count; the format is owned from here on.
            let raw = unsafe { (ndk.extractor_get_track_format)(extractor, index) };
            if raw.is_null() {
                continue;
            }
            let format = OwnedFormat { ndk, raw };
            let Some(mime) = format.string(c"mime") else {
                continue;
            };
            if mime.starts_with("audio/") {
                audio_present = true;
            } else if mime.starts_with("video/") && video.is_none() {
                video = Some((index, mime, format));
            }
        }
        let (track, mime, track_format) =
            video.ok_or_else(|| VideoError::Platform("the file has no video track".into()))?;
        let codec = codec_for_mime(&mime);
        if let (Some(container), Some(codec)) = (container, codec)
            && !Self::capabilities().supports(container, codec)
        {
            return Err(VideoError::UnsupportedCombination { container, codec });
        }
        if codec.is_none() {
            return Err(VideoError::Platform(format!(
                "this backend does not decode {mime}"
            )));
        }

        let width = track_format
            .int32(c"width")
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| VideoError::Platform("the video track has no width".into()))?;
        let height = track_format
            .int32(c"height")
            .and_then(|value| u32::try_from(value).ok())
            .filter(|value| *value > 0)
            .ok_or_else(|| VideoError::Platform("the video track has no height".into()))?;
        let pixels = u64::from(width) * u64::from(height);
        if width > limits.max_width || height > limits.max_height || pixels > limits.max_pixels {
            return Err(VideoError::DimensionLimit);
        }
        let frame_bytes = usize::try_from(pixels)
            .ok()
            .and_then(|value| value.checked_mul(4))
            .ok_or(VideoError::SizeOverflow)?;
        if frame_bytes
            .checked_mul(limits.max_buffered_frames)
            .ok_or(VideoError::SizeOverflow)?
            > limits.max_decoded_bytes
        {
            return Err(VideoError::ByteLimit);
        }

        let duration = track_format
            .int64(c"durationUs")
            .map_or(Duration::ZERO, micros);
        let nominal_frame_rate = track_format
            .int32(c"frame-rate")
            .and_then(|rate| u32::try_from(rate).ok())
            .filter(|rate| *rate > 0)
            .map(|rate| (rate, 1));
        let frame_duration = nominal_frame_rate.map_or(Duration::from_millis(33), |(rate, _)| {
            Duration::from_secs(1) / rate
        });
        // Colour standard 1 is BT.709; colour range 1 is full. With neither stated, HD video
        // is assumed to be BT.709, as players do.
        let colours = Colours {
            bt709: track_format
                .int32(c"color-standard")
                .map_or(height >= 720, |standard| standard == 1),
            full_range: track_format.int32(c"color-range") == Some(1),
        };
        // SAFETY: `track` is one of the extractor's tracks.
        check(
            unsafe { (ndk.extractor_select_track)(extractor, track) },
            "the extractor could not select the video track",
        )?;

        let debug = std::env::var_os("TREND_VIDEO_DEBUG").is_some_and(|value| value != "0");
        let software = std::env::var("TREND_ANDROID_DECODER")
            .is_ok_and(|value| value.eq_ignore_ascii_case("software"));
        let mime = CString::new(mime).map_err(platform_error)?;
        std::mem::forget(guard);
        let mut inner = Box::new(Inner {
            ndk,
            _file: file,
            path: path.to_path_buf(),
            extractor,
            track_format,
            mime,
            codec: std::ptr::null_mut(),
            software,
            layout: None,
            colours,
            info: VideoInfo {
                width,
                height,
                duration,
                nominal_frame_rate,
                audio_present,
                decoder: CAPABILITIES.backend(),
                seek_accuracy: SeekAccuracy::KeyframeThenForward,
            },
            limits,
            frame_duration,
            frames: VecDeque::with_capacity(limits.max_buffered_frames),
            spare_pixels: Vec::new(),
            epoch: 0,
            decoded_frames: 0,
            dropped_frames: 0,
            seek_discarded_frames: 0,
            last_returned_timestamp: None,
            input_done: false,
            output_done: false,
            end_of_stream: false,
            debug,
        });
        if inner.debug {
            eprintln!(
                "trend-video: {} track: {}",
                inner.path.display(),
                inner.track_format.describe()
            );
        }
        inner.start_codec()?;
        Ok(Self { inner })
    }

    /// The video's size, length and frame rate.
    pub fn info(&self) -> &VideoInfo {
        &self.inner.info
    }

    /// How many decoded frames are held at the moment.
    pub fn buffered_frames(&self) -> usize {
        self.inner.frames.len()
    }

    /// How many decoded frames were skipped without being returned, because playback had moved past them.
    pub fn dropped_frames(&self) -> u64 {
        self.inner.dropped_frames
    }

    /// How many frames have been decoded since the file was opened.
    pub fn decoded_frames(&self) -> u64 {
        self.inner.decoded_frames
    }

    /// How many frames were decoded and thrown away while seeking forward to a target time.
    pub fn seek_discarded_frames(&self) -> u64 {
        self.inner.seek_discarded_frames
    }

    /// The bytes held for decoded frames.
    pub fn retained_bytes(&self) -> usize {
        self.inner
            .frames
            .iter()
            .map(|frame| frame.pixels.capacity())
            .sum::<usize>()
            .saturating_add(self.inner.spare_pixels.capacity())
    }

    /// The timestamp of the oldest frame held, which after a seek is the frame the seek landed on.
    pub fn seek_frame_timestamp(&self) -> Option<Duration> {
        self.inner.frames.front().map(|frame| frame.timestamp)
    }

    /// The frame to show at `target`: decodes forward as far as needed and returns the newest frame that is not later than it. `None` when there is no frame left.
    pub fn frame_for_time(&mut self, target: Duration) -> Result<Option<&VideoFrame>, VideoError> {
        self.inner.frame_for_time(target)
    }

    /// Moves to `target`. The next frame returned is the first one at or after it.
    pub fn seek(&mut self, target: Duration) -> Result<(), VideoError> {
        self.inner.seek(target)
    }

    /// Goes back to the start of the video.
    pub fn restart(&mut self) -> Result<(), VideoError> {
        self.inner.seek(Duration::ZERO)
    }
}

/// Deletes an extractor if `open` gives up before `Inner` owns it.
struct ExtractorGuard {
    ndk: &'static MediaNdk,
    extractor: *mut Extractor,
}

impl Drop for ExtractorGuard {
    fn drop(&mut self) {
        // SAFETY: the extractor is live and not owned by anything else yet.
        unsafe { (self.ndk.extractor_delete)(self.extractor) };
    }
}

/// What came out of one step of the decoder.
enum Output {
    Frame(VideoFrame),
    Finished,
    /// The hardware decoder speaks a pixel layout this backend cannot read.
    UnreadableLayout,
}

impl Inner {
    /// Makes and starts a decoder: the phone's own unless `software` is set, Android's
    /// software one otherwise.
    fn start_codec(&mut self) -> Result<(), VideoError> {
        self.stop_codec();
        let ndk = self.ndk;
        let codec = if self.software {
            software_decoder_names(&self.mime)
                .iter()
                .find_map(|name| {
                    let name = CString::new(*name).ok()?;
                    // SAFETY: a NUL-terminated name; a null result just means no such codec.
                    let codec = unsafe { (ndk.codec_create_codec_by_name)(name.as_ptr()) };
                    (!codec.is_null()).then_some(codec)
                })
                .unwrap_or(std::ptr::null_mut())
        } else {
            // SAFETY: a NUL-terminated MIME type.
            unsafe { (ndk.codec_create_decoder_by_type)(self.mime.as_ptr()) }
        };
        if codec.is_null() {
            return Err(VideoError::Platform(format!(
                "this device has no {}decoder for {}",
                if self.software { "software " } else { "" },
                self.mime.to_string_lossy()
            )));
        }
        self.codec = codec;
        // SAFETY: a live codec and format; no surface and no crypto, so frames come back as
        // bytes.
        check(
            unsafe {
                (ndk.codec_configure)(
                    codec,
                    self.track_format.raw,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                )
            },
            "the decoder would not take the video's format",
        )?;
        // SAFETY: a configured codec.
        check(
            unsafe { (ndk.codec_start)(codec) },
            "the decoder would not start",
        )?;
        self.layout = None;
        self.input_done = false;
        self.output_done = false;
        if self.debug {
            eprintln!(
                "trend-video: started the {} decoder{}",
                if self.software {
                    "software"
                } else {
                    "hardware"
                },
                ndk.codec_name(codec)
                    .map(|name| format!(" ({name})"))
                    .unwrap_or_default()
            );
        }
        Ok(())
    }

    fn stop_codec(&mut self) {
        if !self.codec.is_null() {
            // SAFETY: the codec is live and deleted once.
            unsafe {
                (self.ndk.codec_stop)(self.codec);
                (self.ndk.codec_delete)(self.codec);
            }
            self.codec = std::ptr::null_mut();
        }
    }

    fn frame_for_time(&mut self, target: Duration) -> Result<Option<&VideoFrame>, VideoError> {
        while !self.end_of_stream
            && self
                .frames
                .back()
                .is_none_or(|frame| frame.timestamp <= target)
        {
            if self.frames.len() == self.limits.max_buffered_frames {
                self.recycle_oldest(true);
            }
            match self.decode_one()? {
                Some(frame) => self.frames.push_back(frame),
                None => self.end_of_stream = true,
            }
        }
        while self.frames.len() > 1 && self.frames[1].timestamp <= target {
            self.recycle_oldest(true);
        }
        self.last_returned_timestamp = self.frames.front().map(|frame| frame.timestamp);
        Ok(self.frames.front())
    }

    fn seek(&mut self, target: Duration) -> Result<(), VideoError> {
        let micros = i64::try_from(target.as_micros()).map_err(|_| VideoError::SizeOverflow)?;
        // SAFETY: a live extractor.
        check(
            unsafe { (self.ndk.extractor_seek_to)(self.extractor, micros, SEEK_PREVIOUS_SYNC) },
            "the extractor could not seek",
        )?;
        // SAFETY: a live, started codec.
        check(
            unsafe { (self.ndk.codec_flush)(self.codec) },
            "the decoder could not flush",
        )?;
        self.input_done = false;
        self.output_done = false;
        self.epoch = self.epoch.wrapping_add(1);
        while let Some(frame) = self.frames.pop_front() {
            self.spare_pixels = frame.pixels;
        }
        self.last_returned_timestamp = None;
        self.end_of_stream = false;
        while let Some(frame) = self.decode_one()? {
            if frame.timestamp >= target {
                self.frames.push_back(frame);
                break;
            }
            self.seek_discarded_frames = self.seek_discarded_frames.saturating_add(1);
            self.spare_pixels = frame.pixels;
        }
        Ok(())
    }

    fn recycle_oldest(&mut self, dropped: bool) {
        if let Some(frame) = self.frames.pop_front() {
            if dropped && self.last_returned_timestamp != Some(frame.timestamp) {
                self.dropped_frames = self.dropped_frames.saturating_add(1);
            }
            self.spare_pixels = frame.pixels;
        }
    }

    /// The next frame, switching to the software decoder (and starting over from the frame
    /// that was wanted) if the hardware one turns out to speak an unreadable pixel layout.
    fn decode_one(&mut self) -> Result<Option<VideoFrame>, VideoError> {
        match self.step()? {
            Output::Frame(frame) => Ok(Some(frame)),
            Output::Finished => Ok(None),
            Output::UnreadableLayout if !self.software => {
                if self.debug {
                    eprintln!("trend-video: switching to the software decoder");
                }
                // Start the new decoder from the keyframe before the newest frame already
                // held, and skip what it decodes up to that frame again.
                let after = self.frames.back().map(|frame| frame.timestamp);
                self.software = true;
                self.start_codec()?;
                let resume = i64::try_from(after.unwrap_or_default().as_micros())
                    .map_err(|_| VideoError::SizeOverflow)?;
                // SAFETY: a live extractor.
                check(
                    unsafe {
                        (self.ndk.extractor_seek_to)(self.extractor, resume, SEEK_PREVIOUS_SYNC)
                    },
                    "the extractor could not seek",
                )?;
                loop {
                    match self.step()? {
                        Output::Frame(frame) if after.is_some_and(|at| frame.timestamp <= at) => {
                            self.spare_pixels = frame.pixels;
                        }
                        Output::Frame(frame) => return Ok(Some(frame)),
                        Output::Finished => return Ok(None),
                        Output::UnreadableLayout => return Err(VideoError::InvalidDecodedBuffer),
                    }
                }
            }
            Output::UnreadableLayout => Err(VideoError::InvalidDecodedBuffer),
        }
    }

    /// Feeds the decoder and waits for one frame out of it.
    fn step(&mut self) -> Result<Output, VideoError> {
        let ndk = self.ndk;
        let mut last_progress = Instant::now();
        loop {
            if !self.input_done && self.feed()? {
                last_progress = Instant::now();
            }
            let mut info = BufferInfo::default();
            // SAFETY: a live, started codec and a valid info struct.
            let index = unsafe {
                (ndk.codec_dequeue_output_buffer)(self.codec, &mut info, DEQUEUE_TIMEOUT_US)
            };
            match index {
                INFO_TRY_AGAIN_LATER => {
                    if self.output_done {
                        return Ok(Output::Finished);
                    }
                    if last_progress.elapsed() > STALL_LIMIT {
                        return Err(VideoError::Platform(
                            "the decoder stopped producing frames".into(),
                        ));
                    }
                }
                INFO_OUTPUT_FORMAT_CHANGED => {
                    last_progress = Instant::now();
                    // SAFETY: a live codec; the format is owned from here on.
                    let raw = unsafe { (ndk.codec_get_output_format)(self.codec) };
                    if raw.is_null() {
                        continue;
                    }
                    let format = OwnedFormat { ndk, raw };
                    if self.debug {
                        eprintln!("trend-video: frames come out as {}", format.describe());
                    }
                    match Layout::from_format(&format, self.info.width, self.info.height) {
                        Some(layout) => self.layout = Some(layout),
                        None => return Ok(Output::UnreadableLayout),
                    }
                }
                INFO_OUTPUT_BUFFERS_CHANGED => last_progress = Instant::now(),
                index if index >= 0 => {
                    let index = index as usize;
                    let end = info.flags & BUFFER_FLAG_END_OF_STREAM != 0;
                    let frame = if info.size > 0 {
                        self.read_frame(index, &info)
                    } else {
                        Ok(None)
                    };
                    // SAFETY: `index` was just handed out by the codec.
                    unsafe { (ndk.codec_release_output_buffer)(self.codec, index, false) };
                    if end {
                        self.output_done = true;
                    }
                    match frame? {
                        Some(frame) => return Ok(Output::Frame(frame)),
                        None if end => return Ok(Output::Finished),
                        None => last_progress = Instant::now(),
                    }
                }
                error => {
                    return Err(VideoError::Platform(format!(
                        "the decoder failed ({error})"
                    )));
                }
            }
        }
    }

    /// Hands the decoder the next compressed sample, if it has room. Whether it took one.
    fn feed(&mut self) -> Result<bool, VideoError> {
        let ndk = self.ndk;
        // SAFETY: a live, started codec.
        let index = unsafe { (ndk.codec_dequeue_input_buffer)(self.codec, 0) };
        if index < 0 {
            return Ok(false);
        }
        let index = index as usize;
        let mut capacity = 0;
        // SAFETY: `index` was just handed out; the buffer is ours until it is queued.
        let buffer = unsafe { (ndk.codec_get_input_buffer)(self.codec, index, &mut capacity) };
        if buffer.is_null() {
            return Err(VideoError::Platform(
                "the decoder gave no input buffer".into(),
            ));
        }
        // SAFETY: the extractor writes at most `capacity` bytes into the buffer.
        let size = unsafe { (ndk.extractor_read_sample_data)(self.extractor, buffer, capacity) };
        if size < 0 {
            // SAFETY: an empty buffer marked as the end.
            check(
                unsafe {
                    (ndk.codec_queue_input_buffer)(
                        self.codec,
                        index,
                        0,
                        0,
                        0,
                        BUFFER_FLAG_END_OF_STREAM,
                    )
                },
                "the decoder refused the end of the stream",
            )?;
            self.input_done = true;
            return Ok(true);
        }
        let size = size as usize;
        if size > self.limits.max_decoded_bytes {
            return Err(VideoError::ByteLimit);
        }
        // SAFETY: a live extractor.
        let time = unsafe { (ndk.extractor_get_sample_time)(self.extractor) }.max(0);
        // SAFETY: the buffer holds `size` bytes of sample data.
        check(
            unsafe { (ndk.codec_queue_input_buffer)(self.codec, index, 0, size, time as u64, 0) },
            "the decoder refused a sample",
        )?;
        // SAFETY: a live extractor.
        unsafe { (ndk.extractor_advance)(self.extractor) };
        Ok(true)
    }

    /// Converts the output buffer at `index` into an RGBA frame.
    fn read_frame(
        &mut self,
        index: usize,
        info: &BufferInfo,
    ) -> Result<Option<VideoFrame>, VideoError> {
        let layout = match self.layout {
            Some(layout) => layout,
            None => {
                // Some decoders never announce a format change before the first frame, and
                // expect you to ask. Fair enough.
                // SAFETY: a live codec; the format is owned from here on.
                let raw = unsafe { (self.ndk.codec_get_output_format)(self.codec) };
                if raw.is_null() {
                    return Err(VideoError::InvalidDecodedBuffer);
                }
                let format = OwnedFormat { ndk: self.ndk, raw };
                let layout = Layout::from_format(&format, self.info.width, self.info.height)
                    .ok_or(VideoError::InvalidDecodedBuffer)?;
                self.layout = Some(layout);
                layout
            }
        };
        let mut capacity = 0;
        // SAFETY: `index` was handed out by the codec and is released by the caller after this.
        let buffer =
            unsafe { (self.ndk.codec_get_output_buffer)(self.codec, index, &mut capacity) };
        let offset = usize::try_from(info.offset).map_err(|_| VideoError::InvalidDecodedBuffer)?;
        let size = usize::try_from(info.size).map_err(|_| VideoError::InvalidDecodedBuffer)?;
        if buffer.is_null() || offset.checked_add(size).is_none_or(|end| end > capacity) {
            return Err(VideoError::InvalidDecodedBuffer);
        }
        // SAFETY: the range was checked against the buffer's capacity just above.
        let bytes = unsafe { std::slice::from_raw_parts(buffer.add(offset), size) };
        let mut pixels = std::mem::take(&mut self.spare_pixels);
        if !convert(bytes, layout, self.colours, &mut pixels) {
            if self.debug {
                eprintln!("trend-video: a {size}-byte frame does not fit the layout {layout:?}");
            }
            return Err(VideoError::InvalidDecodedBuffer);
        }
        self.decoded_frames = self.decoded_frames.saturating_add(1);
        Ok(Some(VideoFrame {
            pixels,
            width: layout.width as u32,
            height: layout.height as u32,
            timestamp: micros(info.presentation_time_us),
            duration: self.frame_duration,
            epoch: self.epoch,
        }))
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.stop_codec();
        // SAFETY: the extractor is live and deleted once.
        unsafe { (self.ndk.extractor_delete)(self.extractor) };
    }
}

// SAFETY: the codec and extractor are only ever used through `&mut self`, one thread at a time,
// and MediaCodec in synchronous mode does not mind which thread that is.
unsafe impl Send for VideoDecoder {}

fn codec_for_mime(mime: &str) -> Option<VideoCodec> {
    match mime {
        "video/avc" => Some(VideoCodec::H264),
        "video/hevc" => Some(VideoCodec::Hevc),
        "video/x-vnd.on2.vp8" => Some(VideoCodec::Vp8),
        "video/x-vnd.on2.vp9" => Some(VideoCodec::Vp9),
        _ => None,
    }
}

/// Android's own software decoders: Codec 2 names from Android 10, OMX names before that.
fn software_decoder_names(mime: &CStr) -> &'static [&'static str] {
    match mime.to_bytes() {
        b"video/avc" => &["c2.android.avc.decoder", "OMX.google.h264.decoder"],
        b"video/hevc" => &["c2.android.hevc.decoder", "OMX.google.hevc.decoder"],
        b"video/x-vnd.on2.vp8" => &["c2.android.vp8.decoder", "OMX.google.vp8.decoder"],
        b"video/x-vnd.on2.vp9" => &["c2.android.vp9.decoder", "OMX.google.vp9.decoder"],
        _ => &[],
    }
}

/// YUV 4:2:0 in `layout` to RGBA. `false` when the bytes are too few for the layout.
fn convert(bytes: &[u8], layout: Layout, colours: Colours, output: &mut Vec<u8>) -> bool {
    // Some decoders leave off the padding after the last chroma row, so only the rows that
    // are read have to be there.
    let Some(luma) = layout.stride.checked_mul(layout.slice_height) else {
        return false;
    };
    let chroma_stride = if layout.planar {
        layout.stride / 2
    } else {
        layout.stride
    };
    let chroma_rows = (layout.top + layout.height).div_ceil(2);
    let last_chroma = if layout.planar {
        luma + chroma_stride * (layout.slice_height / 2) + chroma_stride * chroma_rows
    } else {
        luma + chroma_stride * chroma_rows
    };
    if bytes.len() < last_chroma {
        return false;
    }
    let (u_plane, v_plane) = if layout.planar {
        let u = luma;
        (u, u + chroma_stride * (layout.slice_height / 2))
    } else {
        (luma, luma + 1)
    };
    let step = if layout.planar { 1 } else { 2 };
    output.resize(layout.width * layout.height * 4, 0);
    for row in 0..layout.height {
        let y_row = (layout.top + row) * layout.stride + layout.left;
        let c_row = ((layout.top + row) / 2) * chroma_stride;
        for column in 0..layout.width {
            let c_column = ((layout.left + column) / 2) * step;
            let y = i32::from(bytes[y_row + column]);
            let u = i32::from(bytes[u_plane + c_row + c_column]) - 128;
            let v = i32::from(bytes[v_plane + c_row + c_column]) - 128;
            let [red, green, blue] = yuv_to_rgb(y, u, v, colours);
            let at = (row * layout.width + column) * 4;
            output[at..at + 4].copy_from_slice(&[red, green, blue, 255]);
        }
    }
    true
}

fn yuv_to_rgb(y: i32, u: i32, v: i32, colours: Colours) -> [u8; 3] {
    let (red, green, blue) = match (colours.full_range, colours.bt709) {
        (true, true) => (
            256 * y + 403 * v,
            256 * y - 48 * u - 120 * v,
            256 * y + 475 * u,
        ),
        (true, false) => (
            256 * y + 359 * v,
            256 * y - 88 * u - 183 * v,
            256 * y + 454 * u,
        ),
        (false, bt709) => {
            let y = (y - 16).max(0);
            if bt709 {
                (
                    298 * y + 459 * v,
                    298 * y - 55 * u - 136 * v,
                    298 * y + 541 * u,
                )
            } else {
                (
                    298 * y + 409 * v,
                    298 * y - 100 * u - 208 * v,
                    298 * y + 516 * u,
                )
            }
        }
    };
    [channel(red), channel(green), channel(blue)]
}

fn channel(value: i32) -> u8 {
    ((value + 128) >> 8).clamp(0, 255) as u8
}

fn micros(value: i64) -> Duration {
    Duration::from_micros(u64::try_from(value).unwrap_or(0))
}

fn check(status: c_int, what: &str) -> Result<(), VideoError> {
    if status == 0 {
        Ok(())
    } else {
        Err(VideoError::Platform(format!(
            "{what} (media status {status})"
        )))
    }
}

fn platform_error(error: impl std::fmt::Display) -> VideoError {
    VideoError::Platform(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(planar: bool) -> Layout {
        Layout {
            planar,
            stride: 4,
            slice_height: 2,
            left: 0,
            top: 0,
            width: 2,
            height: 2,
        }
    }

    const GREY: Colours = Colours {
        bt709: false,
        full_range: true,
    };

    #[test]
    fn planar_and_semi_planar_frames_read_the_same() {
        // A 2x2 picture in a 4x2 buffer: luma 0, 64, 128, 255 and neutral chroma.
        let luma = [0, 64, 0, 0, 128, 255, 0, 0];
        let mut planar = luma.to_vec();
        planar.extend([128, 128, 128, 128]);
        let mut semi = luma.to_vec();
        semi.extend([128, 128, 128, 128]);
        let (mut a, mut b) = (Vec::new(), Vec::new());
        assert!(convert(&planar, layout(true), GREY, &mut a));
        assert!(convert(&semi, layout(false), GREY, &mut b));
        assert_eq!(a, b);
        let greys: Vec<u8> = a.chunks(4).map(|pixel| pixel[0]).collect();
        assert_eq!(greys, [0, 64, 128, 255]);
    }

    #[test]
    fn a_frame_too_short_for_its_layout_is_refused() {
        let mut output = Vec::new();
        assert!(!convert(&[0; 9], layout(true), GREY, &mut output));
    }

    #[test]
    fn chroma_moves_the_colour_the_right_way() {
        // Semi-planar order is U then V: a high V makes red.
        let mut bytes = vec![128; 8];
        bytes.extend([128, 255, 128, 255]);
        let mut output = Vec::new();
        assert!(convert(&bytes, layout(false), GREY, &mut output));
        assert!(output[0] > output[1] && output[0] > output[2]);
    }
}
