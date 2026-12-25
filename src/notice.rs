use crate::{brand, platform::wide};
use std::{
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
};

#[derive(Default)]
pub struct Notice(HWND);

impl Notice {
    pub fn show(&mut self, anchor: HWND, message: &str) {
        unsafe {
            if self.0.is_null() {
                let instance = GetModuleHandleW(null());
                let class = wide("Fileport.CopyNotice");
                let registration = WNDCLASSW {
                    hInstance: instance,
                    lpszClassName: class.as_ptr(),
                    lpfnWndProc: Some(window_proc),
                    ..Default::default()
                };
                RegisterClassW(&registration);
                self.0 = CreateWindowExW(
                    WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                    class.as_ptr(),
                    null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    null_mut(),
                    null_mut(),
                    instance,
                    null(),
                );
                if self.0.is_null() {
                    return;
                }
            }
            let mut monitor = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(
                MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST),
                &mut monitor,
            ) == 0
            {
                return;
            }
            let dpi = GetDpiForWindow(anchor).max(96) as i32;
            let px = |v| (v * dpi + 48) / 96;
            let work = monitor.rcWork;
            let width = px(252).min(work.right - work.left);
            let height = px(52);
            KillTimer(self.0, 1);
            if SetTimer(self.0, 1, 2400, None) == 0 {
                ShowWindow(self.0, SW_HIDE);
                return;
            }
            SetWindowTextW(self.0, wide(message).as_ptr());
            SetWindowPos(
                self.0,
                HWND_TOPMOST,
                (work.right - width - px(16)).max(work.left),
                work.bottom - height - px(16),
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
            InvalidateRect(self.0, null(), 0);
        }
    }
}

impl Drop for Notice {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
}

unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT as LRESULT,
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            unsafe {
                KillTimer(hwnd, 1);
                ShowWindow(hwnd, SW_HIDE);
            }
            0
        }
        WM_PAINT => {
            unsafe {
                let mut paint = PAINTSTRUCT::default();
                let dc = BeginPaint(hwnd, &mut paint);
                let mut area = RECT::default();
                GetClientRect(hwnd, &mut area);
                brand::fill(dc, area, brand::SURFACE);
                let dpi = GetDpiForWindow(hwnd).max(96) as i32;
                brand::fill(
                    dc,
                    RECT {
                        right: (3 * dpi + 48) / 96,
                        ..area
                    },
                    brand::COBALT,
                );
                let font = brand::font((15 * dpi + 48) / 96, FW_SEMIBOLD, false);
                let previous = SelectObject(dc, font);
                SetBkMode(dc, TRANSPARENT as i32);
                SetTextColor(dc, brand::MIST);
                area.left += (18 * dpi + 48) / 96;
                DrawTextW(
                    dc,
                    wide(crate::platform::window_text(hwnd)).as_mut_ptr(),
                    -1,
                    &mut area,
                    DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
                );
                SelectObject(dc, previous);
                DeleteObject(font);
                EndPaint(hwnd, &paint);
            }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
