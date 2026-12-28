use std::ptr::null_mut;
use std::sync::Once;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyNameTextW, GetKeyState, GetKeyboardLayout, HKL, MAPVK_VK_TO_VSC_EX, MOD_ALT, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MapVirtualKeyExW, RegisterHotKey, ToUnicodeEx,
    UnregisterHotKey, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_F1, VK_F4, VK_F24,
    VK_LEFT, VK_LWIN, VK_MENU, VK_PAUSE, VK_RETURN, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SNAPSHOT,
    VK_SPACE, VK_TAB, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW,
    MSG, PM_NOREMOVE, PeekMessageW, SW_SHOW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, WM_CLOSE, WM_DPICHANGED, WM_ERASEBKGND, WM_INPUTLANGCHANGE, WM_KEYDOWN,
    WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETTINGCHANGE,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::dialog::{DialogKind, show_modern_dialog};
use crate::editor::model::RectF;
use crate::fluent::{
    self, Align, BODY, BUTTON_HEIGHT, Button, ButtonStyle, Buttons, CAPTION, PAD, Painter, Surface,
    TITLE, WM_MOUSELEAVE, glyph, rect,
};
use crate::registry::APP_KEY;

pub const HOTKEY_ID_AREA: i32 = 101;
pub const HOTKEY_ID_FULL: i32 = 102;
const HOTKEY_ID_PROBE: i32 = 199;

const REG_VAL_AREA: &str = "HotkeyArea";
const REG_VAL_FULL: &str = "HotkeyFull";

static REGISTER_HOTKEYS_CLASS: Once = Once::new();
const HOTKEYS_CLASS_NAME: &str = "YasctHotkeysDialogClass";

// Layout metrics in DIPs
const WIDTH: f32 = 470.0;
const TOP: f32 = 10.0;
const HEADING_HEIGHT: f32 = 28.0;
const SUBTITLE_HEIGHT: f32 = 20.0;
const ROW_HEIGHT: f32 = 60.0;
const CARD_PAD: f32 = 16.0;
const ICON_SIZE: f32 = 20.0;
const ICON_GAP: f32 = 14.0;
const PANEL_PAD_Y: f32 = 14.0;
const PANEL_MIN_HEIGHT: f32 = 60.0;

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

    /// Labels of each key, modifiers first.
    pub fn key_labels(self) -> Vec<String> {
        let mut parts = modifier_labels(self.modifiers);
        parts.push(vk_to_name(self.vk));
        parts
    }

    pub fn format_label(self) -> String {
        self.key_labels().join(" + ")
    }
}

fn modifier_labels(modifiers: u32) -> Vec<String> {
    [
        (MOD_CONTROL, "Ctrl"),
        (MOD_ALT, "Alt"),
        (MOD_SHIFT, "Shift"),
        (MOD_WIN, "Win"),
    ]
    .iter()
    .filter(|(flag, _)| modifiers & flag != 0)
    .map(|(_, name)| name.to_string())
    .collect()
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

impl SlotKind {
    const ALL: [SlotKind; 2] = [SlotKind::Area, SlotKind::Full];

    fn label(self) -> &'static str {
        match self {
            SlotKind::Area => "Capturar área",
            SlotKind::Full => "Tela inteira",
        }
    }

    fn icon(self) -> &'static str {
        match self {
            SlotKind::Area => glyph::AREA,
            SlotKind::Full => glyph::FULL_SCREEN,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HkBtnId {
    Record(SlotKind),
    Clear(SlotKind),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusTone {
    Hint,
    Success,
    Warning,
}

struct HotkeysDialogState {
    surface: Surface,
    tray_hwnd: HWND,
    cfg: HotkeyConfig,
    recording: Option<SlotKind>,
    status: (StatusTone, String),
    buttons: Buttons<HkBtnId>,
    card: RectF,
    panel: RectF,
    done: bool,
}

pub fn show_hotkeys_dialog(tray_hwnd: HWND, initial: HotkeyConfig) -> HotkeyConfig {
    let Some(hwnd) = fluent::create_dialog_window(
        HOTKEYS_CLASS_NAME,
        &REGISTER_HOTKEYS_CLASS,
        Some(hotkeys_wnd_proc),
        "Atalhos",
    ) else {
        return initial;
    };
    let surface = match Surface::new(hwnd) {
        Ok(surface) => surface,
        Err(err) => {
            unsafe { DestroyWindow(hwnd) };
            show_modern_dialog(
                DialogKind::Warning,
                "Atalhos",
                "Não foi possível abrir a janela de atalhos",
                &err,
                None,
                None,
            );
            return initial;
        }
    };

    // Re-applying is idempotent and tells whether the saved hotkeys are actually active
    let inactive = describe_failed_hotkeys(&apply_hotkeys(tray_hwnd, initial));

    unsafe {
        let state = Box::into_raw(Box::new(HotkeysDialogState {
            surface,
            tray_hwnd,
            cfg: initial,
            recording: None,
            status: match inactive {
                Some(warning) => (StatusTone::Warning, warning),
                None => default_hint(),
            },
            buttons: Buttons::new(),
            card: rect(0.0, 0.0, 0.0, 0.0),
            panel: rect(0.0, 0.0, 0.0, 0.0),
            done: false,
        }));
        (*state).relayout();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);

        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        loop {
            // Set by the window procedure through the same pointer
            if (*state).done || GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        let state = Box::from_raw(state);
        DestroyWindow(hwnd);
        while PeekMessageW(&mut msg, hwnd, 0, 0, PM_NOREMOVE) != 0 {
            if GetMessageW(&mut msg, hwnd, 0, 0) <= 0 {
                break;
            }
        }
        state.cfg
    }
}

fn default_hint() -> (StatusTone, String) {
    (
        StatusTone::Hint,
        "Combinações do Windows ou já em uso são bloqueadas.".into(),
    )
}

impl HotkeysDialogState {
    fn slot(&self, slot: SlotKind) -> Option<HotkeySpec> {
        match slot {
            SlotKind::Area => self.cfg.area,
            SlotKind::Full => self.cfg.full,
        }
    }

    fn set_slot(&mut self, slot: SlotKind, spec: Option<HotkeySpec>) {
        match slot {
            SlotKind::Area => self.cfg.area = spec,
            SlotKind::Full => self.cfg.full = spec,
        }
    }

    /// Recording, and the last combination was not refused.
    fn waiting_for_keys(&self) -> bool {
        self.recording.is_some() && self.status.0 != StatusTone::Warning
    }

    fn row_rect(&self, index: usize) -> RectF {
        rect(
            self.card.left,
            self.card.top + ROW_HEIGHT * index as f32,
            self.card.width(),
            ROW_HEIGHT,
        )
    }

    fn panel_text_rect(&self) -> RectF {
        RectF {
            left: self.panel.left + CARD_PAD + ICON_SIZE + ICON_GAP,
            right: self.panel.right - CARD_PAD,
            ..self.panel
        }
    }

    fn relayout(&mut self) {
        let card_top = TOP + HEADING_HEIGHT + SUBTITLE_HEIGHT + 16.0;
        let card_w = WIDTH - PAD * 2.0;
        self.card = rect(
            PAD,
            card_top,
            card_w,
            ROW_HEIGHT * SlotKind::ALL.len() as f32,
        );
        self.panel = rect(PAD, self.card.bottom + 12.0, card_w, PANEL_MIN_HEIGHT);
        if !self.waiting_for_keys() {
            // Conflict messages may take several lines
            let text_w = self.panel_text_rect().width();
            let text_h = self.surface.measure(&self.status.1, BODY, Some(text_w)).1;
            self.panel.bottom = self.panel.top + (text_h + PANEL_PAD_Y * 2.0).max(PANEL_MIN_HEIGHT);
        }

        let mut buttons = Vec::new();
        for (i, slot) in SlotKind::ALL.into_iter().enumerate() {
            let row = self.row_rect(i);
            let top = row.top + (ROW_HEIGHT - BUTTON_HEIGHT) / 2.0;
            let clear_left = row.right - 12.0 - BUTTON_HEIGHT;
            let record_left = clear_left - 4.0 - BUTTON_HEIGHT;
            buttons.push(Button {
                id: HkBtnId::Record(slot),
                label: String::new(),
                icon: Some(glyph::EDIT),
                style: ButtonStyle::Standard,
                rect: rect(record_left, top, BUTTON_HEIGHT, BUTTON_HEIGHT),
            });
            if self.slot(slot).is_some() {
                buttons.push(Button {
                    id: HkBtnId::Clear(slot),
                    label: String::new(),
                    icon: Some(glyph::CLEAR),
                    style: ButtonStyle::Subtle,
                    rect: rect(clear_left, top, BUTTON_HEIGHT, BUTTON_HEIGHT),
                });
            }
        }
        self.buttons.set(buttons);
        self.surface.resize_client(WIDTH, self.panel.bottom + PAD);
        self.surface.set_opaque_area(None);
        self.surface.invalidate();
    }

    fn draw(&self, painter: &Painter) {
        let theme = painter.theme();
        let text_w = WIDTH - PAD * 2.0;
        painter.text(
            "Atalhos globais",
            rect(PAD, TOP, text_w, HEADING_HEIGHT),
            TITLE,
            theme.text,
            Align::Left,
        );
        painter.text(
            "Funcionam em qualquer aplicativo.",
            rect(PAD, TOP + HEADING_HEIGHT, text_w, SUBTITLE_HEIGHT),
            BODY,
            theme.muted,
            Align::Left,
        );

        painter.card(self.card);
        for (i, slot) in SlotKind::ALL.into_iter().enumerate() {
            let row = self.row_rect(i);
            if i > 0 {
                painter.divider(row.left, row.right, row.top);
            }
            let icon = rect(row.left + CARD_PAD, row.top, ICON_SIZE, ROW_HEIGHT);
            painter.icon(slot.icon(), icon, ICON_SIZE, theme.text);
            let keys_right = row.right - 12.0 - BUTTON_HEIGHT * 2.0 - 4.0 - 12.0;
            let label = RectF {
                left: icon.right + ICON_GAP,
                right: keys_right,
                ..row
            };
            painter.text(slot.label(), label, BODY, theme.text, Align::Left);
            match self.slot(slot) {
                Some(spec) => {
                    painter.keys(&spec.key_labels(), keys_right, (row.top + row.bottom) / 2.0);
                }
                None => painter.text("Não definido", label, BODY, theme.muted, Align::Right),
            }
        }

        let panel = self.panel;
        let icon = rect(panel.left + CARD_PAD, panel.top, ICON_SIZE, panel.height());
        let text = self.panel_text_rect();
        if let Some(slot) = self.recording.filter(|_| self.waiting_for_keys()) {
            painter.active_card(panel);
            painter.icon(glyph::KEYBOARD, icon, ICON_SIZE, theme.accent);
            let title = match slot {
                SlotKind::Area => "Pressione o atalho da área",
                SlotKind::Full => "Pressione o atalho da tela inteira",
            };
            let top = panel.top + (panel.height() - 36.0) / 2.0;
            painter.text(
                title,
                rect(text.left, top, text.width(), 20.0),
                BODY,
                theme.text,
                Align::Left,
            );
            painter.text(
                "Esc cancela",
                rect(text.left, top + 20.0, text.width(), 16.0),
                CAPTION,
                theme.muted,
                Align::Left,
            );
            let mut keys = modifier_labels(unsafe { held_modifiers() });
            keys.push("…".into());
            painter.keys(
                &keys,
                panel.right - CARD_PAD,
                (panel.top + panel.bottom) / 2.0,
            );
        } else {
            let (tone, message) = &self.status;
            let (icon_glyph, icon_color, text_color) = match tone {
                StatusTone::Hint => (glyph::INFO, theme.muted, theme.muted),
                StatusTone::Success => (glyph::DONE, theme.success, theme.text),
                StatusTone::Warning => (glyph::WARNING, theme.warning, theme.text),
            };
            if self.recording.is_some() {
                painter.active_card(panel);
            } else {
                painter.card(panel);
            }
            painter.icon(icon_glyph, icon, ICON_SIZE, icon_color);
            painter.paragraph(message, text, BODY, text_color);
        }
        self.buttons.draw(painter);
    }

    fn on_click(&mut self, button: HkBtnId) {
        match button {
            HkBtnId::Record(slot) if self.recording == Some(slot) => {
                self.recording = None;
                self.status = default_hint();
            }
            HkBtnId::Record(slot) => {
                self.recording = Some(slot);
                self.status = default_hint();
            }
            HkBtnId::Clear(slot) => {
                self.recording = None;
                self.set_slot(slot, None);
                save_config(self.cfg);
                apply_hotkeys(self.tray_hwnd, self.cfg);
                self.status = (
                    StatusTone::Success,
                    format!("Atalho removido: {}.", slot.label()),
                );
            }
        }
        self.relayout();
    }

    fn on_key(&mut self, vk: u16) {
        if vk == VK_ESCAPE {
            if self.recording.take().is_some() {
                self.status = default_hint();
                self.relayout();
            } else {
                self.done = true;
            }
            return;
        }
        let Some(slot) = self.recording else { return };
        // Wait until a non-modifier key is pressed
        if matches!(vk, VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN) {
            self.surface.invalidate();
            return;
        }
        let candidate = HotkeySpec {
            modifiers: unsafe { held_modifiers() },
            vk: vk as u32,
        };
        let other = match slot {
            SlotKind::Area => self.cfg.full,
            SlotKind::Full => self.cfg.area,
        };
        self.status =
            match validate_and_probe_hotkey(self.tray_hwnd, candidate, other, self.slot(slot)) {
                Ok(()) => {
                    self.set_slot(slot, Some(candidate));
                    self.recording = None;
                    save_config(self.cfg);
                    match describe_failed_hotkeys(&apply_hotkeys(self.tray_hwnd, self.cfg)) {
                        Some(warning) => (StatusTone::Warning, warning),
                        None => (
                            StatusTone::Success,
                            format!("Atalho salvo: {}.", candidate.format_label()),
                        ),
                    }
                }
                // Keeps recording, so another combination can be tried right away
                Err(err) => (StatusTone::Warning, err),
            };
        self.relayout();
    }
}

unsafe fn held_modifiers() -> u32 {
    let down = |vk: u16| (unsafe { GetKeyState(vk as i32) }) < 0;
    let mut modifiers = 0;
    if down(VK_CONTROL) {
        modifiers |= MOD_CONTROL;
    }
    if down(VK_MENU) {
        modifiers |= MOD_ALT;
    }
    if down(VK_SHIFT) {
        modifiers |= MOD_SHIFT;
    }
    if down(VK_LWIN) || down(VK_RWIN) {
        modifiers |= MOD_WIN;
    }
    modifiers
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
            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                if let Some(button) = state.buttons.on_mouse(&state.surface, msg, lparam) {
                    state.on_click(button);
                }
                0
            }
            WM_INPUTLANGCHANGE => {
                // Key labels depend on the active layout
                state.surface.invalidate();
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                state.on_key(wparam as u16);
                0
            }
            // Releasing Alt would otherwise open the window menu while recording
            WM_KEYUP | WM_SYSKEYUP if state.recording.is_some() => {
                state.surface.invalidate();
                0
            }
            WM_SETTINGCHANGE => {
                if state.surface.refresh_theme() {
                    state.surface.invalidate();
                }
                0
            }
            WM_DPICHANGED => {
                state.surface.set_dpi_from_message(wparam, lparam);
                state.relayout();
                0
            }
            WM_PAINT => {
                state.surface.paint(|painter| state.draw(painter));
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::win_util::to_wide;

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
