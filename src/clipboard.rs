//! Windows clipboard access shared by image copy, text copy and paste.

use std::ptr::null_mut;
use std::time::Duration;

use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
    SetClipboardData,
};
use windows_sys::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};

use crate::win_util::to_wide;

pub const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

// Clipboard managers and remote-desktop clients hold the clipboard for a few milliseconds
const OPEN_ATTEMPTS: u32 = 10;
const OPEN_RETRY_DELAY: Duration = Duration::from_millis(25);

/// An open clipboard, closed on drop.
pub struct Clipboard(());

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

impl Clipboard {
    /// Opens the clipboard, waiting briefly while another application is using it.
    pub fn open() -> Result<Self, String> {
        retry(OPEN_ATTEMPTS, OPEN_RETRY_DELAY, || {
            unsafe { OpenClipboard(null_mut()) != 0 }.then_some(Self(()))
        })
        .ok_or_else(|| {
            "A área de transferência está em uso por outro aplicativo. Tente novamente.".into()
        })
    }

    pub fn clear(&self) -> Result<(), String> {
        if unsafe { EmptyClipboard() } == 0 {
            return Err("Não foi possível limpar a área de transferência.".into());
        }
        Ok(())
    }

    /// Stores `len` bytes under `format`; `fill` writes them into the zeroed clipboard memory.
    pub fn set(&self, format: u32, len: usize, fill: impl FnOnce(&mut [u8])) -> Result<(), String> {
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, len);
            if handle.is_null() {
                return Err("Falha ao alocar memória para a área de transferência.".into());
            }
            let ptr = GlobalLock(handle) as *mut u8;
            if ptr.is_null() {
                GlobalFree(handle);
                return Err("Falha ao bloquear memória para a área de transferência.".into());
            }
            std::ptr::write_bytes(ptr, 0, len);
            fill(std::slice::from_raw_parts_mut(ptr, len));
            GlobalUnlock(handle);

            // On success the system owns the memory; otherwise it is still ours to free
            if SetClipboardData(format, handle).is_null() {
                GlobalFree(handle);
                return Err("Falha ao gravar na área de transferência.".into());
            }
        }
        Ok(())
    }

    fn text(&self) -> Option<String> {
        unsafe {
            let handle = GetClipboardData(CF_UNICODETEXT);
            if handle.is_null() {
                return None;
            }
            let ptr = GlobalLock(handle) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(ptr, GlobalSize(handle) / 2);
            let len = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            let text = String::from_utf16_lossy(&units[..len]);
            GlobalUnlock(handle);
            Some(text)
        }
    }
}

pub fn register_format(name: &str) -> Option<u32> {
    let id = unsafe { RegisterClipboardFormatW(to_wide(name).as_ptr()) };
    (id != 0).then_some(id)
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let bytes: Vec<u8> = to_wide(text).iter().flat_map(|u| u.to_le_bytes()).collect();
    let clipboard = Clipboard::open()?;
    clipboard.clear()?;
    clipboard.set(CF_UNICODETEXT, bytes.len(), |dst| {
        dst.copy_from_slice(&bytes)
    })
}

/// Current clipboard text; `Ok(None)` when it holds something other than text.
pub fn read_text() -> Result<Option<String>, String> {
    Ok(Clipboard::open()?.text())
}

fn retry<T>(attempts: u32, delay: Duration, mut f: impl FnMut() -> Option<T>) -> Option<T> {
    for attempt in 0..attempts {
        if attempt > 0 {
            std::thread::sleep(delay);
        }
        if let Some(value) = f() {
            return Some(value);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    // The real clipboard is intentionally not exercised: tests must not overwrite the user's data.
    #[test]
    fn retries_until_success_or_attempts_run_out() {
        let mut calls = 0;
        let third_time = retry(5, Duration::ZERO, || {
            calls += 1;
            (calls == 3).then_some("ok")
        });
        assert_eq!((third_time, calls), (Some("ok"), 3));

        let mut calls = 0;
        let never: Option<()> = retry(4, Duration::ZERO, || {
            calls += 1;
            None
        });
        assert_eq!((never, calls), (None, 4));
    }
}
