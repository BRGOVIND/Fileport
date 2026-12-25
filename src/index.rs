use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::BTreeSet,
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

const MAX_FILES: usize = 1_200;
const MAX_ENTRIES_PER_ROOT: usize = 12_000;
const MAX_DEPTH: usize = 5;
const REPARSE_POINT: u32 = 0x400;
const HIDDEN_OR_SYSTEM: u32 = 0x06;
const OFFLINE_OR_UNRECALLED: u32 = 0x0044_1000;

#[derive(Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub source: String,
    pub extension: String,
    pub modified: SystemTime,
    search: String,
}

impl Entry {
    fn read(path: PathBuf, roots: &[PathBuf]) -> Option<Self> {
        let root = roots
            .iter()
            .filter(|root| path.starts_with(root))
            .max_by_key(|root| root.as_os_str().len())?;
        if !under_root(&path, root) {
            return None;
        }
        let metadata = fs::symlink_metadata(&path).ok()?;
        Self::from_metadata(path, &metadata)
    }

    fn from_metadata(path: PathBuf, metadata: &fs::Metadata) -> Option<Self> {
        if !metadata.is_file()
            || metadata.len() == 0
            || metadata.file_attributes()
                & (HIDDEN_OR_SYSTEM | REPARSE_POINT | OFFLINE_OR_UNRECALLED)
                != 0
        {
            return None;
        }
        let name = path.file_name()?.to_string_lossy().into_owned();
        let extension = path
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if matches!(
            extension.as_str(),
            "crdownload" | "part" | "partial" | "tmp" | "download" | "lnk" | "url"
        ) {
            return None;
        }
        let modified = metadata
            .modified()
            .ok()?
            .max(metadata.created().unwrap_or(SystemTime::UNIX_EPOCH));
        let source = path
            .parent()?
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let search = format!("{name} {source}").to_lowercase();
        Some(Self {
            path,
            name,
            source,
            extension,
            modified,
            search,
        })
    }

    pub fn is_image(&self) -> bool {
        matches!(
            self.extension.as_str(),
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "webp"
                | "bmp"
                | "tif"
                | "tiff"
                | "heic"
                | "heif"
                | "avif"
                | "ico"
        )
    }
}

#[derive(Clone, Default)]
pub struct Snapshot {
    pub entries: Arc<[Entry]>,
    pub ready: bool,
    pub watching: usize,
    pub generation: u64,
}
