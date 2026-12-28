pub mod icons;
pub mod layout;
pub mod model;
pub mod renderer;
pub mod text_edit;

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::Once;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END,
    VK_ESCAPE, VK_HOME, VK_LEFT, VK_MENU, VK_OEM_MINUS, VK_OEM_PLUS, VK_RETURN, VK_RIGHT, VK_SHIFT,
    VK_SPACE, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, HICON, HWND_NOTOPMOST,
    HWND_TOPMOST, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS,
    IDC_SIZENWSE, IDC_SIZEWE, IMAGE_ICON, KillTimer, LR_DEFAULTCOLOR, LoadCursorW, LoadImageW, MSG,
    PM_NOREMOVE, PeekMessageW, RegisterClassExW, SIZE_RESTORED, SW_HIDE, SW_SHOW,
    SW_SHOWMINNOACTIVE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, WM_CHAR, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_MINIMIZEBOX, WS_POPUP,
};

use crate::capture::{CaptureMode, CapturedScreen};
use crate::clipboard;
use crate::dialog::{DialogKind, show_modern_dialog};
use crate::export::{
    SaveDialogResult, copy_image_to_clipboard, save_image_with_dialog, share_image_native,
};
use crate::ocr;
use crate::qr;
use crate::tray::show_balloon;
use crate::win_util::{pick_color_dialog, to_wide};

use layout::{
    ActionButtonId, EditorLayout, FontDropdownLayout, ShapeFillFlags, StyleButtonId, ToolButtonId,
    compute_font_dropdown, compute_layout, compute_selected_delete_button, filter_font_indices,
};
use model::{
    Annotation, BorderHit, ColorRgb, EditorDocument, PRESET_COLORS, PointF, RectF, ResizeHandle,
    ToolKind, make_circle_annotation, make_ellipse_annotation,
};
use renderer::{
    EditorRenderer, LiveRenderState, PersistentHud, TextStyle, enumerate_system_fonts,
    measure_text_size, render_final_bgra, text_offset_at_point,
};
use text_edit::{CharDecoder, TextEdit};

thread_local! {
    static PERSISTENT_HUD: RefCell<Option<PersistentHud>> = const { RefCell::new(None) };
}

unsafe fn create_hud_window() -> HWND {
    unsafe {
        let hinstance = GetModuleHandleW(null());
        let class_name = to_wide(EDITOR_CLASS_NAME);
        REGISTER_EDITOR_CLASS.call_once(|| {
            let app_icon = LoadImageW(
                hinstance,
                std::ptr::dangling::<u16>(),
                IMAGE_ICON,
                32,
                32,
                LR_DEFAULTCOLOR,
            ) as HICON;
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(editor_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: app_icon,
                hCursor: LoadCursorW(null_mut(), IDC_CROSS),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: app_icon,
            };
            RegisterClassExW(&wc);
        });

        let title = to_wide("YASCT — Captura de Tela");
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        )
    }
}

/// Pre-warms the hidden HUD window + Direct2D/DirectWrite GPU context at 1x1 px on app startup.
pub fn prewarm_hud() {
    PERSISTENT_HUD.with(|cell| {
        if cell.borrow().is_some() {
            return;
        }
        let hwnd = unsafe { create_hud_window() };
        if hwnd.is_null() {
            return;
        }
        if let Ok(hud) = PersistentHud::new(hwnd) {
            *cell.borrow_mut() = Some(hud);
        } else {
            unsafe {
                DestroyWindow(hwnd);
            }
        }
    });
}

/// Destroys the persistent hidden HUD window on app exit.
pub fn cleanup_hud() {
    PERSISTENT_HUD.with(|cell| {
        if let Some(hud) = cell.borrow_mut().take() {
            let hwnd = hud.hwnd;
            drop(hud);
            unsafe {
                DestroyWindow(hwnd);
            }
        }
    });
}

static REGISTER_EDITOR_CLASS: Once = Once::new();
const EDITOR_CLASS_NAME: &str = "YasctCaptureEditorOverlayClass";
const TIMER_TOAST: usize = 10;
const TIMER_MINIMIZE_AFTER_SHARE: usize = 11;
const STROKE_WIDTHS: [f32; 3] = [2.0, 4.0, 7.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    InitialAreaSelect,
    DrawShape,
    MoveAnnotation,
    ResizeAnnotation,
    ResizeSelection,
    MoveSelection,
    DragFontScrollbar,
    PanViewport,
}

struct EditorState<'a> {
    hwnd: HWND,
    tray_hwnd: HWND,
    screen: &'a CapturedScreen,
    renderer: EditorRenderer<'a>,
    doc: EditorDocument,
    monitor_rect: RectF,
    ocr_available: bool,

    selecting_initial: bool,
    drag_mode: DragMode,
    drag_start_screen: PointF,
    drag_curr_screen: PointF,
    drag_start_img: PointF,
    drag_curr_img: PointF,

    move_ann_idx: Option<usize>,
    move_last_img: PointF,
    move_total_dx: f32,
    move_total_dy: f32,

    resize_ann_idx: Option<usize>,
    resize_handle: Option<ResizeHandle>,
    resize_orig_ann: Option<Annotation>,
    resize_orig_rect: RectF,
    resize_start_img: PointF,

    last_pan_screen: PointF,

    active_tool: ToolKind,
    fills: ShapeFillFlags,
    active_color: ColorRgb,
    stroke_width_idx: usize,
    fill_solid: bool,

    system_fonts: Vec<String>,
    font_idx: usize,
    font_size: f32,
    font_bold: bool,
    font_italic: bool,

    font_dropdown_open: bool,
    font_dropdown_scroll: usize,
    font_filter: String,
    hovered_font_idx: Option<usize>,
    hovered_over_dropdown: bool,

    /// Inline text currently being typed for insertion
    text_editing: Option<TextEdit>,
    char_decoder: CharDecoder,

    hovered_tool: Option<ToolButtonId>,
    hovered_action: Option<ActionButtonId>,
    hovered_style: Option<StyleButtonId>,
    hovered_handle: Option<ResizeHandle>,
    hovered_move_edge: bool,
    hovered_delete_btn: bool,
    hovered_tooltip: Option<(PointF, String)>,

    status_toast: Option<String>,
    minimized_to_taskbar: bool,
    done: bool,
}

impl<'a> EditorState<'a> {
    fn current_font_family(&self) -> &str {
        self.system_fonts
            .get(self.font_idx)
            .map(String::as_str)
            .unwrap_or("Segoe UI")
    }

    fn current_stroke_width(&self) -> f32 {
        STROKE_WIDTHS[self.stroke_width_idx.min(STROKE_WIDTHS.len() - 1)]
    }

    fn current_fill_alpha(&self) -> f32 {
        if self.fill_solid { 1.0 } else { 0.35 }
    }

    fn zoom_percent(&self) -> u32 {
        (self.doc.viewport.zoom * 100.0).round() as u32
    }

    fn selected_is_text(&self) -> bool {
        self.text_editing.is_some()
            || self
                .doc
                .selected_annotation
                .and_then(|i| self.doc.annotations.get(i))
                .map(|a| matches!(a, Annotation::Text { .. }))
                .unwrap_or(false)
    }

    fn selected_delete_btn_rect(&self) -> Option<RectF> {
        let sel_idx = self.doc.selected_annotation?;
        let ann = self.doc.annotations.get(sel_idx)?;
        let is_text = matches!(ann, Annotation::Text { .. });
        if self.active_tool == ToolKind::Select || is_text {
            Some(compute_selected_delete_button(
                ann.bounding_box(),
                self.doc.selection,
                self.doc.viewport,
            ))
        } else {
            None
        }
    }

    fn compute_current_layout(&self) -> EditorLayout {
        compute_layout(
            self.doc.selection,
            self.monitor_rect,
            self.active_tool,
            self.fills,
            self.selected_is_text(),
            self.ocr_available,
            self.zoom_percent(),
        )
    }

    fn compute_current_font_dropdown(&self, layout: &EditorLayout) -> Option<FontDropdownLayout> {
        if !self.font_dropdown_open {
            return None;
        }
        let anchor = layout.font_dropdown_btn_rect?;
        let filtered = filter_font_indices(&self.system_fonts, &self.font_filter);
        Some(compute_font_dropdown(
            anchor,
            self.monitor_rect,
            &filtered,
            self.font_dropdown_scroll,
        ))
    }

    fn sync_style_from_selected_text(&mut self) {
        let Some(idx) = self.doc.selected_annotation else {
            return;
        };
        let Some(Annotation::Text {
            font_family,
            font_size,
            bold,
            italic,
            color,
            ..
        }) = self.doc.annotations.get(idx)
        else {
            return;
        };
        self.active_color = *color;
        self.font_size = *font_size;
        self.font_bold = *bold;
        self.font_italic = *italic;
        if let Some(fi) = self
            .system_fonts
            .iter()
            .position(|f| f.eq_ignore_ascii_case(font_family))
        {
            self.font_idx = fi;
        }
    }

    fn apply_style_to_selected_text(&mut self) {
        let Some(idx) = self.doc.selected_annotation else {
            return;
        };
        let Some(prev) = self.doc.annotations.get(idx).cloned() else {
            return;
        };
        if let Annotation::Text {
            pos,
            base_width,
            base_height,
            box_width,
            box_height,
            content,
            ..
        } = &prev
        {
            let font_name = self.current_font_family().to_string();
            let (new_bw, new_bh) = measure_text_size(
                self.renderer.dwrite_factory,
                content,
                &font_name,
                self.font_size,
                self.font_bold,
                self.font_italic,
            );
            let sx = (*box_width / (*base_width).max(1.0)).max(0.1);
            let sy = (*box_height / (*base_height).max(1.0)).max(0.1);
            let next = Annotation::Text {
                pos: *pos,
                base_width: new_bw,
                base_height: new_bh,
                box_width: (new_bw * sx).max(20.0),
                box_height: (new_bh * sy).max(16.0),
                content: content.clone(),
                font_family: font_name,
                font_size: self.font_size,
                bold: self.font_bold,
                italic: self.font_italic,
                color: self.active_color,
            };
            self.doc.commit_replace(idx, prev, next);
        }
    }

    fn commit_text_if_any(&mut self) {
        if let Some(edit) = self.text_editing.take() {
            let pos = edit.pos;
            let content = edit.into_text();
            if !content.trim().is_empty() {
                let font_name = self.current_font_family().to_string();
                let (w, h) = measure_text_size(
                    self.renderer.dwrite_factory,
                    &content,
                    &font_name,
                    self.font_size,
                    self.font_bold,
                    self.font_italic,
                );
                self.doc.push_annotation(Annotation::Text {
                    pos,
                    base_width: w,
                    base_height: h,
                    box_width: w,
                    box_height: h,
                    content,
                    font_family: font_name,
                    font_size: self.font_size,
                    bold: self.font_bold,
                    italic: self.font_italic,
                    color: self.active_color,
                });
            }
        }
    }

    /// Moves the caret to `img_pt` when it falls on the text being typed.
    fn place_caret_at(&mut self, img_pt: PointF) -> bool {
        let Some(edit) = self.text_editing.as_ref() else {
            return false;
        };
        let style = TextStyle {
            font_family: self.current_font_family(),
            font_size: self.font_size,
            bold: self.font_bold,
            italic: self.font_italic,
        };
        let dwrite = &self.renderer.dwrite_factory;
        let (w, h) = measure_text_size(
            dwrite,
            edit.text(),
            style.font_family,
            style.font_size,
            style.bold,
            style.italic,
        );
        let local = PointF {
            x: img_pt.x - edit.pos.x,
            y: img_pt.y - edit.pos.y,
        };
        // Horizontal slack makes the start and end of the lines easy to hit
        let slack = self.font_size * 0.5;
        if local.x < -slack || local.x > w + slack || local.y < 0.0 || local.y > h {
            return false;
        }
        let offset = text_offset_at_point(dwrite, edit.text(), style, local);
        if let Some(edit) = self.text_editing.as_mut() {
            edit.set_caret(offset);
        }
        true
    }

    /// Handles a key press while text is being typed (characters arrive through `WM_CHAR`).
    fn handle_text_key(&mut self, vk: u16, ctrl: bool, alt: bool) {
        match vk {
            VK_ESCAPE => self.text_editing = None,
            VK_RETURN if ctrl => self.commit_text_if_any(),
            // Alt excluded: AltGr is reported as Ctrl+Alt
            0x56 if ctrl && !alt => match clipboard::read_text() {
                Ok(Some(text)) => {
                    if let Some(edit) = self.text_editing.as_mut() {
                        edit.insert(&text);
                    }
                }
                Ok(None) => self.set_toast("Não há texto na área de transferência"),
                Err(e) => self.set_toast(e),
            },
            _ => {
                let Some(edit) = self.text_editing.as_mut() else {
                    return;
                };
                match vk {
                    VK_RETURN => edit.insert("\n"),
                    VK_BACK if ctrl => edit.backspace_word(),
                    VK_BACK => edit.backspace(),
                    VK_DELETE => edit.delete(),
                    VK_LEFT if ctrl => edit.move_word_left(),
                    VK_LEFT => edit.move_left(),
                    VK_RIGHT if ctrl => edit.move_word_right(),
                    VK_RIGHT => edit.move_right(),
                    VK_UP => edit.move_up(),
                    VK_DOWN => edit.move_down(),
                    VK_HOME if ctrl => edit.move_text_start(),
                    VK_HOME => edit.move_line_start(),
                    VK_END if ctrl => edit.move_text_end(),
                    VK_END => edit.move_line_end(),
                    _ => return,
                }
            }
        }
        self.invalidate();
    }

    fn build_preview_annotation(&self) -> Option<Annotation> {
        if self.drag_mode != DragMode::DrawShape {
            return None;
        }
        let s = self.drag_start_img;
        let e = self.drag_curr_img;
        let sw = self.current_stroke_width();
        let fa = self.current_fill_alpha();
        match self.active_tool {
            ToolKind::Rect => Some(Annotation::Rect {
                rect: RectF::from_points(s, e),
                color: self.active_color,
                stroke_width: sw,
                filled: self.fills.rect,
                fill_alpha: fa,
            }),
            ToolKind::Arrow => Some(Annotation::Arrow {
                start: s,
                end: e,
                color: self.active_color,
                stroke_width: sw,
            }),
            ToolKind::Circle => Some(make_circle_annotation(
                s,
                e,
                self.active_color,
                sw,
                self.fills.circle,
                fa,
            )),
            ToolKind::Ellipse => Some(make_ellipse_annotation(
                s,
                e,
                self.active_color,
                sw,
                self.fills.ellipse,
                fa,
            )),
            ToolKind::Star => Some(Annotation::Star {
                rect: RectF::from_points(s, e),
                color: self.active_color,
                stroke_width: sw,
                filled: self.fills.star,
                fill_alpha: fa,
            }),
            ToolKind::Heart => Some(Annotation::Heart {
                rect: RectF::from_points(s, e),
                color: self.active_color,
                stroke_width: sw,
                filled: self.fills.heart,
                fill_alpha: fa,
            }),
            ToolKind::Select | ToolKind::Text => None,
        }
    }

    fn set_toast(&mut self, msg: impl Into<String>) {
        self.status_toast = Some(msg.into());
        unsafe {
            SetTimer(self.hwnd, TIMER_TOAST, 1800, None);
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    fn invalidate(&self) {
        unsafe {
            InvalidateRect(self.hwnd, null(), 0);
        }
    }

    fn minimize_to_taskbar(&mut self) {
        unsafe {
            ShowWindow(self.hwnd, SW_HIDE);
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let new_ex = (ex & !(WS_EX_TOPMOST as isize) & !(WS_EX_TOOLWINDOW as isize))
                | (WS_EX_APPWINDOW as isize);
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new_ex);
            let st = GetWindowLongPtrW(self.hwnd, GWL_STYLE);
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, st | (WS_MINIMIZEBOX as isize));
            SetWindowPos(
                self.hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
            self.minimized_to_taskbar = true;
            ShowWindow(self.hwnd, SW_SHOWMINNOACTIVE);
        }
    }

    fn handle_action(&mut self, action: ActionButtonId) {
        self.font_dropdown_open = false;
        self.hovered_font_idx = None;
        self.commit_text_if_any();
        match action {
            ActionButtonId::Undo => {
                if self.doc.undo() {
                    self.sync_style_from_selected_text();
                    self.invalidate();
                }
            }
            ActionButtonId::Redo => {
                if self.doc.redo() {
                    self.sync_style_from_selected_text();
                    self.invalidate();
                }
            }
            ActionButtonId::ClearAll => {
                if self.doc.clear_all_annotations() {
                    self.set_toast("Marcações limpas (Ctrl+Z para desfazer)");
                }
            }
            ActionButtonId::Copy => match render_final_bgra(self.screen, &self.doc) {
                Ok((bgra, w, h)) => match copy_image_to_clipboard(&bgra, w, h) {
                    Ok(()) => {
                        if !self.tray_hwnd.is_null() {
                            show_balloon(
                                self.tray_hwnd,
                                "YASCT — Copiado",
                                &format!("Captura ({w}×{h}) copiada para a área de transferência."),
                            );
                        }
                        self.done = true;
                    }
                    Err(e) => self.set_toast(e),
                },
                Err(e) => self.set_toast(e),
            },
            ActionButtonId::Save => match render_final_bgra(self.screen, &self.doc) {
                Ok((bgra, w, h)) => {
                    unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                    match save_image_with_dialog(self.tray_hwnd, &bgra, w, h) {
                        Ok(SaveDialogResult::Saved(path)) => {
                            if !self.tray_hwnd.is_null() {
                                show_balloon(
                                    self.tray_hwnd,
                                    "YASCT — Imagem salva",
                                    &format!("Salvo em: {}", path.display()),
                                );
                            }
                            self.done = true;
                        }
                        Ok(SaveDialogResult::Cancelled) => {
                            unsafe {
                                ShowWindow(self.hwnd, SW_SHOW);
                                SetForegroundWindow(self.hwnd);
                            }
                            self.invalidate();
                        }
                        Ok(SaveDialogResult::Failed {
                            toast_message,
                            opened_defender_settings,
                        }) => {
                            if opened_defender_settings {
                                self.minimize_to_taskbar();
                            } else {
                                unsafe {
                                    ShowWindow(self.hwnd, SW_SHOW);
                                    SetForegroundWindow(self.hwnd);
                                }
                                self.set_toast(toast_message);
                            }
                        }
                        Err(e) => {
                            unsafe {
                                ShowWindow(self.hwnd, SW_SHOW);
                                SetForegroundWindow(self.hwnd);
                            }
                            self.set_toast(e);
                        }
                    }
                }
                Err(e) => self.set_toast(e),
            },
            ActionButtonId::Share => match render_final_bgra(self.screen, &self.doc) {
                Ok((bgra, w, h)) => match share_image_native(self.hwnd, &bgra, w, h) {
                    Ok(()) => {
                        // Minimize overlay to taskbar shortly after Share Sheet opens
                        // so the user can see the target app receiving the image!
                        unsafe {
                            SetTimer(self.hwnd, TIMER_MINIMIZE_AFTER_SHARE, 180, None);
                        }
                    }
                    Err(e) => self.set_toast(e),
                },
                Err(e) => self.set_toast(e),
            },
            ActionButtonId::Minimize => {
                self.minimize_to_taskbar();
            }
            ActionButtonId::Close => {
                self.done = true;
            }
        }
    }

    fn handle_tool_button(&mut self, btn: ToolButtonId) {
        self.font_dropdown_open = false;
        self.hovered_font_idx = None;
        self.commit_text_if_any();
        match btn {
            ToolButtonId::Tool(t) => {
                if self.active_tool == t {
                    match t {
                        ToolKind::Rect => self.fills.rect = !self.fills.rect,
                        ToolKind::Circle => self.fills.circle = !self.fills.circle,
                        ToolKind::Ellipse => self.fills.ellipse = !self.fills.ellipse,
                        ToolKind::Star => self.fills.star = !self.fills.star,
                        ToolKind::Heart => self.fills.heart = !self.fills.heart,
                        _ => {}
                    }
                } else {
                    self.active_tool = t;
                    if t != ToolKind::Select && t != ToolKind::Text {
                        self.doc.selected_annotation = None;
                    }
                }
                self.invalidate();
            }
            ToolButtonId::QrCode => match render_final_bgra(self.screen, &self.doc) {
                Ok((bgra, w, h)) => {
                    unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                    let found = qr::process_bgra_image(self.tray_hwnd, &bgra, w, h);
                    if found {
                        self.done = true;
                    } else {
                        unsafe {
                            ShowWindow(self.hwnd, SW_SHOW);
                            SetForegroundWindow(self.hwnd);
                        }
                        self.invalidate();
                    }
                }
                Err(e) => self.set_toast(e),
            },
            ToolButtonId::Ocr => {
                if !self.ocr_available {
                    return;
                }
                match render_final_bgra(self.screen, &self.doc) {
                    Ok((bgra, w, h)) => {
                        unsafe { ShowWindow(self.hwnd, SW_HIDE) };
                        ocr::process_ocr_bgra(&bgra, w, h);
                        unsafe {
                            ShowWindow(self.hwnd, SW_SHOW);
                            SetForegroundWindow(self.hwnd);
                        }
                        self.invalidate();
                    }
                    Err(e) => self.set_toast(e),
                }
            }
        }
    }

    fn handle_style_button(&mut self, btn: StyleButtonId) {
        match btn {
            StyleButtonId::FontDropdown => {
                self.font_dropdown_open = !self.font_dropdown_open;
                self.hovered_font_idx = None;
                self.hovered_over_dropdown = false;
                if self.font_dropdown_open {
                    self.font_filter.clear();
                    self.font_dropdown_scroll = self.font_idx.saturating_sub(3);
                }
                self.invalidate();
                return;
            }
            _ => {
                self.font_dropdown_open = false;
                self.hovered_font_idx = None;
            }
        }

        match btn {
            StyleButtonId::ColorSwatch(idx) => {
                if let Some(&c) = PRESET_COLORS.get(idx) {
                    self.active_color = c;
                    self.apply_style_to_selected_text();
                }
            }
            StyleButtonId::CustomColor => {
                let init = (
                    self.active_color.r,
                    self.active_color.g,
                    self.active_color.b,
                );
                if let Some((r, g, b)) = pick_color_dialog(self.hwnd, init) {
                    self.active_color = ColorRgb::new(r, g, b);
                    self.apply_style_to_selected_text();
                }
            }
            StyleButtonId::StrokeWidth(idx) => {
                self.stroke_width_idx = idx.min(STROKE_WIDTHS.len() - 1);
            }
            StyleButtonId::FillOpacityToggle => {
                self.fill_solid = !self.fill_solid;
            }
            StyleButtonId::FontSizeDown => {
                self.font_size = (self.font_size - 2.0).clamp(10.0, 96.0);
                self.apply_style_to_selected_text();
            }
            StyleButtonId::FontSizeUp => {
                self.font_size = (self.font_size + 2.0).clamp(10.0, 96.0);
                self.apply_style_to_selected_text();
            }
            StyleButtonId::BoldToggle => {
                self.font_bold = !self.font_bold;
                self.apply_style_to_selected_text();
            }
            StyleButtonId::ItalicToggle => {
                self.font_italic = !self.font_italic;
                self.apply_style_to_selected_text();
            }
            StyleButtonId::FontDropdown => {}
        }
        self.invalidate();
    }

    fn hit_test_active_handles(&self, screen_pt: PointF) -> Option<(BorderHit, RectF, usize)> {
        let img_pt = self
            .doc
            .viewport
            .screen_to_image(screen_pt, self.doc.selection);
        let tol = (8.0 / self.doc.viewport.zoom).clamp(5.0, 18.0);

        if let Some(sel_idx) = self.doc.selected_annotation
            && let Some(ann) = self.doc.annotations.get(sel_idx)
        {
            let is_text = matches!(ann, Annotation::Text { .. });
            if self.active_tool == ToolKind::Select || is_text {
                let bb = ann.bounding_box();
                if let Some(hit) = ResizeHandle::hit_test_border(bb, img_pt, tol) {
                    return Some((hit, bb, sel_idx));
                }
            }
        }
        None
    }

    fn update_hover(&mut self, pt: PointF) {
        if self.selecting_initial {
            return;
        }
        let layout = self.compute_current_layout();
        self.hovered_tool = None;
        self.hovered_action = None;
        self.hovered_style = None;
        self.hovered_tooltip = None;
        self.hovered_handle = None;
        self.hovered_move_edge = false;
        self.hovered_delete_btn = false;
        self.hovered_over_dropdown = false;

        // Font dropdown hover (triggers live font preview on text!)
        if let Some(dd) = self.compute_current_font_dropdown(&layout)
            && dd.panel.contains(pt.x, pt.y)
        {
            self.hovered_over_dropdown = true;
            self.hovered_font_idx = dd
                .rows
                .iter()
                .find(|(_, r)| r.contains(pt.x, pt.y))
                .map(|(idx, _)| *idx);
            return;
        }
        self.hovered_font_idx = None;

        for b in &layout.tool_buttons {
            if b.rect.contains(pt.x, pt.y) {
                self.hovered_tool = Some(b.id);
                self.hovered_tooltip = Some((pt, b.tooltip.clone()));
                return;
            }
        }
        for b in &layout.action_buttons {
            if b.rect.contains(pt.x, pt.y) {
                self.hovered_action = Some(b.id);
                self.hovered_tooltip = Some((pt, b.tooltip.clone()));
                return;
            }
        }
        for b in &layout.style_buttons {
            if b.rect.contains(pt.x, pt.y) {
                self.hovered_style = Some(b.id);
                self.hovered_tooltip = Some((pt, b.tooltip.clone()));
                return;
            }
        }

        if let Some(del_r) = self.selected_delete_btn_rect()
            && del_r.contains(pt.x, pt.y)
        {
            self.hovered_delete_btn = true;
            self.hovered_tooltip = Some((pt, "Remover esta marcação (Del)".into()));
            return;
        }
        if let Some((hit, _, _)) = self.hit_test_active_handles(pt) {
            match hit {
                BorderHit::Resize(h) => self.hovered_handle = Some(h),
                BorderHit::Move => self.hovered_move_edge = true,
            }
        } else if let Some(hit) = ResizeHandle::hit_test_border(self.doc.selection, pt, 8.0) {
            match hit {
                BorderHit::Resize(h) => self.hovered_handle = Some(h),
                BorderHit::Move => self.hovered_move_edge = true,
            }
        }
    }

    fn is_over_ui(&self, pt: PointF) -> bool {
        if self.selecting_initial {
            return false;
        }
        let layout = self.compute_current_layout();
        if let Some(dd) = self.compute_current_font_dropdown(&layout)
            && dd.panel.contains(pt.x, pt.y)
        {
            return true;
        }
        if layout.tools_panel.contains(pt.x, pt.y) || layout.actions_panel.contains(pt.x, pt.y) {
            return true;
        }
        if let Some(sp) = layout.style_panel
            && sp.contains(pt.x, pt.y)
        {
            return true;
        }
        false
    }
}

pub fn run_capture_session(tray_hwnd: HWND, screen: &CapturedScreen, mode: CaptureMode) {
    // Take pre-warmed PersistentHud (or create it on-demand if not yet initialized)
    let mut hud = match PERSISTENT_HUD.with(|cell| cell.borrow_mut().take()) {
        Some(h) => h,
        None => {
            let hwnd = unsafe { create_hud_window() };
            if hwnd.is_null() {
                return;
            }
            match PersistentHud::new(hwnd) {
                Ok(h) => h,
                Err(e) => {
                    unsafe { DestroyWindow(hwnd) };
                    show_modern_dialog(
                        DialogKind::Warning,
                        "YASCT — Erro gráfico",
                        "Não foi possível iniciar o editor Direct2D",
                        &e,
                        None,
                        None,
                    );
                    return;
                }
            }
        }
    };

    let hwnd = hud.hwnd;
    unsafe {
        // Restore topmost toolwindow style and resize hidden HUD to virtual desktop bounds
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (WS_EX_TOPMOST | WS_EX_TOOLWINDOW) as isize,
        );
        SetWindowLongPtrW(hwnd, GWL_STYLE, WS_POPUP as isize);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            screen.virtual_x,
            screen.virtual_y,
            screen.width,
            screen.height,
            SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }

    let renderer = match EditorRenderer::from_hud(&mut hud, screen) {
        Ok(r) => r,
        Err(e) => {
            hud.shrink_to_idle();
            PERSISTENT_HUD.with(|cell| *cell.borrow_mut() = Some(hud));
            show_modern_dialog(
                DialogKind::Warning,
                "YASCT — Erro gráfico",
                "Não foi possível preparar o editor Direct2D",
                &e,
                None,
                None,
            );
            return;
        }
    };

    unsafe {
        let monitor_rect = RectF {
            left: screen.active_monitor_local.left as f32,
            top: screen.active_monitor_local.top as f32,
            right: screen.active_monitor_local.right as f32,
            bottom: screen.active_monitor_local.bottom as f32,
        };

        let initial_sel = match mode {
            CaptureMode::FullScreen => monitor_rect,
            CaptureMode::AreaSelection => RectF {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
        };

        let system_fonts = enumerate_system_fonts();
        let default_font_idx = system_fonts
            .iter()
            .position(|f| f.eq_ignore_ascii_case("Segoe UI"))
            .unwrap_or(0);

        let state = Box::into_raw(Box::new(EditorState {
            hwnd,
            tray_hwnd,
            screen,
            renderer,
            doc: EditorDocument::new(screen.width as f32, screen.height as f32, initial_sel),
            monitor_rect,
            ocr_available: ocr::is_available(),
            selecting_initial: mode == CaptureMode::AreaSelection,
            drag_mode: DragMode::None,
            drag_start_screen: PointF { x: 0.0, y: 0.0 },
            drag_curr_screen: PointF { x: 0.0, y: 0.0 },
            drag_start_img: PointF { x: 0.0, y: 0.0 },
            drag_curr_img: PointF { x: 0.0, y: 0.0 },
            move_ann_idx: None,
            move_last_img: PointF { x: 0.0, y: 0.0 },
            move_total_dx: 0.0,
            move_total_dy: 0.0,
            resize_ann_idx: None,
            resize_handle: None,
            resize_orig_ann: None,
            resize_orig_rect: RectF {
                left: 0.0,
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
            },
            resize_start_img: PointF { x: 0.0, y: 0.0 },
            last_pan_screen: PointF { x: 0.0, y: 0.0 },
            active_tool: ToolKind::Rect,
            fills: ShapeFillFlags {
                rect: false,
                circle: false,
                ellipse: false,
                star: false,
                heart: false,
            },
            active_color: PRESET_COLORS[0],
            stroke_width_idx: 0,
            fill_solid: true,
            system_fonts,
            font_idx: default_font_idx,
            font_size: 22.0,
            font_bold: false,
            font_italic: false,
            font_dropdown_open: false,
            font_dropdown_scroll: 0,
            font_filter: String::new(),
            hovered_font_idx: None,
            hovered_over_dropdown: false,
            text_editing: None,
            char_decoder: CharDecoder::default(),
            hovered_tool: None,
            hovered_action: None,
            hovered_style: None,
            hovered_handle: None,
            hovered_move_edge: false,
            hovered_delete_btn: false,
            hovered_tooltip: None,
            status_toast: None,
            minimized_to_taskbar: false,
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

        KillTimer(hwnd, TIMER_TOAST);
        KillTimer(hwnd, TIMER_MINIMIZE_AFTER_SHARE);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        ShowWindow(hwnd, SW_HIDE);

        while PeekMessageW(&mut msg, hwnd, 0, 0, PM_NOREMOVE) != 0 {
            if GetMessageW(&mut msg, hwnd, 0, 0) <= 0 {
                break;
            }
        }

        // Drop state (and its screen_bitmap) BEFORE shrinking HUD swapchain to 1x1 px!
        drop(Box::from_raw(state));

        // Shrink GPU backbuffer to 1x1 px to free fullscreen VRAM while staying pre-warmed
        SetWindowPos(hwnd, HWND_NOTOPMOST, 0, 0, 1, 1, SWP_NOACTIVATE);
    }

    hud.shrink_to_idle();
    PERSISTENT_HUD.with(|cell| *cell.borrow_mut() = Some(hud));
}

fn lparam_pt(lparam: LPARAM) -> PointF {
    let x = (lparam & 0xFFFF) as i16 as f32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
    PointF { x, y }
}

unsafe fn is_key_down(vk: u16) -> bool {
    (unsafe { GetKeyState(vk as i32) } as u16 & 0x8000) != 0
}

fn cursor_for_handle(h: ResizeHandle) -> *const u16 {
    match h {
        ResizeHandle::Left | ResizeHandle::Right => IDC_SIZEWE,
        ResizeHandle::Top | ResizeHandle::Bottom => IDC_SIZENS,
        ResizeHandle::TopLeft | ResizeHandle::BottomRight => IDC_SIZENWSE,
        ResizeHandle::TopRight | ResizeHandle::BottomLeft => IDC_SIZENESW,
    }
}

unsafe extern "system" fn editor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EditorState<'static>;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *ptr;

        match msg {
            WM_ERASEBKGND => 1,
            WM_TIMER => {
                if wparam == TIMER_TOAST {
                    KillTimer(hwnd, TIMER_TOAST);
                    state.status_toast = None;
                    state.invalidate();
                } else if wparam == TIMER_MINIMIZE_AFTER_SHARE {
                    KillTimer(hwnd, TIMER_MINIMIZE_AFTER_SHARE);
                    state.minimize_to_taskbar();
                }
                0
            }
            WM_SIZE => {
                if state.minimized_to_taskbar && wparam == SIZE_RESTORED as usize {
                    // User clicked the taskbar button to resume editing -> hide taskbar button
                    // and restore topmost fullscreen overlay seamlessly!
                    state.minimized_to_taskbar = false;
                    ShowWindow(hwnd, SW_HIDE);
                    let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                    let orig_ex = (ex & !(WS_EX_APPWINDOW as isize))
                        | (WS_EX_TOPMOST as isize)
                        | (WS_EX_TOOLWINDOW as isize);
                    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, orig_ex);
                    SetWindowLongPtrW(hwnd, GWL_STYLE, WS_POPUP as isize);
                    SetWindowPos(
                        hwnd,
                        HWND_TOPMOST,
                        state.screen.virtual_x,
                        state.screen.virtual_y,
                        state.screen.width,
                        state.screen.height,
                        SWP_SHOWWINDOW | SWP_FRAMECHANGED,
                    );
                    SetForegroundWindow(hwnd);
                    state.invalidate();
                }
                0
            }
            WM_SETCURSOR => {
                let cursor_id = if state.selecting_initial {
                    IDC_CROSS
                } else if state.drag_mode == DragMode::DragFontScrollbar {
                    IDC_HAND
                } else if state.hovered_over_dropdown {
                    if state.hovered_font_idx.is_some() {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    }
                } else if let Some(h) = state.resize_handle.or(state.hovered_handle) {
                    cursor_for_handle(h)
                } else if state.drag_mode == DragMode::MoveAnnotation
                    || state.drag_mode == DragMode::MoveSelection
                    || state.hovered_move_edge
                {
                    IDC_SIZEALL
                } else if state.hovered_delete_btn
                    || state.hovered_tool.is_some()
                    || state.hovered_action.is_some()
                    || state.hovered_style.is_some()
                {
                    IDC_HAND
                } else if state.active_tool == ToolKind::Select {
                    IDC_ARROW
                } else if state.active_tool == ToolKind::Text {
                    IDC_IBEAM
                } else {
                    IDC_CROSS
                };
                SetCursor(LoadCursorW(null_mut(), cursor_id));
                1
            }
            WM_LBUTTONDOWN => {
                let p = lparam_pt(lparam);
                if state.selecting_initial {
                    state.drag_mode = DragMode::InitialAreaSelect;
                    state.drag_start_screen = p;
                    state.drag_curr_screen = p;
                    SetCapture(hwnd);
                    state.invalidate();
                    return 0;
                }

                let layout = state.compute_current_layout();

                // 1. Check Font Dropdown clicks (scrollbar track/thumb + font rows + search box)
                if let Some(dd) = state.compute_current_font_dropdown(&layout) {
                    if dd.panel.contains(p.x, p.y) {
                        if let Some(track) = dd.scrollbar_track
                            && track.contains(p.x, p.y)
                        {
                            state.font_dropdown_scroll = dd.scroll_offset_for_y(p.y);
                            state.drag_mode = DragMode::DragFontScrollbar;
                            SetCapture(hwnd);
                            state.invalidate();
                            return 0;
                        }
                        if let Some((idx, _)) = dd.rows.iter().find(|(_, r)| r.contains(p.x, p.y)) {
                            state.font_idx = *idx;
                            state.font_dropdown_open = false;
                            state.hovered_font_idx = None;
                            state.hovered_over_dropdown = false;
                            state.apply_style_to_selected_text();
                            state.invalidate();
                        }
                        return 0;
                    } else if layout
                        .font_dropdown_btn_rect
                        .map(|r| !r.contains(p.x, p.y))
                        .unwrap_or(true)
                    {
                        state.font_dropdown_open = false;
                        state.hovered_font_idx = None;
                        state.hovered_over_dropdown = false;
                        state.invalidate();
                    }
                }

                // 2. Check UI panel clicks
                for b in &layout.tool_buttons {
                    if b.rect.contains(p.x, p.y) {
                        state.handle_tool_button(b.id);
                        return 0;
                    }
                }
                for b in &layout.action_buttons {
                    if b.rect.contains(p.x, p.y) {
                        state.handle_action(b.id);
                        return 0;
                    }
                }
                for b in &layout.style_buttons {
                    if b.rect.contains(p.x, p.y) {
                        state.handle_style_button(b.id);
                        return 0;
                    }
                }
                if state.is_over_ui(p) {
                    return 0;
                }

                // 3. Space + left drag => Pan viewport
                if is_key_down(VK_SPACE) {
                    state.drag_mode = DragMode::PanViewport;
                    state.last_pan_screen = p;
                    SetCapture(hwnd);
                    return 0;
                }

                // 3.5. Check small circular delete button on currently selected annotation
                if let Some(del_r) = state.selected_delete_btn_rect()
                    && del_r.contains(p.x, p.y)
                {
                    state.doc.remove_selected();
                    state.hovered_delete_btn = false;
                    state.hovered_tooltip = None;
                    state.invalidate();
                    return 0;
                }

                // 4. Check handles (resize) & border edges (move) on selected annotation first,
                // then on the selection area borders!
                if let Some((hit, orig_rect, idx)) = state.hit_test_active_handles(p) {
                    let img_pt = state.doc.viewport.screen_to_image(p, state.doc.selection);
                    match hit {
                        BorderHit::Resize(handle) => {
                            state.resize_handle = Some(handle);
                            state.resize_orig_rect = orig_rect;
                            state.resize_start_img = img_pt;
                            state.resize_ann_idx = Some(idx);
                            state.resize_orig_ann = state.doc.annotations.get(idx).cloned();
                            state.drag_mode = DragMode::ResizeAnnotation;
                        }
                        BorderHit::Move => {
                            state.move_ann_idx = Some(idx);
                            state.move_last_img = img_pt;
                            state.move_total_dx = 0.0;
                            state.move_total_dy = 0.0;
                            state.drag_mode = DragMode::MoveAnnotation;
                        }
                    }
                    SetCapture(hwnd);
                    state.invalidate();
                    return 0;
                }
                if let Some(hit) = ResizeHandle::hit_test_border(state.doc.selection, p, 8.0) {
                    state.commit_text_if_any();
                    state.resize_orig_rect = state.doc.selection;
                    state.drag_start_screen = p;
                    match hit {
                        BorderHit::Resize(handle) => {
                            state.resize_handle = Some(handle);
                            state.drag_mode = DragMode::ResizeSelection;
                        }
                        BorderHit::Move => {
                            state.resize_handle = None;
                            state.drag_mode = DragMode::MoveSelection;
                        }
                    }
                    SetCapture(hwnd);
                    state.invalidate();
                    return 0;
                }

                // 5. Click inside selection viewport
                if state.doc.selection.contains(p.x, p.y) {
                    let img_pt = state.doc.viewport.screen_to_image(p, state.doc.selection);
                    let tol = (8.0 / state.doc.viewport.zoom).clamp(4.0, 20.0);

                    if state.active_tool == ToolKind::Select {
                        state.commit_text_if_any();
                        if let Some(idx) = state.doc.hit_test_topmost(img_pt, tol) {
                            state.doc.selected_annotation = Some(idx);
                            state.sync_style_from_selected_text();
                            state.move_ann_idx = Some(idx);
                            state.move_last_img = img_pt;
                            state.move_total_dx = 0.0;
                            state.move_total_dy = 0.0;
                            state.drag_mode = DragMode::MoveAnnotation;
                            SetCapture(hwnd);
                        } else {
                            state.doc.selected_annotation = None;
                        }
                        state.invalidate();
                        return 0;
                    }

                    if state.active_tool == ToolKind::Text {
                        if state.place_caret_at(img_pt) {
                            state.invalidate();
                            return 0;
                        }
                        state.commit_text_if_any();
                        state.doc.selected_annotation = None;
                        state.text_editing = Some(TextEdit::new(img_pt));
                        state.invalidate();
                        return 0;
                    }

                    state.commit_text_if_any();
                    state.doc.selected_annotation = None;
                    state.drag_start_screen = p;
                    state.drag_curr_screen = p;
                    state.drag_start_img = img_pt;
                    state.drag_curr_img = img_pt;
                    state.drag_mode = DragMode::DrawShape;
                    SetCapture(hwnd);
                    state.invalidate();
                } else {
                    state.commit_text_if_any();
                    state.doc.selected_annotation = None;
                    state.invalidate();
                }
                0
            }
            WM_MBUTTONDOWN => {
                if !state.selecting_initial {
                    state.drag_mode = DragMode::PanViewport;
                    state.last_pan_screen = lparam_pt(lparam);
                    SetCapture(hwnd);
                }
                0
            }
            WM_MBUTTONUP => {
                if state.drag_mode == DragMode::PanViewport {
                    state.drag_mode = DragMode::None;
                    ReleaseCapture();
                }
                0
            }
            WM_MOUSEMOVE => {
                let p = lparam_pt(lparam);
                match state.drag_mode {
                    DragMode::InitialAreaSelect => {
                        state.drag_curr_screen = p;
                        state.invalidate();
                    }
                    DragMode::DrawShape => {
                        state.drag_curr_screen = p;
                        state.drag_curr_img =
                            state.doc.viewport.screen_to_image(p, state.doc.selection);
                        state.invalidate();
                    }
                    DragMode::ResizeSelection => {
                        let dx = p.x - state.drag_start_screen.x;
                        let dy = p.y - state.drag_start_screen.y;
                        let keep_aspect = is_key_down(VK_SHIFT);
                        if let Some(handle) = state.resize_handle {
                            let new_sel = handle
                                .apply_to_rect(
                                    state.resize_orig_rect,
                                    dx,
                                    dy,
                                    24.0,
                                    24.0,
                                    keep_aspect,
                                )
                                .clamp_to(state.doc.screen_bounds);
                            if new_sel.width() >= 24.0 && new_sel.height() >= 24.0 {
                                state.doc.selection = new_sel;
                                state.doc.viewport.reset();
                                state.invalidate();
                            }
                        }
                    }
                    DragMode::MoveSelection => {
                        let orig = state.resize_orig_rect;
                        let w = orig.width();
                        let h = orig.height();
                        let bounds = state.doc.screen_bounds;
                        let max_l = (bounds.right - w).max(bounds.left);
                        let max_t = (bounds.bottom - h).max(bounds.top);
                        let new_l = (orig.left + (p.x - state.drag_start_screen.x))
                            .clamp(bounds.left, max_l);
                        let new_t =
                            (orig.top + (p.y - state.drag_start_screen.y)).clamp(bounds.top, max_t);
                        state.doc.selection = RectF {
                            left: new_l,
                            top: new_t,
                            right: new_l + w,
                            bottom: new_t + h,
                        };
                        state.doc.viewport.reset();
                        state.invalidate();
                    }
                    DragMode::MoveAnnotation => {
                        let img_pt = state.doc.viewport.screen_to_image(p, state.doc.selection);
                        let dx = img_pt.x - state.move_last_img.x;
                        let dy = img_pt.y - state.move_last_img.y;
                        state.move_last_img = img_pt;
                        if let Some(idx) = state.move_ann_idx
                            && let Some(ann) = state.doc.annotations.get_mut(idx)
                        {
                            ann.translate(dx, dy);
                            state.move_total_dx += dx;
                            state.move_total_dy += dy;
                            state.invalidate();
                        }
                    }
                    DragMode::ResizeAnnotation => {
                        let img_pt = state.doc.viewport.screen_to_image(p, state.doc.selection);
                        let dx = img_pt.x - state.resize_start_img.x;
                        let dy = img_pt.y - state.resize_start_img.y;
                        let keep_aspect = is_key_down(VK_SHIFT);
                        if let (Some(idx), Some(handle), Some(orig)) = (
                            state.resize_ann_idx,
                            state.resize_handle,
                            state.resize_orig_ann.as_ref(),
                        ) {
                            let new_rect = handle.apply_to_rect(
                                state.resize_orig_rect,
                                dx,
                                dy,
                                16.0,
                                16.0,
                                keep_aspect,
                            );
                            if let Some(ann) = state.doc.annotations.get_mut(idx) {
                                ann.resize_from(orig, new_rect);
                                state.invalidate();
                            }
                        }
                    }
                    DragMode::DragFontScrollbar => {
                        let layout = state.compute_current_layout();
                        if let Some(dd) = state.compute_current_font_dropdown(&layout) {
                            state.font_dropdown_scroll = dd.scroll_offset_for_y(p.y);
                            state.invalidate();
                        }
                    }
                    DragMode::PanViewport => {
                        let dx = p.x - state.last_pan_screen.x;
                        let dy = p.y - state.last_pan_screen.y;
                        state.last_pan_screen = p;
                        state
                            .doc
                            .viewport
                            .pan_by_screen_delta(dx, dy, state.doc.selection);
                        state.invalidate();
                    }
                    DragMode::None => {
                        let prev_tip = state.hovered_tooltip.clone();
                        let prev_t = state.hovered_tool;
                        let prev_a = state.hovered_action;
                        let prev_s = state.hovered_style;
                        let prev_f = state.hovered_font_idx;
                        let prev_h = state.hovered_handle;
                        let prev_me = state.hovered_move_edge;
                        let prev_del = state.hovered_delete_btn;
                        state.update_hover(p);
                        if prev_t != state.hovered_tool
                            || prev_a != state.hovered_action
                            || prev_s != state.hovered_style
                            || prev_f != state.hovered_font_idx
                            || prev_h != state.hovered_handle
                            || prev_me != state.hovered_move_edge
                            || prev_del != state.hovered_delete_btn
                            || prev_tip.as_ref().map(|t| &t.1)
                                != state.hovered_tooltip.as_ref().map(|t| &t.1)
                        {
                            state.invalidate();
                        }
                    }
                }
                0
            }
            WM_LBUTTONUP => {
                let p = lparam_pt(lparam);
                match state.drag_mode {
                    DragMode::InitialAreaSelect => {
                        state.drag_curr_screen = p;
                        state.drag_mode = DragMode::None;
                        ReleaseCapture();
                        let r = RectF::from_points(state.drag_start_screen, state.drag_curr_screen)
                            .clamp_to(state.doc.screen_bounds);
                        if r.width() >= 12.0 && r.height() >= 12.0 {
                            state.doc.selection = r;
                            state.selecting_initial = false;
                            state.invalidate();
                        } else {
                            state.done = true;
                        }
                    }
                    DragMode::DrawShape => {
                        state.drag_curr_img =
                            state.doc.viewport.screen_to_image(p, state.doc.selection);
                        if let Some(ann) = state.build_preview_annotation() {
                            let dx = (state.drag_curr_img.x - state.drag_start_img.x).abs();
                            let dy = (state.drag_curr_img.y - state.drag_start_img.y).abs();
                            if dx >= 3.0 || dy >= 3.0 {
                                state.doc.push_annotation(ann);
                            }
                        }
                        state.drag_mode = DragMode::None;
                        ReleaseCapture();
                        state.invalidate();
                    }
                    DragMode::MoveAnnotation => {
                        if let Some(idx) = state.move_ann_idx.take() {
                            state
                                .doc
                                .commit_move(idx, state.move_total_dx, state.move_total_dy);
                        }
                        state.drag_mode = DragMode::None;
                        ReleaseCapture();
                        state.invalidate();
                    }
                    DragMode::ResizeAnnotation => {
                        if let (Some(idx), Some(prev)) =
                            (state.resize_ann_idx.take(), state.resize_orig_ann.take())
                            && let Some(next) = state.doc.annotations.get(idx).cloned()
                        {
                            state.doc.commit_replace(idx, prev, next);
                        }
                        state.resize_handle = None;
                        state.drag_mode = DragMode::None;
                        ReleaseCapture();
                        state.invalidate();
                    }
                    DragMode::DragFontScrollbar => {
                        state.drag_mode = DragMode::None;
                        ReleaseCapture();
                        state.invalidate();
                    }
                    DragMode::ResizeSelection | DragMode::MoveSelection => {
                        let next_sel = state.doc.selection;
                        let prev_sel = state.resize_orig_rect;
                        state.doc.commit_selection_resize(prev_sel, next_sel);
                        state.resize_handle = None;
                        state.drag_mode = DragMode::None;
                        ReleaseCapture();
                        state.invalidate();
                    }
                    DragMode::PanViewport => {
                        state.drag_mode = DragMode::None;
                        ReleaseCapture();
                    }
                    DragMode::None => {}
                }
                0
            }
            WM_RBUTTONUP => {
                if state.selecting_initial {
                    if state.drag_mode != DragMode::None {
                        ReleaseCapture();
                    }
                    state.done = true;
                } else if state.font_dropdown_open {
                    state.font_dropdown_open = false;
                    state.hovered_font_idx = None;
                    state.invalidate();
                } else if state.text_editing.is_some() {
                    state.text_editing = None;
                    state.invalidate();
                }
                0
            }
            WM_MOUSEWHEEL => {
                if !state.selecting_initial {
                    let delta = ((wparam >> 16) as i16) as f32;
                    let screen_pt = PointF {
                        x: ((lparam & 0xFFFF) as i16 as i32 - state.screen.virtual_x) as f32,
                        y: (((lparam >> 16) & 0xFFFF) as i16 as i32 - state.screen.virtual_y)
                            as f32,
                    };

                    // Scroll the Font Dropdown list when open and cursor is over it!
                    let layout = state.compute_current_layout();
                    if let Some(dd) = state.compute_current_font_dropdown(&layout)
                        && dd.panel.contains(screen_pt.x, screen_pt.y)
                    {
                        let max_scroll = dd.total_filtered.saturating_sub(dd.visible_count);
                        if delta > 0.0 {
                            state.font_dropdown_scroll =
                                state.font_dropdown_scroll.saturating_sub(3);
                        } else {
                            state.font_dropdown_scroll =
                                (state.font_dropdown_scroll + 3).min(max_scroll);
                        }
                        state.update_hover(screen_pt);
                        state.invalidate();
                        return 0;
                    }

                    let target = if state.doc.selection.contains(screen_pt.x, screen_pt.y) {
                        screen_pt
                    } else {
                        PointF {
                            x: (state.doc.selection.left + state.doc.selection.right) * 0.5,
                            y: (state.doc.selection.top + state.doc.selection.bottom) * 0.5,
                        }
                    };
                    let factor = if delta > 0.0 { 1.18 } else { 1.0 / 1.18 };
                    state
                        .doc
                        .viewport
                        .zoom_at(target, state.doc.selection, factor);
                    state.invalidate();
                }
                0
            }
            WM_CHAR => {
                let Some(c) = state.char_decoder.push(wparam as u16) else {
                    return 0;
                };
                if state.font_dropdown_open {
                    state.font_filter.push(c);
                    state.font_dropdown_scroll = 0;
                    state.hovered_font_idx = None;
                    state.invalidate();
                } else if let Some(edit) = state.text_editing.as_mut() {
                    edit.insert(c.encode_utf8(&mut [0; 4]));
                    state.invalidate();
                }
                0
            }
            WM_KEYDOWN => {
                let vk = wparam as u16;
                let ctrl = is_key_down(VK_CONTROL);

                if state.font_dropdown_open {
                    if vk == VK_BACK {
                        state.font_filter.pop();
                        state.font_dropdown_scroll = 0;
                        state.hovered_font_idx = None;
                        state.invalidate();
                        return 0;
                    } else if vk == VK_RETURN {
                        let filtered = filter_font_indices(&state.system_fonts, &state.font_filter);
                        if let Some(idx) =
                            state.hovered_font_idx.or_else(|| filtered.first().copied())
                        {
                            state.font_idx = idx;
                            state.apply_style_to_selected_text();
                        }
                        state.font_dropdown_open = false;
                        state.hovered_font_idx = None;
                        state.hovered_over_dropdown = false;
                        state.invalidate();
                        return 0;
                    } else if vk == VK_ESCAPE {
                        if !state.font_filter.is_empty() {
                            state.font_filter.clear();
                            state.font_dropdown_scroll = 0;
                        } else {
                            state.font_dropdown_open = false;
                            state.hovered_font_idx = None;
                            state.hovered_over_dropdown = false;
                        }
                        state.invalidate();
                        return 0;
                    }
                    return 0;
                }

                if state.text_editing.is_some() {
                    state.handle_text_key(vk, ctrl, is_key_down(VK_MENU));
                    return 0;
                }

                if vk == VK_ESCAPE {
                    if state.font_dropdown_open {
                        state.font_dropdown_open = false;
                        state.hovered_font_idx = None;
                        state.invalidate();
                    } else if state.drag_mode != DragMode::None {
                        ReleaseCapture();
                        state.drag_mode = DragMode::None;
                        state.invalidate();
                    } else {
                        state.done = true;
                    }
                } else if !state.selecting_initial && ctrl {
                    match vk {
                        0x43 => state.handle_action(ActionButtonId::Copy),
                        0x53 => state.handle_action(ActionButtonId::Save),
                        0x5A => state.handle_action(ActionButtonId::Undo),
                        0x59 => state.handle_action(ActionButtonId::Redo),
                        0x30 => {
                            state.doc.viewport.reset();
                            state.invalidate();
                        }
                        _ => {}
                    }
                } else if !state.selecting_initial {
                    if vk == VK_DELETE || vk == VK_BACK {
                        if state.doc.remove_selected() {
                            state.invalidate();
                        }
                    } else if vk == VK_OEM_PLUS {
                        let center = PointF {
                            x: (state.doc.selection.left + state.doc.selection.right) * 0.5,
                            y: (state.doc.selection.top + state.doc.selection.bottom) * 0.5,
                        };
                        state
                            .doc
                            .viewport
                            .zoom_at(center, state.doc.selection, 1.25);
                        state.invalidate();
                    } else if vk == VK_OEM_MINUS {
                        let center = PointF {
                            x: (state.doc.selection.left + state.doc.selection.right) * 0.5,
                            y: (state.doc.selection.top + state.doc.selection.bottom) * 0.5,
                        };
                        state
                            .doc
                            .viewport
                            .zoom_at(center, state.doc.selection, 1.0 / 1.25);
                        state.invalidate();
                    }
                }
                0
            }
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                BeginPaint(hwnd, &mut ps);

                let layout = if state.selecting_initial {
                    None
                } else {
                    Some(state.compute_current_layout())
                };
                let font_dropdown = layout
                    .as_ref()
                    .and_then(|l| state.compute_current_font_dropdown(l));

                let initial_drag_rect = if state.drag_mode == DragMode::InitialAreaSelect {
                    Some(RectF::from_points(
                        state.drag_start_screen,
                        state.drag_curr_screen,
                    ))
                } else {
                    None
                };
                let preview_ann = state.build_preview_annotation();
                let tip_ref = state
                    .hovered_tooltip
                    .as_ref()
                    .map(|(p, s)| (*p, s.as_str()));
                let preview_font = state
                    .hovered_font_idx
                    .and_then(|i| state.system_fonts.get(i))
                    .map(String::as_str);

                let ui = LiveRenderState {
                    selecting_initial: state.selecting_initial,
                    initial_drag_rect,
                    active_tool: state.active_tool,
                    fills: state.fills,
                    active_color: state.active_color,
                    stroke_width_idx: state.stroke_width_idx,
                    fill_solid: state.fill_solid,
                    font_family: state.current_font_family(),
                    preview_font_override: preview_font,
                    font_size: state.font_size,
                    font_bold: state.font_bold,
                    font_italic: state.font_italic,
                    preview_annotation: preview_ann.as_ref(),
                    text_editing: state.text_editing.as_ref(),
                    font_dropdown: font_dropdown.as_ref(),
                    font_filter: &state.font_filter,
                    system_fonts: &state.system_fonts,
                    active_font_idx: state.font_idx,
                    hovered_font_idx: state.hovered_font_idx,
                    hovered_tooltip: tip_ref,
                    hovered_tool: state.hovered_tool,
                    hovered_action: state.hovered_action,
                    hovered_style: state.hovered_style,
                    selected_delete_btn: state.selected_delete_btn_rect(),
                    hovered_delete_btn: state.hovered_delete_btn,
                    status_toast: state.status_toast.as_deref(),
                    layout: layout.as_ref(),
                    monitor_rect: state.monitor_rect,
                };
                state.renderer.paint(&state.doc, &ui);

                EndPaint(hwnd, &ps);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
