pub mod icons;
pub mod layout;
pub mod model;
pub mod renderer;

use std::ptr::{null, null_mut};
use std::sync::Once;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE,
    VK_OEM_MINUS, VK_OEM_PLUS, VK_RETURN, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_IBEAM,
    IDC_SIZEALL, KillTimer, LoadCursorW, MSG, PM_NOREMOVE, PeekMessageW, RegisterClassExW, SW_HIDE,
    SW_SHOW, SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, WM_CHAR, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::capture::{CaptureMode, CapturedScreen};
use crate::dialog::{DialogKind, show_modern_dialog};
use crate::export::{copy_image_to_clipboard, save_image_with_dialog, share_image_native};
use crate::ocr;
use crate::qr;
use crate::tray::show_balloon;
use crate::win_util::{pick_color_dialog, to_wide};

use layout::{
    ActionButtonId, EditorLayout, ShapeFillFlags, StyleButtonId, ToolButtonId, compute_layout,
};
use model::{
    Annotation, ColorRgb, EditorDocument, PRESET_COLORS, PointF, RectF, ToolKind,
    make_circle_annotation, make_ellipse_annotation,
};
use renderer::{EditorRenderer, LiveRenderState, enumerate_system_fonts, render_final_bgra};

static REGISTER_EDITOR_CLASS: Once = Once::new();
const EDITOR_CLASS_NAME: &str = "YasctCaptureEditorOverlayClass";
const TIMER_TOAST: usize = 10;
const STROKE_WIDTHS: [f32; 3] = [2.0, 4.0, 7.0];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragMode {
    None,
    InitialAreaSelect,
    DrawShape,
    MoveAnnotation,
    CropArea,
    PanViewport,
}

struct EditorState<'a> {
    hwnd: HWND,
    tray_hwnd: HWND,
    screen: &'a CapturedScreen,
    renderer: EditorRenderer,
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

    text_editing: Option<(PointF, String)>,

    hovered_tool: Option<ToolButtonId>,
    hovered_action: Option<ActionButtonId>,
    hovered_style: Option<StyleButtonId>,
    hovered_tooltip: Option<(PointF, String)>,

    status_toast: Option<String>,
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

    fn compute_current_layout(&self) -> EditorLayout {
        compute_layout(
            self.doc.selection,
            self.monitor_rect,
            self.active_tool,
            self.fills,
            self.ocr_available,
            self.zoom_percent(),
        )
    }

    fn commit_text_if_any(&mut self) {
        if let Some((pos, content)) = self.text_editing.take() {
            if !content.trim().is_empty() {
                self.doc.push_annotation(Annotation::Text {
                    pos,
                    content,
                    font_family: self.current_font_family().to_string(),
                    font_size: self.font_size,
                    bold: self.font_bold,
                    italic: self.font_italic,
                    color: self.active_color,
                });
            }
        }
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
            ToolKind::Select | ToolKind::Text | ToolKind::Crop => None,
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

    fn handle_action(&mut self, action: ActionButtonId) {
        self.commit_text_if_any();
        match action {
            ActionButtonId::Undo => {
                if self.doc.undo() {
                    self.invalidate();
                }
            }
            ActionButtonId::Redo => {
                if self.doc.redo() {
                    self.invalidate();
                }
            }
            ActionButtonId::ClearAll => {
                if self.doc.clear_all_annotations() {
                    self.set_toast("Marcações limpas (Ctrl+Z para desfazer)");
                }
            }
            ActionButtonId::ZoomOut => {
                let center = PointF {
                    x: (self.doc.selection.left + self.doc.selection.right) * 0.5,
                    y: (self.doc.selection.top + self.doc.selection.bottom) * 0.5,
                };
                self.doc.viewport.zoom_at(center, self.doc.selection, 1.0 / 1.25);
                self.invalidate();
            }
            ActionButtonId::ZoomReset => {
                self.doc.viewport.reset();
                self.invalidate();
            }
            ActionButtonId::ZoomIn => {
                let center = PointF {
                    x: (self.doc.selection.left + self.doc.selection.right) * 0.5,
                    y: (self.doc.selection.top + self.doc.selection.bottom) * 0.5,
                };
                self.doc.viewport.zoom_at(center, self.doc.selection, 1.25);
                self.invalidate();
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
                        Ok(Some(path)) => {
                            if !self.tray_hwnd.is_null() {
                                show_balloon(
                                    self.tray_hwnd,
                                    "YASCT — Imagem salva",
                                    &format!("Salvo em: {}", path.display()),
                                );
                            }
                            self.done = true;
                        }
                        Ok(None) => {
                            unsafe {
                                ShowWindow(self.hwnd, SW_SHOW);
                                SetForegroundWindow(self.hwnd);
                            }
                            self.invalidate();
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
                Ok((bgra, w, h)) => {
                    // Use the overlay HWND (which is currently visible & foreground) for Share Sheet
                    match share_image_native(self.hwnd, &bgra, w, h) {
                        Ok(()) => {
                            self.set_toast("Compartilhamento nativo aberto");
                        }
                        Err(e) => {
                            self.set_toast(e);
                        }
                    }
                }
                Err(e) => self.set_toast(e),
            },
            ActionButtonId::Close => {
                self.done = true;
            }
        }
    }

    fn handle_tool_button(&mut self, btn: ToolButtonId) {
        self.commit_text_if_any();
        match btn {
            ToolButtonId::Tool(t) => {
                if self.active_tool == t {
                    // Clicking an already-active shape tool toggles outline <-> filled!
                    match t {
                        ToolKind::Rect => self.fills.rect = !self.fills.rect,
                        ToolKind::Circle => self.fills.circle = !self.fills.circle,
                        ToolKind::Ellipse => self.fills.ellipse = !self.fills.ellipse,
                        _ => {}
                    }
                } else {
                    self.active_tool = t;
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
            StyleButtonId::ColorSwatch(idx) => {
                if let Some(&c) = PRESET_COLORS.get(idx) {
                    self.active_color = c;
                }
            }
            StyleButtonId::CustomColor => {
                let init = (self.active_color.r, self.active_color.g, self.active_color.b);
                if let Some((r, g, b)) = pick_color_dialog(self.hwnd, init) {
                    self.active_color = ColorRgb::new(r, g, b);
                }
            }
            StyleButtonId::StrokeWidth(idx) => {
                self.stroke_width_idx = idx.min(STROKE_WIDTHS.len() - 1);
            }
            StyleButtonId::FillOpacityToggle => {
                self.fill_solid = !self.fill_solid;
            }
            StyleButtonId::FontPrev => {
                if !self.system_fonts.is_empty() {
                    self.font_idx = if self.font_idx == 0 {
                        self.system_fonts.len() - 1
                    } else {
                        self.font_idx - 1
                    };
                }
            }
            StyleButtonId::FontNext => {
                if !self.system_fonts.is_empty() {
                    self.font_idx = (self.font_idx + 1) % self.system_fonts.len();
                }
            }
            StyleButtonId::FontSizeDown => {
                self.font_size = (self.font_size - 2.0).clamp(10.0, 96.0);
            }
            StyleButtonId::FontSizeUp => {
                self.font_size = (self.font_size + 2.0).clamp(10.0, 96.0);
            }
            StyleButtonId::BoldToggle => {
                self.font_bold = !self.font_bold;
            }
            StyleButtonId::ItalicToggle => {
                self.font_italic = !self.font_italic;
            }
        }
        self.invalidate();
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
    }

    fn is_over_ui(&self, pt: PointF) -> bool {
        if self.selecting_initial {
            return false;
        }
        let layout = self.compute_current_layout();
        if layout.tools_panel.contains(pt.x, pt.y) || layout.actions_panel.contains(pt.x, pt.y) {
            return true;
        }
        if let Some(sp) = layout.style_panel {
            if sp.contains(pt.x, pt.y) {
                return true;
            }
        }
        false
    }
}

pub fn run_capture_session(tray_hwnd: HWND, screen: &CapturedScreen, mode: CaptureMode) {
    unsafe {
        let hinstance = GetModuleHandleW(null());
        let class_name = to_wide(EDITOR_CLASS_NAME);
        REGISTER_EDITOR_CLASS.call_once(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(editor_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: LoadCursorW(null_mut(), IDC_CROSS),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: class_name.as_ptr(),
                hIconSm: null_mut(),
            };
            RegisterClassExW(&wc);
        });

        let title = to_wide("YASCT — Captura de Tela");
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            screen.virtual_x,
            screen.virtual_y,
            screen.width,
            screen.height,
            null_mut(),
            null_mut(),
            hinstance,
            null(),
        );
        if hwnd.is_null() {
            return;
        }

        let renderer = match EditorRenderer::new(hwnd, screen) {
            Ok(r) => r,
            Err(e) => {
                DestroyWindow(hwnd);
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
        };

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

        let mut state = Box::new(EditorState {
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
            last_pan_screen: PointF { x: 0.0, y: 0.0 },
            active_tool: ToolKind::Rect,
            fills: ShapeFillFlags {
                rect: false,
                circle: false,
                ellipse: false,
            },
            active_color: PRESET_COLORS[0],
            stroke_width_idx: 0,
            fill_solid: true,
            system_fonts,
            font_idx: default_font_idx,
            font_size: 22.0,
            font_bold: false,
            font_italic: false,
            text_editing: None,
            hovered_tool: None,
            hovered_action: None,
            hovered_style: None,
            hovered_tooltip: None,
            status_toast: None,
            done: false,
        });

        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&mut *state as *mut EditorState<'_>) as isize,
        );

        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        InvalidateRect(hwnd, null(), 0);

        let mut msg: MSG = std::mem::zeroed();
        while !state.done {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        KillTimer(hwnd, TIMER_TOAST);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
        DestroyWindow(hwnd);

        while PeekMessageW(&mut msg, hwnd, 0, 0, PM_NOREMOVE) != 0 {
            if GetMessageW(&mut msg, hwnd, 0, 0) <= 0 {
                break;
            }
        }
    }
}

fn lparam_pt(lparam: LPARAM) -> PointF {
    let x = (lparam & 0xFFFF) as i16 as f32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
    PointF { x, y }
}

unsafe fn is_key_down(vk: u16) -> bool {
    (unsafe { GetKeyState(vk as i32) } as u16 & 0x8000) != 0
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
                }
                0
            }
            WM_SETCURSOR => {
                let cursor_id = if state.selecting_initial {
                    IDC_CROSS
                } else if state.drag_mode == DragMode::MoveAnnotation {
                    IDC_SIZEALL
                } else if state.hovered_tool.is_some()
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

                // Check UI panel clicks first
                let layout = state.compute_current_layout();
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

                // Space + left drag => Pan viewport
                if is_key_down(VK_SPACE) {
                    state.drag_mode = DragMode::PanViewport;
                    state.last_pan_screen = p;
                    SetCapture(hwnd);
                    return 0;
                }

                // Click inside selection viewport
                if state.doc.selection.contains(p.x, p.y) {
                    let img_pt = state.doc.viewport.screen_to_image(p, state.doc.selection);
                    if state.active_tool == ToolKind::Select {
                        state.commit_text_if_any();
                        let tol = (8.0 / state.doc.viewport.zoom).clamp(4.0, 20.0);
                        if let Some(idx) = state.doc.hit_test_topmost(img_pt, tol) {
                            state.doc.selected_annotation = Some(idx);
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
                        state.commit_text_if_any();
                        state.text_editing = Some((img_pt, String::new()));
                        state.invalidate();
                        return 0;
                    }

                    state.commit_text_if_any();
                    state.drag_start_screen = p;
                    state.drag_curr_screen = p;
                    state.drag_start_img = img_pt;
                    state.drag_curr_img = img_pt;
                    state.drag_mode = if state.active_tool == ToolKind::Crop {
                        DragMode::CropArea
                    } else {
                        DragMode::DrawShape
                    };
                    SetCapture(hwnd);
                    state.invalidate();
                } else {
                    state.commit_text_if_any();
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
                    DragMode::DrawShape | DragMode::CropArea => {
                        state.drag_curr_screen = p;
                        state.drag_curr_img =
                            state.doc.viewport.screen_to_image(p, state.doc.selection);
                        state.invalidate();
                    }
                    DragMode::MoveAnnotation => {
                        let img_pt = state.doc.viewport.screen_to_image(p, state.doc.selection);
                        let dx = img_pt.x - state.move_last_img.x;
                        let dy = img_pt.y - state.move_last_img.y;
                        state.move_last_img = img_pt;
                        if let Some(idx) = state.move_ann_idx {
                            if let Some(ann) = state.doc.annotations.get_mut(idx) {
                                ann.translate(dx, dy);
                                state.move_total_dx += dx;
                                state.move_total_dy += dy;
                                state.invalidate();
                            }
                        }
                    }
                    DragMode::PanViewport => {
                        let dx = p.x - state.last_pan_screen.x;
                        let dy = p.y - state.last_pan_screen.y;
                        state.last_pan_screen = p;
                        state.doc.viewport.pan_by_screen_delta(dx, dy, state.doc.selection);
                        state.invalidate();
                    }
                    DragMode::None => {
                        let prev_tip = state.hovered_tooltip.clone();
                        let prev_t = state.hovered_tool;
                        let prev_a = state.hovered_action;
                        let prev_s = state.hovered_style;
                        state.update_hover(p);
                        if prev_t != state.hovered_tool
                            || prev_a != state.hovered_action
                            || prev_s != state.hovered_style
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
                            // Update monitor_rect to whichever monitor contains the selection center
                            state.invalidate();
                        } else {
                            // Tiny click -> cancel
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
                            state.doc.commit_move(idx, state.move_total_dx, state.move_total_dy);
                        }
                        state.drag_mode = DragMode::None;
                        ReleaseCapture();
                        state.invalidate();
                    }
                    DragMode::CropArea => {
                        state.drag_curr_img =
                            state.doc.viewport.screen_to_image(p, state.doc.selection);
                        let new_sel =
                            RectF::from_points(state.drag_start_img, state.drag_curr_img);
                        state.doc.apply_crop(new_sel);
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
                    let target = if state.doc.selection.contains(screen_pt.x, screen_pt.y) {
                        screen_pt
                    } else {
                        PointF {
                            x: (state.doc.selection.left + state.doc.selection.right) * 0.5,
                            y: (state.doc.selection.top + state.doc.selection.bottom) * 0.5,
                        }
                    };
                    let factor = if delta > 0.0 { 1.18 } else { 1.0 / 1.18 };
                    state.doc.viewport.zoom_at(target, state.doc.selection, factor);
                    state.invalidate();
                }
                0
            }
            WM_CHAR => {
                if let Some((_, ref mut text)) = state.text_editing {
                    let ch = wparam as u32;
                    if ch >= 32 {
                        if let Some(c) = char::from_u32(ch) {
                            text.push(c);
                            state.invalidate();
                        }
                    }
                }
                0
            }
            WM_KEYDOWN => {
                let vk = wparam as u16;
                let ctrl = is_key_down(VK_CONTROL);

                if let Some((_, ref mut text)) = state.text_editing {
                    if vk == VK_ESCAPE {
                        state.text_editing = None;
                        state.invalidate();
                        return 0;
                    } else if vk == VK_RETURN && ctrl {
                        state.commit_text_if_any();
                        state.invalidate();
                        return 0;
                    } else if vk == VK_RETURN {
                        text.push('\n');
                        state.invalidate();
                        return 0;
                    } else if vk == VK_BACK {
                        text.pop();
                        state.invalidate();
                        return 0;
                    }
                    return 0;
                }

                if vk == VK_ESCAPE {
                    if state.drag_mode != DragMode::None {
                        ReleaseCapture();
                        state.drag_mode = DragMode::None;
                        state.invalidate();
                    } else {
                        state.done = true;
                    }
                } else if !state.selecting_initial && ctrl {
                    match vk {
                        0x43 => state.handle_action(ActionButtonId::Copy),  // Ctrl+C
                        0x53 => state.handle_action(ActionButtonId::Save),  // Ctrl+S
                        0x5A => state.handle_action(ActionButtonId::Undo),  // Ctrl+Z
                        0x59 => state.handle_action(ActionButtonId::Redo),  // Ctrl+Y
                        0x30 => state.handle_action(ActionButtonId::ZoomReset), // Ctrl+0
                        _ => {}
                    }
                } else if !state.selecting_initial {
                    if vk == VK_DELETE || vk == VK_BACK {
                        if state.doc.remove_selected() {
                            state.invalidate();
                        }
                    } else if vk == VK_OEM_PLUS {
                        state.handle_action(ActionButtonId::ZoomIn);
                    } else if vk == VK_OEM_MINUS {
                        state.handle_action(ActionButtonId::ZoomOut);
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
                let initial_drag_rect = if state.drag_mode == DragMode::InitialAreaSelect {
                    Some(RectF::from_points(
                        state.drag_start_screen,
                        state.drag_curr_screen,
                    ))
                } else {
                    None
                };
                let preview_ann = state.build_preview_annotation();
                let crop_preview = if state.drag_mode == DragMode::CropArea {
                    Some(RectF::from_points(state.drag_start_img, state.drag_curr_img))
                } else {
                    None
                };
                let text_edit_ref = state
                    .text_editing
                    .as_ref()
                    .map(|(p, s)| (*p, s.as_str()));
                let tip_ref = state
                    .hovered_tooltip
                    .as_ref()
                    .map(|(p, s)| (*p, s.as_str()));

                let ui = LiveRenderState {
                    selecting_initial: state.selecting_initial,
                    initial_drag_rect,
                    active_tool: state.active_tool,
                    fills: state.fills,
                    active_color: state.active_color,
                    stroke_width_idx: state.stroke_width_idx,
                    fill_solid: state.fill_solid,
                    font_family: state.current_font_family(),
                    font_size: state.font_size,
                    font_bold: state.font_bold,
                    font_italic: state.font_italic,
                    preview_annotation: preview_ann.as_ref(),
                    crop_preview_rect: crop_preview,
                    text_editing: text_edit_ref,
                    hovered_tooltip: tip_ref,
                    hovered_tool: state.hovered_tool,
                    hovered_action: state.hovered_action,
                    hovered_style: state.hovered_style,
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
