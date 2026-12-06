use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromPoint, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CaptureMode {
    AreaSelection,
    FullScreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

pub struct CapturedScreen {
    /// Virtual desktop origin in screen coordinates.
    pub virtual_x: i32,
    pub virtual_y: i32,
    /// Full virtual desktop dimensions in pixels.
    pub width: i32,
    pub height: i32,
    /// Active monitor bounds in virtual-screen-local coordinates (0..width, 0..height).
    pub active_monitor_local: IntRect,
    /// Top-down 32-bit BGRA pixel buffer (alpha forced to 0xFF).
    pub bgra: Vec<u8>,
}

/// Captures the entire virtual desktop (all monitors) before showing the overlay window.
pub fn capture_virtual_screen() -> Option<CapturedScreen> {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);

        if vw <= 0 || vh <= 0 {
            return None;
        }

        // Determine active monitor where cursor currently is
        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let hmon = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let active_monitor_local = if !hmon.is_null() && GetMonitorInfoW(hmon, &mut mi) != 0 {
            let r: RECT = mi.rcMonitor;
            IntRect {
                left: (r.left - vx).clamp(0, vw),
                top: (r.top - vy).clamp(0, vh),
                right: (r.right - vx).clamp(0, vw),
                bottom: (r.bottom - vy).clamp(0, vh),
            }
        } else {
            IntRect {
                left: 0,
                top: 0,
                right: vw,
                bottom: vh,
            }
        };

        let screen_dc = GetDC(null_mut());
        if screen_dc.is_null() {
            return None;
        }

        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(null_mut(), screen_dc);
            return None;
        }

        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = vw;
        bmi.bmiHeader.biHeight = -vh; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits: *mut std::ffi::c_void = null_mut();
        let bmp = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bmp.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);
            return None;
        }

        let old_bmp = SelectObject(mem_dc, bmp);
        // Use fast SRCCOPY (without CAPTUREBLT) to avoid DWM layered-window flush stall (~150-250ms)
        BitBlt(mem_dc, 0, 0, vw, vh, screen_dc, vx, vy, SRCCOPY);

        let pixel_count = (vw as usize) * (vh as usize);
        let byte_len = pixel_count * 4;
        let src_u32 = std::slice::from_raw_parts(bits as *const u32, pixel_count);
        let mut bgra = Vec::with_capacity(byte_len);
        // Copy pixels and force opaque alpha (0xFF00_0000) in a single SIMD-friendly u32 pass
        let dst_ptr = bgra.as_mut_ptr() as *mut u32;
        for i in 0..pixel_count {
            *dst_ptr.add(i) = *src_u32.get_unchecked(i) | 0xFF00_0000;
        }
        bgra.set_len(byte_len);

        SelectObject(mem_dc, old_bmp);
        DeleteObject(bmp);
        DeleteDC(mem_dc);
        ReleaseDC(null_mut(), screen_dc);

        Some(CapturedScreen {
            virtual_x: vx,
            virtual_y: vy,
            width: vw,
            height: vh,
            active_monitor_local,
            bgra,
        })
    }
}
