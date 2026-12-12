//! Pictures loaded in the background and kept ready to draw.

use std::collections::HashMap;
use std::hash::Hash;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

use trend::{PixelBuffer, PixelFrameView};
use trend_ui::Fit;

/// How a thumbnail stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThumbState {
    /// Asked for, not there yet.
    Loading,
    /// Loaded, and can be drawn.
    Ready,
    /// It could not be loaded, and will not be tried again until it is forgotten.
    Failed,
}

/// `picture` no larger than `edge` pixels on its longer side, as a buffer of its own.
pub(crate) fn shrunk(picture: PixelFrameView<'_>, edge: u32) -> Option<PixelBuffer> {
    let (wide, tall) = (picture.width(), picture.height());
    if wide == 0 || tall == 0 {
        return None;
    }
    let longer = wide.max(tall);
    let (width, height) = if longer > edge {
        (
            (u64::from(wide) * u64::from(edge) / u64::from(longer)).max(1) as u32,
            (u64::from(tall) * u64::from(edge) / u64::from(longer)).max(1) as u32,
        )
    } else {
        (wide, tall)
    };
    let mut out = PixelBuffer::new(width, height).ok()?;
    out.view_mut()
        .draw_image_smooth(picture, 0, 0, width, height);
    Some(out)
}

/// Where a picture of `source` pixels goes in a space of `room` pixels: its top left corner
/// and its size. `shape` is how wide a pixel of the room is next to its height.
pub(crate) fn placed(
    source: (u32, u32),
    room: (u32, u32),
    fit: Fit,
    shape: f32,
) -> (i32, i32, u32, u32) {
    let (across, down) = (room.0 as f32, room.1 as f32);
    let (wide, tall) = (source.0.max(1) as f32, source.1.max(1) as f32);
    let (fit_across, fit_down) = (across * shape / wide, down / tall);
    let scale = match fit {
        Fit::Contain => fit_across.min(fit_down),
        Fit::Cover => fit_across.max(fit_down),
        Fit::Stretch => 0.0,
    };
    let (width, height) = if fit == Fit::Stretch {
        (across, down)
    } else {
        (wide * scale / shape, tall * scale)
    };
    let (width, height) = (width.round().max(1.0), height.round().max(1.0));
    (
        ((across - width) / 2.0).round() as i32,
        ((down - height) / 2.0).round() as i32,
        width as u32,
        height as u32,
    )
}

struct Queue<K> {
    /// Newest last: what was asked for most recently is loaded first.
    wanted: Vec<K>,
    closed: bool,
}

struct Shared<K> {
    queue: Mutex<Queue<K>>,
    wake: Condvar,
}

enum Entry {
    Loading,
    Ready { picture: PixelBuffer, used: u64 },
    Failed,
}

struct Sized {
    picture: PixelBuffer,
    used: u64,
}

/// The most requests kept waiting. Beyond it the oldest are dropped, and asked for again if
/// their picture is still wanted: what scrolled out of view does not hold up what is in it.
const WAITING: usize = 256;

/// Thumbnails by key: asked for when first drawn, loaded on background threads, kept in memory
/// up to a limit, and scaled once for each size they are drawn at.
///
/// The key is whatever names a picture in your program: a path, an id, a URL. The loader turns
/// a key into pixels and runs off the main thread, so it may read files or wait on a network.
/// Draw one with [`crate::MediaUi::thumbnail`].
pub struct Thumbnails<K> {
    shared: Arc<Shared<K>>,
    results: Receiver<(K, Option<PixelBuffer>)>,
    /// Kept so that pictures given directly can be handed over the same way.
    entries: HashMap<K, Entry>,
    sized: HashMap<(K, u32, u32, u8), Sized>,
    tick: u64,
    bytes: usize,
    limit: usize,
    edge: u32,
}

fn weight(picture: &PixelBuffer) -> usize {
    picture.width() as usize * picture.height() as usize * 4
}

impl<K: Clone + Eq + Hash + Send + 'static> Thumbnails<K> {
    /// Thumbnails loaded by `loader` on `workers` background threads. The loader returns the
    /// picture at any size; it is made smaller before it is kept.
    pub fn new(
        workers: usize,
        loader: impl Fn(&K) -> Option<PixelBuffer> + Send + Sync + 'static,
    ) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue {
                wanted: Vec::new(),
                closed: false,
            }),
            wake: Condvar::new(),
        });
        let (sender, results) = channel();
        let loader = Arc::new(loader);
        const EDGE: u32 = 512;
        for _ in 0..workers.clamp(1, 16) {
            let (shared, sender, loader) = (shared.clone(), sender.clone(), loader.clone());
            std::thread::spawn(move || work(&shared, &sender, &*loader, EDGE));
        }
        Self {
            shared,
            results,
            entries: HashMap::new(),
            sized: HashMap::new(),
            tick: 0,
            bytes: 0,
            limit: 96 << 20,
            edge: EDGE,
        }
    }

    /// How many bytes of pictures to keep in memory (96 MB unless set). When there are more,
    /// the ones drawn longest ago go first, and load again if they are drawn again.
    pub fn with_limit(mut self, bytes: usize) -> Self {
        self.limit = bytes.max(1 << 20);
        self
    }

    /// Takes in what the background threads have finished. Returns whether anything arrived,
    /// which is when to draw again. Drawing a thumbnail does this by itself.
    pub fn poll(&mut self) -> bool {
        let mut arrived = false;
        while let Ok((key, picture)) = self.results.try_recv() {
            arrived = true;
            // Forgotten while it was loading: not wanted any more.
            if !matches!(self.entries.get(&key), Some(Entry::Loading)) {
                continue;
            }
            self.keep(key, picture);
        }
        arrived
    }

    fn keep(&mut self, key: K, picture: Option<PixelBuffer>) {
        self.forget(&key);
        // Arriving counts as being used: of pictures that came one after another and were
        // never drawn, the latest is the last to go.
        self.tick += 1;
        let entry = match picture {
            Some(picture) => {
                self.bytes += weight(&picture);
                Entry::Ready {
                    picture,
                    used: self.tick,
                }
            }
            None => Entry::Failed,
        };
        self.entries.insert(key, entry);
        self.trim();
    }

    /// Drops the pictures drawn longest ago until what is kept is within the limit.
    fn trim(&mut self) {
        while self.bytes > self.limit {
            let oldest_sized = self
                .sized
                .iter()
                .min_by_key(|(_, sized)| sized.used)
                .map(|(key, sized)| (key.clone(), sized.used));
            let oldest = self
                .entries
                .iter()
                .filter_map(|(key, entry)| match entry {
                    Entry::Ready { used, .. } => Some((key.clone(), *used)),
                    _ => None,
                })
                .min_by_key(|(_, used)| *used);
            match (oldest_sized, oldest) {
                // A scaled copy can be made again from its picture, so it goes first.
                (Some((key, used)), other) if other.as_ref().is_none_or(|(_, o)| used <= *o) => {
                    if let Some(sized) = self.sized.remove(&key) {
                        self.bytes -= weight(&sized.picture);
                    }
                }
                (_, Some((key, _))) => self.forget(&key),
                _ => break,
            }
        }
    }

    /// Asks for `key`'s picture if it has not been asked for. Drawing a thumbnail does this.
    pub fn request(&mut self, key: &K) {
        if self.entries.contains_key(key) {
            return;
        }
        self.entries.insert(key.clone(), Entry::Loading);
        let dropped = {
            let mut queue = self
                .shared
                .queue
                .lock()
                .unwrap_or_else(|held| held.into_inner());
            queue.wanted.push(key.clone());
            let extra = queue.wanted.len().saturating_sub(WAITING);
            queue.wanted.drain(..extra).collect::<Vec<_>>()
        };
        for key in dropped {
            self.entries.remove(&key);
        }
        self.shared.wake.notify_one();
    }

    /// Gives `key` a picture directly, for a program that gets its pictures its own way.
    pub fn put(&mut self, key: K, picture: PixelFrameView<'_>) {
        let picture = shrunk(picture, self.edge);
        self.keep(key, picture);
    }

    /// Gives `key` a picture from the bytes of a PNG, JPEG, BMP or TIFF file (and WebP with
    /// that feature). Returns whether they could be read.
    pub fn put_bytes(&mut self, key: K, bytes: &[u8]) -> bool {
        match trend_image::decode(bytes, trend_image::DecodeLimits::default()) {
            Ok(image) => {
                self.put(key, image.as_view());
                true
            }
            Err(_) => {
                self.keep(key, None);
                false
            }
        }
    }

    /// How `key`'s picture stands, or `None` if it has never been asked for.
    pub fn state(&self, key: &K) -> Option<ThumbState> {
        self.entries.get(key).map(|entry| match entry {
            Entry::Loading => ThumbState::Loading,
            Entry::Ready { .. } => ThumbState::Ready,
            Entry::Failed => ThumbState::Failed,
        })
    }

    /// How many pictures are still on their way. While this is not zero, a program that only
    /// draws when something happens should keep calling [`Self::poll`].
    pub fn pending(&self) -> usize {
        self.entries
            .values()
            .filter(|entry| matches!(entry, Entry::Loading))
            .count()
    }

    /// How many bytes of pictures are kept.
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// `key`'s picture as it is kept: no larger than 512 pixels on its longer side.
    pub fn get(&mut self, key: &K) -> Option<&PixelBuffer> {
        self.tick += 1;
        match self.entries.get_mut(key) {
            Some(Entry::Ready { picture, used }) => {
                *used = self.tick;
                Some(picture)
            }
            _ => None,
        }
    }

    /// `key`'s picture made to fill exactly `width` by `height` pixels as `fit` says, with
    /// anything it does not cover left clear. `shape` is how wide one of those pixels is next
    /// to its height (1 for square ones). The scaled picture is kept, so asking again for the
    /// same size costs nothing.
    pub fn sized(
        &mut self,
        key: &K,
        width: u32,
        height: u32,
        fit: Fit,
        shape: f32,
    ) -> Option<&PixelBuffer> {
        if width == 0 || height == 0 {
            return None;
        }
        self.tick += 1;
        let tick = self.tick;
        let slot = (key.clone(), width, height, fit as u8);
        if !self.sized.contains_key(&slot) {
            let Some(Entry::Ready { picture, used }) = self.entries.get_mut(key) else {
                return None;
            };
            *used = tick;
            let (x, y, wide, tall) = placed(
                (picture.width(), picture.height()),
                (width, height),
                fit,
                shape,
            );
            let mut scaled = PixelBuffer::new(width, height).ok()?;
            scaled
                .view_mut()
                .draw_image_smooth(picture.view(), x, y, wide, tall);
            self.bytes += weight(&scaled);
            self.sized.insert(
                slot.clone(),
                Sized {
                    picture: scaled,
                    used: tick,
                },
            );
            self.trim();
        }
        if let Some(Entry::Ready { used, .. }) = self.entries.get_mut(key) {
            *used = tick;
        }
        let sized = self.sized.get_mut(&slot)?;
        sized.used = tick;
        Some(&sized.picture)
    }

    /// Lets go of `key`'s picture, so that it loads afresh the next time it is drawn: for a
    /// file that has changed, or one that failed and is worth another try.
    pub fn forget(&mut self, key: &K) {
        if let Some(Entry::Ready { picture, .. }) = self.entries.remove(key) {
            self.bytes -= weight(&picture);
        }
        let mut freed = 0;
        self.sized.retain(|(owner, ..), sized| {
            if owner == key {
                freed += weight(&sized.picture);
                false
            } else {
                true
            }
        });
        self.bytes -= freed;
    }

    /// Lets go of everything.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.sized.clear();
        self.bytes = 0;
        let mut queue = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|held| held.into_inner());
        queue.wanted.clear();
    }
}

impl Thumbnails<PathBuf> {
    /// Thumbnails of files, by path: images, and the first frame of animations and videos, in
    /// whatever formats this build of `trend-media` reads.
    pub fn files(workers: usize) -> Self {
        Self::new(workers, |path: &PathBuf| {
            let mut source =
                trend_media::MediaSource::open(path, trend_media::MediaLimits::default()).ok()?;
            let frame = source.representative_frame().ok()??;
            // Made small here, on the worker, before the whole picture crosses threads.
            shrunk(frame, 512)
        })
    }
}

impl<K> Drop for Thumbnails<K> {
    fn drop(&mut self) {
        let mut queue = self
            .shared
            .queue
            .lock()
            .unwrap_or_else(|held| held.into_inner());
        queue.closed = true;
        queue.wanted.clear();
        drop(queue);
        self.shared.wake.notify_all();
    }
}

fn work<K: Clone>(
    shared: &Shared<K>,
    sender: &Sender<(K, Option<PixelBuffer>)>,
    loader: &(dyn Fn(&K) -> Option<PixelBuffer> + Send + Sync),
    edge: u32,
) {
    loop {
        let key = {
            let mut queue = shared.queue.lock().unwrap_or_else(|held| held.into_inner());
            loop {
                if queue.closed {
                    return;
                }
                if let Some(key) = queue.wanted.pop() {
                    break key;
                }
                queue = shared
                    .wake
                    .wait(queue)
                    .unwrap_or_else(|held| held.into_inner());
            }
        };
        let picture = loader(&key).and_then(|picture| {
            if picture.width().max(picture.height()) > edge {
                shrunk(picture.view(), edge)
            } else {
                Some(picture)
            }
        });
        if sender.send((key, picture)).is_err() {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_placed_by_its_fit() {
        // 200 × 100 into 50 × 50 square pixels.
        assert_eq!(
            placed((200, 100), (50, 50), Fit::Contain, 1.0),
            (0, 13, 50, 25)
        );
        assert_eq!(
            placed((200, 100), (50, 50), Fit::Cover, 1.0),
            (-25, 0, 100, 50)
        );
        assert_eq!(
            placed((200, 100), (50, 50), Fit::Stretch, 1.0),
            (0, 0, 50, 50)
        );
        // Pixels half as wide as tall: the same picture needs twice as many across.
        assert_eq!(
            placed((100, 100), (40, 20), Fit::Contain, 0.5),
            (0, 0, 40, 20)
        );
    }

    #[test]
    fn a_large_picture_is_made_smaller_and_a_small_one_kept() {
        let big = PixelBuffer::new(1000, 500).unwrap();
        let small = shrunk(big.view(), 512).unwrap();
        assert_eq!((small.width(), small.height()), (512, 256));
        let tiny = PixelBuffer::new(20, 10).unwrap();
        let same = shrunk(tiny.view(), 512).unwrap();
        assert_eq!((same.width(), same.height()), (20, 10));
    }
}
