#![windows_subsystem = "windows"]

mod capture;
mod dialog;
mod editor;
mod export;
mod hotkeys;
mod ocr;
mod qr;
mod tray;
mod updater;
mod win_util;

use std::ptr::null;

use windows::Win32::System::WinRT::{RO_INIT_SINGLETHREADED, RoInitialize, RoUninitialize};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

use crate::win_util::to_wide;

fn main() {
    unsafe {
        // Ensure crisp 1:1 physical coordinates on scaled / multi-monitor setups
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // Initialize WinRT / COM STA for Direct2D, WIC, Windows.Media.Ocr, and DataTransferManager
        let ro_ok = RoInitialize(RO_INIT_SINGLETHREADED).is_ok();

        // Clean up any leftover .old executable after a portable self-update
        updater::cleanup_old_portable_binary();

        // Single-instance guard: if already running, trigger area capture on the existing instance
        let mutex_name = to_wide("Local\\YasctSingleInstanceMutex");
        let mutex = CreateMutexW(null(), 1, mutex_name.as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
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

        tray::run_tray_app();

        if !mutex.is_null() {
            CloseHandle(mutex);
        }
        if ro_ok {
            RoUninitialize();
        }
    }
}
