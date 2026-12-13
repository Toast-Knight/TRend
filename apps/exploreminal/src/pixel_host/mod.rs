//! The pixel host: a second output for the media viewer, next to the terminal.
//!
//! ```text
//!                      ┌─ cells()  → ExploreMinal's frame → terminal          (unchanged)
//! media frame → TRend ─┤
//!                      └─ pixels() + source_mapping().content() → pixel host  (this module)
//!                                    → placement → reconstruction → WebGL (or CPU) at 1600×960
//! ```
//!
//! Both outputs come from the same encode. The viewer worker publishes the encoder's subcell image and its
//! placement here; a local page (127.0.0.1 only) reconstructs it on the GPU, with the CPU reconstruction in
//! `recon` as the reference and fallback. Only TRend's public API is used.

pub mod recon;
mod server;

use std::io;
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use trend::{RasterSpec, SubcellGrid, Viewport};

use crate::imaging::{DynEncoder, ImageJob};
use recon::{Axis, Placement, derived_beta, quantized_beta};

/// The pixel host's fixed display, in pixels.
pub const DISPLAY: (usize, usize) = (1600, 960);

/// One frame for the pixel host: TRend's subcell image and where it goes on the display.
#[derive(Clone, Debug)]
pub struct PixelFrame {
    pub seq: u64,
    /// What is shown (file name), for the page's status line.
    pub label: String,
    pub encoder: &'static str,
    pub cols: u16,
    pub rows: u16,
    /// `Surface::pixels()`: RGBA, `place.x.stot × place.y.stot`, alpha 0 outside the image.
    pub pixels: Vec<u8>,
    pub place: Placement,
    pub q: (f32, f32),
    pub beta: (f32, f32),
    /// Time spent encoding the cells this frame came from (the terminal's cost), for comparison.
    pub encode_ms: f64,
}

impl PixelFrame {
    pub fn meta_json(&self) -> String {
        let (x, y) = (self.place.x, self.place.y);
        format!(
            concat!(
                "{{\"seq\":{},\"label\":{},\"encoder\":\"{}\",\"cols\":{},\"rows\":{},",
                "\"sub\":[{},{}],\"display\":[{},{}],\"subContent\":[{},{},{},{}],\"displayContent\":[{},{},{},{}],",
                "\"q\":[{:.4},{:.4}],\"m\":[{:.4},{:.4}],\"beta\":[{},{}],\"pixelsBytes\":{},\"encodeMs\":{:.3}}}"
            ),
            self.seq,
            json_string(&self.label),
            self.encoder,
            self.cols,
            self.rows,
            x.stot,
            y.stot,
            x.dtot,
            y.dtot,
            x.s0,
            y.s0,
            x.sl,
            y.sl,
            x.d0,
            y.d0,
            x.dl,
            y.dl,
            self.q.0,
            self.q.1,
            x.m(),
            y.m(),
            self.beta.0,
            self.beta.1,
            self.pixels.len(),
            self.encode_ms,
        )
    }
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Reads one frame for the pixel host from the surface the viewer just encoded with `job`.
///
/// Placement: TRend's image rectangle on the subcell grid (`ImageSource::mapping(surface spec).content()`,
/// the same as `Surface::source_mapping()` after `encode_image`) is mapped onto the host's own display fit:
/// TRend's geometry on a display-resolution spec of the same viewport (square pixels, centred in 1600×960).
/// That keeps the viewer's fit, zoom and pan, and places the image exactly instead of cell by cell.
///
/// With dithering on, the terminal's subcells are dithered; the host gets a clean resample instead.
pub fn capture(
    surface: &trend::Surface<DynEncoder>,
    job: &ImageJob<'_>,
    label: &str,
    encoder: &'static str,
    encode_ms: f64,
) -> Option<PixelFrame> {
    let image = job.image();
    let spec = surface.spec();
    let mapping = image.mapping(spec).ok()?;
    let content = mapping.content()?;
    let Viewport {
        width: cols,
        height: rows,
    } = spec.viewport();
    let (dw, dh) = DISPLAY;
    let gx = (dw / usize::from(cols))
        .min(dh / (2 * usize::from(rows)))
        .clamp(1, 127);
    let (spec_w, spec_h) = (usize::from(cols) * gx, usize::from(rows) * 2 * gx);
    if spec_w > dw || spec_h > dh {
        return None;
    }
    let display_spec = RasterSpec::new(
        spec.viewport(),
        SubcellGrid {
            columns: gx as u8,
            rows: (2 * gx) as u8,
        },
        trend::CellAspect::default(),
    )
    .ok()?;
    let display = image.mapping(&display_spec).ok()?.content()?;
    let (ox, oy) = ((dw - spec_w) / 2, (dh - spec_h) / 2);
    let place = Placement {
        x: Axis {
            s0: content.x as usize,
            sl: content.width as usize,
            d0: ox + display.x as usize,
            dl: display.width as usize,
            stot: spec.width() as usize,
            dtot: dw,
        },
        y: Axis {
            s0: content.y as usize,
            sl: content.height as usize,
            d0: oy + display.y as usize,
            dl: display.height as usize,
            stot: spec.height() as usize,
            dtot: dh,
        },
    };
    // Source pixels per subcell, over the visible part of the image (zoom and pan included).
    let first = mapping.to_source(content.x, content.y)?;
    let last = mapping.to_source(
        content.x + content.width - 1,
        content.y + content.height - 1,
    )?;
    let q = (
        (last.0.abs_diff(first.0) + 1) as f32 / content.width as f32,
        (last.1.abs_diff(first.1) + 1) as f32 / content.height as f32,
    );
    let beta = (
        quantized_beta(derived_beta(q.0, place.x.m())),
        quantized_beta(derived_beta(q.1, place.y.m())),
    );
    let pixels = if job.dither_strength == 0 {
        surface.pixels().view().pixels().to_vec()
    } else {
        let mut clean = trend::PixelBuffer::new(1, 1).ok()?;
        image.render_into(spec, &mut clean).ok()?;
        clean.view().pixels().to_vec()
    };
    Some(PixelFrame {
        seq: 0,
        label: label.to_owned(),
        encoder,
        cols,
        rows,
        pixels,
        place,
        q,
        beta,
        encode_ms,
    })
}

#[derive(Default)]
struct Latest {
    frame: Option<Arc<PixelFrame>>,
    seq: u64,
    status: String,
}

struct Shared {
    latest: Mutex<Latest>,
    changed: Condvar,
    publishing: AtomicBool,
}

/// Where the viewer worker sends frames. Cheap to clone; publishing is a no-op while the pixel view is off.
#[derive(Clone)]
pub struct PixelSink(Arc<Shared>);

impl std::fmt::Debug for PixelSink {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PixelSink")
            .field("publishing", &self.is_publishing())
            .finish()
    }
}

impl PixelSink {
    fn new() -> Self {
        Self(Arc::new(Shared {
            latest: Mutex::new(Latest {
                status: "Waiting for ExploreMinal's media viewer".into(),
                ..Latest::default()
            }),
            changed: Condvar::new(),
            publishing: AtomicBool::new(false),
        }))
    }

    pub fn is_publishing(&self) -> bool {
        self.0.publishing.load(Ordering::Relaxed)
    }

    /// Sends a frame, unless it is identical to the last one (static images are re-encoded every update).
    pub fn publish(&self, mut frame: PixelFrame) {
        if !self.is_publishing() {
            return;
        }
        let mut latest = self.0.latest.lock().expect("pixel host lock");
        if let Some(last) = &latest.frame
            && last.place == frame.place
            && last.beta == frame.beta
            && last.label == frame.label
            && last.encoder == frame.encoder
            && last.pixels == frame.pixels
        {
            return;
        }
        latest.seq += 1;
        frame.seq = latest.seq;
        latest.frame = Some(Arc::new(frame));
        latest.status = "Live".into();
        self.0.changed.notify_all();
    }

    /// Clears the page with a message (viewer closed, pixel view stopped).
    pub fn idle(&self, status: &str) {
        let mut latest = self.0.latest.lock().expect("pixel host lock");
        latest.seq += 1;
        latest.frame = None;
        latest.status = status.into();
        self.0.changed.notify_all();
    }

    fn set_publishing(&self, on: bool) {
        self.0.publishing.store(on, Ordering::Relaxed);
    }

    /// The newest frame after `after`, waiting up to `timeout`. `None` if nothing changed.
    fn wait_newer(
        &self,
        after: u64,
        timeout: Duration,
    ) -> Option<(u64, Option<Arc<PixelFrame>>, String)> {
        let deadline = Instant::now() + timeout;
        let mut latest = self.0.latest.lock().expect("pixel host lock");
        while latest.seq <= after {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            latest = self
                .0
                .changed
                .wait_timeout(latest, deadline - now)
                .expect("pixel host lock")
                .0;
        }
        Some((latest.seq, latest.frame.clone(), latest.status.clone()))
    }

    fn current(&self) -> Option<Arc<PixelFrame>> {
        self.0.latest.lock().expect("pixel host lock").frame.clone()
    }
}

/// The local pixel-host server. Started on first use; lives until ExploreMinal exits.
#[derive(Debug)]
pub struct PixelHost {
    sink: PixelSink,
    url: String,
}

impl PixelHost {
    /// Listens on an ephemeral 127.0.0.1 port. The frames are handed out only to a page that
    /// knows the random key in the address ExploreMinal opens, and only when asked for by that
    /// address, so other programs and web pages (even through DNS rebinding) cannot read them.
    pub fn start() -> io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let key = random_key();
        let url = format!("http://127.0.0.1:{port}/?key={key}");
        let sink = PixelSink::new();
        let server_sink = sink.clone();
        std::thread::Builder::new()
            .name("exploreminal-pixel-host".into())
            .spawn(move || server::serve(listener, server_sink, port, key))?;
        Ok(Self { sink, url })
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// The sink to hand the media viewer while the pixel view is on.
    pub fn sink(&self) -> PixelSink {
        self.sink.clone()
    }

    pub fn set_active(&self, active: bool) {
        self.sink.set_publishing(active);
        if !active {
            self.sink
                .idle("Pixel view paused in ExploreMinal (press P in the media viewer)");
        }
    }
}

/// 128 random bits as hex, from the standard library's per-process random hash keys.
fn random_key() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut key = String::new();
    for round in 0..2_u64 {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(round);
        hasher.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos()),
        );
        hasher.write_u32(std::process::id());
        key.push_str(&format!("{:016x}", hasher.finish()));
    }
    key
}

/// Opens `url` in the default browser, without touching the terminal ExploreMinal draws on.
pub fn open_browser(url: &str) -> io::Result<()> {
    use std::process::{Command, Stdio};
    #[cfg(windows)]
    let mut command = {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", "", url]);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use trend::{CellFrame, FitMode, PixelFormat, PixelFrameView, RenderTransform, SamplingFilter};

    use super::*;
    use crate::imaging::CellImager;
    use crate::settings::CellStyle;

    fn gradient(width: u32, height: u32) -> Vec<u8> {
        (0..height)
            .flat_map(|y| {
                (0..width)
                    .flat_map(move |x| [(x * 255 / width) as u8, (y * 255 / height) as u8, 90, 255])
            })
            .collect()
    }

    fn job(
        view: PixelFrameView<'_>,
        cols: u16,
        rows: u16,
        style: CellStyle,
        fit: FitMode,
        zoom: u16,
    ) -> ImageJob<'_> {
        ImageJob {
            source: view,
            viewport: Viewport {
                width: cols,
                height: rows,
            },
            fit,
            sampling: SamplingFilter::Area,
            dither_strength: 0,
            transform: RenderTransform {
                zoom_percent: zoom,
                ..RenderTransform::default()
            },
            style,
        }
    }

    /// The captured placement agrees with TRend's own mapping, for every encoder grid, fit and zoom, and
    /// the CPU reconstruction lands the image where TRend's display-resolution render puts it.
    #[test]
    fn capture_places_pixels_like_trend_and_reconstructs() {
        let pixels = gradient(1920, 1080);
        let view = PixelFrameView::new(
            &pixels,
            1920,
            1080,
            1920 * 4,
            PixelFormat::Rgba8,
            Duration::ZERO,
        )
        .unwrap();
        let mut imager = CellImager::new();
        for style in CellStyle::ALL {
            for (fit, zoom) in [
                (FitMode::Contain, 100),
                (FitMode::Cover, 100),
                (FitMode::Contain, 250),
            ] {
                let job = job(view, 157, 41, style, fit, zoom);
                let mut cells = CellFrame::default();
                imager.render(&job, 1, &mut cells).unwrap();
                let surface = imager.surface().unwrap();
                let frame = capture(surface, &job, "gradient", style.label(), 0.0).unwrap();
                let content = job
                    .image()
                    .mapping(surface.spec())
                    .unwrap()
                    .content()
                    .unwrap();
                assert_eq!(
                    (frame.place.x.s0, frame.place.x.sl),
                    (content.x as usize, content.width as usize)
                );
                assert_eq!(
                    frame.pixels.len(),
                    frame.place.x.stot * frame.place.y.stot * 4
                );
                assert!(
                    frame.place.x.d0 + frame.place.x.dl <= DISPLAY.0
                        && frame.place.y.d0 + frame.place.y.dl <= DISPLAY.1
                );
                let mut out = vec![0u8; DISPLAY.0 * DISPLAY.1 * 4];
                recon::CpuRecon::new(frame.place, frame.beta).run(&frame.pixels, &mut out);
                // A smooth gradient comes back smooth: red grows left to right inside the image.
                let row = frame.place.y.d0 + frame.place.y.dl / 2;
                let at = |x: usize| out[(row * DISPLAY.0 + x) * 4];
                let (left, right) = (
                    frame.place.x.d0 + 2,
                    frame.place.x.d0 + frame.place.x.dl - 3,
                );
                assert!(at(right) > at(left), "{style:?} {fit:?} {zoom}");
            }
        }
    }

    #[test]
    fn sink_dedupes_and_long_polls() {
        let sink = PixelSink::new();
        let frame = PixelFrame {
            seq: 0,
            label: "a".into(),
            encoder: "Sextant",
            cols: 1,
            rows: 1,
            pixels: vec![
                1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255,
            ],
            place: Placement {
                x: Axis {
                    s0: 0,
                    sl: 2,
                    d0: 0,
                    dl: 10,
                    stot: 2,
                    dtot: 10,
                },
                y: Axis {
                    s0: 0,
                    sl: 3,
                    d0: 0,
                    dl: 15,
                    stot: 3,
                    dtot: 15,
                },
            },
            q: (1.0, 1.0),
            beta: (0.0, 0.0),
            encode_ms: 0.0,
        };
        sink.publish(frame.clone());
        assert!(
            sink.current().is_none(),
            "nothing is published while the view is off"
        );
        sink.set_publishing(true);
        sink.publish(frame.clone());
        sink.publish(frame.clone());
        let (seq, latest, _) = sink.wait_newer(0, Duration::from_millis(10)).unwrap();
        assert_eq!((seq, latest.unwrap().seq), (1, 1));
        assert!(sink.wait_newer(1, Duration::from_millis(10)).is_none());
        assert!(frame.meta_json().contains("\"subContent\":[0,0,2,3]"));
    }
}
