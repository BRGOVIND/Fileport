use crate::platform::wide;
use std::{
    io,
    mem::{size_of, zeroed},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::SystemTime,
};
use windows::{
    Win32::{
        Foundation::SIZE,
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize, IBindCtx},
        UI::Shell::{IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_THUMBNAILONLY},
    },
    core::PCWSTR,
};
use windows_sys::Win32::Graphics::Gdi::*;

#[derive(Clone, Eq, Hash, PartialEq)]
pub struct Key {
    pub path: PathBuf,
    pub modified: SystemTime,
}

pub struct Bitmap(usize);

impl Bitmap {
    pub fn draw(&self, dc: HDC, x: i32, y: i32, side: i32) {
        let handle = self.0 as HBITMAP;
        unsafe {
            let mut bitmap: BITMAP = zeroed();
            if GetObjectW(
                handle,
                size_of::<BITMAP>() as i32,
                (&mut bitmap as *mut BITMAP).cast(),
            ) == 0
                || bitmap.bmWidth <= 0
                || bitmap.bmHeight <= 0
            {
                return;
            }
            let compatible = CreateCompatibleDC(dc);
            if compatible.is_null() {
                return;
            }
            let old = SelectObject(compatible, handle);
            let ratio = side as f64 / bitmap.bmWidth.max(bitmap.bmHeight) as f64;
            let w = (bitmap.bmWidth as f64 * ratio).round() as i32;
            let h = (bitmap.bmHeight as f64 * ratio).round() as i32;
            SetStretchBltMode(dc, HALFTONE);
            StretchBlt(
                dc,
                x + (side - w) / 2,
                y + (side - h) / 2,
                w,
                h,
                compatible,
                0,
                0,
                bitmap.bmWidth,
                bitmap.bmHeight,
                SRCCOPY,
            );
            SelectObject(compatible, old);
            DeleteDC(compatible);
        }
    }
}

impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.0 as HBITMAP) };
    }
}

pub struct Result {
    pub key: Key,
    pub bitmap: Option<Bitmap>,
}

pub struct Preview {
    pending: Arc<Mutex<Vec<Key>>>,
    wake: SyncSender<()>,
    pub completed: Receiver<Result>,
}

impl Preview {
    pub fn start(notify: impl Fn() + Send + 'static) -> io::Result<Self> {
        let pending: Arc<Mutex<Vec<Key>>> = Arc::new(Mutex::new(Vec::new()));
        let next = pending.clone();
        let (wake, sleeping) = mpsc::sync_channel(1);
        let (answer, completed) = mpsc::sync_channel(24);
        thread::Builder::new()
            .name("image-previews".into())
            .spawn(move || {
                let com = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
                if com.is_err() {
                    return;
                }
                while sleeping.recv().is_ok() {
                    // Each pass takes the latest visible set before the next thumbnail.
                    loop {
                        let key = next.lock().unwrap().pop();
                        let Some(key) = key else { break };
                        let bitmap = thumbnail(&key.path);
                        if answer.try_send(Result { key, bitmap }).is_ok() {
                            notify();
                        }
                    }
                }
                unsafe { CoUninitialize() };
            })?;
        Ok(Self {
            pending,
            wake,
            completed,
        })
    }

    pub fn request(&self, mut keys: Vec<Key>) {
        let has_work = !keys.is_empty();
        keys.reverse();
        *self.pending.lock().unwrap() = keys;
        if has_work {
            let _ = self.wake.try_send(());
        }
    }
}

fn thumbnail(path: &Path) -> Option<Bitmap> {
    let path = wide(path);
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None::<&IBindCtx>).ok()?;
        // Ask the shell for a small thumbnail on this worker, never on the UI thread.
        let bitmap = factory
            .GetImage(SIZE { cx: 96, cy: 96 }, SIIGBF_THUMBNAILONLY)
            .ok()?;
        (!bitmap.0.is_null()).then_some(Bitmap(bitmap.0 as usize))
    }
}
