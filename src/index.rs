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

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub enum Category {
    #[default]
    All,
    Images,
    Pdfs,
    Video,
    Documents,
    Audio,
    Archives,
}

impl Category {
    pub const VALUES: [Self; 7] = [
        Self::All,
        Self::Images,
        Self::Pdfs,
        Self::Video,
        Self::Documents,
        Self::Audio,
        Self::Archives,
    ];
    pub const LABELS: [&'static str; 7] = [
        "All files",
        "Images",
        "PDFs",
        "Video",
        "Docs",
        "Audio",
        "Archives",
    ];

    pub fn next(self) -> Self {
        Self::VALUES[(self as usize + 1) % Self::VALUES.len()]
    }

    fn matches(self, file: &Entry) -> bool {
        match self {
            Self::All => true,
            Self::Images => file.is_image() || file.extension == "svg",
            Self::Pdfs => file.extension == "pdf",
            Self::Video => matches!(
                file.extension.as_str(),
                "mp4"
                    | "mov"
                    | "webm"
                    | "mkv"
                    | "avi"
                    | "m4v"
                    | "wmv"
                    | "mpeg"
                    | "mpg"
                    | "mts"
                    | "m2ts"
                    | "3gp"
                    | "ogv"
            ),
            Self::Documents => matches!(
                file.extension.as_str(),
                "pdf"
                    | "doc"
                    | "docx"
                    | "odt"
                    | "rtf"
                    | "txt"
                    | "md"
                    | "csv"
                    | "tsv"
                    | "xls"
                    | "xlsx"
                    | "ods"
                    | "ppt"
                    | "pptx"
                    | "odp"
                    | "pages"
                    | "numbers"
                    | "key"
                    | "epub"
            ),
            Self::Audio => matches!(
                file.extension.as_str(),
                "mp3"
                    | "wav"
                    | "m4a"
                    | "aac"
                    | "ogg"
                    | "oga"
                    | "opus"
                    | "flac"
                    | "aiff"
                    | "aif"
                    | "wma"
                    | "alac"
            ),
            Self::Archives => matches!(
                file.extension.as_str(),
                "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "cab"
            ),
        }
    }
}

enum Change {
    Watch(notify::Result<Event>),
    Roots(Vec<PathBuf>),
    Refresh,
}

pub struct Index {
    snapshot: Arc<RwLock<Snapshot>>,
    changes: SyncSender<Change>,
    // The sender is also held by the watcher. Closing this stops the worker.
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl Index {
    pub fn start(roots: Vec<PathBuf>, on_update: impl Fn() + Send + 'static) -> io::Result<Self> {
        let (changes, inbox) = mpsc::sync_channel(512);
        let snapshot = Arc::new(RwLock::new(Snapshot::default()));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_snapshot = snapshot.clone();
        let worker_changes = changes.clone();
        let worker_stop = stop.clone();
        thread::Builder::new()
            .name("file-index".into())
            .spawn(move || {
                run(
                    roots,
                    inbox,
                    worker_changes,
                    &worker_snapshot,
                    &worker_stop,
                    on_update,
                );
            })?;
        Ok(Self {
            snapshot,
            changes,
            stop,
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.read().unwrap().clone()
    }

    pub fn set_roots(&self, roots: Vec<PathBuf>) -> bool {
        self.changes.try_send(Change::Roots(roots)).is_ok()
    }

    pub fn refresh(&self) {
        let _ = self.changes.try_send(Change::Refresh);
    }
}

impl Drop for Index {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = self.changes.try_send(Change::Refresh);
    }
}

fn run(
    mut roots: Vec<PathBuf>,
    inbox: Receiver<Change>,
    sender: SyncSender<Change>,
    snapshot: &RwLock<Snapshot>,
    stop: &std::sync::atomic::AtomicBool,
    on_update: impl Fn(),
) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    let overflow = Arc::new(AtomicBool::new(false));
    let watcher_overflow = overflow.clone();
    let mut watcher = notify::recommended_watcher(move |event| {
        if let Err(TrySendError::Full(_)) = sender.try_send(Change::Watch(event)) {
            watcher_overflow.store(true, Relaxed);
        }
    })
    .ok();
    let mut watched: Vec<PathBuf> = Vec::new();
    let mut files = Vec::new();
    let mut rescan = true;
    let mut reset_watcher = true;
    let mut pending = BTreeSet::new();
    let mut generation = 0;

    while !stop.load(Relaxed) {
        if reset_watcher {
            reset_watcher = false;
            if let Some(watcher) = &mut watcher {
                for root in watched.drain(..) {
                    let _ = watcher.unwatch(&root);
                }
                watched = watch_roots(watcher, &roots);
            }
        }
        if rescan || !pending.is_empty() {
            if rescan {
                scan(&roots, &mut files);
            } else {
                files.retain(|entry| !pending.contains(&entry.path));
                for path in std::mem::take(&mut pending) {
                    files.extend(Entry::read(path, &roots));
                }
                trim(&mut files);
            }
            pending.clear();
            rescan = false;
            generation += 1;
            *snapshot.write().unwrap() = Snapshot {
                entries: files.clone().into(),
                ready: true,
                watching: watched.len(),
                generation,
            };
            on_update();
        }

        let Ok(first) = inbox.recv() else { break };
        let until = Instant::now() + Duration::from_millis(90);
        let mut change = Some(first);
        while let Some(event) = change {
            match event {
                Change::Roots(next) => {
                    roots = next;
                    reset_watcher = true;
                    rescan = true;
                }
                Change::Refresh => {
                    reset_watcher = true;
                    rescan = true;
                }
                Change::Watch(Ok(event)) => {
                    if event.need_rescan()
                        || matches!(
                            event.kind,
                            EventKind::Remove(notify::event::RemoveKind::Folder)
                        )
                    {
                        rescan = true;
                    } else if !matches!(event.kind, EventKind::Access(_)) {
                        for path in event.paths {
                            if roots.contains(&path) {
                                reset_watcher = true;
                                rescan = true;
                            } else if roots.iter().any(|root| under_root(&path, root)) {
                                if path.is_dir()
                                    || files.iter().any(|file| {
                                        file.path.starts_with(&path) && file.path != path
                                    })
                                {
                                    rescan = true;
                                } else {
                                    pending.insert(path);
                                }
                            }
                        }
                    }
                }
                Change::Watch(Err(_)) => {
                    rescan = true;
                }
            }
            let remaining = until.saturating_duration_since(Instant::now());
            change = if remaining.is_zero() {
                None
            } else {
                inbox.recv_timeout(remaining).ok()
            };
        }
        rescan |= overflow.swap(false, Relaxed);
    }
}

fn watch_roots(watcher: &mut RecommendedWatcher, roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut sorted = roots.to_vec();
    sorted.sort_by_key(|root| root.as_os_str().len());
    let mut watched: Vec<PathBuf> = Vec::new();
    for root in sorted.iter().filter(|root| root.is_dir()) {
        if !watched.iter().any(|parent| root.starts_with(parent))
            && watcher.watch(root, RecursiveMode::Recursive).is_ok()
        {
            watched.push(root.clone());
        }
    }
    for root in sorted.iter().filter(|root| !root.is_dir()) {
        if let Some(parent) = root.parent()
            && !watched.iter().any(|root| parent.starts_with(root))
            && watcher.watch(parent, RecursiveMode::NonRecursive).is_ok()
        {
            // Watch for creation of a default folder, such as Pictures/Screenshots.
            watched.push(parent.to_owned());
        }
    }
    watched
}

fn scan(roots: &[PathBuf], files: &mut Vec<Entry>) {
    files.clear();
    let mut visited = BTreeSet::new();
    for root in roots {
        let mut folders = vec![root.clone()];
        let mut remaining = MAX_ENTRIES_PER_ROOT;
        while let Some(folder) = folders.pop() {
            if remaining == 0 {
                break;
            }
            if !visited.insert(folder.clone()) {
                continue;
            }
            let Ok(children) = fs::read_dir(&folder) else {
                continue;
            };
            for child in children.take(remaining).flatten() {
                remaining -= 1;
                let path = child.path();
                if !under_root(&path, root) {
                    continue;
                }
                let Ok(metadata) = child.metadata() else {
                    continue;
                };
                if metadata.is_dir() {
                    if metadata.file_attributes() & (REPARSE_POINT | HIDDEN_OR_SYSTEM) == 0 {
                        folders.push(path);
                    }
                } else if metadata.is_file() {
                    // Windows directory enumeration already returned this metadata.
                    files.extend(Entry::from_metadata(path, &metadata));
                    if files.len() >= MAX_FILES * 2 {
                        trim(files);
                    }
                }
            }
        }
    }
    trim(files);
}

fn under_root(path: &Path, root: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    let mut count = 0;
    for piece in relative.components() {
        count += 1;
        let name = piece.as_os_str().to_string_lossy();
        if count > MAX_DEPTH
            || name.starts_with('.')
            || matches!(
                &*name,
                "node_modules" | "$RECYCLE.BIN" | "System Volume Information"
            )
        {
            return false;
        }
    }
    count != 0
}

fn trim(files: &mut Vec<Entry>) {
    files.sort_unstable_by(|left, right| {
        right
            .modified
            .cmp(&left.modified)
            .then_with(|| left.path.cmp(&right.path))
    });
    files.dedup_by(|left, right| left.path == right.path);
    files.truncate(MAX_FILES);
}

pub fn results(
    snapshot: &Snapshot,
    query: &str,
    allowed: &[String],
    category: Category,
    limit: usize,
) -> Vec<Entry> {
    let query = query.trim().to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    let matches = snapshot.entries.iter().filter(|entry| {
        category.matches(entry) && words.iter().all(|word| entry.search.contains(word))
    });
    if allowed.is_empty() {
        return matches.take(limit).cloned().collect();
    }
    let preferred = |entry: &Entry| allowed.contains(&entry.extension);
    matches
        .clone()
        .filter(|entry| preferred(entry))
        .chain(matches.filter(|entry| !preferred(entry)))
        .take(limit)
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_queries_preserve_recency_and_dialog_filters_prioritize_matching_files() {
        let entry = |name: &str, extension: &str| Entry {
            path: PathBuf::from(name),
            name: name.into(),
            extension: extension.into(),
            source: "Downloads".into(),
            modified: SystemTime::UNIX_EPOCH,
            search: name.into(),
        };
        let snapshot = Snapshot {
            entries: vec![entry("invoice.pdf", "pdf"), entry("screen.png", "png")].into(),
            ..Snapshot::default()
        };
        assert_eq!(
            results(&snapshot, "", &[], Category::All, 1)[0].name,
            "invoice.pdf"
        );
        assert_eq!(
            results(&snapshot, "", &["png".into()], Category::All, 1)[0].name,
            "screen.png"
        );
        assert_eq!(
            results(&snapshot, "invoice pdf", &[], Category::All, 1)[0].name,
            "invoice.pdf"
        );
        assert_eq!(results(&snapshot, "", &[], Category::Images, 80).len(), 1);
    }
}
