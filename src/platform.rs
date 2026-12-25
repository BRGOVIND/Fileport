use crate::keys::Keymap;
use std::{
    ffi::{OsStr, OsString},
    fs, io,
    mem::{size_of, zeroed},
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, SYSTEMTIME},
    Storage::FileSystem::{MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW},
    System::{
        Com::CoTaskMemFree,
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::{CF_HDROP, CF_UNICODETEXT},
    },
    UI::{
        Controls::EM_SETSEL,
        Shell::{
            BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, DROPFILES, FOLDERID_Desktop,
            FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Screenshots, KF_FLAG_DONT_VERIFY,
            SHBrowseForFolderW, SHGetKnownFolderPath, SHGetPathFromIDListEx,
        },
        WindowsAndMessaging::*,
    },
};

const FILE_NAME_COMBO: i32 = 1148;
const FILE_NAME_EDIT: i32 = 1152;
const FILE_TYPES_COMBO: i32 = 1136;
const MAX_ROOTS: usize = 12;

pub fn wide(value: impl AsRef<OsStr>) -> Vec<u16> {
    value.as_ref().encode_wide().chain([0]).collect()
}

pub fn message(title: &str, message: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(message).as_ptr(),
            wide(title).as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        )
    };
}

fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    let mut data = null_mut();
    unsafe {
        if SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, null_mut(), &mut data) < 0
            || data.is_null()
        {
            return None;
        }
        let mut len = 0;
        while *data.add(len) != 0 {
            len += 1;
        }
        let path = PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(data, len)));
        CoTaskMemFree(data.cast());
        Some(path)
    }
}

pub struct Settings {
    pub roots: Vec<PathBuf>,
    pub keys: Keymap,
    folder_file: Option<PathBuf>,
    shortcut_file: Option<PathBuf>,
}

impl Settings {
    pub fn load(override_roots: Vec<PathBuf>) -> Self {
        let local = known_folder(&FOLDERID_LocalAppData);
        let profile = std::env::var_os("FILEPORT_PROFILE")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute());
        let settings_dir = profile
            .clone()
            .or_else(|| local.as_ref().map(|dir| dir.join("Fileport")));
        let persistent = override_roots.is_empty() || profile.is_some();
        let folder_file = settings_dir
            .as_ref()
            .filter(|_| persistent)
            .map(|dir| dir.join("folders.txt"));
        let shortcut_file = settings_dir
            .as_ref()
            .filter(|_| persistent)
            .map(|dir| dir.join("shortcuts.txt"));
        let saved_roots = folder_file
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .or_else(|| {
                if profile.is_some() || !persistent {
                    return None;
                }
                local.and_then(|dir| {
                    fs::read_to_string(dir.join("Quick Attach").join("folders.txt")).ok()
                })
            })
            .map(|contents| {
                contents
                    .lines()
                    .map(PathBuf::from)
                    .filter(|path| path.is_absolute())
                    .take(MAX_ROOTS)
                    .collect()
            })
            .unwrap_or_else(default_roots);
        let roots = if override_roots.is_empty() {
            saved_roots
        } else {
            override_roots
        };
        let keys = shortcut_file
            .as_ref()
            .and_then(|path| fs::read_to_string(path).ok())
            .map_or_else(Keymap::default, |contents| Keymap::decode(&contents));
        Self {
            roots,
            keys,
            folder_file,
            shortcut_file,
        }
    }

    pub fn save(&self, roots: &[PathBuf]) -> io::Result<()> {
        if roots.len() > MAX_ROOTS {
            return Err(io::Error::other("Fileport can watch up to 12 folders."));
        }
        let contents = roots
            .iter()
            .map(|root| root.to_string_lossy())
            .collect::<Vec<_>>()
            .join("\n");
        save_settings(self.folder_file.as_deref(), &contents)
    }

    pub fn save_shortcuts(&self, keys: Keymap) -> io::Result<()> {
        save_settings(self.shortcut_file.as_deref(), &keys.encode())
    }
}

fn save_settings(path: Option<&Path>, contents: &str) -> io::Result<()> {
    if let Some(path) = path {
        let directory = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing settings directory"))?;
        fs::create_dir_all(directory)?;
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, contents)?;
        if unsafe {
            MoveFileExW(
                wide(&tmp).as_ptr(),
                wide(path).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

pub fn default_roots() -> Vec<PathBuf> {
    [FOLDERID_Downloads, FOLDERID_Screenshots, FOLDERID_Desktop]
        .iter()
        .filter_map(known_folder)
        .collect()
}

pub fn choose_folder(owner: HWND) -> Option<PathBuf> {
    let prompt = wide("Choose a folder to include in Fileport");
    let info = BROWSEINFOW {
        hwndOwner: owner,
        lpszTitle: prompt.as_ptr(),
        ulFlags: BIF_NEWDIALOGSTYLE | BIF_RETURNONLYFSDIRS,
        ..unsafe { zeroed() }
    };
    unsafe {
        let item = SHBrowseForFolderW(&info);
        if item.is_null() {
            return None;
        }
        let mut path = vec![0; 32_768];
        let found = SHGetPathFromIDListEx(item, path.as_mut_ptr(), path.len() as u32, 0) != 0;
        CoTaskMemFree(item.cast());
        if !found {
            return None;
        }
        let length = path.iter().position(|character| *character == 0)?;
        Some(PathBuf::from(OsString::from_wide(&path[..length])))
    }
}

#[derive(Default)]
struct DialogControls {
    shell: bool,
    name: HWND,
    types: HWND,
    ambiguous: bool,
}

// Standard Windows file dialog controls. A custom picker falls back to copying.
fn controls(dialog: HWND) -> Option<DialogControls> {
    if dialog.is_null()
        || !has_class(dialog, "#32770")
        || unsafe { GetAncestor(dialog, GA_ROOT) } != dialog
    {
        return None;
    }
    let mut state = DialogControls::default();
    unsafe {
        EnumChildWindows(
            dialog,
            Some(inspect_child),
            (&mut state as *mut DialogControls) as LPARAM,
        )
    };
    (state.shell && !state.ambiguous && !state.name.is_null()).then_some(state)
}

unsafe extern "system" fn inspect_child(hwnd: HWND, context: LPARAM) -> i32 {
    let state = unsafe { &mut *(context as *mut DialogControls) };
    let id = unsafe { GetDlgCtrlID(hwnd) };
    if has_class(hwnd, "SHELLDLL_DefView") || has_class(hwnd, "DirectUIHWND") {
        state.shell = true;
    }
    if id == FILE_TYPES_COMBO && has_class(hwnd, "ComboBox") {
        state.types = hwnd;
    }
    if has_class(hwnd, "Edit") && unsafe { IsWindowVisible(hwnd) } != 0 {
        let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
        let parent = unsafe { GetParent(hwnd) };
        let outer = unsafe { GetParent(parent) };
        let direct = parent == root && matches!(id, FILE_NAME_COMBO | FILE_NAME_EDIT);
        let boxed = has_class(parent, "ComboBox")
            && (unsafe { GetDlgCtrlID(parent) } == FILE_NAME_COMBO
                || (has_class(outer, "ComboBoxEx32")
                    && unsafe { GetDlgCtrlID(outer) } == FILE_NAME_COMBO)
                || (id == 1001
                    && has_class(outer, "FloatNotifySink")
                    && has_class(unsafe { GetParent(outer) }, "DirectUIHWND")));
        if direct || boxed {
            state.ambiguous |= !state.name.is_null();
            state.name = hwnd;
        }
    }
    1
}

fn has_class(hwnd: HWND, expected: &str) -> bool {
    let mut buffer = [0; 80];
    let count = unsafe { GetClassNameW(hwnd, buffer.as_mut_ptr(), buffer.len() as i32) };
    count > 0
        && expected
            .encode_utf16()
            .eq(buffer[..count as usize].iter().copied())
}

fn send(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> Option<usize> {
    let mut result = 0;
    let sent = unsafe {
        SendMessageTimeoutW(
            hwnd,
            message,
            wparam,
            lparam,
            SMTO_BLOCK | SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
            100,
            &mut result,
        )
    };
    (sent != 0).then_some(result)
}

pub fn window_text(hwnd: HWND) -> String {
    let mut text = [0; 384];
    let count = unsafe { GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..count.max(0) as usize])
}

fn action_label(dialog: HWND) -> String {
    let ok = unsafe { GetDlgItem(dialog, IDOK) };
    let mut label = [0; 128];
    let count = send(ok, WM_GETTEXT, label.len(), label.as_mut_ptr() as isize).unwrap_or(0);
    String::from_utf16_lossy(&label[..count.min(label.len())])
        .replace('&', "")
        .to_lowercase()
}

pub struct Dialog {
    pub window: HWND,
    pub filters: Vec<String>,
    pid: u32,
}

impl Dialog {
    pub fn detect(window: HWND) -> Option<Self> {
        let controls = controls(window)?;
        if action_label(window).starts_with("save")
            || window_text(window).to_lowercase().starts_with("save")
        {
            return None;
        }
        let mut filters = Vec::new();
        if !controls.types.is_null() {
            let mut text = [0; 512];
            let count = send(
                controls.types,
                WM_GETTEXT,
                text.len(),
                text.as_mut_ptr() as isize,
            )
            .unwrap_or(0);
            filters = extensions(&String::from_utf16_lossy(&text[..count.min(text.len())]));
        }
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        (pid != 0).then_some(Self {
            window,
            filters,
            pid,
        })
    }

    pub fn fill(&self, paths: &[&Path]) -> bool {
        let mut pid = 0;
        let valid =
            unsafe { GetWindowThreadProcessId(self.window, &mut pid) } != 0 && pid == self.pid;
        if !valid || action_label(self.window).starts_with("save") {
            return false;
        }
        let Some(controls) = controls(self.window) else {
            return false;
        };
        let Some(value) = dialog_value(paths) else {
            return false;
        };
        unsafe { SetForegroundWindow(self.window) };
        let _ = send(self.window, WM_NEXTDLGCTL, controls.name as usize, 1);
        if send(controls.name, WM_SETTEXT, 0, value.as_ptr() as isize).unwrap_or(0) == 0 {
            return false;
        }
        let mut readback = vec![0; value.len()];
        let verified = send(
            controls.name,
            WM_GETTEXT,
            readback.len(),
            readback.as_mut_ptr() as isize,
        );
        let _ = send(
            controls.name,
            EM_SETSEL,
            value.len() - 1,
            (value.len() - 1) as isize,
        );
        verified == Some(value.len() - 1) && readback == value
    }
}

fn dialog_value(paths: &[&Path]) -> Option<Vec<u16>> {
    let mut characters = Vec::new();
    let multiple = paths.len() > 1;
    for path in paths {
        if !path.is_absolute() {
            return None;
        }
        if multiple {
            if !characters.is_empty() {
                characters.push(b' ' as u16)
            }
            characters.push(b'"' as u16);
        }
        characters.extend(path.as_os_str().encode_wide());
        if multiple {
            characters.push(b'"' as u16)
        }
    }
    if characters.is_empty() || characters.len() >= 30_000 || characters.contains(&0) {
        return None;
    }
    characters.push(0);
    Some(characters)
}

fn extensions(label: &str) -> Vec<String> {
    let label = label.to_lowercase();
    if label.contains("*.*") || label.contains("all files") {
        return Vec::new();
    }
    let types: Vec<String> = label
        .split("*.")
        .skip(1)
        .map(|tail| {
            tail.chars()
                .take_while(char::is_ascii_alphanumeric)
                .collect::<String>()
        })
        .filter(|extension| !extension.is_empty())
        .collect();
    if !types.is_empty() {
        return types;
    }
    let hints: &[&str] = if label.contains("image") || label.contains("picture") {
        &[
            "png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "heic", "svg",
        ]
    } else if label.contains("pdf") {
        &["pdf"]
    } else if label.contains("video") {
        &["mp4", "mov", "webm", "mkv", "avi"]
    } else if label.contains("audio") {
        &["mp3", "wav", "m4a", "ogg", "flac"]
    } else {
        &[]
    };
    hints.iter().map(|value| (*value).into()).collect()
}

pub fn copy(owner: HWND, paths: &[&Path], as_paths: bool) -> bool {
    if paths.is_empty() {
        return false;
    }
    let header = if as_paths { 0 } else { size_of::<DROPFILES>() };
    let separator: &[u16] = if as_paths { &[13, 10] } else { &[0] };
    let text: Vec<u16> = paths
        .iter()
        .enumerate()
        .flat_map(|(index, path)| {
            let prefix = if index == 0 { &[][..] } else { separator };
            prefix.iter().copied().chain(path.as_os_str().encode_wide())
        })
        .chain([0])
        .chain((!as_paths).then_some(0))
        .collect();
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, header + text.len() * size_of::<u16>());
        if memory.is_null() {
            return false;
        }
        let buffer = GlobalLock(memory);
        if buffer.is_null() {
            GlobalFree(memory);
            return false;
        }
        if !as_paths {
            buffer.cast::<DROPFILES>().write(DROPFILES {
                pFiles: header as u32,
                fWide: 1,
                ..zeroed()
            });
        }
        std::ptr::copy_nonoverlapping(
            text.as_ptr(),
            buffer.cast::<u8>().add(header).cast(),
            text.len(),
        );
        GlobalUnlock(memory);
        for attempt in 0..4 {
            if OpenClipboard(owner) != 0 {
                let kind = if as_paths { CF_UNICODETEXT } else { CF_HDROP };
                let success =
                    EmptyClipboard() != 0 && !SetClipboardData(kind as u32, memory).is_null();
                CloseClipboard();
                if !success {
                    GlobalFree(memory);
                }
                return success;
            }
            if attempt < 3 {
                thread::sleep(Duration::from_millis(8));
            }
        }
        GlobalFree(memory);
        false
    }
}

pub fn open_folder(file: &Path) -> bool {
    let Some(folder) = file.parent() else {
        return false;
    };
    let verb = wide("open");
    let path = wide(folder);
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            path.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        ) as isize
            > 32
    }
}

pub fn timestamp(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let ticks = (seconds + 11_644_473_600).saturating_mul(10_000_000);
    let utc = windows_sys::Win32::Foundation::FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    unsafe {
        use windows_sys::Win32::System::Time::{
            FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime,
        };
        let mut calendar: SYSTEMTIME = zeroed();
        let mut local: SYSTEMTIME = zeroed();
        if FileTimeToSystemTime(&utc, &mut calendar) == 0
            || SystemTimeToTzSpecificLocalTime(null(), &calendar, &mut local) == 0
        {
            return String::new();
        }
        format!(
            "{:02}/{:02}  {:02}:{:02}",
            local.wMonth, local.wDay, local.wHour, local.wMinute
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_only_specific_filters() {
        assert_eq!(extensions("Images (*.PNG;*.jpeg)"), ["png", "jpeg"]);
        assert!(extensions("All Files (*.*)").is_empty());
        assert!(extensions("Unrecognized").is_empty());
    }

    #[test]
    fn formats_unicode_and_multiple_paths_without_losing_spaces() {
        let value = dialog_value(&[
            Path::new(r"C:\Docs\draft revised.pdf"),
            Path::new(r"D:\Screenshots\部.png"),
        ])
        .unwrap();
        assert_eq!(
            OsString::from_wide(&value[..value.len() - 1]),
            r#""C:\Docs\draft revised.pdf" "D:\Screenshots\部.png""#
        );
        assert!(dialog_value(&[Path::new("relative.png")]).is_none());
    }
}
