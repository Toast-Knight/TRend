use std::ffi::OsStr;
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FileType {
    Folder,
    File,
    Image,
    Video,
    Audio,
    Archive,
    Executable,
    Code,
    Text,
    Pdf,
    /// A 3D model (OBJ, STL, PLY).
    Model,
    Symlink,
    Unknown,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum IconKind {
    Folder,
    File,
    Image,
    Video,
    Audio,
    Archive,
    Executable,
    Code,
    Text,
    Pdf,
    Model,
    Unknown,
    Drive,
    Network,
    Device,
}

#[derive(Clone, Debug)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub kind: FileType,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub permissions: Permissions,
    pub hidden: bool,
    pub extension: Option<String>,
    pub icon_kind: IconKind,
}

impl FileEntry {
    pub fn is_directory(&self) -> bool {
        self.kind == FileType::Folder
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Permissions {
    pub readonly: bool,
    pub executable: bool,
}

#[derive(Clone, Debug)]
pub struct DirectoryListing {
    pub path: PathBuf,
    pub entries: Vec<FileEntry>,
    pub unreadable_entries: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Volume {
    pub name: String,
    pub path: PathBuf,
    pub icon_kind: IconKind,
}

pub trait Filesystem {
    fn volumes(&self) -> io::Result<Vec<Volume>>;
    fn list_directory(&self, path: &Path) -> io::Result<DirectoryListing>;
    fn stat(&self, path: &Path) -> io::Result<FileEntry>;
    fn exists(&self, path: &Path) -> bool;
    fn open(&self, path: &Path) -> io::Result<File>;

    fn parent(&self, path: &Path) -> Option<PathBuf> {
        path.parent().map(Path::to_path_buf)
    }

    fn join(&self, path: &Path, child: &OsStr) -> PathBuf {
        path.join(child)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct LocalFilesystem;

impl Filesystem for LocalFilesystem {
    fn volumes(&self) -> io::Result<Vec<Volume>> {
        Ok(platform_volumes())
    }

    fn list_directory(&self, path: &Path) -> io::Result<DirectoryListing> {
        let mut entries = Vec::new();
        let mut unreadable_entries = 0;
        for result in fs::read_dir(path)? {
            match result.and_then(|entry| entry_from_path(entry.path())) {
                Ok(entry) => entries.push(entry),
                Err(_) => unreadable_entries += 1,
            }
        }
        entries.sort_by(|left, right| {
            right
                .is_directory()
                .cmp(&left.is_directory())
                .then_with(|| left.name.to_lowercase().cmp(&right.name.to_lowercase()))
        });
        Ok(DirectoryListing {
            path: path.to_path_buf(),
            entries,
            unreadable_entries,
        })
    }

    fn stat(&self, path: &Path) -> io::Result<FileEntry> {
        entry_from_path(path.to_path_buf())
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn open(&self, path: &Path) -> io::Result<File> {
        File::open(path)
    }
}

fn entry_from_path(path: PathBuf) -> io::Result<FileEntry> {
    let metadata = fs::symlink_metadata(&path)?;
    let extension = path
        .extension()
        .and_then(OsStr::to_str)
        .map(|value| value.to_ascii_lowercase());
    let permissions = Permissions {
        readonly: metadata.permissions().readonly(),
        executable: is_executable(&path, &metadata),
    };
    let kind = classify(&metadata, extension.as_deref(), permissions.executable);
    let name = path
        .file_name()
        .unwrap_or_else(|| path.as_os_str())
        .to_string_lossy()
        .into_owned();
    Ok(FileEntry {
        hidden: is_hidden(&name, &metadata),
        icon_kind: icon_for(kind),
        name,
        path,
        kind,
        size: metadata.len(),
        modified: metadata.modified().ok(),
        permissions,
        extension,
    })
}

fn classify(metadata: &Metadata, extension: Option<&str>, executable: bool) -> FileType {
    if metadata.file_type().is_symlink() {
        return FileType::Symlink;
    }
    if metadata.is_dir() {
        return FileType::Folder;
    }
    let extension = extension.unwrap_or_default();
    if matches!(
        extension,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg"
    ) {
        FileType::Image
    } else if matches!(extension, "mp4" | "mkv" | "mov" | "avi" | "webm" | "m4v") {
        FileType::Video
    } else if matches!(extension, "mp3" | "wav" | "flac" | "ogg" | "m4a" | "aac") {
        FileType::Audio
    } else if matches!(
        extension,
        "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz"
    ) {
        FileType::Archive
    } else if extension == "pdf" {
        FileType::Pdf
    } else if trend_3d::ModelFormat::from_extension(extension).is_some()
        || crate::plugins::is_model_extension(extension)
    {
        FileType::Model
    } else if matches!(
        extension,
        "rs" | "py"
            | "js"
            | "ts"
            | "tsx"
            | "jsx"
            | "c"
            | "h"
            | "cpp"
            | "hpp"
            | "go"
            | "java"
            | "kt"
            | "swift"
            | "sh"
            | "ps1"
            | "toml"
            | "yaml"
            | "yml"
            | "json"
            | "xml"
            | "html"
            | "css"
    ) {
        FileType::Code
    } else if matches!(extension, "txt" | "md" | "log" | "csv" | "rtf") {
        FileType::Text
    } else if executable || matches!(extension, "exe" | "com" | "bat" | "cmd" | "appimage") {
        FileType::Executable
    } else if metadata.is_file() {
        FileType::File
    } else {
        FileType::Unknown
    }
}

fn icon_for(kind: FileType) -> IconKind {
    match kind {
        FileType::Folder => IconKind::Folder,
        FileType::Image => IconKind::Image,
        FileType::Video => IconKind::Video,
        FileType::Audio => IconKind::Audio,
        FileType::Archive => IconKind::Archive,
        FileType::Executable => IconKind::Executable,
        FileType::Code => IconKind::Code,
        FileType::Text => IconKind::Text,
        FileType::Pdf => IconKind::Pdf,
        FileType::Model => IconKind::Model,
        FileType::Unknown => IconKind::Unknown,
        FileType::File | FileType::Symlink => IconKind::File,
    }
}

#[cfg(unix)]
fn is_executable(_: &Path, metadata: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(path: &Path, _: &Metadata) -> bool {
    matches!(
        path.extension()
            .and_then(OsStr::to_str)
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("exe" | "com" | "bat" | "cmd")
    )
}

#[cfg(windows)]
fn is_hidden(name: &str, metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    name.starts_with('.') || metadata.file_attributes() & 0x2 != 0
}

#[cfg(not(windows))]
fn is_hidden(name: &str, _: &Metadata) -> bool {
    name.starts_with('.')
}

#[cfg(windows)]
fn platform_volumes() -> Vec<Volume> {
    ('A'..='Z')
        .map(|letter| PathBuf::from(format!("{letter}:\\")))
        .filter(|path| path.exists())
        .map(|path| Volume {
            name: path.display().to_string(),
            path,
            icon_kind: IconKind::Drive,
        })
        .collect()
}

#[cfg(not(windows))]
fn platform_volumes() -> Vec<Volume> {
    vec![Volume {
        name: "Filesystem".into(),
        path: PathBuf::from("/"),
        icon_kind: IconKind::Drive,
    }]
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn lists_and_classifies_names_without_losing_unicode_or_spaces() {
        let directory = tempdir().unwrap();
        fs::create_dir(directory.path().join("Folder name")).unwrap();
        File::create(directory.path().join("résumé.md"))
            .unwrap()
            .write_all(b"hello")
            .unwrap();
        File::create(directory.path().join("clip.MP4")).unwrap();
        File::create(directory.path().join("odd.weird-extension")).unwrap();
        File::create(directory.path().join(".hidden")).unwrap();

        let listing = LocalFilesystem.list_directory(directory.path()).unwrap();

        assert_eq!(listing.entries[0].kind, FileType::Folder);
        assert_eq!(listing.entries.len(), 5);
        assert_eq!(
            listing
                .entries
                .iter()
                .find(|entry| entry.name == "résumé.md")
                .unwrap()
                .kind,
            FileType::Text
        );
        assert_eq!(
            listing
                .entries
                .iter()
                .find(|entry| entry.name == "clip.MP4")
                .unwrap()
                .kind,
            FileType::Video
        );
        assert!(
            listing
                .entries
                .iter()
                .find(|entry| entry.name == ".hidden")
                .unwrap()
                .hidden
        );
    }

    #[test]
    fn empty_directory_has_no_entries() {
        let directory = tempdir().unwrap();
        let listing = LocalFilesystem.list_directory(directory.path()).unwrap();
        assert!(listing.entries.is_empty());
    }

    #[test]
    fn large_directory_is_stably_sorted() {
        let directory = tempdir().unwrap();
        for index in (0..300).rev() {
            File::create(directory.path().join(format!("item {index:03}.txt"))).unwrap();
        }
        let listing = LocalFilesystem.list_directory(directory.path()).unwrap();
        assert_eq!(listing.entries.len(), 300);
        assert_eq!(listing.entries[0].name, "item 000.txt");
        assert_eq!(listing.entries[299].name, "item 299.txt");
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_reported_without_following_them() {
        use std::os::unix::fs::symlink;
        let directory = tempdir().unwrap();
        symlink("missing", directory.path().join("link")).unwrap();
        let listing = LocalFilesystem.list_directory(directory.path()).unwrap();
        assert_eq!(listing.entries[0].kind, FileType::Symlink);
    }
}
