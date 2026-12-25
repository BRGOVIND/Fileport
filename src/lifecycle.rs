use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0},
    System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        QueryFullProcessImageNameW, WaitForSingleObject,
    },
    UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId, PostMessageW, WM_APP,
    },
};

pub const QUIT: u32 = WM_APP + 8;
pub const POPUP_CLASS: &str = "Fileport.Popup";

struct Search {
    executable: PathBuf,
    instances: Vec<HANDLE>,
}

pub fn quit_same_installation() -> bool {
    let Ok(executable) = std::env::current_exe() else {
        return false;
    };
    let mut search = Search {
        executable: executable.canonicalize().unwrap_or(executable),
        instances: Vec::new(),
    };
    unsafe { EnumWindows(Some(find_instance), (&raw mut search) as LPARAM) };
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut stopped = true;
    for instance in search.instances {
        let remaining = deadline
            .saturating_duration_since(Instant::now())
            .as_millis() as u32;
        unsafe {
            stopped &= WaitForSingleObject(instance, remaining) == WAIT_OBJECT_0;
            CloseHandle(instance);
        }
    }
    stopped
}

unsafe extern "system" fn find_instance(window: HWND, context: LPARAM) -> i32 {
    let mut class = [0; 40];
    let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    if length <= 0
        || !class[..length as usize]
            .iter()
            .copied()
            .eq(POPUP_CLASS.encode_utf16())
    {
        return 1;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window, &mut pid) };
    let process = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            pid,
        )
    };
    if process.is_null() {
        return 1;
    }
    let state = unsafe { &mut *(context as *mut Search) };
    let mut path = vec![0; 32_768];
    let mut length = path.len() as u32;
    let read = unsafe {
        QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut length)
    } != 0;
    let matches = read && {
        let running = PathBuf::from(OsString::from_wide(&path[..length as usize]));
        let running = running.canonicalize().unwrap_or(running);
        running
            .to_string_lossy()
            .eq_ignore_ascii_case(&state.executable.to_string_lossy())
    };
    if matches {
        // Request a normal exit. Waiting on the process handle accounts for the
        // window closing before Windows releases the running executable.
        unsafe { PostMessageW(window, QUIT, 0, 0) };
        state.instances.push(process);
    } else {
        unsafe { CloseHandle(process) };
    }
    1
}
