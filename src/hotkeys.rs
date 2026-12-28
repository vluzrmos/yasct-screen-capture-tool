use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Once;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DT_CENTER, DT_LEFT, DT_NOPREFIX,
    DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW,
    HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, PAINTSTRUCT, PS_SOLID, RoundRect, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyNameTextW, GetKeyState, GetKeyboardLayout, HKL, MAPVK_VK_TO_VSC_EX, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MapVirtualKeyExW, RegisterHotKey, ToUnicodeEx,
    UnregisterHotKey, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F1, VK_F4, VK_F24,
    VK_LEFT, VK_LWIN, VK_MENU, VK_PAUSE, VK_RETURN, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SNAPSHOT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWLP_USERDATA, GetClientRect, GetCursorPos, GetMessageW, GetWindowLongPtrW, IDC_ARROW,
    IDC_HAND, LoadCursorW, MSG, PM_NOREMOVE, PeekMessageW, RegisterClassExW, SW_SHOW, SetCursor,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, TranslateMessage, WM_CLOSE, WM_ERASEBKGND,
    WM_INPUTLANGCHANGE, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR,
    WM_SYSKEYDOWN, WNDCLASSEXW, WS_CAPTION, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU,
};

use crate::registry::APP_KEY;
use crate::win_util::to_wide;

pub const HOTKEY_ID_AREA: i32 = 101;
pub const HOTKEY_ID_FULL: i32 = 102;
const HOTKEY_ID_PROBE: i32 = 199;

const REG_VAL_AREA: &str = "HotkeyArea";
const REG_VAL_FULL: &str = "HotkeyFull";

static REGISTER_HOTKEYS_CLASS: Once = Once::new();
const HOTKEYS_CLASS_NAME: &str = "YasctHotkeysDialogClass";

// Palette matching dialog.rs (COLORREF = 0x00BBGGRR)
const COL_BG: u32 = 0x002A_170F;
const COL_SURFACE: u32 = 0x003B_291E;
const COL_BORDER: u32 = 0x0055_3333;
const COL_TEXT: u32 = 0x00FC_FAF8;
const COL_MUTED: u32 = 0x00B8_A394;
const COL_PRIMARY: u32 = 0x00E9_A50E;
const COL_PRIMARY_HOVER: u32 = 0x00F8_BD38;
const COL_SECONDARY: u32 = 0x0055_3333;
const COL_SECONDARY_HOVER: u32 = 0x0069_5547;
const COL_SUCCESS: u32 = 0x0081_B910;
const COL_WARN: u32 = 0x000B_9EF5;
const COL_DANGER: u32 = 0x0044_44EF;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HotkeySpec {
    /// Bitmask of `MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_WIN` (without `MOD_NOREPEAT`).
    pub modifiers: u32,
    /// Virtual-key code (`VK_*`).
    pub vk: u32,
}

impl HotkeySpec {
    pub fn pack(self) -> u32 {
        ((self.modifiers & 0xFFFF) << 16) | (self.vk & 0xFFFF)
    }

    pub fn unpack(raw: u32) -> Option<Self> {
        let vk = raw & 0xFFFF;
        let modifiers = (raw >> 16) & 0xFFFF;
        if vk == 0 {
            return None;
        }
        Some(Self { modifiers, vk })
    }

    pub fn format_label(self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if (self.modifiers & MOD_CONTROL) != 0 {
            parts.push("Ctrl".into());
        }
        if (self.modifiers & MOD_ALT) != 0 {
            parts.push("Alt".into());
        }
        if (self.modifiers & MOD_SHIFT) != 0 {
            parts.push("Shift".into());
        }
        if (self.modifiers & MOD_WIN) != 0 {
            parts.push("Win".into());
        }
        parts.push(vk_to_name(self.vk));
        parts.join(" + ")
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HotkeyConfig {
    pub area: Option<HotkeySpec>,
    pub full: Option<HotkeySpec>,
}

/// Loads persisted hotkeys from `HKCU\Software\YASCT`.
/// Both default to `None` (no pre-registered hotkeys).
pub fn load_config() -> HotkeyConfig {
    HotkeyConfig {
        area: APP_KEY
            .read_dword(REG_VAL_AREA)
            .and_then(HotkeySpec::unpack),
        full: APP_KEY
            .read_dword(REG_VAL_FULL)
            .and_then(HotkeySpec::unpack),
    }
}

pub fn save_config(cfg: HotkeyConfig) {
    for (name, hotkey) in [(REG_VAL_AREA, cfg.area), (REG_VAL_FULL, cfg.full)] {
        match hotkey {
            Some(hk) => {
                APP_KEY.write_dword(name, hk.pack());
            }
            None => APP_KEY.delete_value(name),
        }
    }
}

/// Applies the configured hotkeys to the hidden tray window, replacing previous bindings.
///
/// Returns the configured hotkeys that could NOT be registered, usually because another
/// application already owns the combination.
pub fn apply_hotkeys(tray_hwnd: HWND, cfg: HotkeyConfig) -> Vec<HotkeySpec> {
    unregister_all(tray_hwnd);

    let mut failed = Vec::new();
    for (id, hotkey) in [(HOTKEY_ID_AREA, cfg.area), (HOTKEY_ID_FULL, cfg.full)] {
        let Some(hk) = hotkey else {
            continue;
        };
        let duplicated = id == HOTKEY_ID_FULL && hotkey == cfg.area;
        let registered = !duplicated
            && !is_reserved_windows_shortcut(hk)
            && unsafe { RegisterHotKey(tray_hwnd, id, hk.modifiers | MOD_NOREPEAT, hk.vk) } != 0;
        if !registered {
            failed.push(hk);
        }
    }
    failed
}

/// User-facing explanation for the hotkeys returned by [`apply_hotkeys`], if any.
pub fn describe_failed_hotkeys(failed: &[HotkeySpec]) -> Option<String> {
    let labels: Vec<String> = failed.iter().map(|hk| hk.format_label()).collect();
    match labels.as_slice() {
        [] => None,
        [one] => Some(format!(
            "\"{one}\" não está ativo: já está em uso por outro aplicativo."
        )),
        many => Some(format!(
            "Atalhos inativos, em uso por outro aplicativo: {}.",
            many.join(" e ")
        )),
    }
}

pub fn unregister_all(tray_hwnd: HWND) {
    unsafe {
        UnregisterHotKey(tray_hwnd, HOTKEY_ID_AREA);
        UnregisterHotKey(tray_hwnd, HOTKEY_ID_FULL);
    }
}

/// Returns `true` if `hk` is a standard Windows shortcut, universal editing shortcut,
/// or lacks required modifiers (to avoid hijacking normal typing or OS shortcuts).
pub fn is_reserved_windows_shortcut(hk: HotkeySpec) -> bool {
    let m = hk.modifiers;
    let vk = hk.vk as u16;
    let ctrl = (m & MOD_CONTROL) != 0;
    let alt = (m & MOD_ALT) != 0;
    let shift = (m & MOD_SHIFT) != 0;
    let win = (m & MOD_WIN) != 0;

    // Pure modifier keys or system-only keys cannot be hotkeys
    if matches!(
        vk,
        VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN | VK_ESCAPE | VK_RETURN | VK_BACK
    ) {
        return true;
    }

    // Must have at least one primary modifier (Ctrl, Alt, or Win)
    if !ctrl && !alt && !win {
        return true;
    }

    // Block standard Windows key combinations (Explorer, Snipping Tool, Lock, Virtual Desktops, etc.)
    if win {
        let win_common = matches!(
            vk,
            0x41 /* A */ | 0x43 /* C */ | 0x44 /* D */ | 0x45 /* E */ | 0x47 /* G */
            | 0x48 /* H */ | 0x49 /* I */ | 0x4B /* K */ | 0x4C /* L */ | 0x4D /* M */
            | 0x4E /* N */ | 0x50 /* P */ | 0x52 /* R */ | 0x53 /* S */ | 0x54 /* T */
            | 0x56 /* V */ | 0x57 /* W */ | 0x58 /* X */ | 0x5A /* Z */
            | VK_TAB | VK_SPACE | VK_SNAPSHOT | VK_PAUSE | VK_F4
            | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN
            | 0x31..=0x39 /* 1..9 */
        );
        if win_common {
            return true;
        }
    }

    // Alt system shortcuts
    if alt
        && !ctrl
        && !win
        && matches!(
            vk,
            VK_TAB | VK_F4 | VK_SPACE | VK_ESCAPE | VK_SNAPSHOT | VK_RETURN
        )
    {
        return true;
    }

    // Ctrl+Alt+Del / Ctrl+Shift+Esc / Ctrl+Esc
    if ctrl && alt && vk == VK_DELETE {
        return true;
    }
    if ctrl && (vk == VK_ESCAPE || (shift && vk == VK_ESCAPE)) {
        return true;
    }

    // Universal Ctrl+<key> editing/browser shortcuts (without Alt/Win)
    if ctrl && !alt && !win {
        if !shift
            && matches!(
                vk,
                0x41 /* A */ | 0x43 /* C */ | 0x46 /* F */ | 0x4E /* N */ | 0x4F /* O */
                | 0x50 /* P */ | 0x53 /* S */ | 0x54 /* T */ | 0x56 /* V */ | 0x57 /* W */
                | 0x58 /* X */ | 0x59 /* Y */ | 0x5A /* Z */ | VK_TAB | VK_F4
            )
        {
            return true;
        }
        if shift && matches!(vk, 0x54 /* T */ | 0x5A /* Z */ | VK_TAB) {
            return true;
        }
    }

    // F1 alone or Ctrl+F1
    vk == VK_F1 && !alt && !win && !shift
}

/// Validates a candidate hotkey against:
/// 1) Standard Windows / universal shortcuts blocklist
/// 2) Duplicate with the other YASCT action
/// 3) Live OS probe via `RegisterHotKey` (checks if Windows or another running app already owns it)
pub fn validate_and_probe_hotkey(
    tray_hwnd: HWND,
    candidate: HotkeySpec,
    other_slot: Option<HotkeySpec>,
    current_slot: Option<HotkeySpec>,
) -> Result<(), String> {
    if is_reserved_windows_shortcut(candidate) {
        return Err(format!(
            "\"{}\" é um atalho padrão do Windows/sistema e não pode ser usado.",
            candidate.format_label()
        ));
    }

    if other_slot == Some(candidate) {
        return Err(format!(
            "\"{}\" já está atribuído à outra ação do YASCT.",
            candidate.format_label()
        ));
    }

    // If identical to the already-registered shortcut for this same slot, allow it directly
    if current_slot == Some(candidate) {
        return Ok(());
    }

    // Live OS probe via RegisterHotKey: fails if Windows or ANY other running app already uses it!
    unsafe {
        let ok = RegisterHotKey(
            tray_hwnd,
            HOTKEY_ID_PROBE,
            candidate.modifiers | MOD_NOREPEAT,
            candidate.vk,
        );
        if ok == 0 {
            return Err(format!(
                "\"{}\" já está em uso pelo Windows ou por outro aplicativo e não pode ser substituído.",
                candidate.format_label()
            ));
        }
        UnregisterHotKey(tray_hwnd, HOTKEY_ID_PROBE);
    }

    Ok(())
}

/// Name of a virtual key as printed on the active keyboard layout.
fn vk_to_name(vk: u32) -> String {
    vk_to_name_for_layout(vk, unsafe { GetKeyboardLayout(0) })
}

fn vk_to_name_for_layout(vk: u32, layout: HKL) -> String {
    let v = vk as u16;
    if (0x41..=0x5A).contains(&v) {
        return ((v as u8) as char).to_string();
    }
    if (0x30..=0x39).contains(&v) {
        return ((v as u8) as char).to_string();
    }
    if (VK_F1..=VK_F24).contains(&v) {
        return format!("F{}", (v - VK_F1) + 1);
    }
    match v {
        VK_SNAPSHOT => "PrintScreen".into(),
        VK_SPACE => "Espaço".into(),
        VK_TAB => "Tab".into(),
        VK_DELETE => "Delete".into(),
        VK_LEFT => "←".into(),
        VK_RIGHT => "→".into(),
        VK_UP => "↑".into(),
        VK_DOWN => "↓".into(),
        0x2D => "Insert".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        // Numpad keys are named explicitly: the layout only reports their bare character,
        // which would be indistinguishable from the main-block key.
        0x60..=0x69 => format!("Num {}", v - 0x60),
        0x6A => "Num *".into(),
        0x6B => "Num +".into(),
        0x6D => "Num -".into(),
        0x6E => "Num ,".into(),
        0x6F => "Num /".into(),
        0xC2 => "Num .".into(), // VK_ABNT_C2
        _ => layout_key_label(vk, layout)
            .or_else(|| system_key_name(vk, layout))
            .unwrap_or_else(|| format!("Key(0x{v:02X})")),
    }
}

/// Resolves the unshifted character printed on a key (`VK_OEM_*` codes vary per layout:
/// 0xDB is `[` on US but the `´` accent key on ABNT2).
fn layout_key_label(vk: u32, layout: HKL) -> Option<String> {
    // Leaves the thread's pending dead-key state untouched (Windows 10 1607+).
    const NO_KEYBOARD_STATE_CHANGE: u32 = 1 << 2;

    let key_state = [0u8; 256];
    let mut buf = [0u16; 8];
    let len = unsafe {
        ToUnicodeEx(
            vk,
            MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC_EX, layout),
            key_state.as_ptr(),
            buf.as_mut_ptr(),
            buf.len() as i32,
            NO_KEYBOARD_STATE_CHANGE,
            layout,
        )
    };
    // Negative for dead keys (accents), whose character is still written to the buffer
    let count = (len.unsigned_abs() as usize).min(buf.len());
    let c = char::decode_utf16(buf[..count].iter().copied())
        .next()?
        .ok()?;
    (!c.is_control() && !c.is_whitespace()).then(|| c.to_uppercase().collect())
}

/// Localized key name provided by the keyboard driver, for keys that type no character.
fn system_key_name(vk: u32, layout: HKL) -> Option<String> {
    let scan = unsafe { MapVirtualKeyExW(vk, MAPVK_VK_TO_VSC_EX, layout) };
    if scan == 0 {
        return None;
    }
    let extended = (scan >> 8) & 0xFF == 0xE0;
    let key_lparam = ((scan & 0xFF) << 16) | ((extended as u32) << 24);
    let mut buf = [0u16; 64];
    let len = unsafe { GetKeyNameTextW(key_lparam as i32, buf.as_mut_ptr(), buf.len() as i32) };
    (len > 0).then(|| String::from_utf16_lossy(&buf[..len as usize]))
}

// =============================================================================
// Modern Windows 11 Dark / Fluent Shortcuts Configuration Window
// =============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotKind {
    Area,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HkBtnId {
    RecordArea,
    ClearArea,
    RecordFull,
    ClearFull,
    Close,
}

struct HkButton {
    id: HkBtnId,
    label: &'static str,
    rect: RECT,
}

struct HotkeysDialogState {
    tray_hwnd: HWND,
    cfg: HotkeyConfig,
    recording: Option<SlotKind>,
    status_msg: String,
    status_is_error: bool,
    hovered: Option<HkBtnId>,
    buttons: Vec<HkButton>,
    dpi: i32,
    bg_brush: HBRUSH,
    font_badge: HFONT,
    font_title: HFONT,
    font_sub: HFONT,
    font_label: HFONT,
    font_key: HFONT,
    font_btn: HFONT,
    done: bool,
}

impl HotkeysDialogState {
    fn s(&self, px: i32) -> i32 {
        (px * self.dpi + 48) / 96
    }
}

unsafe fn make_font(name: &str, height: i32, weight: i32) -> HFONT {
    let w = to_wide(name);
    unsafe { CreateFontW(-height, 0, 0, 0, weight, 0, 0, 0, 0, 0, 0, 5, 0, w.as_ptr()) }
}

pub fn show_hotkeys_dialog(tray_hwnd: HWND, initial: HotkeyConfig) -> HotkeyConfig {
    unsafe {
        let hinstance = GetModuleHandleW(null());
        let class_name = to_wide(HOTKEYS_CLASS_NAME);

        REGISTER_HOTKEYS_CLASS.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(hotkeys_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);
        });

        let title = to_wide("YASCT — Atalhos Globais");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            0,
            0,
            520,
            340,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        );
        if hwnd.is_null() {
            return initial;
        }

        let dark: u32 = 1;
        let corner: u32 = DWMWCP_ROUND as u32;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &corner as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR as u32,
            &COL_BG as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR as u32,
            &COL_TEXT as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &COL_BORDER as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );

        let dpi = (GetDpiForWindow(hwnd) as i32).max(96);
        let s = |px: i32| (px * dpi + 48) / 96;
        let win_w = s(540);
        let win_h = s(360);

        let mut cursor = POINT { x: 0, y: 0 };
        GetCursorPos(&mut cursor);
        let hmon = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        let (pos_x, pos_y) = if GetMonitorInfoW(hmon, &mut mi) != 0 {
            let wr = mi.rcWork;
            (
                wr.left + ((wr.right - wr.left) - win_w) / 2,
                wr.top + ((wr.bottom - wr.top) - win_h) / 2,
            )
        } else {
            (200, 200)
        };

        windows_sys::Win32::UI::WindowsAndMessaging::MoveWindow(
            hwnd, pos_x, pos_y, win_w, win_h, 0,
        );

        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        GetClientRect(hwnd, &mut client);
        let cw = client.right - client.left;
        let ch = client.bottom - client.top;
        let pad = s(22);

        let row1_top = s(98);
        let row_h = s(64);
        let row2_top = row1_top + row_h + s(12);
        let btn_h = s(30);
        let def_w = s(74);
        let clr_w = s(34);
        let right_edge = cw - pad - s(12);

        let buttons = vec![
            HkButton {
                id: HkBtnId::RecordArea,
                label: "Definir",
                rect: RECT {
                    left: right_edge - clr_w - s(6) - def_w,
                    top: row1_top + (row_h - btn_h) / 2,
                    right: right_edge - clr_w - s(6),
                    bottom: row1_top + (row_h + btn_h) / 2,
                },
            },
            HkButton {
                id: HkBtnId::ClearArea,
                label: "×",
                rect: RECT {
                    left: right_edge - clr_w,
                    top: row1_top + (row_h - btn_h) / 2,
                    right: right_edge,
                    bottom: row1_top + (row_h + btn_h) / 2,
                },
            },
            HkButton {
                id: HkBtnId::RecordFull,
                label: "Definir",
                rect: RECT {
                    left: right_edge - clr_w - s(6) - def_w,
                    top: row2_top + (row_h - btn_h) / 2,
                    right: right_edge - clr_w - s(6),
                    bottom: row2_top + (row_h + btn_h) / 2,
                },
            },
            HkButton {
                id: HkBtnId::ClearFull,
                label: "×",
                rect: RECT {
                    left: right_edge - clr_w,
                    top: row2_top + (row_h - btn_h) / 2,
                    right: right_edge,
                    bottom: row2_top + (row_h + btn_h) / 2,
                },
            },
            HkButton {
                id: HkBtnId::Close,
                label: "Fechar",
                rect: RECT {
                    left: cw - pad - s(92),
                    top: ch - s(48),
                    right: cw - pad,
                    bottom: ch - s(16),
                },
            },
        ];

        // Re-applying is idempotent and tells whether the saved hotkeys are actually active
        let inactive = describe_failed_hotkeys(&apply_hotkeys(tray_hwnd, initial));

        let state = Box::into_raw(Box::new(HotkeysDialogState {
            tray_hwnd,
            cfg: initial,
            recording: None,
            status_is_error: inactive.is_some(),
            status_msg: inactive.unwrap_or_else(|| {
                "Clique em \"Definir\" e pressione uma combinação (ex: Ctrl + Alt + A).".into()
            }),
            hovered: None,
            buttons,
            dpi,
            bg_brush: CreateSolidBrush(COL_BG),
            font_badge: make_font("Segoe UI", s(11), 700),
            font_title: make_font("Segoe UI", s(20), 600),
            font_sub: make_font("Segoe UI", s(12), 400),
            font_label: make_font("Segoe UI", s(13), 600),
            font_key: make_font("Consolas", s(13), 600),
            font_btn: make_font("Segoe UI", s(12), 600),
            done: false,
        }));

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);

        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        InvalidateRect(hwnd, null(), 0);

        let mut msg: MSG = std::mem::zeroed();
        loop {
            // Set by the window procedure through the same pointer
            if (*state).done {
                break;
            }
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let state = Box::from_raw(state);
        let final_cfg = state.cfg;
        DestroyWindow(hwnd);
        while PeekMessageW(&mut msg, hwnd, 0, 0, PM_NOREMOVE) != 0 {
            if GetMessageW(&mut msg, hwnd, 0, 0) <= 0 {
                break;
            }
        }

        DeleteObject(state.bg_brush);
        DeleteObject(state.font_badge);
        DeleteObject(state.font_title);
        DeleteObject(state.font_sub);
        DeleteObject(state.font_label);
        DeleteObject(state.font_key);
        DeleteObject(state.font_btn);

        final_cfg
    }
}

fn pt_in_rect(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe fn is_vk_down(vk: u16) -> bool {
    (unsafe { GetKeyState(vk as i32) } as u16 & 0x8000) != 0
}

unsafe extern "system" fn hotkeys_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HotkeysDialogState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *ptr;

        match msg {
            WM_ERASEBKGND => 1,
            WM_CLOSE => {
                state.done = true;
                0
            }
            WM_SETCURSOR => {
                let c = if state.hovered.is_some() {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                SetCursor(LoadCursorW(null_mut(), c));
                1
            }
            WM_MOUSEMOVE => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let prev = state.hovered;
                state.hovered = state
                    .buttons
                    .iter()
                    .find(|b| pt_in_rect(&b.rect, x, y))
                    .map(|b| b.id);
                if prev != state.hovered {
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i16 as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                if let Some(btn_id) = state
                    .buttons
                    .iter()
                    .find(|b| pt_in_rect(&b.rect, x, y))
                    .map(|b| b.id)
                {
                    match btn_id {
                        HkBtnId::RecordArea => {
                            state.recording = Some(SlotKind::Area);
                            state.status_msg =
                                "Pressione a combinação desejada para Captura de Área (ESC cancela)..."
                                    .into();
                            state.status_is_error = false;
                        }
                        HkBtnId::ClearArea => {
                            state.recording = None;
                            state.cfg.area = None;
                            save_config(state.cfg);
                            apply_hotkeys(state.tray_hwnd, state.cfg);
                            state.status_msg = "Atalho de Captura de Área removido.".into();
                            state.status_is_error = false;
                        }
                        HkBtnId::RecordFull => {
                            state.recording = Some(SlotKind::Full);
                            state.status_msg =
                                "Pressione a combinação desejada para Tela Inteira (ESC cancela)..."
                                    .into();
                            state.status_is_error = false;
                        }
                        HkBtnId::ClearFull => {
                            state.recording = None;
                            state.cfg.full = None;
                            save_config(state.cfg);
                            apply_hotkeys(state.tray_hwnd, state.cfg);
                            state.status_msg = "Atalho de Tela Inteira removido.".into();
                            state.status_is_error = false;
                        }
                        HkBtnId::Close => {
                            state.done = true;
                        }
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_INPUTLANGCHANGE => {
                // Key labels depend on the active layout
                InvalidateRect(hwnd, null(), 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let vk = wparam as u16;
                if vk == VK_ESCAPE {
                    if state.recording.is_some() {
                        state.recording = None;
                        state.status_msg = "Gravação de atalho cancelada.".into();
                        state.status_is_error = false;
                        InvalidateRect(hwnd, null(), 0);
                    } else {
                        state.done = true;
                    }
                    return 0;
                }

                if let Some(slot) = state.recording {
                    // Wait until a non-modifier key is pressed
                    if matches!(vk, VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN) {
                        return 0;
                    }
                    let mut mods = 0u32;
                    if is_vk_down(VK_CONTROL) {
                        mods |= MOD_CONTROL;
                    }
                    if is_vk_down(VK_MENU) {
                        mods |= MOD_ALT;
                    }
                    if is_vk_down(VK_SHIFT) {
                        mods |= MOD_SHIFT;
                    }
                    if is_vk_down(VK_LWIN) || is_vk_down(VK_RWIN) {
                        mods |= MOD_WIN;
                    }
                    let cand = HotkeySpec {
                        modifiers: mods,
                        vk: vk as u32,
                    };
                    let (current_slot, other_slot) = match slot {
                        SlotKind::Area => (state.cfg.area, state.cfg.full),
                        SlotKind::Full => (state.cfg.full, state.cfg.area),
                    };

                    match validate_and_probe_hotkey(state.tray_hwnd, cand, other_slot, current_slot)
                    {
                        Ok(()) => {
                            match slot {
                                SlotKind::Area => state.cfg.area = Some(cand),
                                SlotKind::Full => state.cfg.full = Some(cand),
                            }
                            save_config(state.cfg);
                            let inactive =
                                describe_failed_hotkeys(&apply_hotkeys(state.tray_hwnd, state.cfg));
                            state.recording = None;
                            state.status_is_error = inactive.is_some();
                            state.status_msg = inactive.unwrap_or_else(|| {
                                format!("Atalho salvo com sucesso: {}", cand.format_label())
                            });
                        }
                        Err(err) => {
                            state.status_msg = err;
                            state.status_is_error = true;
                        }
                    }
                    InvalidateRect(hwnd, null(), 0);
                }
                0
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut client = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                GetClientRect(hwnd, &mut client);
                let cw = client.right - client.left;
                let ch = client.bottom - client.top;
                FillRect(hdc, &client, state.bg_brush);
                SetBkMode(hdc, TRANSPARENT as i32);

                let pad = state.s(22);

                // Badge
                draw_rounded_box(
                    hdc,
                    RECT {
                        left: pad,
                        top: state.s(16),
                        right: pad + state.s(66),
                        bottom: state.s(36),
                    },
                    state.s(10),
                    COL_PRIMARY,
                    COL_PRIMARY,
                );
                draw_text_in(
                    hdc,
                    state.font_badge,
                    COL_TEXT,
                    "ATALHOS",
                    RECT {
                        left: pad,
                        top: state.s(16),
                        right: pad + state.s(66),
                        bottom: state.s(36),
                    },
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );

                // Title & subtitle
                draw_text_in(
                    hdc,
                    state.font_title,
                    COL_TEXT,
                    "Atalhos Globais",
                    RECT {
                        left: pad,
                        top: state.s(42),
                        right: cw - pad,
                        bottom: state.s(68),
                    },
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                draw_text_in(
                    hdc,
                    state.font_sub,
                    COL_MUTED,
                    "Nenhum atalho vem pré-cadastrado. Atalhos do Windows ou em uso são bloqueados.",
                    RECT {
                        left: pad,
                        top: state.s(70),
                        right: cw - pad,
                        bottom: state.s(88),
                    },
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );

                // Two slot cards
                let row1_top = state.s(98);
                let row_h = state.s(64);
                let row2_top = row1_top + row_h + state.s(12);
                let rows = [
                    (
                        SlotKind::Area,
                        "Captura de área de seleção",
                        state.cfg.area,
                        row1_top,
                    ),
                    (
                        SlotKind::Full,
                        "Captura de tela inteira",
                        state.cfg.full,
                        row2_top,
                    ),
                ];

                for (slot, label, hk, top) in rows {
                    let is_rec = state.recording == Some(slot);
                    let border_col = if is_rec { COL_PRIMARY } else { COL_BORDER };
                    draw_rounded_box(
                        hdc,
                        RECT {
                            left: pad,
                            top,
                            right: cw - pad,
                            bottom: top + row_h,
                        },
                        state.s(8),
                        COL_SURFACE,
                        border_col,
                    );

                    draw_text_in(
                        hdc,
                        state.font_label,
                        COL_TEXT,
                        label,
                        RECT {
                            left: pad + state.s(14),
                            top: top + state.s(8),
                            right: cw - pad - state.s(130),
                            bottom: top + state.s(30),
                        },
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );

                    let val_str = if is_rec {
                        "Aguardando teclas...".to_string()
                    } else if let Some(spec) = hk {
                        spec.format_label()
                    } else {
                        "Não definido".to_string()
                    };
                    let val_col = if is_rec {
                        COL_PRIMARY_HOVER
                    } else if hk.is_some() {
                        COL_SUCCESS
                    } else {
                        COL_MUTED
                    };
                    draw_text_in(
                        hdc,
                        state.font_key,
                        val_col,
                        &val_str,
                        RECT {
                            left: pad + state.s(14),
                            top: top + state.s(32),
                            right: cw - pad - state.s(130),
                            bottom: top + row_h - state.s(6),
                        },
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                    );
                }

                // Status message banner
                let status_col = if state.status_is_error {
                    COL_WARN
                } else {
                    COL_MUTED
                };
                draw_text_in(
                    hdc,
                    state.font_sub,
                    status_col,
                    &state.status_msg,
                    RECT {
                        left: pad,
                        top: row2_top + row_h + state.s(10),
                        right: cw - pad,
                        bottom: ch - state.s(54),
                    },
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
                );

                // Buttons
                for btn in &state.buttons {
                    let is_hov = state.hovered == Some(btn.id);
                    let bg = match btn.id {
                        HkBtnId::RecordArea | HkBtnId::RecordFull => {
                            if is_hov {
                                COL_PRIMARY_HOVER
                            } else {
                                COL_PRIMARY
                            }
                        }
                        HkBtnId::ClearArea | HkBtnId::ClearFull => {
                            if is_hov {
                                COL_DANGER
                            } else {
                                COL_SECONDARY
                            }
                        }
                        HkBtnId::Close => {
                            if is_hov {
                                COL_SECONDARY_HOVER
                            } else {
                                COL_SECONDARY
                            }
                        }
                    };
                    draw_rounded_box(hdc, btn.rect, state.s(6), bg, bg);
                    draw_text_in(
                        hdc,
                        state.font_btn,
                        COL_TEXT,
                        btn.label,
                        btn.rect,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }

                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

unsafe fn draw_rounded_box(hdc: HDC, r: RECT, radius: i32, fill: u32, border: u32) {
    unsafe {
        let brush = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, 1, border);
        let old_b = SelectObject(hdc, brush as HGDIOBJ);
        let old_p = SelectObject(hdc, pen as HGDIOBJ);
        RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(hdc, old_p);
        SelectObject(hdc, old_b);
        DeleteObject(pen);
        DeleteObject(brush);
    }
}

unsafe fn draw_text_in(hdc: HDC, font: HFONT, color: u32, text: &str, mut r: RECT, flags: u32) {
    unsafe {
        let old_f = SelectObject(hdc, font as HGDIOBJ);
        SetTextColor(hdc, color);
        let w = to_wide(text);
        DrawTextW(hdc, w.as_ptr(), -1, &mut r, flags);
        SelectObject(hdc, old_f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_standard_windows_and_editing_shortcuts() {
        // Win+Shift+S (Snipping Tool), Win+L (Lock), Alt+F4, Ctrl+C, Ctrl+V, plain 'A'
        assert!(is_reserved_windows_shortcut(HotkeySpec {
            modifiers: MOD_WIN | MOD_SHIFT,
            vk: 0x53,
        }));
        assert!(is_reserved_windows_shortcut(HotkeySpec {
            modifiers: MOD_WIN,
            vk: 0x4C,
        }));
        assert!(is_reserved_windows_shortcut(HotkeySpec {
            modifiers: MOD_ALT,
            vk: VK_F4 as u32,
        }));
        assert!(is_reserved_windows_shortcut(HotkeySpec {
            modifiers: MOD_CONTROL,
            vk: 0x43,
        }));
        assert!(is_reserved_windows_shortcut(HotkeySpec {
            modifiers: 0,
            vk: 0x41,
        }));

        // Valid custom shortcuts: Ctrl+Alt+A, Ctrl+Shift+F9
        assert!(!is_reserved_windows_shortcut(HotkeySpec {
            modifiers: MOD_CONTROL | MOD_ALT,
            vk: 0x41,
        }));
        assert!(!is_reserved_windows_shortcut(HotkeySpec {
            modifiers: MOD_CONTROL | MOD_SHIFT,
            vk: (VK_F1 + 8) as u32,
        }));
    }

    #[test]
    fn packs_unpacks_and_formats_hotkey_spec() {
        let hk = HotkeySpec {
            modifiers: MOD_CONTROL | MOD_ALT,
            vk: 0x41,
        };
        assert_eq!(HotkeySpec::unpack(hk.pack()), Some(hk));
        assert_eq!(hk.format_label(), "Ctrl + Alt + A");
        assert_eq!(HotkeySpec::unpack(0), None);
    }

    /// Runs `f` with the given layout, unloading it afterwards only if the test loaded it.
    fn with_layout(klid: &str, f: impl FnOnce(HKL)) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            GetKeyboardLayoutList, KLF_NOTELLSHELL, LoadKeyboardLayoutW, UnloadKeyboardLayout,
        };
        unsafe {
            let mut loaded: [HKL; 64] = [null_mut(); 64];
            let n = GetKeyboardLayoutList(loaded.len() as i32, loaded.as_mut_ptr()) as usize;
            let layout = LoadKeyboardLayoutW(to_wide(klid).as_ptr(), KLF_NOTELLSHELL);
            assert!(!layout.is_null(), "layout {klid} unavailable");
            f(layout);
            if !loaded[..n].contains(&layout) {
                UnloadKeyboardLayout(layout);
            }
        }
    }

    #[test]
    fn names_oem_keys_using_keyboard_layout() {
        with_layout("00010416", |abnt2| {
            assert_eq!(vk_to_name_for_layout(0xDB, abnt2), "´");
            assert_eq!(vk_to_name_for_layout(0xDE, abnt2), "~");
            assert_eq!(vk_to_name_for_layout(0xBA, abnt2), "Ç");
            assert_eq!(vk_to_name_for_layout(0xBF, abnt2), ";");
            assert_eq!(vk_to_name_for_layout(0xC1, abnt2), "/");
        });
        with_layout("00000409", |us| {
            assert_eq!(vk_to_name_for_layout(0xDB, us), "[");
            assert_eq!(vk_to_name_for_layout(0xC0, us), "`");
        });
    }

    #[test]
    fn describes_hotkeys_that_failed_to_register() {
        let hk = |vk| HotkeySpec {
            modifiers: MOD_CONTROL | MOD_ALT,
            vk,
        };
        assert_eq!(describe_failed_hotkeys(&[]), None);
        let one = describe_failed_hotkeys(&[hk(0x41)]).unwrap();
        assert!(one.contains("\"Ctrl + Alt + A\""));
        let two = describe_failed_hotkeys(&[hk(0x41), hk(0x42)]).unwrap();
        assert!(two.contains("Ctrl + Alt + A e Ctrl + Alt + B"));
    }

    #[test]
    fn reports_hotkey_already_owned_by_another_registration() {
        // Thread-level hotkeys (null HWND) with an unlikely combination
        let hk = HotkeySpec {
            modifiers: MOD_CONTROL | MOD_ALT | MOD_SHIFT,
            vk: VK_F24 as u32,
        };
        let cfg = HotkeyConfig {
            area: Some(hk),
            full: None,
        };
        unsafe {
            assert_ne!(RegisterHotKey(null_mut(), 900, hk.modifiers, hk.vk), 0);
            assert_eq!(apply_hotkeys(null_mut(), cfg), vec![hk]);
            UnregisterHotKey(null_mut(), 900);
        }
        assert_eq!(apply_hotkeys(null_mut(), cfg), vec![]);
        unregister_all(null_mut());
    }

    #[test]
    fn names_numpad_and_extended_function_keys() {
        assert_eq!(vk_to_name(0x60), "Num 0");
        assert_eq!(vk_to_name(0x6B), "Num +");
        assert_eq!(vk_to_name(VK_F24 as u32), "F24");
    }
}
