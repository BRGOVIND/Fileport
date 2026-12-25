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
