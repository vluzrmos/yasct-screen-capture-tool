//! Windows 11 (Fluent) look shared by the app dialogs: system theme and accent color, Mica
//! backdrop, and Direct2D/DirectWrite drawing. All coordinates are in DIPs (1/96 inch).

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Once;

use windows::Win32::Foundation::RECT as WinRect;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::HDC as WinHdc;
use windows::core::{HSTRING, w};

use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMSBT_MAINWINDOW, DWMWA_CAPTION_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, GetMonitorInfoW, HBITMAP, HDC,
    InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, MonitorFromWindow,
    PAINTSTRUCT, SRCCOPY, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DI_NORMAL, DestroyIcon, DrawIconEx, GetClientRect,
    GetCursorPos, GetWindowRect, IDC_ARROW, LoadCursorW, RegisterClassExW, SWP_NOACTIVATE,
    SWP_NOZORDER, SetWindowPos, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WNDCLASSEXW, WNDPROC,
    WS_CAPTION, WS_CLIPCHILDREN, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU,
};

use crate::editor::model::RectF;
use crate::registry::{RegKey, Root};
use crate::win_util::{load_app_icon, to_wide, window_class_icons};

pub const WM_MOUSELEAVE: u32 = 0x02A3;

const WINDOW_STYLE: u32 = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
const WINDOW_EX_STYLE: u32 = WS_EX_TOPMOST;

const PERSONALIZE_KEY: RegKey = RegKey::new(
    Root::CurrentUser,
    r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
);

/// Window padding shared by every dialog.
pub const PAD: f32 = 24.0;
pub const BUTTON_HEIGHT: f32 = 32.0;
pub const BUTTON_GAP: f32 = 8.0;
const CARD_RADIUS: f32 = 7.0;
const CONTROL_RADIUS: f32 = 4.0;

/// Segoe Fluent Icons codepoints, also present in the Windows 10 Segoe MDL2 Assets font.
pub mod glyph {
    pub const OPEN: &str = "\u{E8A7}";
    pub const COPY: &str = "\u{E8C8}";
    pub const SAVE: &str = "\u{E74E}";
    pub const CHECK: &str = "\u{E73E}";
    pub const DOWNLOAD: &str = "\u{E896}";
    pub const DONE: &str = "\u{E930}";
    pub const WARNING: &str = "\u{E7BA}";
    pub const LINK: &str = "\u{E71B}";
    pub const WIFI: &str = "\u{E701}";
    pub const TEXT: &str = "\u{E8D2}";
    pub const LANGUAGE: &str = "\u{F2B7}";
    pub const EDIT: &str = "\u{E70F}";
    pub const CLEAR: &str = "\u{E711}";
    pub const KEYBOARD: &str = "\u{E765}";
    pub const AREA: &str = "\u{F407}";
    pub const FULL_SCREEN: &str = "\u{E740}";
    pub const INFO: &str = "\u{E946}";
}

pub type Color = D2D1_COLOR_F;

pub fn rect(left: f32, top: f32, width: f32, height: f32) -> RectF {
    RectF {
        left,
        top,
        right: left + width,
        bottom: top + height,
    }
}

const fn rgba(rgb: u32, a: f32) -> Color {
    Color {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a,
    }
}

fn with_alpha(color: Color, a: f32) -> Color {
    Color { a, ..color }
}

/// `0x00BBGGRR`, ignoring alpha.
pub fn to_colorref(c: Color) -> u32 {
    let byte = |v: f32| (v * 255.0).round() as u32;
    byte(c.r) | (byte(c.g) << 8) | (byte(c.b) << 16)
}

/// Black or white, whichever is more readable over `background` (WCAG contrast).
fn readable_over(background: Color) -> Color {
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = 0.2126 * linear(background.r)
        + 0.7152 * linear(background.g)
        + 0.0722 * linear(background.b);
    // Both contrasts are equal at this luminance
    if luminance > 0.179 {
        rgba(0x000000, 1.0)
    } else {
        rgba(0xFFFFFF, 1.0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// Window background where Mica is unavailable.
    pub background: Color,
    pub text: Color,
    pub muted: Color,
    /// Opaque, so the native EDIT control placed on a card matches it exactly.
    pub card: Color,
    pub stroke: Color,
    control: Color,
    control_hover: Color,
    control_pressed: Color,
    key: Color,
    key_edge: Color,
    pub accent: Color,
    on_accent: Color,
    pub success: Color,
    pub warning: Color,
}

impl Theme {
    pub fn new(dark: bool, accent: Color) -> Self {
        let common = Self {
            dark,
            background: rgba(0x202020, 1.0),
            text: rgba(0xFFFFFF, 1.0),
            muted: rgba(0xFFFFFF, 0.70),
            card: rgba(0x2D2D2D, 1.0),
            stroke: rgba(0xFFFFFF, 0.09),
            control: rgba(0xFFFFFF, 0.07),
            control_hover: rgba(0xFFFFFF, 0.11),
            control_pressed: rgba(0xFFFFFF, 0.04),
            key: rgba(0x3B3B3B, 1.0),
            key_edge: rgba(0x555555, 1.0),
            accent,
            on_accent: readable_over(accent),
            success: rgba(0x6CCB5F, 1.0),
            warning: rgba(0xFCE100, 1.0),
        };
        if dark {
            return common;
        }
        Self {
            background: rgba(0xF3F3F3, 1.0),
            text: rgba(0x000000, 0.90),
            muted: rgba(0x000000, 0.61),
            card: rgba(0xFBFBFB, 1.0),
            stroke: rgba(0x000000, 0.10),
            control: rgba(0xFFFFFF, 0.80),
            control_hover: rgba(0x000000, 0.04),
            control_pressed: rgba(0x000000, 0.08),
            key: rgba(0xFFFFFF, 1.0),
            key_edge: rgba(0xC8C8C8, 1.0),
            success: rgba(0x0F7B0F, 1.0),
            warning: rgba(0x9D5D00, 1.0),
            ..common
        }
    }

    /// Theme and accent color currently selected in the Windows settings.
    pub fn from_system() -> Self {
        let dark = PERSONALIZE_KEY.read_dword("AppsUseLightTheme") == Some(0);
        Self::new(dark, system_accent(dark))
    }
}

/// The accent shade Windows itself uses for controls on each theme.
fn system_accent(dark: bool) -> Color {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    let shade = if dark {
        UIColorType::AccentLight2
    } else {
        UIColorType::AccentDark1
    };
    match UISettings::new().and_then(|s| s.GetColorValue(shade)) {
        Ok(c) => rgba(
            (u32::from(c.R) << 16) | (u32::from(c.G) << 8) | u32::from(c.B),
            1.0,
        ),
        Err(_) if dark => rgba(0x4CC2FF, 1.0),
        Err(_) => rgba(0x0067C0, 1.0),
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TextStyle {
    size: f32,
    strong: bool,
}

pub const TITLE: TextStyle = TextStyle {
    size: 20.0,
    strong: true,
};
pub const BODY: TextStyle = TextStyle {
    size: 14.0,
    strong: false,
};
pub const BODY_STRONG: TextStyle = TextStyle {
    size: 14.0,
    strong: true,
};
const KEY_LABEL: TextStyle = TextStyle {
    size: 12.0,
    strong: true,
};
pub const CAPTION: TextStyle = TextStyle {
    size: 12.0,
    strong: false,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

struct Fonts {
    text: HSTRING,
    display: HSTRING,
    icons: HSTRING,
}

/// GDI surface that Direct2D draws into before it is copied to the window.
struct Dib {
    dc: HDC,
    bitmap: HBITMAP,
    previous: *mut c_void,
    bits: *mut c_void,
}

impl Dib {
    fn new(width: i32, height: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return None;
            }
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            Some(Self {
                dc,
                bitmap,
                previous: SelectObject(dc, bitmap),
                bits,
            })
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

/// Everything a dialog needs to size and draw itself: theme, scale, Direct2D and fonts.
pub struct Surface {
    pub hwnd: HWND,
    pub theme: Theme,
    dpi: u32,
    mica: bool,
    d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: RefCell<Option<ID2D1DCRenderTarget>>,
    fonts: Fonts,
}

impl Surface {
    pub fn new(hwnd: HWND) -> Result<Self, String> {
        let (d2d, dwrite) = unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("Falha ao inicializar Direct2D: {e}"))?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("Falha ao inicializar DirectWrite: {e}"))?;
            (d2d, dwrite)
        };
        let target = create_target(&d2d)
            .map_err(|e| format!("Falha ao criar a superfície Direct2D: {e}"))?;
        let fonts = Fonts {
            text: pick_font(&dwrite, "Segoe UI Variable Text", "Segoe UI"),
            display: pick_font(&dwrite, "Segoe UI Variable Display", "Segoe UI"),
            icons: pick_font(&dwrite, "Segoe Fluent Icons", "Segoe MDL2 Assets"),
        };
        let mut surface = Self {
            hwnd,
            theme: Theme::from_system(),
            dpi: unsafe { GetDpiForWindow(hwnd) }.max(96),
            mica: false,
            d2d,
            dwrite,
            target: RefCell::new(Some(target)),
            fonts,
        };
        surface.apply_frame_theme();
        Ok(surface)
    }

    pub fn scale(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    /// DIPs to physical pixels.
    pub fn px(&self, dips: f32) -> i32 {
        (dips * self.scale()).round() as i32
    }

    /// Picks up a theme or accent change made in the Windows settings. Returns whether it changed.
    pub fn refresh_theme(&mut self) -> bool {
        let theme = Theme::from_system();
        if theme == self.theme {
            return false;
        }
        self.theme = theme;
        self.apply_frame_theme();
        true
    }

    /// Follows the window to a monitor with another scale (`WM_DPICHANGED`).
    pub fn set_dpi_from_message(&mut self, wparam: WPARAM, lparam: LPARAM) {
        self.dpi = ((wparam & 0xFFFF) as u32).max(96);
        let suggested = lparam as *const RECT;
        if let Some(r) = unsafe { suggested.as_ref() } {
            unsafe {
                SetWindowPos(
                    self.hwnd,
                    null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
        }
    }

    fn apply_frame_theme(&mut self) {
        set_dwm_attribute(
            self.hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            u32::from(self.theme.dark),
        );
        set_dwm_attribute(
            self.hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            DWMWCP_ROUND as u32,
        );
        // Windows 11 22H2+. Older versions keep a solid background.
        self.mica = set_dwm_attribute(
            self.hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            DWMSBT_MAINWINDOW as u32,
        );
        if !self.mica {
            set_dwm_attribute(
                self.hwnd,
                DWMWA_CAPTION_COLOR,
                to_colorref(self.theme.background),
            );
        }
    }

    /// Lets Mica show through the client area, except over `opaque`: GDI controls write no alpha,
    /// so the native EDIT must stay outside the glass.
    pub fn set_opaque_area(&self, opaque: Option<RectF>) {
        if !self.mica {
            return;
        }
        let mut client = empty_rect();
        unsafe { GetClientRect(self.hwnd, &mut client) };
        let margins = match opaque {
            Some(r) => MARGINS {
                cxLeftWidth: self.px(r.left),
                cxRightWidth: client.right - self.px(r.right),
                cyTopHeight: self.px(r.top),
                cyBottomHeight: client.bottom - self.px(r.bottom),
            },
            None => MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            },
        };
        unsafe { DwmExtendFrameIntoClientArea(self.hwnd, &margins) };
    }

    fn frame_size(&self) -> (i32, i32) {
        let mut r = empty_rect();
        unsafe { AdjustWindowRectExForDpi(&mut r, WINDOW_STYLE, 0, WINDOW_EX_STYLE, self.dpi) };
        (r.right - r.left, r.bottom - r.top)
    }

    /// Largest client area, in DIPs, that fits the monitor the window is on.
    pub fn max_client_size(&self) -> (f32, f32) {
        let work = work_area(unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) });
        let (frame_w, frame_h) = self.frame_size();
        (
            (work.right - work.left - frame_w) as f32 / self.scale(),
            (work.bottom - work.top - frame_h) as f32 / self.scale(),
        )
    }

    /// Resizes the client area around the current window center, inside the monitor.
    pub fn resize_client(&self, width: f32, height: f32) {
        let work = work_area(unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) });
        let (frame_w, frame_h) = self.frame_size();
        let w = (self.px(width) + frame_w).min(work.right - work.left);
        let h = (self.px(height) + frame_h).min(work.bottom - work.top);
        let mut current = empty_rect();
        unsafe {
            GetWindowRect(self.hwnd, &mut current);
            SetWindowPos(
                self.hwnd,
                null_mut(),
                ((current.left + current.right - w) / 2).clamp(work.left, work.right - w),
                ((current.top + current.bottom - h) / 2).clamp(work.top, work.bottom - h),
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    pub fn invalidate(&self) {
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    fn text_format(&self, style: TextStyle, wrap: bool) -> Option<IDWriteTextFormat> {
        let family = if style.size >= TITLE.size {
            &self.fonts.display
        } else {
            &self.fonts.text
        };
        self.format(family, style, wrap)
    }

    fn format(&self, family: &HSTRING, style: TextStyle, wrap: bool) -> Option<IDWriteTextFormat> {
        let weight = if style.strong {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        unsafe {
            let format = self
                .dwrite
                .CreateTextFormat(
                    family,
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    style.size,
                    w!("pt-BR"),
                )
                .ok()?;
            let _ = format.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            if let Ok(sign) = self.dwrite.CreateEllipsisTrimmingSign(&format) {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    ..Default::default()
                };
                let _ = format.SetTrimming(&trimming, &sign);
            }
            Some(format)
        }
    }

    /// Width and height of `text`, wrapping at `max_width` when given.
    pub fn measure(&self, text: &str, style: TextStyle, max_width: Option<f32>) -> (f32, f32) {
        let Some(format) = self.text_format(style, max_width.is_some()) else {
            return (0.0, 0.0);
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        unsafe {
            if let Ok(layout) = self.dwrite.CreateTextLayout(
                &utf16,
                &format,
                max_width.unwrap_or(10_000.0),
                10_000.0,
            ) {
                let _ = layout.GetMetrics(&mut metrics);
            }
        }
        (
            metrics.widthIncludingTrailingWhitespace.ceil(),
            metrics.height.ceil(),
        )
    }

    /// Family used for body text, also valid as a GDI font name.
    pub fn text_font(&self) -> String {
        self.fonts.text.to_string_lossy()
    }

    pub fn button_width(&self, label: &str, icon: bool) -> f32 {
        let icon_w = if icon { 22.0 } else { 0.0 };
        self.measure(label, BODY_STRONG, None).0 + icon_w + 28.0
    }

    pub fn keys_width(&self, keys: &[String]) -> f32 {
        let widths: f32 = keys.iter().map(|k| self.key_width(k)).sum();
        widths + KEY_GAP * keys.len().saturating_sub(1) as f32
    }

    fn key_width(&self, key: &str) -> f32 {
        (self.measure(key, KEY_LABEL, None).0 + 18.0).max(KEY_HEIGHT)
    }

    /// Handles `WM_PAINT`.
    pub fn paint(&self, draw: impl FnOnce(&Painter)) {
        unsafe {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let hdc = BeginPaint(self.hwnd, &mut ps);
            let mut client = empty_rect();
            GetClientRect(self.hwnd, &mut client);
            let (w, h) = (client.right, client.bottom);
            if w > 0
                && h > 0
                && let Some(dib) = Dib::new(w, h)
            {
                if self.render(&dib, w, h, draw) {
                    BitBlt(hdc, 0, 0, w, h, dib.dc, 0, 0, SRCCOPY);
                } else {
                    // Lost device: the target was dropped and the next paint creates a new one
                    self.invalidate();
                }
            }
            EndPaint(self.hwnd, &ps);
        }
    }

    fn render(&self, dib: &Dib, w: i32, h: i32, draw: impl FnOnce(&Painter)) -> bool {
        let mut slot = self.target.borrow_mut();
        if slot.is_none() {
            *slot = create_target(&self.d2d).ok();
        }
        let Some(target) = slot.as_ref() else {
            // Nothing to retry with: keep the zeroed bitmap instead of repainting forever
            return true;
        };
        let bounds = WinRect {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        let ok = unsafe {
            target.BindDC(WinHdc(dib.dc), &bounds).is_ok() && {
                target.SetDpi(self.dpi as f32, self.dpi as f32);
                target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                target.BeginDraw();
                let clear = if self.mica {
                    rgba(0, 0.0)
                } else {
                    self.theme.background
                };
                target.Clear(Some(&clear));
                draw(&Painter {
                    surface: self,
                    target,
                });
                target.EndDraw(None, None).is_ok()
            }
        };
        if !ok {
            *slot = None;
        }
        ok
    }
}

fn create_target(d2d: &ID2D1Factory) -> windows::core::Result<ID2D1DCRenderTarget> {
    // Dialogs are small and the result is copied to the window anyway, so the software rasterizer
    // wins: creating a GPU device would delay every dialog by about 250 ms.
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: premultiplied_bgra(),
        ..Default::default()
    };
    unsafe { d2d.CreateDCRenderTarget(&props) }
}

fn premultiplied_bgra() -> D2D1_PIXEL_FORMAT {
    D2D1_PIXEL_FORMAT {
        format: DXGI_FORMAT_B8G8R8A8_UNORM,
        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
    }
}

fn pick_font(dwrite: &IDWriteFactory, preferred: &str, fallback: &str) -> HSTRING {
    let preferred = HSTRING::from(preferred);
    let found = unsafe {
        let mut fonts = None;
        let (mut index, mut exists) = (0, false.into());
        dwrite.GetSystemFontCollection(&mut fonts, false).is_ok()
            && fonts.is_some_and(|f| {
                f.FindFamilyName(&preferred, &mut index, &mut exists)
                    .is_ok()
            })
            && exists.as_bool()
    };
    if found {
        preferred
    } else {
        HSTRING::from(fallback)
    }
}

fn set_dwm_attribute(hwnd: HWND, attribute: i32, value: u32) -> bool {
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            attribute as u32,
            &value as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        ) >= 0
    }
}

fn empty_rect() -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }
}

fn work_area(monitor: *mut c_void) -> RECT {
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            info.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
            }
        }
    }
}

/// Creates a hidden dialog window centered on the monitor with the mouse cursor, so it already
/// has the right DPI when its content is measured.
pub fn create_dialog_window(
    class: &str,
    register: &'static Once,
    wnd_proc: WNDPROC,
    title: &str,
) -> Option<HWND> {
    let class = to_wide(class);
    let title = to_wide(title);
    unsafe {
        let instance = GetModuleHandleW(null());
        register.call_once(|| {
            let (icon, icon_small) = window_class_icons();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: wnd_proc,
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: instance,
                hIcon: icon,
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class.as_ptr(),
                hIconSm: icon_small,
            };
            RegisterClassExW(&wc);
        });

        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let work = work_area(MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST));
        const INITIAL: i32 = 200;
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE,
            class.as_ptr(),
            title.as_ptr(),
            WINDOW_STYLE,
            (work.left + work.right - INITIAL) / 2,
            (work.top + work.bottom - INITIAL) / 2,
            INITIAL,
            INITIAL,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        (!hwnd.is_null()).then_some(hwnd)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Accent,
    Standard,
    /// No frame until hovered.
    Subtle,
}

#[derive(Debug, Clone)]
pub struct Button<Id> {
    pub id: Id,
    pub label: String,
    pub icon: Option<&'static str>,
    pub style: ButtonStyle,
    pub rect: RectF,
}

/// Buttons of a dialog plus their mouse state.
pub struct Buttons<Id> {
    items: Vec<Button<Id>>,
    hovered: Option<Id>,
    pressed: Option<Id>,
    tracking: bool,
}

impl<Id: Copy + PartialEq> Buttons<Id> {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            hovered: None,
            pressed: None,
            tracking: false,
        }
    }

    pub fn set(&mut self, items: Vec<Button<Id>>) {
        let exists = |id: &Id| items.iter().any(|b| b.id == *id);
        self.hovered = self.hovered.filter(exists);
        self.pressed = self.pressed.filter(exists);
        self.items = items;
    }

    pub fn contains(&self, id: Id) -> bool {
        self.items.iter().any(|b| b.id == id)
    }

    /// Feeds a mouse message (including `WM_MOUSELEAVE`) and returns the clicked button, if any.
    pub fn on_mouse(&mut self, surface: &Surface, msg: u32, lparam: LPARAM) -> Option<Id> {
        let scale = surface.scale();
        let x = (lparam & 0xFFFF) as i16 as f32 / scale;
        let y = ((lparam >> 16) & 0xFFFF) as i16 as f32 / scale;
        let before = (self.hovered, self.pressed);
        let mut clicked = None;
        if msg == WM_MOUSELEAVE {
            self.tracking = false;
            self.hovered = None;
            self.pressed = None;
        } else {
            self.hovered = self
                .items
                .iter()
                .find(|b| b.rect.contains(x, y))
                .map(|b| b.id);
        }
        match msg {
            WM_MOUSEMOVE if !self.tracking => {
                let mut event = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: surface.hwnd,
                    dwHoverTime: 0,
                };
                self.tracking = unsafe { TrackMouseEvent(&mut event) } != 0;
            }
            WM_LBUTTONDOWN => self.pressed = self.hovered,
            WM_LBUTTONUP => {
                let pressed = self.pressed.take();
                clicked = self.hovered.filter(|id| pressed == Some(*id));
            }
            _ => {}
        }
        if before != (self.hovered, self.pressed) {
            surface.invalidate();
        }
        clicked
    }

    pub fn draw(&self, painter: &Painter) {
        for button in &self.items {
            painter.button(
                button,
                self.hovered == Some(button.id),
                self.pressed == Some(button.id),
            );
        }
    }
}

pub const KEY_HEIGHT: f32 = 26.0;
const KEY_GAP: f32 = 4.0;

pub struct Painter<'a> {
    surface: &'a Surface,
    target: &'a ID2D1DCRenderTarget,
}

impl Painter<'_> {
    pub fn theme(&self) -> &Theme {
        &self.surface.theme
    }

    fn brush(&self, color: Color) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.target.CreateSolidColorBrush(&color, None).ok() }
    }

    /// Aligns to physical pixels so 1px borders stay sharp at 125% and 150%.
    fn snap(&self, r: RectF) -> RectF {
        let scale = self.surface.scale();
        let snap = |v: f32| (v * scale).round() / scale;
        RectF {
            left: snap(r.left),
            top: snap(r.top),
            right: snap(r.right),
            bottom: snap(r.bottom),
        }
    }

    pub fn fill(&self, r: RectF, radius: f32, color: Color) {
        if let Some(brush) = self.brush(color) {
            let shape = rounded(self.snap(r), radius);
            unsafe { self.target.FillRoundedRectangle(&shape, &brush) };
        }
    }

    pub fn outline(&self, r: RectF, radius: f32, color: Color) {
        if let Some(brush) = self.brush(color) {
            let px = 1.0 / self.surface.scale();
            let shape = rounded(self.snap(r).expanded(-px / 2.0), radius);
            unsafe { self.target.DrawRoundedRectangle(&shape, &brush, px, None) };
        }
    }

    pub fn card(&self, r: RectF) {
        self.fill(r, CARD_RADIUS, self.theme().card);
        self.outline(r, CARD_RADIUS, self.theme().stroke);
    }

    /// Same as [`Painter::card`], highlighted with the accent color.
    pub fn active_card(&self, r: RectF) {
        self.fill(r, CARD_RADIUS, self.theme().card);
        self.outline(r, CARD_RADIUS, self.theme().accent);
    }

    pub fn divider(&self, left: f32, right: f32, y: f32) {
        let px = 1.0 / self.surface.scale();
        self.fill(rect(left, y, right - left, px), 0.0, self.theme().stroke);
    }

    /// Single line, vertically centered in `r`, with an ellipsis when it does not fit.
    pub fn text(&self, text: &str, r: RectF, style: TextStyle, color: Color, align: Align) {
        if let Some(format) = self.surface.text_format(style, false) {
            self.draw_text(text, r, &format, color, align);
        }
    }

    /// Wrapped text, vertically centered in `r`.
    pub fn paragraph(&self, text: &str, r: RectF, style: TextStyle, color: Color) {
        if let Some(format) = self.surface.text_format(style, true) {
            self.draw_text(text, r, &format, color, Align::Left);
        }
    }

    pub fn icon(&self, glyph: &str, r: RectF, size: f32, color: Color) {
        let style = TextStyle {
            size,
            strong: false,
        };
        if let Some(format) = self.surface.format(&self.surface.fonts.icons, style, false) {
            self.draw_text(glyph, r, &format, color, Align::Center);
        }
    }

    fn draw_text(
        &self,
        text: &str,
        r: RectF,
        format: &IDWriteTextFormat,
        color: Color,
        align: Align,
    ) {
        let Some(brush) = self.brush(color) else {
            return;
        };
        let alignment: DWRITE_TEXT_ALIGNMENT = match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let bounds = d2d_rect(r);
        unsafe {
            let _ = format.SetTextAlignment(alignment);
            let _ = format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            self.target.DrawText(
                &utf16,
                format,
                &bounds,
                &brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    pub fn app_icon(&self, r: RectF) {
        let size = self.surface.px(r.width());
        let Some(dib) = Dib::new(size, size) else {
            return;
        };
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: premultiplied_bgra(),
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let pixels = D2D_SIZE_U {
            width: size as u32,
            height: size as u32,
        };
        let bounds = d2d_rect(self.snap(r));
        unsafe {
            let icon = load_app_icon(size, size);
            DrawIconEx(dib.dc, 0, 0, icon, size, size, 0, null_mut(), DI_NORMAL);
            DestroyIcon(icon);
            if let Ok(bitmap) =
                self.target
                    .CreateBitmap(pixels, Some(dib.bits), pixels.width * 4, &props)
            {
                self.target.DrawBitmap(
                    &bitmap,
                    Some(&bounds),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
    }

    /// Indeterminate progress ring; `turn` goes from 0 to 1.
    pub fn progress_ring(&self, r: RectF, turn: f32) {
        const STROKE: f32 = 3.0;
        let radius = r.width() / 2.0 - STROKE;
        let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let at = |turn: f32| {
            let angle = turn * std::f32::consts::TAU;
            D2D_POINT_2F {
                x: cx + radius * angle.sin(),
                y: cy - radius * angle.cos(),
            }
        };
        let (Some(track), Some(accent)) = (
            self.brush(self.theme().stroke),
            self.brush(self.theme().accent),
        ) else {
            return;
        };
        unsafe {
            let circle = D2D1_ELLIPSE {
                point: D2D_POINT_2F { x: cx, y: cy },
                radiusX: radius,
                radiusY: radius,
            };
            self.target.DrawEllipse(&circle, &track, STROKE, None);
            if let Ok(path) = self.surface.d2d.CreatePathGeometry()
                && let Ok(sink) = path.Open()
            {
                sink.BeginFigure(at(turn), D2D1_FIGURE_BEGIN_HOLLOW);
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: at(turn + 0.3),
                    size: D2D_SIZE_F {
                        width: radius,
                        height: radius,
                    },
                    rotationAngle: 0.0,
                    sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
                if sink.Close().is_ok() {
                    self.target.DrawGeometry(&path, &accent, STROKE, None);
                }
            }
        }
    }

    /// Key caps ending at `right`, vertically centered on `center_y`.
    pub fn keys(&self, keys: &[String], right: f32, center_y: f32) {
        let mut x = right - self.surface.keys_width(keys);
        for key in keys {
            let r = self.snap(rect(
                x,
                center_y - KEY_HEIGHT / 2.0,
                self.surface.key_width(key),
                KEY_HEIGHT,
            ));
            let px = 1.0 / self.surface.scale();
            let face = RectF {
                left: r.left + px,
                top: r.top + px,
                right: r.right - px,
                bottom: r.bottom - 2.0,
            };
            self.fill(r, CONTROL_RADIUS, self.theme().key_edge);
            self.fill(face, CONTROL_RADIUS - 1.0, self.theme().key);
            self.text(key, face, KEY_LABEL, self.theme().text, Align::Center);
            x = r.right + KEY_GAP;
        }
    }

    fn button<Id>(&self, button: &Button<Id>, hovered: bool, pressed: bool) {
        let theme = self.theme();
        let r = button.rect;
        let (fill, stroke, content, label_style) = match button.style {
            ButtonStyle::Accent => {
                let alpha = if pressed {
                    0.8
                } else if hovered {
                    0.9
                } else {
                    1.0
                };
                (
                    Some(with_alpha(theme.accent, alpha)),
                    None,
                    theme.on_accent,
                    BODY_STRONG,
                )
            }
            style => {
                let fill = if pressed {
                    Some(theme.control_pressed)
                } else if hovered {
                    Some(theme.control_hover)
                } else if style == ButtonStyle::Standard {
                    Some(theme.control)
                } else {
                    None
                };
                let stroke = (style == ButtonStyle::Standard).then_some(theme.stroke);
                (fill, stroke, theme.text, BODY)
            }
        };
        if let Some(fill) = fill {
            self.fill(r, CONTROL_RADIUS, fill);
        }
        if let Some(stroke) = stroke {
            self.outline(r, CONTROL_RADIUS, stroke);
        }
        let Some(icon) = button.icon else {
            self.text(&button.label, r, label_style, content, Align::Center);
            return;
        };
        if button.label.is_empty() {
            self.icon(icon, r, 14.0, content);
            return;
        }
        let label_w = self.surface.measure(&button.label, label_style, None).0;
        let left = r.left + (r.width() - label_w - 22.0) / 2.0;
        self.icon(icon, rect(left, r.top, 14.0, r.height()), 14.0, content);
        let label = RectF {
            left: left + 22.0,
            right: r.right,
            ..r
        };
        self.text(&button.label, label, label_style, content, Align::Left);
    }
}

fn rounded(r: RectF, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT {
        rect: d2d_rect(r),
        radiusX: radius,
        radiusY: radius,
    }
}

fn d2d_rect(r: RectF) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accent_text_is_readable_on_light_and_dark_accents() {
        let black = rgba(0x000000, 1.0);
        let white = rgba(0xFFFFFF, 1.0);
        assert_eq!(readable_over(rgba(0x4CC2FF, 1.0)), black);
        assert_eq!(readable_over(rgba(0xFFD700, 1.0)), black);
        assert_eq!(readable_over(rgba(0x0067C0, 1.0)), white);
        assert_eq!(readable_over(rgba(0x5B1E7A, 1.0)), white);
    }

    #[test]
    fn converts_color_to_gdi_byte_order() {
        assert_eq!(to_colorref(rgba(0x112233, 1.0)), 0x0033_2211);
    }

    #[test]
    fn cards_are_opaque_in_both_themes() {
        // The EDIT control relies on it to blend with the card
        for dark in [true, false] {
            assert_eq!(Theme::new(dark, rgba(0x0067C0, 1.0)).card.a, 1.0);
        }
    }
}
