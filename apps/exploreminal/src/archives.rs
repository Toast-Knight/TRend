//! Browsing archives like folders: an archive is unpacked once, in the background, into
//! ExploreMinal's cache, and then opened there. The archive itself is never changed.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::UNIX_EPOCH;

use exploreminal_plugin::{UnpackError, UnpackLimits, UnpackProgress, UnpackSummary};

use crate::plugins;

/// `<folder>.<suffix>` next to `folder`. Cache folder names contain no dots, so this never
/// clashes with another archive's folder.
fn sibling(folder: &Path, suffix: &str) -> PathBuf {
    let name = folder
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    folder.with_file_name(format!("{name}.{suffix}"))
}

/// Marks a completely unpacked archive: a file next to its folder, so nothing extra appears
/// among the archive's contents.
fn marker(folder: &Path) -> PathBuf {
    sibling(folder, "done")
}
/// The cache is trimmed to this size (least recently opened first) when ExploreMinal starts.
const CACHE_LIMIT_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// What the explorer should do after an archive request or a poll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchiveEvent {
    /// The archive's contents are ready in this folder.
    Open {
        folder: PathBuf,
        archive: String,
    },
    /// Unpacking is under way.
    Status(String),
    Failed(String),
}

enum Message {
    Progress(UnpackProgress),
    Done(Result<UnpackSummary, String>),
}

struct Job {
    name: String,
    destination: PathBuf,
    receiver: Receiver<Message>,
    cancel: Arc<AtomicBool>,
    progress: UnpackProgress,
}

/// Unpacks archives into the cache, one at a time.
pub struct ArchiveBrowser {
    root: Option<PathBuf>,
    job: Option<Job>,
}

impl std::fmt::Debug for ArchiveBrowser {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ArchiveBrowser")
            .field("root", &self.root)
            .field("busy", &self.job.is_some())
            .finish()
    }
}

impl Default for ArchiveBrowser {
    fn default() -> Self {
        let browser = Self::with_root(default_root());
        browser.prune_in_background();
        browser
    }
}

/// `%LOCALAPPDATA%\ExploreMinal-TRend\archives`, or `~/.cache/exploreminal-trend/archives`.
fn default_root() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(|base| PathBuf::from(base).join("ExploreMinal-TRend"))
        .or_else(|| {
            std::env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
                .map(|base| base.join("exploreminal-trend"))
        })
        .map(|base| base.join("archives"))
}

impl ArchiveBrowser {
    pub fn with_root(root: Option<PathBuf>) -> Self {
        Self { root, job: None }
    }

    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    /// The cache folder for one version of `archive` (its path, size and time).
    fn destination(&self, archive: &Path) -> Option<PathBuf> {
        let root = self.root.as_ref()?;
        let metadata = fs::metadata(archive).ok()?;
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_nanos());
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let key = format!("{}|{}|{modified}", archive.display(), metadata.len());
        for byte in key.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        let stem: String = archive
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default()
            .chars()
            .map(|character| {
                if character.is_alphanumeric() || matches!(character, '-' | '_') {
                    character
                } else {
                    '_'
                }
            })
            .take(48)
            .collect();
        Some(root.join(format!("{stem}-{hash:016x}")))
    }

    /// Opens `archive`: at once if it was unpacked before, otherwise starts unpacking it.
    pub fn open(&mut self, archive: &Path) -> ArchiveEvent {
        let name = archive
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let Some(plugin) = plugins::registry().archive_for(archive) else {
            return ArchiveEvent::Failed(format!("{name} is not an archive ExploreMinal can open"));
        };
        let Some(destination) = self.destination(archive) else {
            return ArchiveEvent::Failed("no cache folder for unpacked archives".into());
        };
        if marker(&destination).exists() && destination.is_dir() {
            // Mark as recently used, so pruning keeps it.
            let _ = fs::write(marker(&destination), b"");
            return ArchiveEvent::Open {
                folder: content_folder(&destination),
                archive: name,
            };
        }
        if let Some(job) = &self.job {
            return ArchiveEvent::Status(format!("Still unpacking {}...", job.name));
        }
        let partial = sibling(&destination, "partial");
        let _ = fs::remove_dir_all(&partial);
        if let Err(error) = fs::create_dir_all(&partial) {
            return ArchiveEvent::Failed(format!("cannot unpack {name}: {error}"));
        }
        let (sender, receiver) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&cancel);
        let archive_path = archive.to_path_buf();
        let target = destination.clone();
        // The plug-in registry lives for the whole program, so the thread can use it.
        let plugin_name = plugin.name();
        let spawned = thread::Builder::new()
            .name("exploreminal-unpack".into())
            .spawn(move || {
                let Some(plugin) = plugins::registry()
                    .archives()
                    .iter()
                    .find(|plugin| plugin.name() == plugin_name)
                else {
                    let _ = sender.send(Message::Done(Err("archive plug-in missing".into())));
                    return;
                };
                let progress_sender = sender.clone();
                let result = plugin
                    .unpack(
                        &archive_path,
                        &partial,
                        UnpackLimits::default(),
                        &mut |progress| {
                            let _ = progress_sender.send(Message::Progress(progress));
                            !stop.load(Ordering::Relaxed)
                        },
                    )
                    .map_err(|error| match error {
                        UnpackError::Cancelled => "cancelled".to_owned(),
                        other => other.to_string(),
                    })
                    .and_then(|summary| {
                        let _ = fs::remove_dir_all(&target);
                        fs::rename(&partial, &target)
                            .and_then(|()| fs::write(marker(&target), b""))
                            .map(|()| summary)
                            .map_err(|error| error.to_string())
                    });
                if result.is_err() {
                    let _ = fs::remove_dir_all(&partial);
                }
                let _ = sender.send(Message::Done(result));
            });
        if let Err(error) = spawned {
            return ArchiveEvent::Failed(error.to_string());
        }
        self.job = Some(Job {
            name: name.clone(),
            destination,
            receiver,
            cancel,
            progress: UnpackProgress::default(),
        });
        ArchiveEvent::Status(format!("Unpacking {name}..."))
    }

    /// Progress or the end of the current unpacking, if anything happened.
    pub fn poll(&mut self) -> Option<ArchiveEvent> {
        let job = self.job.as_mut()?;
        let mut changed = false;
        loop {
            match job.receiver.try_recv() {
                Ok(Message::Progress(progress)) => {
                    job.progress = progress;
                    changed = true;
                }
                Ok(Message::Done(result)) => {
                    let job = self.job.take().expect("job exists");
                    return Some(match result {
                        Ok(_) => ArchiveEvent::Open {
                            folder: content_folder(&job.destination),
                            archive: job.name,
                        },
                        Err(error) => ArchiveEvent::Failed(format!("{}: {error}", job.name)),
                    });
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let job = self.job.take().expect("job exists");
                    return Some(ArchiveEvent::Failed(format!(
                        "{}: unpacking stopped",
                        job.name
                    )));
                }
            }
        }
        changed.then(|| {
            let progress = job.progress;
            let files = match progress.files_total {
                Some(total) => format!("{}/{total} files", progress.files_done),
                None => format!("{} files", progress.files_done),
            };
            ArchiveEvent::Status(format!(
                "Unpacking {}: {files}, {:.0} MB",
                job.name,
                progress.bytes_done as f64 / 1_048_576.0
            ))
        })
    }

    /// Stops the current unpacking; its partial files are removed.
    pub fn cancel(&mut self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn prune_in_background(&self) {
        let Some(root) = self.root.clone() else {
            return;
        };
        let _ = thread::Builder::new()
            .name("exploreminal-archive-prune".into())
            .spawn(move || prune(&root, CACHE_LIMIT_BYTES));
    }
}

/// The folder to show for an unpacked archive: the archive's own top folder when it wraps
/// everything in one (as most packs do).
fn content_folder(destination: &Path) -> PathBuf {
    let mut folder = destination.to_path_buf();
    for _ in 0..2 {
        let Ok(entries) = fs::read_dir(&folder) else {
            break;
        };
        let entries: Vec<_> = entries.flatten().collect();
        match entries.as_slice() {
            [only] if only.file_type().is_ok_and(|kind| kind.is_dir()) => folder = only.path(),
            _ => break,
        }
    }
    folder
}

fn folder_size(folder: &Path) -> u64 {
    let mut total = 0;
    let mut pending = vec![folder.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(entry.path()),
                Ok(_) => total += entry.metadata().map_or(0, |metadata| metadata.len()),
                Err(_) => {}
            }
        }
    }
    total
}

/// Removes leftovers of interrupted unpacking, then the least recently opened archives until the
/// cache is under `limit`.
pub fn prune(root: &Path, limit: u64) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    let mut unpacked = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if !marker(&path).exists() {
            // Interrupted unpacking (a `.partial` folder, or a folder without its marker).
            let _ = fs::remove_dir_all(&path);
            continue;
        }
        let used = fs::metadata(marker(&path))
            .and_then(|metadata| metadata.modified())
            .unwrap_or(UNIX_EPOCH);
        unpacked.push((used, folder_size(&path), path));
    }
    let mut total: u64 = unpacked.iter().map(|(_, size, _)| size).sum();
    unpacked.sort_by_key(|(used, _, _)| *used);
    for (_, size, path) in unpacked {
        if total <= limit {
            break;
        }
        if fs::remove_dir_all(&path).is_ok() {
            let _ = fs::remove_file(marker(&path));
            total = total.saturating_sub(size);
        }
    }
}
