#![windows_subsystem = "windows"]

mod capture;
mod clipboard;
mod dialog;
mod editor;
mod export;
mod fluent;
mod hotkeys;
mod ocr;
mod qr;
mod registry;
mod tray;
mod updater;
mod win_util;

use std::ptr::null;

use windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

use crate::win_util::to_wide;

/// How long an updated portable executable waits for the previous version to exit.
const UPDATE_HANDOVER_TIMEOUT_MS: u32 = 15_000;

/// Waits until the instance that owns `mutex` exits, taking over its ownership.
unsafe fn wait_for_previous_instance(mutex: HANDLE, timeout_ms: u32) -> bool {
    // WAIT_ABANDONED: the owner exited without releasing it, which is the expected case
    matches!(
        unsafe { WaitForSingleObject(mutex, timeout_ms) },
        WAIT_OBJECT_0 | WAIT_ABANDONED
    )
}

fn main() {
    unsafe {
        // Ensure crisp 1:1 physical coordinates on scaled / multi-monitor setups
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // Initialize WinRT / COM STA for Direct2D, WIC, Windows.Media.Ocr, and DataTransferManager
        let ro_ok = RoInitialize(RO_INIT_SINGLETHREADED).is_ok();

        // Clean up any leftover .old executable after a portable self-update. If it is still in
        // use, this process was just launched by the version being replaced.
        let previous_version_exiting = !updater::cleanup_old_portable_binary();

        // Single-instance guard: if already running, trigger area capture on the existing instance
        let mutex_name = to_wide("Local\\YasctSingleInstanceMutex");
        let mutex = CreateMutexW(null(), 1, mutex_name.as_ptr());
        let already_running = !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS;
        let took_over = already_running
            && previous_version_exiting
            && wait_for_previous_instance(mutex, UPDATE_HANDOVER_TIMEOUT_MS);
        if already_running && !took_over {
            let class_name = to_wide(tray::TRAY_CLASS_NAME);
            let existing = FindWindowW(class_name.as_ptr(), null());
            if !existing.is_null() {
                PostMessageW(existing, tray::WM_TRIGGER_CAPTURE, 0, 0);
            }
            CloseHandle(mutex);
            if ro_ok {
                RoUninitialize();
            }
            return;
        }

        if took_over {
            // The old process may take a moment to release its executable after the mutex
            std::thread::spawn(|| {
                for _ in 0..20 {
                    if updater::cleanup_old_portable_binary() {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            });
        }

        tray::run_tray_app();

        if !mutex.is_null() {
            CloseHandle(mutex);
        }
        if ro_ok {
            RoUninitialize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn takes_over_mutex_only_after_previous_owner_exits() {
        let name = to_wide(&format!("Local\\YasctTestMutex-{}", std::process::id()));
        let owner_name = name.clone();
        let (ready_tx, ready_rx) = mpsc::channel();
        let (exit_tx, exit_rx) = mpsc::channel::<()>();
        let owner = std::thread::spawn(move || unsafe {
            let mutex = CreateMutexW(null(), 1, owner_name.as_ptr());
            ready_tx.send(()).unwrap();
            exit_rx.recv().unwrap();
            // Same as `main`: closes the handle without releasing ownership
            CloseHandle(mutex);
        });
        ready_rx.recv_timeout(Duration::from_secs(5)).unwrap();

        unsafe {
            let mutex = CreateMutexW(null(), 1, name.as_ptr());
            assert_eq!(GetLastError(), ERROR_ALREADY_EXISTS);
            assert!(!wait_for_previous_instance(mutex, 50));
            exit_tx.send(()).unwrap();
            assert!(wait_for_previous_instance(mutex, 5_000));
            CloseHandle(mutex);
        }
        owner.join().unwrap();
    }
}
