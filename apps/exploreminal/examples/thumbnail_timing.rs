//! Measures how long a folder's grid previews take to load: cold (decode every file), from the disk
//! cache (a later run), and on returning to the folder (memory cache).
//!
//! `cargo run --release --example thumbnail_timing -- <folder> [card-width] [card-height]`

use std::path::PathBuf;
use std::time::{Duration, Instant};

use exploreminal::filesystem::{Filesystem, LocalFilesystem};
use exploreminal::media::ThumbnailManager;
use exploreminal::settings::{CellStyle, DitherLevel, RenderSampling};
use exploreminal::thumbcache::ThumbnailStore;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let folder = PathBuf::from(arguments.next().expect("usage: thumbnail_timing <folder>"));
    let width: u16 = arguments.next().map_or(21, |value| value.parse().unwrap());
    let height: u16 = arguments.next().map_or(7, |value| value.parse().unwrap());
    let listing = LocalFilesystem
        .list_directory(&folder)
        .expect("folder is readable");
    let cache = std::env::temp_dir().join(format!("thumbnail-timing-{}", std::process::id()));
    let store = ThumbnailStore::at(&cache);

    let run = |label: &str, manager: &mut ThumbnailManager| {
        manager.set_context(&folder);
        let started = Instant::now();
        let mut first = None;
        loop {
            let mut ready = 0;
            for entry in &listing.entries {
                let shown = manager
                    .thumbnail(
                        entry,
                        width,
                        height,
                        RenderSampling::Balanced,
                        DitherLevel::Off,
                        CellStyle::Sextant,
                    )
                    .unwrap()
                    .is_some();
                ready += usize::from(shown);
            }
            if ready > 0 && first.is_none() {
                first = Some(started.elapsed());
            }
            if !manager.is_loading() {
                println!(
                    "{label:>22}: {ready:>3} previews, first after {:>7.1} ms, all after {:>8.1} ms  {:?}",
                    first.unwrap_or_default().as_secs_f64() * 1000.0,
                    started.elapsed().as_secs_f64() * 1000.0,
                    manager.stats()
                );
                break;
            }
            // The app redraws on a 50 ms input poll; a faster loop here only measures sooner.
            std::thread::sleep(Duration::from_millis(2));
        }
    };

    let mut first_run = ThumbnailManager::with_store(store.clone());
    run("cold (decode)", &mut first_run);
    first_run.set_context(&std::env::temp_dir());
    run("back to folder (memory)", &mut first_run);
    drop(first_run);
    let mut second_run = ThumbnailManager::with_store(store.clone());
    run("next run (disk cache)", &mut second_run);
    println!(
        "{:>22}: {:.1} MB for {} entries",
        "disk cache",
        store.size_on_disk() as f64 / 1_048_576.0,
        listing.entries.len()
    );
    let _ = std::fs::remove_dir_all(cache);
}
