//! What the home page lists: the files of the user's folders, sorted into the tabs, and the space left on the disk.
//!
//! It is the counterpart of `DeviceFileCatalog.kt` on the phone. The folders are the ones every PC has: Downloads,
//! Documents, Pictures, Videos, Music and the Desktop. They are walked a few levels deep, once at the start and again
//! when the user asks, and never in the middle of a transfer.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use walkdir::WalkDir;

pub const DOCUMENTS: u8 = 1;
pub const DOWNLOADS: u8 = 2;
pub const VIDEOS: u8 = 4;
pub const AUDIO: u8 = 8;
pub const APPS: u8 = 16;
pub const IMAGES: u8 = 32;

/// How many levels below a folder are visited.
const DEPTH: usize = 5;
/// The list keeps this many files, the most recent first.
const MAX_FILES: usize = 8_000;
/// A folder with an enormous number of entries is cut here, so the first scan stays quick.
const MAX_VISITED: usize = 80_000;
/// Folders that hold the work of programs, not the files of the user.
const SKIPPED_FOLDERS: [&str; 5] = ["node_modules", "target", "__pycache__", "venv", "AppData"];

const DOCUMENT_EXTENSIONS: [&str; 15] = [
    "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "csv", "odt", "ods", "epub", "md", "rtf", "json",
];
const VIDEO_EXTENSIONS: [&str; 7] = ["mp4", "mkv", "avi", "mov", "webm", "wmv", "m4v"];
const AUDIO_EXTENSIONS: [&str; 7] = ["mp3", "wav", "flac", "aac", "ogg", "m4a", "opus"];
const APP_EXTENSIONS: [&str; 6] = ["exe", "msi", "appimage", "deb", "rpm", "apk"];
const IMAGE_EXTENSIONS: [&str; 8] = ["jpg", "jpeg", "png", "gif", "webp", "bmp", "heic", "svg"];

/// One file of the list.
#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    /// Seconds since 1970.
    pub modified: u64,
    /// The tabs the file belongs to, as a mix of the constants above.
    pub kinds: u8,
}

/// The tab behind a chip: 0 is All, which is every file. The recent tab is not a tab of files.
pub fn tab_mask(tab: i32) -> Option<u8> {
    match tab {
        1 => Some(DOCUMENTS),
        2 => Some(DOWNLOADS),
        3 => Some(VIDEOS),
        4 => Some(AUDIO),
        5 => Some(APPS),
        6 => Some(IMAGES),
        _ => None,
    }
}

fn extension(path: &Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// The tabs a file belongs to. A file in the Downloads folder is in Downloads, whatever its type, and also in the
/// tab of its type.
pub fn kinds_of(path: &Path, downloads: Option<&Path>) -> u8 {
    let ext = extension(path);
    let ext = ext.as_str();
    let mut kinds = 0;
    if DOCUMENT_EXTENSIONS.contains(&ext) {
        kinds |= DOCUMENTS;
    }
    if VIDEO_EXTENSIONS.contains(&ext) {
        kinds |= VIDEOS;
    }
    if AUDIO_EXTENSIONS.contains(&ext) {
        kinds |= AUDIO;
    }
    if APP_EXTENSIONS.contains(&ext) {
        kinds |= APPS;
    }
    if IMAGE_EXTENSIONS.contains(&ext) {
        kinds |= IMAGES;
    }
    if downloads.is_some_and(|folder| path.starts_with(folder)) {
        kinds |= DOWNLOADS;
    }
    kinds
}

/// The colour family of a file, by its type first and then by its folder: the first tab it belongs to.
pub fn family(kinds: u8) -> u8 {
    [DOCUMENTS, VIDEOS, AUDIO, APPS, IMAGES, DOWNLOADS]
        .into_iter()
        .find(|kind| kinds & kind != 0)
        .unwrap_or(0)
}

/// The letters on the icon of a file: its extension, at most four.
pub fn badge(path: &Path) -> String {
    let ext = extension(path).to_uppercase();
    if ext.is_empty() {
        "FILE".to_string()
    } else {
        ext.chars().take(4).collect()
    }
}

/// The folders to walk.
pub fn roots() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = [
        dirs::download_dir(),
        dirs::document_dir(),
        dirs::picture_dir(),
        dirs::video_dir(),
        dirs::audio_dir(),
        dirs::desktop_dir(),
    ]
    .into_iter()
    .flatten()
    .filter(|p| p.is_dir())
    .collect();
    found.sort();
    found.dedup();
    found
}

/// Walks `roots` and lists the files, the most recent first.
pub fn scan_in(roots: &[PathBuf], downloads: Option<&Path>) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut visited = 0usize;
    for root in roots {
        let walker = WalkDir::new(root)
            .max_depth(DEPTH)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                entry.depth() == 0
                    || !(name.starts_with('.')
                        || (entry.file_type().is_dir() && SKIPPED_FOLDERS.contains(&name.as_ref())))
            });
        for entry in walker.flatten() {
            visited += 1;
            if visited > MAX_VISITED {
                break;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let modified = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            entries.push(Entry {
                kinds: kinds_of(entry.path(), downloads),
                name: entry.file_name().to_string_lossy().to_string(),
                path: entry.path().to_path_buf(),
                size: meta.len(),
                modified,
            });
        }
    }
    // A file seen under two roots, such as Downloads inside Documents, is listed once.
    entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    entries.dedup_by(|a, b| a.path == b.path);
    entries.truncate(MAX_FILES);
    entries
}

/// Walks the folders of the user.
pub fn scan() -> Vec<Entry> {
    scan_in(&roots(), dirs::download_dir().as_deref())
}

/// The disk of the home folder.
#[derive(Clone, Copy, Debug)]
pub struct Space {
    pub free: u64,
    pub total: u64,
}

impl Space {
    /// The part of the disk that is used, from 0 to 1.
    pub fn used(&self) -> f32 {
        if self.total == 0 {
            return 0.0;
        }
        (1.0 - self.free as f32 / self.total as f32).clamp(0.0, 1.0)
    }
}

pub fn space() -> Option<Space> {
    let home = dirs::home_dir()?;
    Some(Space {
        free: fs4::available_space(&home).ok()?,
        total: fs4::total_space(&home).ok()?,
    })
}

/// How long ago a file changed, in words.
pub fn age_text(modified: u64, now: u64) -> String {
    let days = now.saturating_sub(modified) / 86_400;
    match days {
        0 => "today".to_string(),
        1 => "yesterday".to_string(),
        2..=13 => format!("{days} days ago"),
        14..=59 => format!("{} weeks ago", days / 7),
        60..=729 => format!("{} months ago", days / 30),
        _ => format!("{} years ago", days / 365),
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_belongs_to_the_tab_of_its_type() {
        assert_eq!(kinds_of(Path::new("a/report.PDF"), None), DOCUMENTS);
        assert_eq!(kinds_of(Path::new("a/film.mkv"), None), VIDEOS);
        assert_eq!(kinds_of(Path::new("a/song.mp3"), None), AUDIO);
        assert_eq!(kinds_of(Path::new("a/setup.exe"), None), APPS);
        assert_eq!(kinds_of(Path::new("a/photo.jpg"), None), IMAGES);
        assert_eq!(kinds_of(Path::new("a/archive.xyz"), None), 0);
    }

    #[test]
    fn a_download_is_also_in_downloads() {
        let downloads = Path::new("/home/me/Downloads");
        let kinds = kinds_of(Path::new("/home/me/Downloads/cv.pdf"), Some(downloads));
        assert_eq!(kinds, DOCUMENTS | DOWNLOADS);
        let other = kinds_of(Path::new("/home/me/Documents/cv.pdf"), Some(downloads));
        assert_eq!(other, DOCUMENTS);
    }

    #[test]
    fn the_colour_follows_the_type_before_the_folder() {
        assert_eq!(family(DOCUMENTS | DOWNLOADS), DOCUMENTS);
        assert_eq!(family(DOWNLOADS), DOWNLOADS);
        assert_eq!(family(0), 0);
    }

    #[test]
    fn the_badge_is_the_extension_in_capitals() {
        assert_eq!(badge(Path::new("x/cours.docx")), "DOCX");
        assert_eq!(badge(Path::new("x/archive.longext")), "LONG");
        assert_eq!(badge(Path::new("x/README")), "FILE");
    }

    #[test]
    fn ages_are_in_words() {
        let day = 86_400;
        assert_eq!(age_text(1_000_000, 1_000_000 + 3_600), "today");
        assert_eq!(age_text(1_000_000, 1_000_000 + day), "yesterday");
        assert_eq!(age_text(1_000_000, 1_000_000 + 5 * day), "5 days ago");
        assert_eq!(age_text(1_000_000, 1_000_000 + 21 * day), "3 weeks ago");
        assert_eq!(age_text(1_000_000, 1_000_000 + 120 * day), "4 months ago");
        assert_eq!(age_text(1_000_000, 1_000_000 + 800 * day), "2 years ago");
    }

    #[test]
    fn the_used_part_of_a_disk_is_between_zero_and_one() {
        assert!((Space { free: 25, total: 100 }.used() - 0.75).abs() < 1e-6);
        assert_eq!(Space { free: 0, total: 0 }.used(), 0.0);
    }

    #[test]
    fn the_scan_lists_files_deep_down_and_skips_hidden_and_work_folders() {
        let root = std::env::temp_dir().join(format!("flick-catalog-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Downloads/sub")).unwrap();
        std::fs::create_dir_all(root.join(".hidden")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/pkg")).unwrap();
        std::fs::write(root.join("Downloads/sub/a.pdf"), b"pdf").unwrap();
        std::fs::write(root.join("b.mp3"), b"mp3").unwrap();
        std::fs::write(root.join(".hidden/c.pdf"), b"no").unwrap();
        std::fs::write(root.join("node_modules/pkg/d.pdf"), b"no").unwrap();
        let found = scan_in(&[root.clone()], Some(&root.join("Downloads")));
        let names: Vec<&str> = found.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"a.pdf") && names.contains(&"b.mp3"));
        assert!(!names.contains(&"c.pdf") && !names.contains(&"d.pdf"));
        let pdf = found.iter().find(|e| e.name == "a.pdf").unwrap();
        assert_eq!(pdf.kinds, DOCUMENTS | DOWNLOADS);
    }

    #[test]
    fn a_folder_listed_twice_gives_each_file_once() {
        let root = std::env::temp_dir().join(format!("flick-catalog-twice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("a.txt"), b"x").unwrap();
        let found = scan_in(&[root.clone(), root.clone()], None);
        assert_eq!(found.len(), 1);
    }
}
