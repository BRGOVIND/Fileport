use crate::{
    brand,
    keys::{FIELD_LABELS, Keymap},
    platform::{wide, window_text},
};
use std::{
    cell::Cell,
    mem::zeroed,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        Controls::{DRAWITEMSTRUCT, EM_SETLIMITTEXT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED},
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{EnableWindow, VK_ESCAPE, VK_RETURN},
        WindowsAndMessaging::*,
    },
};

const CLASS: &str = "Fileport.Settings";
const SAVE: u16 = 350;
const CANCEL: u16 = 351;
const RESET: u16 = 352;
const FIELD_START: u16 = 360;

thread_local! {
    static COMMAND: Cell<u16> = const { Cell::new(0) };
    static BRUSHES: Cell<[HBRUSH; 2]> = const { Cell::new([null_mut(); 2]) };
}

pub fn edit(owner: HWND, initial: Keymap, mut save: impl FnMut(Keymap) -> Result<(), String>) {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let template = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hIcon: brand::icon(32),
            ..zeroed()
        };
        RegisterClassW(&template);
        let background = CreateSolidBrush(brand::MIDNIGHT);
        let surface = CreateSolidBrush(brand::SURFACE);
        BRUSHES.set([background, surface]);
        let scale = |value| (value * GetDpiForWindow(owner).max(96) as i32 + 48) / 96;
        let mut owner_rect = RECT::default();
        GetWindowRect(owner, &mut owner_rect);
        let mut monitor: MONITORINFO = zeroed();
        monitor.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(
            MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST),
            &mut monitor,
        );
        let work = monitor.rcWork;
        let width = scale(520).min(work.right - work.left).max(1);
        let height = scale(504).min(work.bottom - work.top).max(1);
        let x =
            ((owner_rect.left + owner_rect.right - width) / 2).clamp(work.left, work.right - width);
        let y = ((owner_rect.top + owner_rect.bottom - height) / 2)
            .clamp(work.top, work.bottom - height);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            wide("Fileport Settings").as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            x,
            y,
            width,
            height,
            owner,
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            BRUSHES.set([null_mut(); 2]);
            DeleteObject(background);
            DeleteObject(surface);
            crate::platform::message("Fileport", "Could not open Settings.");
            return;
        }
        brand::window(hwnd);
        let font = brand::font(scale(15), FW_NORMAL, false);
        let heading = brand::font(scale(23), FW_NORMAL, true);
        let mut area = RECT::default();
        GetClientRect(hwnd, &mut area);
        let body_width = area.right - scale(40);
        let control = |class: &str,
                       label: &str,
                       id: u16,
                       style: u32,
                       bounds: (i32, i32, i32, i32),
                       face: HFONT| {
            let (x, y, width, height) = bounds;
            let handle = CreateWindowExW(
                0,
                wide(class).as_ptr(),
                wide(label).as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                x,
                y,
                width,
                height,
                hwnd,
                usize::from(id) as HMENU,
                instance,
                null(),
            );
            SendMessageW(handle, WM_SETFONT, face as usize, 0);
            handle
        };
        control(
            "STATIC",
            "Shortcuts",
            0,
            0,
            (scale(20), scale(17), body_width, scale(35)),
            heading,
        );
        control(
            "STATIC",
            "Type a shortcut, such as Ctrl+Alt+F or F8.",
            0,
            0,
            (scale(20), scale(56), body_width, scale(21)),
            font,
        );
        let existing = initial.fields();
        let input_x = scale(235).min(area.right * 49 / 100);
        let row_step = ((area.bottom - scale(183)) / 7).clamp(scale(24), scale(40));
        let edits: [HWND; 7] = std::array::from_fn(|i| {
            let y = scale(89) + i as i32 * row_step;
            control(
                "STATIC",
                FIELD_LABELS[i],
                0,
                0,
                (scale(20), y + scale(4), input_x - scale(25), scale(24)),
                font,
            );
            let entry = control(
                "EDIT",
                &existing[i].to_string(),
                FIELD_START + i as u16,
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                (
                    input_x,
                    y,
                    area.right - input_x - scale(20),
                    scale(29).min(row_step - scale(3)),
                ),
                font,
            );
            SendMessageW(entry, EM_SETLIMITTEXT, 45, 0);
            entry
        });
        let feedback = control(
            "STATIC",
            "",
            0,
            0,
            (scale(20), scale(91) + 7 * row_step, body_width, scale(42)),
            font,
        );
        let bottom = area.bottom - scale(43);
        let style = WS_TABSTOP | BS_OWNERDRAW as u32;
        control(
            "BUTTON",
            "Reset defaults",
            RESET,
            style,
            (scale(20), bottom, scale(116), scale(28)),
            font,
        );
        control(
            "BUTTON",
            "Cancel",
            CANCEL,
            style,
            (area.right - scale(194), bottom, scale(79), scale(28)),
            font,
        );
        control(
            "BUTTON",
            "Save",
            SAVE,
            style,
            (area.right - scale(104), bottom, scale(84), scale(28)),
            font,
        );

        COMMAND.set(0);
        EnableWindow(owner, 0);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus(edits[0]);
        SendMessageW(edits[0], windows_sys::Win32::UI::Controls::EM_SETSEL, 0, -1);
        let quit = loop {
            let mut event = MSG::default();
            let received = GetMessageW(&mut event, null_mut(), 0, 0);
            if received <= 0 {
                break (received == 0).then_some(event.wParam as i32);
            }
            if event.message == WM_KEYDOWN
                && (event.hwnd == hwnd || IsChild(hwnd, event.hwnd) != 0)
                && (event.wParam == VK_ESCAPE as usize
                    || (event.wParam == VK_RETURN as usize && edits.contains(&event.hwnd)))
            {
                COMMAND.set(if event.wParam == VK_ESCAPE as usize {
                    CANCEL
                } else {
                    SAVE
                });
            } else if IsDialogMessageW(hwnd, &event) == 0 {
                TranslateMessage(&event);
                DispatchMessageW(&event);
            }
            match COMMAND.replace(0) {
                CANCEL => break None,
                RESET => {
                    for (control, chord) in edits.into_iter().zip(Keymap::default().fields()) {
                        SetWindowTextW(control, wide(chord.to_string()).as_ptr());
                    }
                    SetWindowTextW(
                        feedback,
                        wide("Defaults loaded. Save to apply them.").as_ptr(),
                    );
                }
                SAVE => {
                    let values = edits.map(window_text);
                    match Keymap::from_fields(values.each_ref().map(String::as_str))
                        .and_then(&mut save)
                    {
                        Ok(()) => break None,
                        Err(message) => {
                            SetWindowTextW(feedback, wide(message).as_ptr());
                        }
                    }
                }
                _ => {}
            }
        };
        EnableWindow(owner, 1);
        DestroyWindow(hwnd);
        if IsWindowVisible(owner) != 0 {
            SetForegroundWindow(owner);
        }
        BRUSHES.set([null_mut(); 2]);
        for object in [font, heading, background, surface] {
            DeleteObject(object);
        }
        if let Some(code) = quit {
            PostQuitMessage(code)
        }
    }
}

pub fn draw_button(item: &DRAWITEMSTRUCT, label: &str, font: HFONT, primary: bool, selected: bool) {
    let mut rect = item.rcItem;
    let pressed = item.itemState & ODS_SELECTED != 0;
    let (background, accent) = if item.itemState & ODS_DISABLED != 0 {
        (brand::MIDNIGHT, brand::MUTED)
    } else if primary {
        (
            if pressed {
                brand::SELECTED
            } else {
                brand::COBALT
            },
            brand::MIST,
        )
    } else if pressed || selected {
        (brand::SELECTED, brand::MIST)
    } else {
        (brand::SURFACE, brand::MUTED)
    };
    brand::fill(item.hDC, rect, brand::MIDNIGHT);
    unsafe {
        let brush = CreateSolidBrush(background);
        let edge = CreatePen(
            PS_SOLID,
            1,
            if selected || primary {
                brand::COBALT
            } else {
                brand::EDGE
            },
        );
        let previous_brush = SelectObject(item.hDC, brush);
        let previous_pen = SelectObject(item.hDC, edge);
        let radius = ((rect.bottom - rect.top) / 3).clamp(6, 14);
        RoundRect(
            item.hDC,
            rect.left,
            rect.top,
            rect.right,
            rect.bottom,
            radius,
            radius,
        );
        SelectObject(item.hDC, previous_pen);
        SelectObject(item.hDC, previous_brush);
        DeleteObject(edge);
        DeleteObject(brush);
        let old = SelectObject(item.hDC, font);
        SetBkMode(item.hDC, TRANSPARENT as i32);
        SetTextColor(item.hDC, accent);
        DrawTextW(
            item.hDC,
            wide(label).as_mut_ptr(),
            -1,
            &mut rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        SelectObject(item.hDC, old);
        if item.itemState & ODS_FOCUS != 0 {
            InflateRect(&mut rect, -3, -3);
            DrawFocusRect(item.hDC, &rect);
        }
    }
}

unsafe extern "system" fn proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CLOSE => {
            COMMAND.set(CANCEL);
            0
        }
        WM_COMMAND if matches!(wparam as u16, SAVE | CANCEL | RESET) => {
            COMMAND.set(wparam as u16);
            0
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
            let input = message == WM_CTLCOLOREDIT;
            brand::control_text(
                wparam as HDC,
                if input { brand::MIST } else { brand::MUTED },
                if input {
                    brand::SURFACE
                } else {
                    brand::MIDNIGHT
                },
            );
            BRUSHES.get()[usize::from(input)] as isize
        }
        WM_ERASEBKGND => {
            let mut rect = RECT::default();
            unsafe {
                GetClientRect(hwnd, &mut rect);
                FillRect(wparam as HDC, &rect, BRUSHES.get()[0]);
            }
            1
        }
        WM_DRAWITEM => {
            let item = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
            let font = unsafe { SendMessageW(item.hwndItem, WM_GETFONT, 0, 0) } as HFONT;
            draw_button(
                item,
                &window_text(item.hwndItem),
                font,
                item.CtlID == u32::from(SAVE),
                false,
            );
            1
        }
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}
