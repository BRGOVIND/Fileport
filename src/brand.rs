use crate::platform::wide;
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HANDLE, HWND},
    Graphics::{
        Dwm::{
            DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_TRANSITIONS_FORCEDISABLED,
            DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
            DwmSetWindowAttribute,
        },
        Gdi::*,
    },
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::SetWindowTheme,
        WindowsAndMessaging::{
            HICON, IDI_APPLICATION, IMAGE_ICON, LR_SHARED, LoadIconW, LoadImageW,
        },
    },
};

const fn color(red: u32, green: u32, blue: u32) -> u32 {
    red | green << 8 | blue << 16
}

pub const MIDNIGHT: u32 = color(12, 25, 54);
pub const SURFACE: u32 = color(17, 34, 69);
pub const EDGE: u32 = color(38, 62, 109);
pub const MIST: u32 = color(221, 235, 255);
pub const MUTED: u32 = color(174, 196, 233);
pub const COBALT: u32 = color(47, 86, 211);
pub const SELECTED: u32 = color(32, 65, 142);
pub const ACCENT: u32 = color(163, 190, 255);

pub struct Typeface(HANDLE);

impl Typeface {
    pub fn load() -> Self {
        let bytes = include_bytes!("../assets/Michroma-Regular.ttf");
        let mut fonts = 0;
        let font = unsafe {
            AddFontMemResourceEx(
                bytes.as_ptr() as *mut _,
                bytes.len() as u32,
                null_mut(),
                &raw mut fonts,
            )
        };
        Self(font)
    }
}

impl Drop for Typeface {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { RemoveFontMemResourceEx(self.0) };
        }
    }
}

pub fn font(height: i32, weight: u32, display: bool) -> HFONT {
    let face = wide(if display { "Michroma" } else { "Segoe UI" });
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            weight as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            DEFAULT_PITCH as u32,
            face.as_ptr(),
        )
    }
}

pub fn icon(side: i32) -> HICON {
    unsafe {
        let icon = LoadImageW(
            GetModuleHandleW(null()),
            101usize as *const u16,
            IMAGE_ICON,
            side,
            side,
            LR_SHARED,
        );
        if icon.is_null() {
            LoadIconW(null_mut(), IDI_APPLICATION)
        } else {
            icon
        }
    }
}

pub fn window(hwnd: HWND) {
    unsafe {
        let corner = DWMWCP_ROUND;
        for (attribute, value) in [
            (DWMWA_WINDOW_CORNER_PREFERENCE, corner as u32),
            (DWMWA_USE_IMMERSIVE_DARK_MODE, 1),
            (DWMWA_TRANSITIONS_FORCEDISABLED, 1),
            (DWMWA_CAPTION_COLOR, MIDNIGHT),
            (DWMWA_TEXT_COLOR, MIST),
        ] {
            DwmSetWindowAttribute(
                hwnd,
                attribute as u32,
                (&value as *const u32).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

pub fn dark_scrollbar(hwnd: HWND) {
    unsafe { SetWindowTheme(hwnd, wide("DarkMode_Explorer").as_ptr(), null()) };
}

pub fn fill(dc: HDC, rect: windows_sys::Win32::Foundation::RECT, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        FillRect(dc, &rect, brush);
        DeleteObject(brush);
    }
}

pub fn control_text(dc: HDC, color: u32, background: u32) {
    unsafe {
        SetTextColor(dc, color);
        SetBkColor(dc, background);
    }
}
