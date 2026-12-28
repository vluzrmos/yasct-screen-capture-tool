use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, Once};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DT_CALCRECT, DT_EDITCONTROL, DT_LEFT, DT_NOPREFIX, DT_WORDBREAK,
    DeleteObject, DrawTextW, GetDC, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, ReleaseDC,
    SelectObject, SetBkColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    EM_GETSEL, EM_SETMARGINS, EM_SETSEL, SetWindowTheme, ShowScrollBar,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_ESCAPE, VK_RETURN,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, ES_AUTOHSCROLL,
    ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, KillTimer, MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MSG,
    MessageBoxW, MoveWindow, PM_NOREMOVE, PeekMessageW, PostMessageW, SB_HORZ, SB_VERT, SW_HIDE,
    SW_SHOW, SendMessageW, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowTextW,
    ShowWindow, TranslateMessage, WM_APP, WM_CLOSE, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WM_SETFONT, WM_SETTINGCHANGE, WM_TIMER, WS_CHILD, WS_HSCROLL, WS_TABSTOP, WS_VSCROLL,
};

use crate::clipboard;
use crate::editor::model::RectF;
use crate::fluent::{
    self, Align, BODY, BODY_STRONG, BUTTON_GAP, BUTTON_HEIGHT, Button, ButtonStyle, Buttons, Color,
    PAD, Painter, Surface, TITLE, Theme, WM_MOUSELEAVE, glyph, rect,
};
use crate::updater::{self, CURRENT_VERSION, CheckOutcome, REPO_URL, UpdateInfo};
use crate::win_util::{open_url, save_text_file_dialog, show_save_error_dialog, to_wide};

static REGISTER_DIALOG_CLASS: Once = Once::new();
const DIALOG_CLASS_NAME: &str = "YasctModernDialogClass";

const TIMER_FEEDBACK_RESET: usize = 1;
const TIMER_SPINNER: usize = 2;
const SPINNER_INTERVAL_MS: u32 = 33;
const EC_LEFTMARGIN: usize = 1;
const EC_RIGHTMARGIN: usize = 2;
const WM_DIALOG_CHECK_DONE: u32 = WM_APP + 20;
const WM_DIALOG_APPLY_DONE: u32 = WM_APP + 21;

// Layout metrics in DIPs
const TOP: f32 = 12.0;
const ICON_SIZE: f32 = 28.0;
const APP_ICON_SIZE: f32 = 56.0;
const HEADER_GAP: f32 = 14.0;
const SECTION_GAP: f32 = 18.0;
const ROW_HEIGHT: f32 = 44.0;
const CARD_PAD_X: f32 = 16.0;
const CARD_PAD_Y: f32 = 12.0;
const CARD_TITLE_HEIGHT: f32 = 26.0;
const COMPACT_WIDTH: f32 = 420.0;
const TEXT_WIDTH: f32 = 480.0;
/// Recognized text keeps its columns, so it may use a wider window before scrolling.
const MAX_COLUMNS_WIDTH: f32 = 760.0;
const MAX_TEXT_HEIGHT: f32 = 380.0;
const BODY_SIZE: f32 = 14.0;
const SUBTITLE_HEIGHT: f32 = 20.0;
const MIN_TEXT_HEIGHT: f32 = 20.0;
const SCROLLBAR_ROOM: f32 = 20.0;
/// Absorbs rounding differences between the measured text and the EDIT control.
const WRAP_SLACK: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogKind {
    Link,
    Wifi,
    Text,
    Ocr,
    Warning,
}

impl DialogKind {
    fn badge(self) -> Badge {
        match self {
            DialogKind::Link => Badge::Icon(glyph::LINK, Tone::Accent),
            DialogKind::Wifi => Badge::Icon(glyph::WIFI, Tone::Accent),
            DialogKind::Text | DialogKind::Ocr => Badge::Icon(glyph::TEXT, Tone::Accent),
            DialogKind::Warning => Badge::Icon(glyph::WARNING, Tone::Warning),
        }
    }

    fn primary_icon(self) -> Option<&'static str> {
        match self {
            DialogKind::Link => Some(glyph::OPEN),
            DialogKind::Wifi => Some(glyph::WIFI),
            DialogKind::Ocr => Some(glyph::LANGUAGE),
            DialogKind::Text | DialogKind::Warning => None,
        }
    }
}

pub struct ManualUpdateOutcome {
    pub found_update: Option<UpdateInfo>,
    pub should_exit_for_update: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogResult {
    PrimaryAction,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Accent,
    Success,
    Warning,
}

impl Tone {
    fn color(self, theme: &Theme) -> Color {
        match self {
            Tone::Accent => theme.accent,
            Tone::Success => theme.success,
            Tone::Warning => theme.warning,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Badge {
    AppIcon,
    Icon(&'static str, Tone),
    Spinner,
}

impl Badge {
    fn size(self) -> f32 {
        match self {
            Badge::AppIcon => APP_ICON_SIZE,
            _ => ICON_SIZE,
        }
    }
}

enum Body {
    None,
    /// Label and value pairs.
    Rows(Vec<(&'static str, String)>),
    /// Selectable text in a native EDIT control.
    Text {
        title: Option<&'static str>,
        text: String,
        /// Fixed-width font and no wrapping, for text whose spacing matters.
        columns: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActionId {
    Primary,
    Copy,
    SaveAs,
    OpenRelease,
    Close,
}

struct Action {
    id: ActionId,
    label: String,
    icon: Option<&'static str>,
    style: ButtonStyle,
}

impl Action {
    fn new(id: ActionId, label: &str, icon: Option<&'static str>, style: ButtonStyle) -> Self {
        Self {
            id,
            label: label.to_string(),
            icon,
            style,
        }
    }

    fn primary(label: &str, icon: Option<&'static str>) -> Self {
        Self::new(ActionId::Primary, label, icon, ButtonStyle::Accent)
    }

    fn copy(label: &str) -> Self {
        Self::new(
            ActionId::Copy,
            label,
            Some(glyph::COPY),
            ButtonStyle::Standard,
        )
    }

    fn close(label: &str) -> Self {
        Self::new(ActionId::Close, label, None, ButtonStyle::Subtle)
    }
}

/// What the dialog shows at a given moment. The update dialog goes through several views.
struct View {
    badge: Badge,
    heading: String,
    subtitle: String,
    body: Body,
    /// Copied when nothing is selected.
    copy_text: String,
    /// Left to right. [`ActionId::Close`] is aligned to the right edge.
    actions: Vec<Action>,
}

impl View {
    fn min_width(&self) -> f32 {
        match self.body {
            Body::Text { title: None, .. } => TEXT_WIDTH,
            _ => COMPACT_WIDTH,
        }
    }
}

#[derive(Default)]
struct Layout {
    badge: Option<RectF>,
    heading: Option<RectF>,
    subtitle: Option<RectF>,
    card: Option<RectF>,
    edit: Option<RectF>,
}

struct UpdateFlow {
    found: Option<UpdateInfo>,
    should_exit: bool,
    pending_check: Arc<Mutex<Option<CheckOutcome>>>,
    pending_apply: Arc<Mutex<Option<Result<bool, String>>>>,
}

struct DialogState {
    surface: Surface,
    view: View,
    layout: Layout,
    buttons: Buttons<ActionId>,
    edit: HWND,
    edit_font: HFONT,
    card_brush: HBRUSH,
    feedback: Option<ActionId>,
    spinner_turn: f32,
    /// Present only in the update dialog.
    update: Option<UpdateFlow>,
    result: DialogResult,
    done: bool,
}

impl Drop for DialogState {
    fn drop(&mut self) {
        unsafe {
            DeleteObject(self.edit_font);
            DeleteObject(self.card_brush);
        }
    }
}

/// Shows text found by the QR Code reader or OCR, or a warning about them.
pub fn show_modern_dialog(
    kind: DialogKind,
    window_title: &str,
    heading: &str,
    selectable_content: &str,
    default_copy_text: Option<&str>,
    primary_button_label: Option<&str>,
) -> DialogResult {
    let mut actions = Vec::new();
    if let Some(label) = primary_button_label {
        actions.push(Action::primary(label, kind.primary_icon()));
    }
    if default_copy_text.is_some() {
        actions.push(Action::copy("Copiar"));
        actions.push(Action::new(
            ActionId::SaveAs,
            "Salvar como",
            Some(glyph::SAVE),
            ButtonStyle::Standard,
        ));
    }
    if actions.is_empty() {
        actions.push(Action::new(
            ActionId::Close,
            "Fechar",
            None,
            ButtonStyle::Standard,
        ));
    }
    let subtitle = if default_copy_text.is_some() {
        "Selecione um trecho para copiar só uma parte"
    } else {
        ""
    };
    let view = View {
        badge: kind.badge(),
        heading: heading.to_string(),
        subtitle: subtitle.to_string(),
        body: Body::Text {
            title: None,
            text: selectable_content.to_string(),
            columns: kind == DialogKind::Ocr,
        },
        copy_text: default_copy_text.unwrap_or(selectable_content).to_string(),
        actions,
    };
    run_dialog(window_title, view, None).0
}

/// Shows the app identity, `rows` of details and a button that copies `details`.
pub fn show_about_dialog(rows: Vec<(&'static str, String)>, details: &str) -> DialogResult {
    let view = View {
        badge: Badge::AppIcon,
        heading: "YASCT".to_string(),
        subtitle: "Yet Another Screen Capture Tool".to_string(),
        body: Body::Rows(rows),
        copy_text: details.to_string(),
        actions: vec![
            Action::primary("Abrir no GitHub", Some(glyph::OPEN)),
            Action::copy("Copiar detalhes"),
        ],
    };
    run_dialog("Sobre", view, None).0
}

/// Opens the update dialog. Without a `prefound` update it checks GitHub in a background thread
/// and shows the result (up to date, update available, or error). Downloads and installs the
/// update if the user accepts.
pub fn show_manual_update_dialog(prefound: Option<UpdateInfo>) -> ManualUpdateOutcome {
    let view = match &prefound {
        Some(info) => update_available_view(info),
        None => busy_view("Verificando atualizações", "Consultando o GitHub"),
    };
    let flow = UpdateFlow {
        found: prefound,
        should_exit: false,
        pending_check: Arc::new(Mutex::new(None)),
        pending_apply: Arc::new(Mutex::new(None)),
    };
    let (_, flow) = run_dialog("Atualizações", view, Some(flow));
    ManualUpdateOutcome {
        should_exit_for_update: flow.as_ref().is_some_and(|f| f.should_exit),
        found_update: flow.and_then(|f| f.found),
    }
}

fn busy_view(heading: &str, subtitle: &str) -> View {
    View {
        badge: Badge::Spinner,
        heading: heading.to_string(),
        subtitle: subtitle.to_string(),
        body: Body::None,
        copy_text: String::new(),
        actions: vec![Action::close("Fechar")],
    }
}

fn update_available_view(info: &UpdateInfo) -> View {
    let notes = plain_release_notes(&info.release_notes);
    View {
        badge: Badge::Icon(glyph::DOWNLOAD, Tone::Accent),
        heading: format!("Versão {} disponível", info.version),
        subtitle: format!("Você usa a {CURRENT_VERSION}"),
        body: Body::Text {
            title: Some("Novidades"),
            text: if notes.is_empty() {
                "Veja no GitHub o que mudou nesta versão.".to_string()
            } else {
                notes
            },
            columns: false,
        },
        copy_text: info.html_url.clone(),
        actions: vec![
            Action::primary("Baixar e instalar", None),
            Action::new(
                ActionId::OpenRelease,
                "Ver no GitHub",
                None,
                ButtonStyle::Standard,
            ),
            Action::close("Depois"),
        ],
    }
}

fn up_to_date_view() -> View {
    let mode = install_mode_label();
    let build = concat!(
        env!("BUILD_GIT_HASH"),
        " (",
        env!("BUILD_PROFILE"),
        ", ",
        env!("BUILD_TARGET"),
        ")"
    );
    View {
        badge: Badge::Icon(glyph::DONE, Tone::Success),
        heading: "Você já está na versão mais recente".to_string(),
        subtitle: format!("YASCT {CURRENT_VERSION}"),
        body: Body::Rows(vec![
            ("Modo", mode.to_string()),
            ("Build", env!("BUILD_GIT_HASH").to_string()),
        ]),
        copy_text: format!(
            "YASCT v{CURRENT_VERSION}\nModo: {mode}\nBuild: {build}\nRepositório: {REPO_URL}"
        ),
        actions: vec![Action::copy("Copiar detalhes"), Action::close("Fechar")],
    }
}

fn update_error_view(heading: &str, subtitle: &str, error: String) -> View {
    View {
        badge: Badge::Icon(glyph::WARNING, Tone::Warning),
        heading: heading.to_string(),
        subtitle: subtitle.to_string(),
        copy_text: error.clone(),
        body: Body::Text {
            title: None,
            text: error,
            columns: false,
        },
        actions: vec![Action::copy("Copiar"), Action::close("Fechar")],
    }
}

pub fn install_mode_label() -> &'static str {
    if updater::is_installed_mode() {
        "Instalado"
    } else {
        "Portátil"
    }
}

/// Removes the Markdown marks that GitHub release notes commonly use.
fn plain_release_notes(notes: &str) -> String {
    let lines: Vec<String> = notes
        .lines()
        .map(|line| {
            let line = line.trim_end();
            let text = line.trim_start();
            let indent = &line[..line.len() - text.len()];
            let line = if let Some(item) = text.strip_prefix("- ").or(text.strip_prefix("* ")) {
                format!("{indent}• {item}")
            } else {
                let title = text.trim_start_matches('#');
                if title.len() < text.len() && title.starts_with(' ') {
                    title.trim_start().to_string()
                } else {
                    line.to_string()
                }
            };
            line.replace("**", "").replace('`', "")
        })
        .collect();
    lines.join("\n").trim().to_string()
}

fn run_dialog(
    window_title: &str,
    view: View,
    update: Option<UpdateFlow>,
) -> (DialogResult, Option<UpdateFlow>) {
    let Some(hwnd) = fluent::create_dialog_window(
        DIALOG_CLASS_NAME,
        &REGISTER_DIALOG_CLASS,
        Some(dialog_wnd_proc),
        window_title,
    ) else {
        return (DialogResult::Closed, update);
    };
    let surface = match Surface::new(hwnd) {
        Ok(surface) => surface,
        Err(err) => {
            // This dialog also reports Direct2D failures, so it cannot depend on Direct2D
            unsafe { DestroyWindow(hwnd) };
            show_plain_message(window_title, &view, &err);
            return (DialogResult::Closed, update);
        }
    };

    unsafe {
        let check_now = update.as_ref().is_some_and(|u| u.found.is_none());
        let state = Box::into_raw(Box::new(DialogState {
            card_brush: CreateSolidBrush(fluent::to_colorref(surface.theme.card)),
            surface,
            view,
            layout: Layout::default(),
            buttons: Buttons::new(),
            edit: null_mut(),
            edit_font: null_mut(),
            feedback: None,
            spinner_turn: 0.0,
            update,
            result: DialogResult::Closed,
            done: false,
        }));
        (*state).show_view();
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state as isize);

        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        if check_now {
            (*state).start_check();
        }

        let mut msg: MSG = std::mem::zeroed();
        loop {
            // Set by the window procedure through the same pointer
            if (*state).done || GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            if msg.message == WM_KEYDOWN && (*state).on_key(msg.hwnd, msg.wParam as u16) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        KillTimer(hwnd, TIMER_FEEDBACK_RESET);
        KillTimer(hwnd, TIMER_SPINNER);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        DestroyWindow(hwnd);
        while PeekMessageW(&mut msg, hwnd, 0, 0, PM_NOREMOVE) != 0 {
            if GetMessageW(&mut msg, hwnd, 0, 0) <= 0 {
                break;
            }
        }

        let mut state = Box::from_raw(state);
        (state.result, state.update.take())
    }
}

fn show_plain_message(window_title: &str, view: &View, error: &str) {
    let body = match &view.body {
        Body::Text { text, .. } => text.as_str(),
        Body::Rows(_) => view.copy_text.as_str(),
        Body::None => view.subtitle.as_str(),
    };
    let text = to_wide(&format!("{}\n\n{body}\n\n{error}", view.heading));
    let title = to_wide(window_title);
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND,
        );
    }
}

impl DialogState {
    fn hwnd(&self) -> HWND {
        self.surface.hwnd
    }

    fn set_view(&mut self, view: View) {
        self.view = view;
        self.feedback = None;
        self.show_view();
    }

    /// Applies the current view: selectable text, spinner, size and buttons.
    fn show_view(&mut self) {
        unsafe {
            if self.view.badge == Badge::Spinner {
                SetTimer(self.hwnd(), TIMER_SPINNER, SPINNER_INTERVAL_MS, None);
            } else {
                KillTimer(self.hwnd(), TIMER_SPINNER);
            }
            if let Body::Text { text, columns, .. } = &self.view.body {
                let wide = to_wide(&normalize_crlf(text));
                if self.edit.is_null() {
                    self.edit = create_edit(self.hwnd(), *columns);
                }
                SetWindowTextW(self.edit, wide.as_ptr());
                SendMessageW(self.edit, EM_SETSEL, 0, 0);
            }
        }
        self.apply_edit_theme();
        self.relayout();
    }

    fn apply_edit_theme(&mut self) {
        unsafe {
            DeleteObject(self.card_brush);
            self.card_brush = CreateSolidBrush(fluent::to_colorref(self.surface.theme.card));
            if !self.edit.is_null() {
                let name = to_wide(if self.surface.theme.dark {
                    "DarkMode_Explorer"
                } else {
                    "Explorer"
                });
                SetWindowTheme(self.edit, name.as_ptr(), null());
                InvalidateRect(self.edit, null(), 1);
            }
        }
    }

    /// Recomputes every position for the current view and DPI and resizes the window to fit.
    fn relayout(&mut self) {
        let surface = &self.surface;
        let view = &self.view;
        let (max_w, max_h) = surface.max_client_size();

        if let Body::Text { columns, .. } = view.body {
            let family = if columns {
                "Consolas".to_string()
            } else {
                surface.text_font()
            };
            unsafe {
                let font = make_font(&family, surface.px(BODY_SIZE));
                SendMessageW(self.edit, WM_SETFONT, font as WPARAM, 1);
                // The card already has padding, and a new font brings its own margins back
                SendMessageW(self.edit, EM_SETMARGINS, EC_LEFTMARGIN | EC_RIGHTMARGIN, 0);
                DeleteObject(self.edit_font);
                self.edit_font = font;
            }
        }
        let measure_edit = |text: &str, wrap: Option<f32>| {
            let size = unsafe {
                measure_text(self.edit, self.edit_font, text, wrap.map(|w| surface.px(w)))
            };
            (
                size.cx as f32 / surface.scale(),
                size.cy as f32 / surface.scale(),
            )
        };

        // Width: the view minimum, grown for the buttons and for text in columns
        let widths: Vec<f32> = view
            .actions
            .iter()
            .map(|a| {
                let label = surface.button_width(&a.label, a.icon.is_some());
                // Room for the feedback, so the button does not change size after a click
                feedback_label(a.id).map_or(label, |f| label.max(surface.button_width(f, true)))
            })
            .collect();
        let buttons_w =
            widths.iter().sum::<f32>() + BUTTON_GAP * widths.len().saturating_sub(1) as f32;
        let mut width = view.min_width().max(buttons_w + PAD * 2.0);
        if let Body::Text {
            text,
            columns: true,
            ..
        } = &view.body
        {
            let text_w = measure_edit(text, None).0 + SCROLLBAR_ROOM + (PAD + CARD_PAD_X) * 2.0;
            width = width.max(text_w.min(MAX_COLUMNS_WIDTH));
        }
        let width = width.min(max_w);
        let right = width - PAD;

        // Header
        let badge = view.badge.size();
        let text_left = PAD + badge + HEADER_GAP;
        let text_w = right - text_left;
        let heading_h = surface.measure(&view.heading, TITLE, Some(text_w)).1;
        let subtitle_h = if view.subtitle.is_empty() {
            0.0
        } else {
            SUBTITLE_HEIGHT
        };
        let header_h = (heading_h + subtitle_h).max(badge);
        let text_top = TOP + (header_h - heading_h - subtitle_h) / 2.0;
        let mut layout = Layout {
            badge: Some(rect(PAD, TOP + (header_h - badge) / 2.0, badge, badge)),
            heading: Some(rect(text_left, text_top, text_w, heading_h)),
            subtitle: (subtitle_h > 0.0)
                .then(|| rect(text_left, text_top + heading_h, text_w, subtitle_h)),
            ..Layout::default()
        };

        // Body
        let mut y = TOP + header_h;
        let footer_h = SECTION_GAP + BUTTON_HEIGHT + PAD;
        let mut scroll = (false, false);
        match &view.body {
            Body::None => {}
            Body::Rows(rows) => {
                let h = ROW_HEIGHT * rows.len() as f32;
                layout.card = Some(rect(PAD, y + SECTION_GAP, right - PAD, h));
                y += SECTION_GAP + h;
            }
            Body::Text {
                title,
                text,
                columns,
            } => {
                let title_h = if title.is_some() {
                    CARD_TITLE_HEIGHT
                } else {
                    0.0
                };
                let inner_w = right - PAD - CARD_PAD_X * 2.0;
                let chrome = SECTION_GAP + title_h + CARD_PAD_Y * 2.0;
                let limit = MAX_TEXT_HEIGHT.min(max_h - y - chrome - footer_h);
                let (text_w, text_h) =
                    measure_edit(text, (!columns).then_some(inner_w - WRAP_SLACK));
                scroll.0 = *columns && text_w > inner_w;
                let bar_h = if scroll.0 { SCROLLBAR_ROOM } else { 0.0 };
                scroll.1 = text_h + bar_h > limit;
                let edit_h = if scroll.1 {
                    // Whole lines only, so the last visible one is not cut in half
                    let line_h = measure_edit("X", None).1.max(1.0);
                    ((limit - bar_h) / line_h).floor() * line_h + bar_h
                } else {
                    text_h + bar_h
                }
                .max(MIN_TEXT_HEIGHT);
                let card = rect(
                    PAD,
                    y + SECTION_GAP,
                    right - PAD,
                    title_h + edit_h + CARD_PAD_Y * 2.0,
                );
                layout.edit = Some(rect(
                    card.left + CARD_PAD_X,
                    card.top + CARD_PAD_Y + title_h,
                    inner_w,
                    edit_h,
                ));
                y = card.bottom;
                layout.card = Some(card);
            }
        }

        // Footer
        let button_top = y + SECTION_GAP;
        let mut x = PAD;
        let single = view.actions.len() == 1;
        let buttons = view
            .actions
            .iter()
            .zip(&widths)
            .map(|(action, &w)| {
                let left = if action.id == ActionId::Close || single {
                    right - w
                } else {
                    x
                };
                x += w + BUTTON_GAP;
                let done = self.feedback == Some(action.id);
                Button {
                    id: action.id,
                    label: feedback_label(action.id)
                        .filter(|_| done)
                        .unwrap_or(&action.label)
                        .to_string(),
                    icon: if done {
                        Some(glyph::CHECK)
                    } else {
                        action.icon
                    },
                    style: action.style,
                    rect: rect(left, button_top, w, BUTTON_HEIGHT),
                }
            })
            .collect();
        self.buttons.set(buttons);

        surface.resize_client(width, y + footer_h);
        surface.set_opaque_area(layout.edit);
        if !self.edit.is_null() {
            unsafe {
                if let Some(r) = layout.edit {
                    let (left, top) = (surface.px(r.left), surface.px(r.top));
                    MoveWindow(
                        self.edit,
                        left,
                        top,
                        surface.px(r.right) - left,
                        surface.px(r.bottom) - top,
                        1,
                    );
                    ShowScrollBar(self.edit, SB_VERT, i32::from(scroll.1));
                    ShowScrollBar(self.edit, SB_HORZ, i32::from(scroll.0));
                    ShowWindow(self.edit, SW_SHOW);
                } else {
                    ShowWindow(self.edit, SW_HIDE);
                }
            }
        }
        self.layout = layout;
        self.surface.invalidate();
    }

    fn draw(&self, painter: &Painter) {
        let theme = painter.theme();
        let view = &self.view;
        if let Some(r) = self.layout.badge {
            match view.badge {
                Badge::AppIcon => painter.app_icon(r),
                Badge::Icon(icon, tone) => painter.icon(icon, r, ICON_SIZE, tone.color(theme)),
                Badge::Spinner => painter.progress_ring(r, self.spinner_turn),
            }
        }
        if let Some(r) = self.layout.heading {
            painter.paragraph(&view.heading, r, TITLE, theme.text);
        }
        if let Some(r) = self.layout.subtitle {
            painter.text(&view.subtitle, r, BODY, theme.muted, Align::Left);
        }
        if let Some(card) = self.layout.card {
            painter.card(card);
            let inner_left = card.left + CARD_PAD_X;
            let inner_w = card.width() - CARD_PAD_X * 2.0;
            match &view.body {
                Body::Rows(rows) => {
                    for (i, (label, value)) in rows.iter().enumerate() {
                        let top = card.top + ROW_HEIGHT * i as f32;
                        if i > 0 {
                            painter.divider(card.left, card.right, top);
                        }
                        let label_w = self.surface.measure(label, BODY, None).0;
                        let row = rect(inner_left, top, inner_w, ROW_HEIGHT);
                        let value_rect = RectF {
                            left: row.left + label_w + CARD_PAD_X,
                            ..row
                        };
                        painter.text(label, row, BODY, theme.text, Align::Left);
                        painter.text(value, value_rect, BODY, theme.muted, Align::Right);
                    }
                }
                Body::Text {
                    title: Some(title), ..
                } => {
                    let r = rect(inner_left, card.top + CARD_PAD_Y - 2.0, inner_w, 20.0);
                    painter.text(title, r, BODY_STRONG, theme.text, Align::Left);
                }
                _ => {}
            }
        }
        self.buttons.draw(painter);
    }

    /// Returns whether the key was consumed.
    fn on_key(&mut self, target: HWND, vk: u16) -> bool {
        match vk {
            VK_ESCAPE => {
                self.close(DialogResult::Closed);
                true
            }
            VK_RETURN if target == self.hwnd() => {
                if self.buttons.contains(ActionId::Primary) {
                    self.run_action(ActionId::Primary);
                } else {
                    self.close(DialogResult::Closed);
                }
                true
            }
            _ if vk == u16::from(b'A')
                && !self.edit.is_null()
                && unsafe { GetKeyState(VK_CONTROL as i32) } < 0 =>
            {
                unsafe { SendMessageW(self.edit, EM_SETSEL, 0, -1) };
                true
            }
            _ => false,
        }
    }

    fn close(&mut self, result: DialogResult) {
        self.result = result;
        self.done = true;
    }

    fn run_action(&mut self, action: ActionId) {
        match action {
            ActionId::Primary if self.update.is_some() => self.start_download(),
            ActionId::Primary => self.close(DialogResult::PrimaryAction),
            ActionId::Close => self.close(DialogResult::Closed),
            ActionId::OpenRelease => {
                if let Some(info) = self.update.as_ref().and_then(|u| u.found.as_ref()) {
                    open_url(&info.html_url);
                }
            }
            ActionId::Copy => {
                let text = self
                    .selected_text()
                    .unwrap_or_else(|| self.view.copy_text.clone());
                if clipboard::copy_text(&text).is_ok() {
                    self.show_feedback(ActionId::Copy);
                }
            }
            ActionId::SaveAs => self.save_as(),
        }
    }

    fn save_as(&mut self) {
        let content = self
            .selected_text()
            .unwrap_or_else(|| match &self.view.body {
                Body::Text { text, .. } => text.clone(),
                _ => self.view.copy_text.clone(),
            });
        let Some(path) = save_text_file_dialog(self.hwnd(), "qrcode.txt") else {
            return;
        };
        match std::fs::write(&path, content.as_bytes()) {
            Ok(()) => self.show_feedback(ActionId::SaveAs),
            Err(err) => {
                show_save_error_dialog(self.hwnd(), &path, &err);
            }
        }
    }

    fn selected_text(&self) -> Option<String> {
        self.layout.edit?;
        unsafe { get_selected_edit_text(self.edit) }
    }

    fn show_feedback(&mut self, action: ActionId) {
        self.feedback = Some(action);
        unsafe { SetTimer(self.hwnd(), TIMER_FEEDBACK_RESET, 1800, None) };
        self.relayout();
    }

    fn start_check(&mut self) {
        let Some(update) = &self.update else { return };
        let slot = Arc::clone(&update.pending_check);
        let hwnd = self.hwnd() as isize;
        std::thread::spawn(move || {
            let outcome = updater::check_for_update(true);
            if let Ok(mut guard) = slot.lock() {
                *guard = Some(outcome);
            }
            unsafe { PostMessageW(hwnd as HWND, WM_DIALOG_CHECK_DONE, 0, 0) };
        });
    }

    fn finish_check(&mut self) {
        let Some(update) = &mut self.update else {
            return;
        };
        let outcome = update.pending_check.lock().ok().and_then(|mut g| g.take());
        let view = match outcome {
            Some(CheckOutcome::UpdateAvailable { info }) => {
                let view = update_available_view(&info);
                update.found = Some(info);
                view
            }
            Some(CheckOutcome::UpToDate | CheckOutcome::NotModified) => up_to_date_view(),
            Some(CheckOutcome::Error(err)) => update_error_view(
                "Não foi possível verificar atualizações",
                "Confira a conexão e tente novamente",
                err,
            ),
            None => return,
        };
        self.set_view(view);
    }

    fn start_download(&mut self) {
        let Some((info, slot)) = self.update.as_ref().and_then(|u| {
            let info = u.found.clone()?;
            Some((info, Arc::clone(&u.pending_apply)))
        }) else {
            return;
        };
        self.set_view(busy_view(
            &format!("Baixando a versão {}", info.version),
            "O arquivo é verificado antes de instalar",
        ));
        let hwnd = self.hwnd() as isize;
        std::thread::spawn(move || {
            let result = updater::apply_update(&info);
            if let Ok(mut guard) = slot.lock() {
                *guard = Some(result);
            }
            unsafe { PostMessageW(hwnd as HWND, WM_DIALOG_APPLY_DONE, 0, 0) };
        });
    }

    fn finish_download(&mut self) {
        let Some(update) = &mut self.update else {
            return;
        };
        let result = update.pending_apply.lock().ok().and_then(|mut g| g.take());
        match result {
            Some(Ok(should_exit)) => {
                update.should_exit = should_exit;
                self.done = true;
            }
            Some(Err(err)) => self.set_view(update_error_view(
                "Falha ao atualizar",
                "A versão atual continua funcionando",
                err,
            )),
            None => {}
        }
    }
}

/// Label shown for a moment after the action succeeds.
fn feedback_label(action: ActionId) -> Option<&'static str> {
    match action {
        ActionId::Copy => Some("Copiado"),
        ActionId::SaveAs => Some("Salvo"),
        _ => None,
    }
}

/// Read-only multiline EDIT, hidden until it is positioned.
unsafe fn create_edit(parent: HWND, columns: bool) -> HWND {
    let mut style =
        WS_CHILD | WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32;
    if columns {
        style |= WS_HSCROLL | ES_AUTOHSCROLL as u32;
    }
    let class = to_wide("EDIT");
    unsafe {
        CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            style,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    }
}

/// Text size in pixels for a GDI `font`, wrapping at `wrap_width` the way an EDIT control does.
unsafe fn measure_text(hwnd: HWND, font: HFONT, text: &str, wrap_width: Option<i32>) -> SIZE {
    let mut bounds = RECT {
        left: 0,
        top: 0,
        right: wrap_width.unwrap_or(0),
        bottom: 0,
    };
    let mut flags = DT_CALCRECT | DT_LEFT | DT_NOPREFIX;
    if wrap_width.is_some() {
        flags |= DT_WORDBREAK | DT_EDITCONTROL;
    }
    let text = to_wide(text);
    unsafe {
        let hdc = GetDC(hwnd);
        let old_font = SelectObject(hdc, font as HGDIOBJ);
        DrawTextW(hdc, text.as_ptr(), -1, &mut bounds, flags);
        SelectObject(hdc, old_font);
        ReleaseDC(hwnd, hdc);
    }
    SIZE {
        cx: bounds.right - bounds.left,
        cy: bounds.bottom - bounds.top,
    }
}

fn normalize_crlf(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 16);
    let mut prev_cr = false;
    for ch in s.chars() {
        if ch == '\n' && !prev_cr {
            out.push('\r');
        }
        out.push(ch);
        prev_cr = ch == '\r';
    }
    out
}

unsafe fn make_font(face: &str, height: i32) -> HFONT {
    const CLEARTYPE_QUALITY: u32 = 5;
    let name = to_wide(face);
    unsafe {
        CreateFontW(
            -height,
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            0,
            0,
            0,
            CLEARTYPE_QUALITY,
            0,
            name.as_ptr(),
        )
    }
}

unsafe fn get_selected_edit_text(edit_hwnd: HWND) -> Option<String> {
    if edit_hwnd.is_null() {
        return None;
    }
    unsafe {
        let mut start: u32 = 0;
        let mut end: u32 = 0;
        SendMessageW(
            edit_hwnd,
            EM_GETSEL,
            &mut start as *mut u32 as WPARAM,
            &mut end as *mut u32 as LPARAM,
        );
        if end <= start {
            return None;
        }
        let len = GetWindowTextLengthW(edit_hwnd);
        if len <= 0 {
            return None;
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(edit_hwnd, buf.as_mut_ptr(), buf.len() as i32) as usize;
        let s = (start as usize).min(copied);
        let e = (end as usize).min(copied);
        if e > s {
            Some(String::from_utf16_lossy(&buf[s..e]))
        } else {
            None
        }
    }
}

unsafe extern "system" fn dialog_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut DialogState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *ptr;

        match msg {
            WM_ERASEBKGND => 1,
            WM_CLOSE => {
                state.close(DialogResult::Closed);
                0
            }
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT => {
                let hdc = wparam as HDC;
                let theme = &state.surface.theme;
                SetTextColor(hdc, fluent::to_colorref(theme.text));
                SetBkColor(hdc, fluent::to_colorref(theme.card));
                state.card_brush as LRESULT
            }
            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP => {
                if let Some(action) = state.buttons.on_mouse(&state.surface, msg, lparam) {
                    state.run_action(action);
                }
                0
            }
            WM_TIMER if wparam == TIMER_FEEDBACK_RESET => {
                KillTimer(hwnd, TIMER_FEEDBACK_RESET);
                state.feedback = None;
                state.relayout();
                0
            }
            WM_TIMER if wparam == TIMER_SPINNER => {
                state.spinner_turn = (state.spinner_turn + 0.03) % 1.0;
                state.surface.invalidate();
                0
            }
            WM_DIALOG_CHECK_DONE => {
                state.finish_check();
                0
            }
            WM_DIALOG_APPLY_DONE => {
                state.finish_download();
                0
            }
            WM_SETTINGCHANGE => {
                if state.surface.refresh_theme() {
                    state.apply_edit_theme();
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

    #[test]
    fn release_notes_lose_markdown_marks() {
        assert_eq!(
            plain_release_notes("## Novidades\n\n- **Ícone** restaurado\n* `Sobre` maior\n"),
            "Novidades\n\n• Ícone restaurado\n• Sobre maior"
        );
        assert_eq!(plain_release_notes("Corrige #12"), "Corrige #12");
        assert_eq!(plain_release_notes("  \n"), "");
    }

    #[test]
    fn normalizes_line_endings_for_edit_control() {
        assert_eq!(normalize_crlf("a\nb\r\nc"), "a\r\nb\r\nc");
    }
}
