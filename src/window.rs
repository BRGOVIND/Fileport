use crate::{
    brand::{self, ACCENT, EDGE, MIDNIGHT, MIST, MUTED, SURFACE, fill},
    index::{self, Category, Entry, Index},
    keys::{Chord, Keymap},
    lifecycle::{POPUP_CLASS as CLASS, QUIT},
    notice::Notice,
    platform::{self, Dialog, Settings, wide},
    preview::{Bitmap, Key, Preview},
    settings_window,
};
use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    ffi::OsStr,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
    },
    Graphics::Gdi::*,
    System::{
        Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        LibraryLoader::GetModuleHandleW,
        Threading::CreateMutexW,
    },
    UI::{
        Controls::{DRAWITEMSTRUCT, EM_SETLIMITTEXT, EM_SETSEL, ODS_FOCUS, ODS_SELECTED},
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
            SetProcessDpiAwarenessContext,
        },
        Input::KeyboardAndMouse::*,
        Shell::*,
        WindowsAndMessaging::*,
    },
};

const HOTKEY: i32 = 1;
const SEARCH: i32 = 100;
const LIST: i32 = 101;
const USE_FILE: i32 = 102;
const COPY_PATH: i32 = 103;
const FOLDERS: i32 = 104;
const SETTINGS: i32 = 105;
const COPY_FILE: i32 = 106;
const OPEN_FOLDER: i32 = 107;
const FILTER_FIRST: i32 = 110;
const FILTER_COUNT: usize = Category::VALUES.len();
const FILTER_LAST: i32 = FILTER_FIRST + FILTER_COUNT as i32 - 1;
const MENU_SHOW: u16 = 201;
const MENU_ADD: u16 = 202;
const MENU_REFRESH: u16 = 203;
const MENU_DEFAULTS: u16 = 204;
const MENU_EXIT: u16 = 205;
const MENU_SETTINGS: u16 = 206;
const MENU_REMOVE: u16 = 220;
const INDEX_READY: u32 = WM_APP + 1;
const PREVIEW_READY: u32 = WM_APP + 2;
const TRAY: u32 = WM_APP + 3;
const SHOW: u32 = WM_APP + 4;
const SEARCH_CHANGED: u32 = WM_APP + 5;
const LIST_CHANGED: u32 = WM_APP + 6;
const ACT: u32 = WM_APP + 7;

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    // Win32 can ask for paint colors while a layout or show call holds APP.
    static PAINT: Cell<Option<Paint>> = const { Cell::new(None) };
}

#[derive(Clone, Copy)]
struct Paint {
    heading: HFONT,
    font: HFONT,
    background: HBRUSH,
    surface: HBRUSH,
    logo: HICON,
    dpi: u32,
    hint: &'static str,
}

struct Ui {
    search_label: HWND,
    search: HWND,
    list: HWND,
    status: HWND,
    use_file: HWND,
    copy_path: HWND,
    open_folder: HWND,
    folders: HWND,
    settings: HWND,
    filters: [HWND; FILTER_COUNT],
    font: HFONT,
    strong: HFONT,
    heading: HFONT,
    background: HBRUSH,
    surface: HBRUSH,
    logo: HICON,
    layout_size: Cell<(i32, i32, u32)>,
    dpi: u32,
}

impl Ui {
    fn new(owner: HWND) -> Result<Self, String> {
        let tab = WS_TABSTOP;
        let button = |name, id| child(owner, "BUTTON", name, id, tab | BS_OWNERDRAW as u32, 0);
        let mut ui = Self {
            search_label: child(owner, "STATIC", "Search files", 0, 0, 0),
            search: child(
                owner,
                "EDIT",
                "",
                SEARCH,
                ES_AUTOHSCROLL as u32 | tab | WS_BORDER,
                0,
            ),
            list: child(
                owner,
                "LISTBOX",
                "",
                LIST,
                WS_VSCROLL
                    | tab
                    | (LBS_NOTIFY
                        | LBS_OWNERDRAWFIXED
                        | LBS_HASSTRINGS
                        | LBS_EXTENDEDSEL
                        | LBS_NOINTEGRALHEIGHT) as u32,
                0,
            ),
            status: child(owner, "STATIC", "Scanning your folders…", 0, 0, 0),
            use_file: button("Copy file", USE_FILE),
            copy_path: button("Copy path", COPY_PATH),
            open_folder: button("Open folder", OPEN_FOLDER),
            folders: button("Folders", FOLDERS),
            settings: button("Settings", SETTINGS),
            filters: std::array::from_fn(|i| button(Category::LABELS[i], FILTER_FIRST + i as i32)),
            font: null_mut(),
            strong: null_mut(),
            heading: null_mut(),
            background: unsafe { CreateSolidBrush(MIDNIGHT) },
            surface: unsafe { CreateSolidBrush(SURFACE) },
            logo: brand::icon(48),
            layout_size: Cell::new((0, 0, 0)),
            dpi: 96,
        };
        if [
            ui.search_label,
            ui.search,
            ui.list,
            ui.status,
            ui.use_file,
            ui.copy_path,
            ui.open_folder,
            ui.folders,
            ui.settings,
        ]
        .iter()
        .chain(ui.filters.iter())
        .any(|control| control.is_null())
        {
            return Err(last_error("creating the picker controls"));
        }
        unsafe {
            SendMessageW(ui.search, EM_SETLIMITTEXT, 160, 0);
        }
        brand::dark_scrollbar(ui.list);
        brand::dark_scrollbar(ui.search);
        ui.scale(unsafe { GetDpiForWindow(owner) }.max(96));
        Ok(ui)
    }

    fn scale(&mut self, dpi: u32) {
        let old = [self.font, self.strong, self.heading];
        self.dpi = dpi;
        self.font = brand::font(self.px(14), FW_NORMAL, false);
        self.strong = brand::font(self.px(15), FW_SEMIBOLD, false);
        self.heading = brand::font(self.px(19), FW_NORMAL, true);
        self.logo = brand::icon(self.px(38));
        PAINT.set(Some(Paint {
            heading: self.heading,
            font: self.font,
            background: self.background,
            surface: self.surface,
            logo: self.logo,
            dpi,
            hint: PAINT
                .get()
                .map_or("Choose a recent file.", |paint| paint.hint),
        }));
        unsafe {
            for control in [
                self.search_label,
                self.search,
                self.list,
                self.status,
                self.use_file,
                self.copy_path,
                self.open_folder,
                self.folders,
                self.settings,
            ]
            .into_iter()
            .chain(self.filters)
            {
                SendMessageW(control, WM_SETFONT, self.font as usize, 0);
            }
            SendMessageW(self.list, LB_SETITEMHEIGHT, 0, self.px(51) as isize);
            for font in old.into_iter().filter(|font| !font.is_null()) {
                DeleteObject(font);
            }
        }
    }

    fn px(&self, value: i32) -> i32 {
        (value * self.dpi as i32 + 48) / 96
    }

    fn layout(&self, owner: HWND) {
        let mut area = RECT::default();
        unsafe { GetClientRect(owner, &mut area) };
        let size = (area.right, area.bottom, self.dpi);
        if self.layout_size.replace(size) == size {
            return;
        }
        let px = |value| self.px(value);
        let width = area.right - px(44);
        let list_bottom = area.bottom - px(76);
        let x = px(22);
        unsafe {
            MoveWindow(self.search_label, x, px(69), width, px(18), 1);
            MoveWindow(self.search, x, px(91), width, px(32), 1);
            let tab_width = (width / FILTER_COUNT as i32).min(px(82));
            for (i, filter) in self.filters.into_iter().enumerate() {
                MoveWindow(
                    filter,
                    x + i as i32 * tab_width,
                    px(132),
                    tab_width,
                    px(29),
                    1,
                );
            }
            MoveWindow(
                self.list,
                x,
                px(170),
                width,
                (list_bottom - px(170)).max(px(30)),
                1,
            );
            MoveWindow(self.status, x, list_bottom + px(8), width, px(19), 1);
            MoveWindow(self.folders, x, area.bottom - px(41), px(68), px(30), 1);
            MoveWindow(
                self.settings,
                x + px(73),
                area.bottom - px(41),
                px(72),
                px(30),
                1,
            );
            MoveWindow(
                self.open_folder,
                area.right - px(329),
                area.bottom - px(41),
                px(95),
                px(30),
                1,
            );
            MoveWindow(
                self.copy_path,
                area.right - px(229),
                area.bottom - px(41),
                px(78),
                px(30),
                1,
            );
            MoveWindow(
                self.use_file,
                area.right - px(142),
                area.bottom - px(41),
                px(120),
                px(30),
                1,
            );
        }
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        PAINT.set(None);
        unsafe {
            for handle in [self.font, self.strong, self.heading, self.background]
                .into_iter()
                .chain([self.surface])
                .filter(|font| !font.is_null())
            {
                DeleteObject(handle);
            }
        }
    }
}

struct App {
    window: HWND,
    ui: Ui,
    index: Index,
    preview: Option<Preview>,
    notice: Notice,
    thumbnails: VecDeque<(Key, Option<Bitmap>)>,
    rows: Vec<Entry>,
    target: Option<Dialog>,
    settings: Settings,
    tray: bool,
    hotkey: Option<(i32, Chord)>,
    filter: Category,
    row_cache: Option<RowCache>,
    row_details: Vec<Vec<u16>>,
    taskbar_created: u32,
}

#[derive(PartialEq)]
struct RowCache {
    generation: u64,
    search: String,
    allowed: Vec<String>,
    filter: Category,
}

impl App {
    fn show(&mut self, toggle: bool) {
        if unsafe { IsWindowEnabled(self.window) } == 0 {
            unsafe { SetForegroundWindow(GetLastActivePopup(self.window)) };
            return;
        }
        let foreground = unsafe { GetForegroundWindow() };
        if foreground == self.window && unsafe { IsWindowVisible(self.window) } != 0 {
            if toggle {
                unsafe { ShowWindow(self.window, SW_HIDE) };
            }
            return;
        }
        let was_dialog = self.target.is_some();
        self.target = Dialog::detect(foreground);
        if self.row_cache.is_none() || was_dialog != self.target.is_some() {
            let (description, button) = if self.target.is_some() {
                ("Pick recent files for this dialog.", "Attach files")
            } else {
                ("Choose a recent file to copy.", "Copy file")
            };
            header_hint(self.window, description);
            set_text(self.ui.use_file, button);
        }
        if !platform::window_text(self.ui.search).is_empty() {
            set_text(self.ui.search, "");
        }
        self.place(foreground);
        self.refresh_rows(false);
        unsafe {
            ShowWindow(self.window, SW_SHOW);
            // A first show can inherit SW_HIDE from the launcher. An explicit
            // picker request should still open a window in a tray-only session.
            if IsWindowVisible(self.window) == 0 {
                ShowWindow(self.window, SW_SHOW);
            }
            SetForegroundWindow(self.window);
            SetFocus(self.ui.search);
            RedrawWindow(
                self.window,
                null(),
                null_mut(),
                RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
        self.request_previews();
    }

    fn place(&mut self, foreground: HWND) {
        unsafe {
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor);
            let monitor = if foreground.is_null() {
                MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
            } else {
                MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST)
            };
            let mut bounds = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..zeroed()
            };
            if GetMonitorInfoW(monitor, &mut bounds) == 0 {
                return;
            }
            let work = bounds.rcWork;
            let dpi = if foreground.is_null() {
                GetDpiForWindow(self.window)
            } else {
                GetDpiForWindow(foreground)
            };
            if dpi != 0 && dpi != self.ui.dpi {
                self.ui.scale(dpi)
            }
            let width = self.ui.px(646).min(work.right - work.left);
            let height = self.ui.px(621).min(work.bottom - work.top);
            let mut center = work;
            if let Some(target) = &self.target {
                let mut target_rect = RECT::default();
                if GetWindowRect(target.window, &mut target_rect) != 0 {
                    center = target_rect
                }
            }
            let x = ((center.left + center.right - width) / 2).clamp(work.left, work.right - width);
            let y =
                ((center.top + center.bottom - height) / 2).clamp(work.top, work.bottom - height);
            let mut current = RECT::default();
            if GetWindowRect(self.window, &mut current) == 0
                || (
                    current.left,
                    current.top,
                    current.right - current.left,
                    current.bottom - current.top,
                ) != (x, y, width, height)
            {
                SetWindowPos(
                    self.window,
                    null_mut(),
                    x,
                    y,
                    width,
                    height,
                    SWP_NOACTIVATE | SWP_NOZORDER,
                );
            }
        }
        self.ui.layout(self.window);
    }

    fn refresh_rows(&mut self, keep_selection: bool) {
        let snapshot = self.index.snapshot();
        let query = platform::window_text(self.ui.search);
        let allowed = self
            .target
            .as_ref()
            .map(|dialog| dialog.filters.as_slice())
            .unwrap_or_default();
        if self.row_cache.as_ref().is_some_and(|cache| {
            cache.generation == snapshot.generation
                && cache.search == query
                && cache.allowed == allowed
                && cache.filter == self.filter
        }) {
            if !keep_selection && self.select_first() {
                self.status();
            }
            return;
        }
        let selected: Vec<_> = if keep_selection {
            self.selected()
                .into_iter()
                .filter_map(|index| self.rows.get(index).map(|entry| entry.path.clone()))
                .collect()
        } else {
            Vec::new()
        };
        self.rows = index::results(&snapshot, &query, allowed, self.filter, 80);
        self.row_details = self
            .rows
            .iter()
            .map(|entry| {
                wide(format!(
                    "{}  ·  {}",
                    entry.source,
                    platform::timestamp(entry.modified)
                ))
            })
            .collect();
        self.row_cache = Some(RowCache {
            generation: snapshot.generation,
            search: query,
            allowed: allowed.to_vec(),
            filter: self.filter,
        });
        let list = self.ui.list;
        unsafe {
            SendMessageW(list, WM_SETREDRAW, 0, 0);
            SendMessageW(list, LB_RESETCONTENT, 0, 0);
            let mut count = 0;
            for (i, row) in self.rows.iter().enumerate() {
                SendMessageW(list, LB_ADDSTRING, 0, wide(&row.name).as_ptr() as isize);
                if selected.contains(&row.path) {
                    SendMessageW(list, LB_SETSEL, 1, i as isize);
                    count += 1;
                }
            }
            if count == 0 && !self.rows.is_empty() {
                SendMessageW(list, LB_SETSEL, 1, 0);
                SendMessageW(list, LB_SETCARETINDEX, 0, 0);
            }
            SendMessageW(list, WM_SETREDRAW, 1, 0);
            InvalidateRect(list, null(), 1);
        }
        self.status();
        self.request_previews();
    }

    fn select_first(&self) -> bool {
        if self.rows.is_empty() {
            return false;
        }
        let list = self.ui.list;
        unsafe {
            if SendMessageW(list, LB_GETSELCOUNT, 0, 0) == 1
                && SendMessageW(list, LB_GETSEL, 0, 0) == 1
                && SendMessageW(list, LB_GETTOPINDEX, 0, 0) == 0
            {
                return false;
            }
            SendMessageW(list, WM_SETREDRAW, 0, 0);
            SendMessageW(list, LB_SETSEL, 0, -1);
            SendMessageW(list, LB_SETSEL, 1, 0);
            SendMessageW(list, LB_SETCARETINDEX, 0, 0);
            SendMessageW(list, LB_SETTOPINDEX, 0, 0);
            SendMessageW(list, WM_SETREDRAW, 1, 0);
            InvalidateRect(list, null(), 0);
        }
        true
    }

    fn filter(&mut self, next: Category) {
        self.filter = next;
        for button in self.ui.filters {
            unsafe { InvalidateRect(button, null(), 0) };
        }
        self.refresh_rows(false);
    }

    fn save_keys(&mut self, keys: Keymap) -> Result<(), String> {
        let prior = self.hotkey;
        let next = if let Some(active) = prior.filter(|(_, chord)| *chord == keys.open) {
            active
        } else {
            let id = if prior.is_some_and(|(id, _)| id == HOTKEY) {
                HOTKEY + 1
            } else {
                HOTKEY
            };
            if !keys.open.register(self.window, id) {
                return Err(format!(
                    "Windows could not register {}. Try a different shortcut.",
                    keys.open
                ));
            }
            (id, keys.open)
        };
        if let Err(error) = self.settings.save_shortcuts(keys) {
            if Some(next) != prior {
                unsafe { UnregisterHotKey(self.window, next.0) };
            }
            return Err(format!("Could not save shortcuts: {error}"));
        }
        if let Some((old, _)) = prior
            && old != next.0
        {
            unsafe { UnregisterHotKey(self.window, old) };
        }
        self.hotkey = Some(next);
        self.settings.keys = keys;
        self.tray_icon(if self.tray { NIM_MODIFY } else { NIM_ADD });
        self.status();
        Ok(())
    }

    fn status(&self) {
        let snapshot = self.index.snapshot();
        let count = unsafe { SendMessageW(self.ui.list, LB_GETSELCOUNT, 0, 0) };
        unsafe {
            for control in [self.ui.use_file, self.ui.copy_path, self.ui.open_folder] {
                EnableWindow(control, (count > 0) as i32);
            }
        }
        let status = if !snapshot.ready {
            "Scanning your folders…".into()
        } else if self.rows.is_empty() {
            if self.filter != Category::All {
                "No matching files in this filter.".into()
            } else if platform::window_text(self.ui.search).is_empty() {
                "No recent files. Add a folder or refresh from Folders.".into()
            } else {
                "No files match that search.".into()
            }
        } else {
            let choose = self.settings.keys.choose;
            let watching = if snapshot.watching == 0 {
                "  ·  Use Folders to refresh"
            } else {
                ""
            };
            if count > 1 {
                format!("{count} files selected  ·  {choose} to use{watching}")
            } else {
                format!("{choose} to use  ·  Ctrl+click to select more{watching}")
            }
        };
        if platform::window_text(self.ui.status) != status {
            set_text(self.ui.status, &status)
        }
    }

    fn selected(&self) -> Vec<usize> {
        let mut selected = [0i32; 80];
        let count = unsafe {
            SendMessageW(
                self.ui.list,
                LB_GETSELITEMS,
                selected.len(),
                selected.as_mut_ptr() as isize,
            )
        };
        selected[..count.max(0) as usize]
            .iter()
            .map(|&index| index as usize)
            .collect()
    }

    fn pick(&mut self, action: u16) {
        let action = i32::from(action);
        let rows = self.selected();
        let selection: Vec<_> = rows
            .iter()
            .filter_map(|&index| self.rows.get(index))
            .collect();
        if selection.is_empty() {
            return;
        }
        let paths: Vec<_> = selection.iter().map(|entry| entry.path.as_path()).collect();
        let filled = action == USE_FILE
            && self
                .target
                .as_ref()
                .is_some_and(|dialog| dialog.fill(&paths));
        if filled {
            unsafe { ShowWindow(self.window, SW_HIDE) };
            return;
        }
        let fallback = action == USE_FILE && self.target.is_some();
        let as_paths = action == COPY_PATH || fallback;
        if platform::copy(self.window, &paths, as_paths) {
            let noun = if as_paths { "path" } else { "file" };
            let confirmation = format!(
                "Copied {} {noun}{}",
                paths.len(),
                if paths.len() == 1 { "" } else { "s" }
            );
            set_text(
                self.ui.status,
                if fallback {
                    "Path copied. Paste it into the filename field."
                } else if action == COPY_PATH {
                    "Path copied."
                } else {
                    "Copied. Press Ctrl+V to paste."
                },
            );
            if !fallback {
                unsafe { ShowWindow(self.window, SW_HIDE) };
            }
            self.notice.show(self.window, &confirmation);
        } else {
            set_text(self.ui.status, "The clipboard was busy. Try again.");
        }
    }

    fn reveal_folder(&self) {
        let selected = self.selected();
        let caret = unsafe { SendMessageW(self.ui.list, LB_GETCARETINDEX, 0, 0) } as usize;
        let index = selected
            .iter()
            .find(|&&index| index == caret)
            .or_else(|| selected.first());
        let Some(file) = index.and_then(|index| self.rows.get(*index)) else {
            return;
        };
        if platform::open_folder(&file.path) {
            unsafe {
                ShowWindow(self.window, SW_HIDE);
            }
        } else {
            set_text(self.ui.status, "Could not open this file's folder.");
        }
    }

    fn request_previews(&mut self) {
        if unsafe { IsWindowVisible(self.window) } == 0 {
            if let Some(preview) = &self.preview {
                preview.request(Vec::new());
            }
            return;
        }
        let top = unsafe { SendMessageW(self.ui.list, LB_GETTOPINDEX, 0, 0) }.max(0) as usize;
        let new: Vec<_> = self
            .rows
            .iter()
            .skip(top)
            .take(10)
            .filter(|file| file.is_image())
            .map(preview_key)
            .filter(|key| !self.thumbnails.iter().any(|(cached, _)| cached == key))
            .collect();
        if self.preview.is_none() && !new.is_empty() {
            let target = self.window as usize;
            self.preview = Preview::start(move || unsafe {
                PostMessageW(target as HWND, PREVIEW_READY, 0, 0);
            })
            .ok();
        }
        if let Some(preview) = &self.preview {
            preview.request(new);
        }
    }

    fn add_previews(&mut self) {
        let Some(preview) = &self.preview else { return };
        for result in preview.completed.try_iter() {
            self.thumbnails.retain(|(key, _)| *key != result.key);
            self.thumbnails.push_back((result.key, result.bitmap));
            if self.thumbnails.len() > 18 {
                self.thumbnails.pop_front();
            }
        }
        unsafe { InvalidateRect(self.ui.list, null(), 0) };
    }

    fn draw_row(&self, item: &DRAWITEMSTRUCT) {
        let Some(entry) = self.rows.get(item.itemID as usize) else {
            return;
        };
        let dc = item.hDC;
        let rect = item.rcItem;
        let px = |value| self.ui.px(value);
        let left = rect.left + px(9);
        let top = rect.top + px(7);
        let side = px(36);
        let selected = item.itemState & ODS_SELECTED != 0;
        fill(dc, rect, if selected { EDGE } else { SURFACE });
        let image = self
            .thumbnails
            .iter()
            .find(|(key, _)| key.path == entry.path && key.modified == entry.modified)
            .and_then(|(_, image)| image.as_ref());
        if let Some(image) = image {
            image.draw(dc, left, top, side);
        } else {
            let tag: String = entry
                .extension
                .chars()
                .take(4)
                .flat_map(char::to_uppercase)
                .collect();
            let badge = if tag.is_empty() { "FILE" } else { &tag };
            text(
                dc,
                badge,
                RECT {
                    left,
                    top,
                    right: left + side,
                    bottom: top + side,
                },
                self.ui.font,
                ACCENT,
                DT_CENTER | DT_VCENTER,
            );
        }
        let start = left + side + px(12);
        text(
            dc,
            &entry.name,
            RECT {
                left: start,
                top: rect.top + px(3),
                right: rect.right - px(10),
                bottom: rect.top + px(26),
            },
            self.ui.strong,
            MIST,
            DT_VCENTER,
        );
        text_wide(
            dc,
            &self.row_details[item.itemID as usize],
            RECT {
                left: start,
                top: rect.top + px(25),
                right: rect.right - px(10),
                bottom: rect.top + px(46),
            },
            self.ui.font,
            MUTED,
            DT_VCENTER,
        );
        if item.itemState & ODS_FOCUS != 0 {
            unsafe { DrawFocusRect(dc, &rect) };
        }
    }

    fn tray_icon(&mut self, action: u32) {
        let mut icon = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.window,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: brand::icon(16),
            ..unsafe { zeroed() }
        };
        let tip = wide(format!(
            "Fileport ({})",
            self.hotkey.map_or_else(
                || "open from the tray".into(),
                |(_, chord)| chord.to_string()
            )
        ));
        icon.szTip[..tip.len()].copy_from_slice(&tip);
        let ok = unsafe { Shell_NotifyIconW(action, &icon) } != 0;
        if action != NIM_MODIFY {
            self.tray = action != NIM_DELETE && ok;
        }
    }

    fn menu(&mut self, from_tray: bool) -> u16 {
        unsafe {
            let menu = CreatePopupMenu();
            let mut anchor = RECT::default();
            let mut point = POINT::default();
            if from_tray {
                append(menu, MENU_SHOW, "Open Fileport");
                append(menu, MENU_SETTINGS, "Settings");
                GetCursorPos(&mut point);
            } else {
                GetWindowRect(self.ui.folders, &mut anchor);
                point = POINT {
                    x: anchor.left,
                    y: anchor.top,
                };
            }
            append(menu, MENU_ADD, "Add a folder…");
            append(menu, MENU_REFRESH, "Refresh files");
            let remove = CreatePopupMenu();
            for (i, path) in self.settings.roots.iter().enumerate() {
                append(
                    remove,
                    MENU_REMOVE + i as u16,
                    &path.to_string_lossy().replace('&', "&&"),
                );
            }
            AppendMenuW(
                menu,
                MF_POPUP
                    | if self.settings.roots.is_empty() {
                        MF_GRAYED
                    } else {
                        0
                    },
                remove as usize,
                wide("Remove a folder").as_ptr(),
            );
            append(menu, MENU_DEFAULTS, "Restore default folders");
            if from_tray {
                AppendMenuW(menu, MF_SEPARATOR, 0, null());
                append(menu, MENU_EXIT, "Quit");
            }
            SetForegroundWindow(self.window);
            let result = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
                point.x,
                point.y,
                0,
                self.window,
                null(),
            );
            DestroyMenu(menu);
            PostMessageW(self.window, INDEX_READY, 0, 0);
            result as u16
        }
    }

    fn apply_folders(&mut self, roots: Vec<PathBuf>) {
        if let Err(error) = self.settings.save(&roots) {
            platform::message("Fileport folder settings", &error.to_string());
            return;
        }
        if self.index.set_roots(roots.clone()) {
            self.settings.roots = roots;
            set_text(self.ui.status, "Updating your watched folders…");
        } else {
            set_text(self.ui.status, "The index is busy. Refresh to retry.");
            // Keep disk and the running index in agreement if the queue was full.
            let _ = self.settings.save(&self.settings.roots);
        }
    }
}

fn child(parent: HWND, class: &str, name: &str, id: i32, flags: u32, extra: u32) -> HWND {
    unsafe {
        CreateWindowExW(
            extra,
            wide(class).as_ptr(),
            wide(name).as_ptr(),
            WS_CHILD | WS_VISIBLE | flags,
            0,
            0,
            0,
            0,
            parent,
            id as usize as HMENU,
            GetModuleHandleW(null()),
            null(),
        )
    }
}

fn text(dc: HDC, value: &str, rect: RECT, font: HFONT, color: u32, flags: u32) {
    text_wide(dc, &wide(value), rect, font, color, flags);
}

fn text_wide(dc: HDC, value: &[u16], mut rect: RECT, font: HFONT, color: u32, flags: u32) {
    unsafe {
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, color);
        DrawTextW(
            dc,
            value.as_ptr() as *mut u16,
            -1,
            &mut rect,
            flags | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
        );
        SelectObject(dc, old);
    }
}

fn set_text(hwnd: HWND, value: impl AsRef<OsStr>) {
    unsafe { SetWindowTextW(hwnd, wide(value).as_ptr()) };
}

fn header_hint(hwnd: HWND, hint: &'static str) {
    if let Some(mut paint) = PAINT.get() {
        if paint.hint == hint {
            return;
        }
        paint.hint = hint;
        PAINT.set(Some(paint));
        let mut area = RECT::default();
        unsafe { GetClientRect(hwnd, &mut area) };
        area.bottom = (62 * paint.dpi as i32 + 48) / 96;
        unsafe { InvalidateRect(hwnd, &area, 0) };
    }
}

fn paint_picker(hwnd: HWND, dc: HDC) {
    let mut area = RECT::default();
    unsafe { GetClientRect(hwnd, &mut area) };
    let Some(paint) = PAINT.get() else {
        fill(dc, area, MIDNIGHT);
        return;
    };
    let px = |value| (value * paint.dpi as i32 + 48) / 96;
    unsafe {
        FillRect(dc, &area, paint.background);
        DrawIconEx(
            dc,
            px(22),
            px(12),
            paint.logo,
            px(38),
            px(38),
            0,
            null_mut(),
            DI_NORMAL,
        );
    }
    let right = area.right - px(22);
    text(
        dc,
        "Fileport",
        RECT {
            left: px(71),
            top: px(2),
            right,
            bottom: px(36),
        },
        paint.heading,
        MIST,
        DT_VCENTER,
    );
    text(
        dc,
        paint.hint,
        RECT {
            left: px(72),
            top: px(34),
            right,
            bottom: px(54),
        },
        paint.font,
        MUTED,
        DT_VCENTER,
    );
    fill(
        dc,
        RECT {
            left: px(22),
            top: px(60),
            right,
            bottom: px(61),
        },
        EDGE,
    );
}

fn draw_quiet_button(item: &DRAWITEMSTRUCT, label: &str, active: bool, ui: &Ui) {
    let mut rect = item.rcItem;
    let pressed = item.itemState & ODS_SELECTED != 0;
    fill(item.hDC, rect, if pressed { SURFACE } else { MIDNIGHT });
    text(
        item.hDC,
        label,
        rect,
        ui.font,
        if active || pressed { MIST } else { MUTED },
        DT_CENTER | DT_VCENTER,
    );
    if active {
        let inset = ui.px(8);
        let bottom = rect.bottom - ui.px(2);
        fill(
            item.hDC,
            RECT {
                left: rect.left + inset,
                right: rect.right - inset,
                top: bottom - ui.px(2),
                bottom,
            },
            ACCENT,
        );
    }
    if item.itemState & ODS_FOCUS != 0 {
        unsafe {
            InflateRect(&mut rect, -ui.px(2), -ui.px(2));
            DrawFocusRect(item.hDC, &rect);
        }
    }
}

fn preview_key(entry: &Entry) -> Key {
    Key {
        path: entry.path.clone(),
        modified: entry.modified,
    }
}

fn append(menu: HMENU, id: u16, title: &str) {
    unsafe { AppendMenuW(menu, MF_STRING, id as usize, wide(title).as_ptr()) };
}

fn last_error(action: &str) -> String {
    format!(
        "Fileport failed while {action}.\n\n{}",
        std::io::Error::last_os_error()
    )
}

fn with_app<T>(callback: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|app| {
        app.try_borrow_mut()
            .ok()
            .and_then(|mut state| state.as_mut().map(callback))
    })
}

fn dpi_and_size(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) {
    with_app(|app| {
        if message == WM_DPICHANGED {
            app.ui.scale(wparam as u16 as u32);
            let bounds = unsafe { *(lparam as *const RECT) };
            unsafe {
                SetWindowPos(
                    hwnd,
                    null_mut(),
                    bounds.left,
                    bounds.top,
                    bounds.right - bounds.left,
                    bounds.bottom - bounds.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
            };
        }
        app.ui.layout(hwnd);
    });
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        QUIT => {
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_HOTKEY | SHOW => {
            with_app(|app| {
                if message == SHOW || app.hotkey.is_some_and(|(id, _)| id as usize == wparam) {
                    app.show(message == WM_HOTKEY);
                }
            });
            0
        }
        WM_CLOSE => {
            if with_app(|app| app.tray).unwrap_or(false) {
                with_app(|app| {
                    if let Some(preview) = &app.preview {
                        preview.request(Vec::new())
                    }
                });
                unsafe { ShowWindow(hwnd, SW_HIDE) };
            } else {
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        WM_DESTROY => {
            with_app(|app| {
                if app.tray {
                    app.tray_icon(NIM_DELETE)
                }
            });
            unsafe {
                UnregisterHotKey(hwnd, HOTKEY);
                UnregisterHotKey(hwnd, HOTKEY + 1);
                PostQuitMessage(0);
            }
            0
        }
        WM_COMMAND => {
            let id = wparam as u16 as i32;
            let code = (wparam >> 16) as u16;
            match (id, code as u32) {
                (SEARCH, EN_CHANGE) => unsafe {
                    PostMessageW(hwnd, SEARCH_CHANGED, 0, 0);
                },
                (LIST, LBN_SELCHANGE) => unsafe {
                    PostMessageW(hwnd, LIST_CHANGED, 0, 0);
                },
                (LIST, LBN_DBLCLK) => unsafe {
                    PostMessageW(hwnd, ACT, USE_FILE as usize, 0);
                },
                (
                    USE_FILE
                    | COPY_PATH
                    | OPEN_FOLDER
                    | FOLDERS
                    | SETTINGS
                    | FILTER_FIRST..=FILTER_LAST,
                    _,
                ) => unsafe {
                    PostMessageW(hwnd, ACT, id as usize, 0);
                },
                _ => {}
            }
            0
        }
        SEARCH_CHANGED => {
            with_app(|app| app.refresh_rows(true));
            0
        }
        LIST_CHANGED => {
            with_app(|app| {
                app.status();
                app.request_previews();
            });
            0
        }
        INDEX_READY => {
            if unsafe { IsWindowVisible(hwnd) } != 0 {
                with_app(|app| app.refresh_rows(true));
            }
            0
        }
        PREVIEW_READY => {
            with_app(|app| app.add_previews());
            0
        }
        WM_SIZE | WM_DPICHANGED => {
            dpi_and_size(hwnd, message, wparam, lparam);
            0
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = unsafe { BeginPaint(hwnd, &mut paint) };
            paint_picker(hwnd, dc);
            unsafe { EndPaint(hwnd, &paint) };
            0
        }
        WM_PRINTCLIENT => {
            paint_picker(hwnd, wparam as HDC);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => {
            let dc = wparam as HDC;
            let input = message != WM_CTLCOLORSTATIC;
            let background = if input { SURFACE } else { MIDNIGHT };
            brand::control_text(dc, if input { MIST } else { MUTED }, background);
            if let Some(paint) = PAINT.get() {
                if input {
                    paint.surface as isize
                } else {
                    paint.background as isize
                }
            } else {
                unsafe {
                    SetDCBrushColor(dc, background);
                    GetStockObject(DC_BRUSH) as isize
                }
            }
        }
        WM_DRAWITEM if wparam == LIST as usize => {
            with_app(|app| app.draw_row(unsafe { &*(lparam as *const DRAWITEMSTRUCT) }));
            1
        }
        WM_DRAWITEM => {
            with_app(|app| {
                let item = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                let id = item.CtlID as i32;
                let selected = id == FILTER_FIRST + app.filter as i32;
                let label = platform::window_text(item.hwndItem);
                if id == USE_FILE {
                    settings_window::draw_button(item, &label, app.ui.font, true, false);
                } else {
                    draw_quiet_button(item, &label, selected, &app.ui);
                }
            });
            1
        }
        TRAY => {
            match lparam as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => unsafe {
                    PostMessageW(hwnd, SHOW, 0, 0);
                },
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    if let Some(action) = with_app(|app| app.menu(true)) {
                        unsafe {
                            PostMessageW(hwnd, ACT, action as usize, 0);
                        }
                    }
                }
                _ => {}
            }
            0
        }
        ACT => {
            action(hwnd, wparam as u16);
            0
        }
        other => {
            if with_app(|app| {
                app.taskbar_created != 0 && app.taskbar_created == other && {
                    app.tray_icon(NIM_ADD);
                    true
                }
            })
            .unwrap_or(false)
            {
                0
            } else {
                unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
            }
        }
    }
}

fn action(hwnd: HWND, action: u16) {
    match action {
        value if value == MENU_SETTINGS || i32::from(value) == SETTINGS => {
            if let Some(keys) = with_app(|app| app.settings.keys) {
                settings_window::edit(hwnd, keys, |keys| {
                    with_app(|app| app.save_keys(keys))
                        .unwrap_or_else(|| Err("The picker is busy. Try saving again.".into()))
                });
            }
        }
        MENU_SHOW => {
            with_app(|app| app.show(false));
        }
        MENU_EXIT => {
            unsafe { DestroyWindow(hwnd) };
        }
        MENU_ADD => {
            if let Some(path) = platform::choose_folder(hwnd) {
                with_app(|app| {
                    if !app.settings.roots.contains(&path) {
                        let mut roots = app.settings.roots.clone();
                        roots.push(path);
                        app.apply_folders(roots);
                    }
                });
            }
        }
        MENU_DEFAULTS => {
            with_app(|app| app.apply_folders(platform::default_roots()));
        }
        MENU_REFRESH => {
            with_app(|app| app.index.refresh());
        }
        MENU_REMOVE..=231 => {
            with_app(|app| {
                let index = (action - MENU_REMOVE) as usize;
                if index < app.settings.roots.len() {
                    let mut roots = app.settings.roots.clone();
                    roots.remove(index);
                    app.apply_folders(roots);
                }
            });
        }
        value if value == FOLDERS as u16 => {
            if let Some(next) = with_app(|app| app.menu(false)) {
                unsafe { PostMessageW(hwnd, ACT, next as usize, 0) };
            }
        }
        value if (FILTER_FIRST..=FILTER_LAST).contains(&i32::from(value)) => {
            let next = Category::VALUES[(i32::from(value) - FILTER_FIRST) as usize];
            with_app(|app| app.filter(next));
        }
        value if i32::from(value) == OPEN_FOLDER => {
            with_app(|app| app.reveal_folder());
        }
        value if matches!(i32::from(value), USE_FILE | COPY_PATH | COPY_FILE) => {
            with_app(|app| app.pick(value));
        }
        _ => {}
    }
}

fn handle_keys(hwnd: HWND, message: &MSG) -> bool {
    if !matches!(message.message, WM_KEYDOWN | WM_SYSKEYDOWN)
        || (message.hwnd != hwnd && unsafe { IsChild(hwnd, message.hwnd) } == 0)
    {
        return false;
    }
    let key = message.wParam as u16;
    let chord = Chord::pressed(key);
    with_app(|app| {
        let focus = unsafe { GetFocus() };
        let keys = app.settings.keys;
        if chord == keys.close {
            unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
            return true;
        }
        if chord == keys.search {
            unsafe {
                SetFocus(app.ui.search);
                SendMessageW(app.ui.search, EM_SETSEL, 0, -1);
            }
            return true;
        }
        if chord == keys.copy_paths
            && (focus != app.ui.search || chord != Keymap::default().copy_paths)
        {
            app.pick(COPY_PATH as u16);
            return true;
        }
        if chord == keys.copy_files {
            app.pick(COPY_FILE as u16);
            return true;
        }
        if chord == keys.filter {
            app.filter(app.filter.next());
            return true;
        }
        if chord == keys.choose
            && (key != VK_RETURN || focus == app.ui.list || focus == app.ui.search)
        {
            unsafe { PostMessageW(hwnd, ACT, USE_FILE as usize, 0) };
            return true;
        }
        if focus == app.ui.search && (key == VK_DOWN || key == VK_UP) && !app.rows.is_empty() {
            unsafe { SetFocus(app.ui.list) };
            return true;
        }
        if focus == app.ui.list
            && matches!(key, VK_DOWN | VK_UP | VK_NEXT | VK_PRIOR | VK_END | VK_HOME)
        {
            unsafe { PostMessageW(hwnd, LIST_CHANGED, 0, 0) };
        }
        false
    })
    .unwrap_or(false)
}

fn arguments() -> Result<(bool, Vec<PathBuf>), String> {
    let mut start_hidden = false;
    let mut folders = Vec::new();
    let mut args = std::env::args_os().skip(1);
    while let Some(argument) = args.next() {
        if argument == "--tray" {
            start_hidden = true;
        } else if argument == "--folder" {
            let path = PathBuf::from(args.next().ok_or("--folder needs a directory path.")?);
            let path = std::path::absolute(&path).map_err(|error| error.to_string())?;
            if !Path::is_dir(&path) {
                return Err(format!("Folder is unavailable: {}", path.display()));
            }
            folders.push(path);
        } else {
            return Err("Supported options are --tray and --folder <path>.".into());
        }
    }
    Ok((start_hidden, folders))
}

pub fn run() -> Result<(), String> {
    let (tray_only, roots) = arguments()?;
    let session = if roots.is_empty() {
        "Local\\Fileport.Desktop"
    } else {
        "Local\\Fileport.FolderSession"
    };
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mutex = CreateMutexW(null(), 0, wide(session).as_ptr());
        let already_open = GetLastError() == ERROR_ALREADY_EXISTS;
        if mutex.is_null() {
            return Err(last_error("starting the app"));
        }
        if already_open {
            let active = FindWindowW(wide(CLASS).as_ptr(), null());
            if !active.is_null() && !tray_only {
                PostMessageW(active, SHOW, 0, 0);
            }
            CloseHandle(mutex);
            return Ok(());
        }
        let com = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let result = run_instance(tray_only, Settings::load(roots));
        if com >= 0 {
            CoUninitialize()
        }
        CloseHandle(mutex);
        result
    }
}

fn run_instance(tray_only: bool, settings: Settings) -> Result<(), String> {
    unsafe {
        let class = wide(CLASS);
        let instance = GetModuleHandleW(null());
        let registration = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: brand::icon(32),
            ..zeroed()
        };
        if RegisterClassW(&registration) == 0 {
            return Err(last_error("registering the picker"));
        }
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            wide("Fileport").as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            646,
            621,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if window.is_null() {
            return Err(last_error("opening the picker"));
        }
        let target = window as usize;
        let index = Index::start(settings.roots.clone(), move || {
            PostMessageW(target as HWND, INDEX_READY, 0, 0);
        })
        .map_err(|error| format!("Could not start the file index: {error}"))?;
        let _typeface = brand::Typeface::load();
        brand::window(window);
        let ui = Ui::new(window)?;
        let hotkey = [
            settings.keys.open,
            Chord::new(MOD_CONTROL | MOD_ALT, VK_SPACE),
        ]
        .into_iter()
        .find(|chord| chord.register(window, HOTKEY))
        .map(|chord| (HOTKEY, chord));
        let app = App {
            window,
            ui,
            index,
            preview: None,
            notice: Notice::default(),
            rows: Vec::new(),
            thumbnails: VecDeque::new(),
            target: None,
            settings,
            tray: false,
            hotkey,
            filter: Category::All,
            row_cache: None,
            row_details: Vec::new(),
            taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
        };
        APP.with(|state| *state.borrow_mut() = Some(app));
        let tray = with_app(|app| {
            app.tray_icon(NIM_ADD);
            app.tray
        })
        .unwrap_or(false);
        if !tray_only || !tray || hotkey.is_none() {
            with_app(|app| {
                app.show(false);
                if hotkey.is_none() {
                    header_hint(
                        app.window,
                        "Shortcut unavailable. Choose a new one in Settings.",
                    );
                }
            });
        }

        let mut message = MSG::default();
        let result = loop {
            match GetMessageW(&mut message, null_mut(), 0, 0) {
                0 => break Ok(()),
                -1 => break Err(last_error("reading window messages")),
                _ if handle_keys(window, &message) => {}
                _ if IsWindowVisible(window) != 0 && IsDialogMessageW(window, &message) != 0 => {}
                _ => {
                    TranslateMessage(&message);
                    DispatchMessageW(&message);
                    if message.message == WM_MOUSEWHEEL {
                        with_app(|app| {
                            if message.hwnd == app.ui.list {
                                app.request_previews();
                            }
                        });
                    }
                }
            }
        };
        APP.with(|state| {
            state.borrow_mut().take();
        });
        result
    }
}
