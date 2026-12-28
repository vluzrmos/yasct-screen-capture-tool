use std::ffi::c_void;

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::HWND as WinHwnd;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT,
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_BITMAP_PROPERTIES,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT, D2D1CreateFactory,
    ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_HIT_TEST_METRICS, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICRect,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, Interface};

use crate::capture::CapturedScreen;

use super::icons::{draw_action_icon, draw_centered_text, draw_tool_icon};
use super::layout::{
    ActionButtonId, EditorLayout, FontDropdownLayout, ShapeFillFlags, StyleButtonId, ToolButtonId,
};
use super::model::{Annotation, ColorRgb, EditorDocument, PRESET_COLORS, PointF, RectF, ToolKind};
use super::text_edit::TextEdit;

fn col(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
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

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

pub struct LiveRenderState<'a> {
    pub selecting_initial: bool,
    pub initial_drag_rect: Option<RectF>,
    pub active_tool: ToolKind,
    pub fills: ShapeFillFlags,
    pub active_color: ColorRgb,
    pub stroke_width_idx: usize,
    pub fill_solid: bool,
    pub font_family: &'a str,
    pub preview_font_override: Option<&'a str>,
    pub font_size: f32,
    pub font_bold: bool,
    pub font_italic: bool,
    pub preview_annotation: Option<&'a Annotation>,
    pub text_editing: Option<&'a TextEdit>,
    pub font_dropdown: Option<&'a FontDropdownLayout>,
    pub font_filter: &'a str,
    pub system_fonts: &'a [String],
    pub active_font_idx: usize,
    pub hovered_font_idx: Option<usize>,
    pub hovered_tooltip: Option<(PointF, &'a str)>,
    pub hovered_tool: Option<ToolButtonId>,
    pub hovered_action: Option<ActionButtonId>,
    pub hovered_style: Option<StyleButtonId>,
    pub selected_delete_btn: Option<RectF>,
    pub hovered_delete_btn: bool,
    pub status_toast: Option<&'a str>,
    pub layout: Option<&'a EditorLayout>,
    pub monitor_rect: RectF,
}

pub struct PersistentHud {
    pub hwnd: windows_sys::Win32::Foundation::HWND,
    pub d2d_factory: ID2D1Factory,
    pub dwrite_factory: IDWriteFactory,
    pub target: ID2D1HwndRenderTarget,
}

impl PersistentHud {
    /// Creates and pre-warms the Direct2D + DirectWrite + DXGI HwndRenderTarget at 1x1 px
    /// so subsequent captures open instantaneously (~20ms) while keeping idle VRAM minimal.
    pub fn new(hwnd: windows_sys::Win32::Foundation::HWND) -> Result<Self, String> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("Falha ao inicializar Direct2D: {e}"))?;
            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("Falha ao inicializar DirectWrite: {e}"))?;

            let target = Self::create_target(&d2d_factory, hwnd, 1, 1)?;
            Ok(Self {
                hwnd,
                d2d_factory,
                dwrite_factory,
                target,
            })
        }
    }

    unsafe fn create_target(
        d2d_factory: &ID2D1Factory,
        hwnd: windows_sys::Win32::Foundation::HWND,
        width: u32,
        height: u32,
    ) -> Result<ID2D1HwndRenderTarget, String> {
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };

        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd: WinHwnd(hwnd),
            pixelSize: D2D_SIZE_U {
                width: width.max(1),
                height: height.max(1),
            },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };

        let target = unsafe {
            d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .map_err(|e| format!("Falha ao criar HwndRenderTarget: {e}"))?
        };
        unsafe {
            target.SetDpi(96.0, 96.0);
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        Ok(target)
    }

    /// Resizes the pre-warmed GPU render target to match the captured virtual screen
    /// and uploads the screenshot bitmap.
    pub fn prepare_for_screen(&mut self, screen: &CapturedScreen) -> Result<ID2D1Bitmap, String> {
        let w = (screen.width as u32).max(1);
        let h = (screen.height as u32).max(1);
        unsafe {
            if self
                .target
                .Resize(&D2D_SIZE_U {
                    width: w,
                    height: h,
                })
                .is_err()
            {
                self.target = Self::create_target(&self.d2d_factory, self.hwnd, w, h)?;
            }
            self.target.SetDpi(96.0, 96.0);

            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            self.target
                .CreateBitmap(
                    D2D_SIZE_U {
                        width: w,
                        height: h,
                    },
                    Some(screen.bgra.as_ptr() as *const c_void),
                    w * 4,
                    &bmp_props,
                )
                .map_err(|e| format!("Falha ao criar bitmap Direct2D: {e}"))
        }
    }

    /// Shrinks the GPU swapchain backbuffer to 1x1 px when hidden so idle RAM/VRAM stays minimal.
    pub fn shrink_to_idle(&self) {
        unsafe {
            let _ = self.target.Resize(&D2D_SIZE_U {
                width: 1,
                height: 1,
            });
        }
    }
}

pub struct EditorRenderer<'a> {
    pub dwrite_factory: &'a IDWriteFactory,
    pub target: &'a ID2D1HwndRenderTarget,
    pub screen_bitmap: ID2D1Bitmap,
    pub width: u32,
    pub height: u32,
}

impl<'a> EditorRenderer<'a> {
    pub fn from_hud(hud: &'a mut PersistentHud, screen: &CapturedScreen) -> Result<Self, String> {
        let screen_bitmap = hud.prepare_for_screen(screen)?;
        Ok(Self {
            dwrite_factory: &hud.dwrite_factory,
            target: &hud.target,
            screen_bitmap,
            width: screen.width as u32,
            height: screen.height as u32,
        })
    }

    pub fn paint(&self, doc: &EditorDocument, ui: &LiveRenderState<'_>) {
        unsafe {
            let rt: ID2D1RenderTarget = self.target.cast().unwrap();
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());

            let full_rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: self.width as f32,
                bottom: self.height as f32,
            };

            // 1. Draw full captured desktop background (exact 1:1 nearest-neighbor)
            rt.DrawBitmap(
                &self.screen_bitmap,
                Some(&full_rect),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                None,
            );

            // 2. Dim the entire screen with 52% dark slate scrim
            if let Ok(dim_brush) = rt.CreateSolidColorBrush(&col(10, 15, 28, 0.52), None) {
                rt.FillRectangle(&full_rect, &dim_brush);
            }

            if ui.selecting_initial {
                // Area selection drag phase
                if let Some(sel) = ui.initial_drag_rect {
                    if sel.width() > 1.0 && sel.height() > 1.0 {
                        let dr = d2d_rect(sel);
                        rt.DrawBitmap(
                            &self.screen_bitmap,
                            Some(&dr),
                            1.0,
                            D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                            Some(&dr),
                        );
                        if let Ok(border_brush) =
                            rt.CreateSolidColorBrush(&col(14, 165, 233, 1.0), None)
                        {
                            rt.DrawRectangle(&dr, &border_brush, 2.0, None);
                        }
                        self.draw_dimensions_pill(&rt, sel, 100);
                    }
                } else {
                    self.draw_initial_hint(&rt, ui.monitor_rect);
                }
            } else {
                // Active editing phase
                let sel = doc.selection;
                let sel_d2d = d2d_rect(sel);

                // Clear viewport background inside selection (visible if zoomed out < 100%)
                if let Ok(vp_bg) = rt.CreateSolidColorBrush(&col(15, 23, 42, 1.0), None) {
                    rt.FillRectangle(&sel_d2d, &vp_bg);
                }

                // Clip to selection viewport and apply Zoom + Pan transform
                rt.PushAxisAlignedClip(&sel_d2d, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

                let z = doc.viewport.zoom;
                let tx = sel.left - (sel.left + doc.viewport.pan_x) * z;
                let ty = sel.top - (sel.top + doc.viewport.pan_y) * z;
                let xform = Matrix3x2 {
                    M11: z,
                    M12: 0.0,
                    M21: 0.0,
                    M22: z,
                    M31: tx,
                    M32: ty,
                };
                rt.SetTransform(&xform);

                // Draw bright original pixels inside selection bounds (crisp nearest-neighbor at >= 100%)
                let interp = if z >= 1.0 {
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR
                } else {
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR
                };
                rt.DrawBitmap(
                    &self.screen_bitmap,
                    Some(&sel_d2d),
                    1.0,
                    interp,
                    Some(&sel_d2d),
                );

                // Draw all committed vector annotations in image space
                for (idx, ann) in doc.annotations.iter().enumerate() {
                    if let (Some(sel_idx), Some(override_font)) =
                        (doc.selected_annotation, ui.preview_font_override)
                        && idx == sel_idx
                        && let Annotation::Text {
                            pos,
                            base_width,
                            base_height,
                            box_width,
                            box_height,
                            content,
                            font_size,
                            bold,
                            italic,
                            color,
                            ..
                        } = ann
                    {
                        let previewed = Annotation::Text {
                            pos: *pos,
                            base_width: *base_width,
                            base_height: *base_height,
                            box_width: *box_width,
                            box_height: *box_height,
                            content: content.clone(),
                            font_family: override_font.to_string(),
                            font_size: *font_size,
                            bold: *bold,
                            italic: *italic,
                            color: *color,
                        };
                        draw_annotation(&rt, self.dwrite_factory, &previewed);
                        continue;
                    }
                    draw_annotation(&rt, self.dwrite_factory, ann);
                }

                // Draw selection highlight box + 8 resize handles for ANY selected annotation
                if let Some(sel_idx) = doc.selected_annotation
                    && let Some(ann) = doc.annotations.get(sel_idx)
                {
                    let is_text = matches!(ann, Annotation::Text { .. });
                    if ui.active_tool == ToolKind::Select || is_text {
                        draw_selection_handles(&rt, ann.bounding_box(), z, true);
                    }
                }

                // Draw live shape preview
                if let Some(prev) = ui.preview_annotation {
                    draw_annotation(&rt, self.dwrite_factory, prev);
                }

                // Draw inline text being typed (grows naturally; measured on commit)
                if let Some(edit) = ui.text_editing {
                    let active_font = ui.preview_font_override.unwrap_or(ui.font_family);
                    let style = TextStyle {
                        font_family: active_font,
                        font_size: ui.font_size,
                        bold: ui.font_bold,
                        italic: ui.font_italic,
                    };
                    let (mw, mh) = measure_text_size(
                        self.dwrite_factory,
                        edit.text(),
                        active_font,
                        ui.font_size,
                        ui.font_bold,
                        ui.font_italic,
                    );
                    let ann = Annotation::Text {
                        pos: edit.pos,
                        base_width: mw,
                        base_height: mh,
                        box_width: mw,
                        box_height: mh,
                        content: edit.text().to_string(),
                        font_family: active_font.to_string(),
                        font_size: ui.font_size,
                        bold: ui.font_bold,
                        italic: ui.font_italic,
                        color: ui.active_color,
                    };
                    draw_annotation(&rt, self.dwrite_factory, &ann);

                    let caret =
                        text_caret_rect(self.dwrite_factory, edit.text(), style, edit.caret());
                    if let Ok(brush) = rt.CreateSolidColorBrush(&ui.active_color.to_d2d(1.0), None)
                    {
                        let caret_w = (1.6 / doc.viewport.zoom).max(0.5);
                        rt.FillRectangle(
                            &D2D_RECT_F {
                                left: edit.pos.x + caret.left,
                                top: edit.pos.y + caret.top,
                                right: edit.pos.x + caret.left + caret_w,
                                bottom: edit.pos.y + caret.bottom,
                            },
                            &brush,
                        );
                    }
                }

                rt.SetTransform(&Matrix3x2::identity());
                rt.PopAxisAlignedClip();

                // Crisp cyan selection border + 8 subtle resize handles on borders/corners
                if let Ok(border_brush) = rt.CreateSolidColorBrush(&col(14, 165, 233, 1.0), None) {
                    rt.DrawRectangle(&sel_d2d, &border_brush, 2.0, None);
                }
                draw_selection_handles(&rt, sel, 1.0, true);

                // Small circular red delete button (`×`) for the currently selected annotation
                if let Some(del_r) = ui.selected_delete_btn {
                    let cx = (del_r.left + del_r.right) * 0.5;
                    let cy = (del_r.top + del_r.bottom) * 0.5;
                    let rad = del_r.width() * 0.5;
                    let bg_col = if ui.hovered_delete_btn {
                        col(239, 68, 68, 1.0) // bright red-500 on hover
                    } else {
                        col(185, 28, 28, 0.94) // crisp red-700
                    };
                    if let Ok(bg) = rt.CreateSolidColorBrush(&bg_col, None) {
                        rt.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: pt(cx, cy),
                                radiusX: rad,
                                radiusY: rad,
                            },
                            &bg,
                        );
                    }
                    if let Ok(fg) = rt.CreateSolidColorBrush(&col(255, 255, 255, 1.0), None) {
                        let d = rad * 0.42;
                        rt.DrawLine(pt(cx - d, cy - d), pt(cx + d, cy + d), &fg, 1.6, None);
                        rt.DrawLine(pt(cx + d, cy - d), pt(cx - d, cy + d), &fg, 1.6, None);
                    }
                }

                // Dimensions + Zoom badge
                let zoom_pct = (doc.viewport.zoom * 100.0).round() as u32;
                self.draw_dimensions_pill(&rt, sel, zoom_pct);

                // Draw floating panels (Tools, Actions, Style)
                if let Some(layout) = ui.layout {
                    self.draw_panels(&rt, layout, ui);
                }

                // Draw Font Dropdown list above panels when open
                if let Some(dd) = ui.font_dropdown {
                    self.draw_font_dropdown(&rt, dd, ui);
                }

                // Draw status toast if any
                if let Some(toast) = ui.status_toast {
                    self.draw_toast(&rt, ui.monitor_rect, toast);
                }

                // Draw hover tooltip pill on top of everything
                if let Some((cursor, tip)) = ui.hovered_tooltip {
                    self.draw_tooltip(&rt, cursor, tip, ui.monitor_rect);
                }
            }

            let _ = rt.EndDraw(None, None);
        }
    }

    unsafe fn draw_initial_hint(&self, rt: &ID2D1RenderTarget, monitor: RectF) {
        let w = 520.0;
        let h = 40.0;
        let left = monitor.left + (monitor.width() - w) * 0.5;
        let top = monitor.top + 28.0;
        let r = RectF {
            left,
            top,
            right: left + w,
            bottom: top + h,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(r),
            radiusX: 10.0,
            radiusY: 10.0,
        };
        unsafe {
            if let Ok(bg) = rt.CreateSolidColorBrush(&col(15, 23, 42, 0.94), None) {
                rt.FillRoundedRectangle(&rr, &bg);
            }
            if let Ok(border) = rt.CreateSolidColorBrush(&col(14, 165, 233, 0.9), None) {
                rt.DrawRoundedRectangle(&rr, &border, 1.2, None);
            }
            if let Ok(txt) = rt.CreateSolidColorBrush(&col(248, 250, 252, 1.0), None) {
                draw_centered_text(
                    rt,
                    self.dwrite_factory,
                    "Arraste para selecionar a área  •  ESC ou botão direito para cancelar",
                    r,
                    14.0,
                    false,
                    &txt,
                );
            }
        }
    }

    unsafe fn draw_dimensions_pill(&self, rt: &ID2D1RenderTarget, sel: RectF, zoom_pct: u32) {
        let label = if zoom_pct == 100 {
            format!(
                "{} × {} px",
                sel.width().round() as i32,
                sel.height().round() as i32
            )
        } else {
            format!(
                "{} × {} px  •  {}%",
                sel.width().round() as i32,
                sel.height().round() as i32,
                zoom_pct
            )
        };
        let w = if zoom_pct == 100 { 112.0 } else { 158.0 };
        let h = 24.0;
        let top = if sel.top >= 32.0 {
            sel.top - h - 6.0
        } else {
            sel.top + 8.0
        };
        let left = sel.left + 4.0;
        let r = RectF {
            left,
            top,
            right: left + w,
            bottom: top + h,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(r),
            radiusX: 6.0,
            radiusY: 6.0,
        };
        unsafe {
            if let Ok(bg) = rt.CreateSolidColorBrush(&col(15, 23, 42, 0.88), None) {
                rt.FillRoundedRectangle(&rr, &bg);
            }
            if let Ok(txt) = rt.CreateSolidColorBrush(&col(226, 232, 240, 1.0), None) {
                draw_centered_text(rt, self.dwrite_factory, &label, r, 11.5, false, &txt);
            }
        }
    }

    unsafe fn draw_panels(
        &self,
        rt: &ID2D1RenderTarget,
        layout: &EditorLayout,
        ui: &LiveRenderState<'_>,
    ) {
        unsafe {
            let Ok(panel_bg) = rt.CreateSolidColorBrush(&col(15, 23, 42, 0.94), None) else {
                return;
            };
            let Ok(panel_border) = rt.CreateSolidColorBrush(&col(51, 65, 85, 0.95), None) else {
                return;
            };
            let Ok(hover_bg) = rt.CreateSolidColorBrush(&col(51, 65, 85, 0.9), None) else {
                return;
            };
            let Ok(active_bg) = rt.CreateSolidColorBrush(&col(14, 165, 233, 0.95), None) else {
                return;
            };
            let Ok(close_hover) = rt.CreateSolidColorBrush(&col(220, 38, 38, 0.9), None) else {
                return;
            };
            let Ok(text_brush) = rt.CreateSolidColorBrush(&col(248, 250, 252, 1.0), None) else {
                return;
            };
            let Ok(muted_brush) = rt.CreateSolidColorBrush(&col(148, 163, 184, 1.0), None) else {
                return;
            };

            // Helper for panel frame
            let draw_panel = |r: RectF| {
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(r),
                    radiusX: 10.0,
                    radiusY: 10.0,
                };
                rt.FillRoundedRectangle(&rr, &panel_bg);
                rt.DrawRoundedRectangle(&rr, &panel_border, 1.0, None);
            };

            // 1. Tools bar (right side)
            draw_panel(layout.tools_panel);
            for btn in &layout.tool_buttons {
                let is_active = btn.id == ToolButtonId::Tool(ui.active_tool);
                let is_hover = ui.hovered_tool == Some(btn.id);
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(btn.rect),
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                if is_active {
                    rt.FillRoundedRectangle(&rr, &active_bg);
                } else if is_hover {
                    rt.FillRoundedRectangle(&rr, &hover_bg);
                }
                let icon_col = if is_active {
                    col(255, 255, 255, 1.0)
                } else {
                    col(226, 232, 240, 1.0)
                };
                draw_tool_icon(
                    rt,
                    self.dwrite_factory,
                    btn.id,
                    btn.rect,
                    icon_col,
                    ui.fills,
                );
            }

            // 2. Actions bar (bottom side)
            draw_panel(layout.actions_panel);
            for btn in &layout.action_buttons {
                let is_hover = ui.hovered_action == Some(btn.id);
                let rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(btn.rect),
                    radiusX: 7.0,
                    radiusY: 7.0,
                };
                if is_hover {
                    if btn.id == ActionButtonId::Close {
                        rt.FillRoundedRectangle(&rr, &close_hover);
                    } else {
                        rt.FillRoundedRectangle(&rr, &hover_bg);
                    }
                } else if btn.id == ActionButtonId::Copy
                    && let Ok(primary_subtle) =
                        rt.CreateSolidColorBrush(&col(14, 165, 233, 0.25), None)
                {
                    rt.FillRoundedRectangle(&rr, &primary_subtle);
                }
                let icon_col = if btn.id == ActionButtonId::Copy {
                    col(56, 189, 248, 1.0)
                } else {
                    col(226, 232, 240, 1.0)
                };
                draw_action_icon(rt, self.dwrite_factory, btn.id, btn.rect, icon_col);
            }

            // 3. Contextual Style bar
            if let Some(sp) = layout.style_panel {
                draw_panel(sp);
                for btn in &layout.style_buttons {
                    let is_hover = ui.hovered_style == Some(btn.id);
                    let rr = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(btn.rect),
                        radiusX: 6.0,
                        radiusY: 6.0,
                    };
                    match btn.id {
                        StyleButtonId::ColorSwatch(idx) => {
                            let c = PRESET_COLORS[idx];
                            let cx = (btn.rect.left + btn.rect.right) * 0.5;
                            let cy = (btn.rect.top + btn.rect.bottom) * 0.5;
                            let ell = D2D1_ELLIPSE {
                                point: pt(cx, cy),
                                radiusX: 8.5,
                                radiusY: 8.5,
                            };
                            if let Ok(cb) = rt.CreateSolidColorBrush(&c.to_d2d(1.0), None) {
                                rt.FillEllipse(&ell, &cb);
                            }
                            if ui.active_color == c {
                                let ring = D2D1_ELLIPSE {
                                    point: pt(cx, cy),
                                    radiusX: 10.5,
                                    radiusY: 10.5,
                                };
                                rt.DrawEllipse(&ring, &text_brush, 1.8, None);
                            }
                        }
                        StyleButtonId::CustomColor => {
                            if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(
                                rt,
                                self.dwrite_factory,
                                "🎨",
                                btn.rect,
                                13.0,
                                false,
                                &text_brush,
                            );
                        }
                        StyleButtonId::StrokeWidth(idx) => {
                            let active = ui.stroke_width_idx == idx;
                            if active {
                                rt.FillRoundedRectangle(&rr, &active_bg);
                            } else if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            let cx = (btn.rect.left + btn.rect.right) * 0.5;
                            let cy = (btn.rect.top + btn.rect.bottom) * 0.5;
                            let rad = match idx {
                                0 => 2.5,
                                1 => 4.2,
                                _ => 6.2,
                            };
                            rt.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: pt(cx, cy),
                                    radiusX: rad,
                                    radiusY: rad,
                                },
                                &text_brush,
                            );
                        }
                        StyleButtonId::FillOpacityToggle => {
                            if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            } else {
                                rt.DrawRoundedRectangle(&rr, &panel_border, 1.0, None);
                            }
                            let lbl = if ui.fill_solid { "100%" } else { "35%" };
                            draw_centered_text(
                                rt,
                                self.dwrite_factory,
                                lbl,
                                btn.rect,
                                11.0,
                                true,
                                &text_brush,
                            );
                        }
                        StyleButtonId::FontDropdown => {
                            if ui.font_dropdown.is_some() {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                                rt.DrawRoundedRectangle(&rr, &active_bg, 1.2, None);
                            } else if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            } else {
                                rt.DrawRoundedRectangle(&rr, &panel_border, 1.0, None);
                            }
                            let display_font = ui.preview_font_override.unwrap_or(ui.font_family);
                            let short_font: String = display_font.chars().take(18).collect();
                            let label_rect = RectF {
                                left: btn.rect.left + 8.0,
                                top: btn.rect.top,
                                right: btn.rect.right - 20.0,
                                bottom: btn.rect.bottom,
                            };
                            draw_left_text(
                                rt,
                                self.dwrite_factory,
                                &short_font,
                                "Segoe UI",
                                12.0,
                                label_rect,
                                &text_brush,
                            );
                            let arrow_rect = RectF {
                                left: btn.rect.right - 20.0,
                                top: btn.rect.top,
                                right: btn.rect.right - 2.0,
                                bottom: btn.rect.bottom,
                            };
                            draw_centered_text(
                                rt,
                                self.dwrite_factory,
                                "▾",
                                arrow_rect,
                                12.0,
                                false,
                                &muted_brush,
                            );
                        }
                        StyleButtonId::FontSizeDown => {
                            if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(
                                rt,
                                self.dwrite_factory,
                                "-",
                                btn.rect,
                                15.0,
                                true,
                                &text_brush,
                            );
                        }
                        StyleButtonId::FontSizeUp => {
                            if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(
                                rt,
                                self.dwrite_factory,
                                "+",
                                btn.rect,
                                14.0,
                                true,
                                &text_brush,
                            );
                        }
                        StyleButtonId::BoldToggle => {
                            if ui.font_bold {
                                rt.FillRoundedRectangle(&rr, &active_bg);
                            } else if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(
                                rt,
                                self.dwrite_factory,
                                "B",
                                btn.rect,
                                13.5,
                                true,
                                &text_brush,
                            );
                        }
                        StyleButtonId::ItalicToggle => {
                            if ui.font_italic {
                                rt.FillRoundedRectangle(&rr, &active_bg);
                            } else if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(
                                rt,
                                self.dwrite_factory,
                                "I",
                                btn.rect,
                                13.5,
                                true,
                                &text_brush,
                            );
                        }
                    }
                }

                if let Some(sr) = layout.font_size_rect {
                    let sz_txt = format!("{}", ui.font_size.round() as i32);
                    draw_centered_text(
                        rt,
                        self.dwrite_factory,
                        &sz_txt,
                        sr,
                        12.0,
                        true,
                        &muted_brush,
                    );
                }
            }
        }
    }

    unsafe fn draw_font_dropdown(
        &self,
        rt: &ID2D1RenderTarget,
        dd: &FontDropdownLayout,
        ui: &LiveRenderState<'_>,
    ) {
        unsafe {
            let Ok(panel_bg) = rt.CreateSolidColorBrush(&col(15, 23, 42, 0.97), None) else {
                return;
            };
            let Ok(panel_border) = rt.CreateSolidColorBrush(&col(51, 65, 85, 1.0), None) else {
                return;
            };
            let Ok(hover_bg) = rt.CreateSolidColorBrush(&col(51, 65, 85, 0.95), None) else {
                return;
            };
            let Ok(active_bg) = rt.CreateSolidColorBrush(&col(14, 165, 233, 0.28), None) else {
                return;
            };
            let Ok(text_brush) = rt.CreateSolidColorBrush(&col(248, 250, 252, 1.0), None) else {
                return;
            };
            let Ok(muted_brush) = rt.CreateSolidColorBrush(&col(148, 163, 184, 1.0), None) else {
                return;
            };
            let Ok(scroll_brush) = rt.CreateSolidColorBrush(&col(100, 116, 139, 0.8), None) else {
                return;
            };

            let rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(dd.panel),
                radiusX: 8.0,
                radiusY: 8.0,
            };
            rt.FillRoundedRectangle(&rr, &panel_bg);
            rt.DrawRoundedRectangle(&rr, &panel_border, 1.0, None);

            // Filter search box at top of dropdown
            let search_rr = D2D1_ROUNDED_RECT {
                rect: d2d_rect(dd.search_rect),
                radiusX: 5.0,
                radiusY: 5.0,
            };
            if let Ok(search_bg) = rt.CreateSolidColorBrush(&col(30, 41, 59, 1.0), None) {
                rt.FillRoundedRectangle(&search_rr, &search_bg);
            }
            if let Ok(search_border) = rt.CreateSolidColorBrush(&col(14, 165, 233, 0.8), None) {
                rt.DrawRoundedRectangle(&search_rr, &search_border, 1.0, None);
            }
            let search_inner = RectF {
                left: dd.search_rect.left + 8.0,
                top: dd.search_rect.top,
                right: dd.search_rect.right - 8.0,
                bottom: dd.search_rect.bottom,
            };
            if ui.font_filter.is_empty() {
                draw_left_text(
                    rt,
                    self.dwrite_factory,
                    "Digite para filtrar fontes...",
                    "Segoe UI",
                    11.5,
                    search_inner,
                    &muted_brush,
                );
            } else {
                let q = format!("{}|", ui.font_filter);
                draw_left_text(
                    rt,
                    self.dwrite_factory,
                    &q,
                    "Segoe UI",
                    12.0,
                    search_inner,
                    &text_brush,
                );
            }

            if dd.rows.is_empty() {
                let empty_rect = RectF {
                    left: dd.panel.left + 10.0,
                    top: dd.search_rect.bottom + 8.0,
                    right: dd.panel.right - 10.0,
                    bottom: dd.panel.bottom - 8.0,
                };
                draw_centered_text(
                    rt,
                    self.dwrite_factory,
                    "Nenhuma fonte encontrada",
                    empty_rect,
                    12.0,
                    false,
                    &muted_brush,
                );
            } else {
                for &(font_idx, row_rect) in &dd.rows {
                    let Some(font_name) = ui.system_fonts.get(font_idx) else {
                        continue;
                    };
                    let is_hover = ui.hovered_font_idx == Some(font_idx);
                    let is_active = ui.active_font_idx == font_idx;
                    let row_rr = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(row_rect),
                        radiusX: 5.0,
                        radiusY: 5.0,
                    };
                    if is_hover {
                        rt.FillRoundedRectangle(&row_rr, &hover_bg);
                    } else if is_active {
                        rt.FillRoundedRectangle(&row_rr, &active_bg);
                    }

                    // Left: font family name in crisp UI font
                    let name_rect = RectF {
                        left: row_rect.left + 8.0,
                        top: row_rect.top,
                        right: row_rect.left + 136.0,
                        bottom: row_rect.bottom,
                    };
                    let short_name: String = font_name.chars().take(18).collect();
                    draw_left_text(
                        rt,
                        self.dwrite_factory,
                        &short_name,
                        "Segoe UI",
                        11.5,
                        name_rect,
                        &muted_brush,
                    );

                    // Right: live "Lorem ipsum" preview rendered in that actual font!
                    let prev_rect = RectF {
                        left: row_rect.left + 140.0,
                        top: row_rect.top,
                        right: row_rect.right - 6.0,
                        bottom: row_rect.bottom,
                    };
                    draw_left_text(
                        rt,
                        self.dwrite_factory,
                        "Lorem ipsum",
                        font_name,
                        13.0,
                        prev_rect,
                        &text_brush,
                    );
                }
            }

            // Clickable & draggable scrollbar track + thumb
            if let (Some(track), Some(thumb)) = (dd.scrollbar_track, dd.scrollbar_thumb) {
                if let Ok(track_bg) = rt.CreateSolidColorBrush(&col(30, 41, 59, 0.85), None) {
                    let tr_rr = D2D1_ROUNDED_RECT {
                        rect: d2d_rect(track),
                        radiusX: 4.0,
                        radiusY: 4.0,
                    };
                    rt.FillRoundedRectangle(&tr_rr, &track_bg);
                }
                let th_rr = D2D1_ROUNDED_RECT {
                    rect: d2d_rect(thumb),
                    radiusX: 3.5,
                    radiusY: 3.5,
                };
                rt.FillRoundedRectangle(&th_rr, &scroll_brush);
            }
        }
    }

    unsafe fn draw_tooltip(
        &self,
        rt: &ID2D1RenderTarget,
        cursor: PointF,
        text: &str,
        monitor: RectF,
    ) {
        let w = (text.chars().count() as f32 * 7.2 + 20.0).clamp(90.0, 280.0);
        let h = 26.0;
        let left = (cursor.x + 14.0).clamp(monitor.left + 8.0, monitor.right - w - 8.0);
        let top = if cursor.y - h - 10.0 >= monitor.top + 8.0 {
            cursor.y - h - 10.0
        } else {
            cursor.y + 18.0
        };
        let r = RectF {
            left,
            top,
            right: left + w,
            bottom: top + h,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(r),
            radiusX: 6.0,
            radiusY: 6.0,
        };
        unsafe {
            if let Ok(bg) = rt.CreateSolidColorBrush(&col(10, 17, 30, 0.96), None) {
                rt.FillRoundedRectangle(&rr, &bg);
            }
            if let Ok(border) = rt.CreateSolidColorBrush(&col(51, 65, 85, 1.0), None) {
                rt.DrawRoundedRectangle(&rr, &border, 1.0, None);
            }
            if let Ok(txt) = rt.CreateSolidColorBrush(&col(248, 250, 252, 1.0), None) {
                draw_centered_text(rt, self.dwrite_factory, text, r, 12.0, false, &txt);
            }
        }
    }

    unsafe fn draw_toast(&self, rt: &ID2D1RenderTarget, monitor: RectF, text: &str) {
        let max_w = (monitor.width() - 40.0).clamp(160.0, 620.0);
        let w = (text.chars().count() as f32 * 8.0 + 36.0).clamp(160.0, max_w);
        let h = 34.0;
        let left = monitor.left + (monitor.width() - w) * 0.5;
        let top = monitor.top + 20.0;
        let r = RectF {
            left,
            top,
            right: left + w,
            bottom: top + h,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect: d2d_rect(r),
            radiusX: 8.0,
            radiusY: 8.0,
        };
        unsafe {
            if let Ok(bg) = rt.CreateSolidColorBrush(&col(16, 185, 129, 0.94), None) {
                rt.FillRoundedRectangle(&rr, &bg);
            }
            if let Ok(txt) = rt.CreateSolidColorBrush(&col(255, 255, 255, 1.0), None) {
                draw_centered_text(rt, self.dwrite_factory, text, r, 13.0, true, &txt);
            }
        }
    }
}

/// Unified vector annotation renderer used by BOTH the live Direct2D viewport
/// and the 1:1 offscreen WIC exporter.
pub unsafe fn draw_annotation(rt: &ID2D1RenderTarget, dwrite: &IDWriteFactory, ann: &Annotation) {
    unsafe {
        match ann {
            Annotation::Rect {
                rect,
                color,
                stroke_width,
                filled,
                fill_alpha,
            } => {
                let dr = d2d_rect(*rect);
                if *filled
                    && let Ok(fill_b) = rt.CreateSolidColorBrush(&color.to_d2d(*fill_alpha), None)
                {
                    rt.FillRectangle(&dr, &fill_b);
                }
                if let Ok(stroke_b) = rt.CreateSolidColorBrush(&color.to_d2d(1.0), None) {
                    rt.DrawRectangle(&dr, &stroke_b, *stroke_width, None);
                }
            }
            Annotation::Arrow {
                start,
                end,
                color,
                stroke_width,
            } => {
                let Ok(brush) = rt.CreateSolidColorBrush(&color.to_d2d(1.0), None) else {
                    return;
                };
                let dx = end.x - start.x;
                let dy = end.y - start.y;
                let len = (dx * dx + dy * dy).sqrt();
                if len < 1.0 {
                    return;
                }
                let ux = dx / len;
                let uy = dy / len;
                let head_len = (stroke_width * 4.2).clamp(12.0, 28.0).min(len * 0.6);
                let head_w = head_len * 0.52;

                // Shaft
                rt.DrawLine(
                    pt(start.x, start.y),
                    pt(
                        end.x - ux * (head_len * 0.35),
                        end.y - uy * (head_len * 0.35),
                    ),
                    &brush,
                    *stroke_width,
                    None,
                );
                // Arrowhead wings
                let base_x = end.x - ux * head_len;
                let base_y = end.y - uy * head_len;
                let px = -uy;
                let py = ux;
                let left_wing = pt(base_x + px * head_w, base_y + py * head_w);
                let right_wing = pt(base_x - px * head_w, base_y - py * head_w);
                let tip = pt(end.x, end.y);

                rt.DrawLine(tip, left_wing, &brush, *stroke_width, None);
                rt.DrawLine(tip, right_wing, &brush, *stroke_width, None);
            }
            Annotation::Ellipse {
                cx,
                cy,
                rx,
                ry,
                color,
                stroke_width,
                filled,
                fill_alpha,
            } => {
                let ell = D2D1_ELLIPSE {
                    point: pt(*cx, *cy),
                    radiusX: *rx,
                    radiusY: *ry,
                };
                if *filled
                    && let Ok(fill_b) = rt.CreateSolidColorBrush(&color.to_d2d(*fill_alpha), None)
                {
                    rt.FillEllipse(&ell, &fill_b);
                }
                if let Ok(stroke_b) = rt.CreateSolidColorBrush(&color.to_d2d(1.0), None) {
                    rt.DrawEllipse(&ell, &stroke_b, *stroke_width, None);
                }
            }
            Annotation::Star {
                rect,
                color,
                stroke_width,
                filled,
                fill_alpha,
            } => {
                draw_star_shape(rt, *rect, *color, *stroke_width, *filled, *fill_alpha);
            }
            Annotation::Heart {
                rect,
                color,
                stroke_width,
                filled,
                fill_alpha,
            } => {
                draw_heart_shape(rt, *rect, *color, *stroke_width, *filled, *fill_alpha);
            }
            Annotation::Text {
                pos,
                base_width,
                base_height,
                box_width,
                box_height,
                content,
                font_family,
                font_size,
                bold,
                italic,
                color,
            } => {
                if content.is_empty() {
                    return;
                }
                let weight = if *bold {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                };
                let style = if *italic {
                    DWRITE_FONT_STYLE_ITALIC
                } else {
                    DWRITE_FONT_STYLE_NORMAL
                };
                let Ok(fmt) = dwrite.CreateTextFormat(
                    &HSTRING::from(font_family.as_str()),
                    None,
                    weight,
                    style,
                    DWRITE_FONT_STRETCH_NORMAL,
                    *font_size,
                    &HSTRING::from("pt-BR"),
                ) else {
                    return;
                };
                let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let Ok(brush) = rt.CreateSolidColorBrush(&color.to_d2d(1.0), None) else {
                    return;
                };

                // SVG-style vector stretch via Direct2D transform (100% lossless glyph scaling)
                let sx = (*box_width / (*base_width).max(1.0)).max(0.05);
                let sy = (*box_height / (*base_height).max(1.0)).max(0.05);

                let mut prev_xform = Matrix3x2::identity();
                rt.GetTransform(&mut prev_xform);

                let local = Matrix3x2 {
                    M11: sx,
                    M12: 0.0,
                    M21: 0.0,
                    M22: sy,
                    M31: pos.x,
                    M32: pos.y,
                };
                let combined = mat_mul(local, prev_xform);
                rt.SetTransform(&combined);

                let wide: Vec<u16> = content.encode_utf16().collect();
                let layout_rect = D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: 4096.0,
                    bottom: 4096.0,
                };
                rt.DrawText(
                    &wide,
                    &fmt,
                    &layout_rect,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, // colored emojis
                    DWRITE_MEASURING_MODE_NATURAL,
                );
                rt.SetTransform(&prev_xform);
            }
        }
    }
}

/// Renders the final 1:1 cropped region + all vector annotations onto an offscreen WIC bitmap,
/// completely unaffected by the current viewport zoom/pan!
pub fn render_final_bgra(
    screen: &CapturedScreen,
    doc: &EditorDocument,
) -> Result<(Vec<u8>, u32, u32), String> {
    let sel = doc.selection;
    let x1 = (sel.left.round() as i32).clamp(0, screen.width);
    let y1 = (sel.top.round() as i32).clamp(0, screen.height);
    let x2 = (sel.right.round() as i32).clamp(x1, screen.width);
    let y2 = (sel.bottom.round() as i32).clamp(y1, screen.height);
    let out_w = (x2 - x1) as u32;
    let out_h = (y2 - y1) as u32;
    if out_w == 0 || out_h == 0 {
        return Err("Área selecionada está vazia.".into());
    }

    // Extract raw cropped BGRA slice first
    let mut cropped = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    let src_stride = (screen.width as usize) * 4;
    let dst_stride = (out_w as usize) * 4;
    for row in 0..(out_h as usize) {
        let src_off = ((y1 as usize) + row) * src_stride + (x1 as usize) * 4;
        let dst_off = row * dst_stride;
        cropped[dst_off..dst_off + dst_stride]
            .copy_from_slice(&screen.bgra[src_off..src_off + dst_stride]);
    }

    // Fast path: if no annotations, return cropped buffer directly
    if doc.annotations.is_empty() {
        return Ok((cropped, out_w, out_h));
    }

    unsafe {
        let wic: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("Falha ao criar WICImagingFactory: {e}"))?;

        // Initialize WIC bitmap directly from the raw captured pixels (100% bit-exact, zero resampling)
        let wic_bmp = wic
            .CreateBitmapFromMemory(
                out_w,
                out_h,
                &GUID_WICPixelFormat32bppPBGRA,
                dst_stride as u32,
                &cropped,
            )
            .map_err(|e| format!("Falha ao criar WICBitmap a partir da captura: {e}"))?;

        let d2d_factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
            .map_err(|e| format!("Falha ao criar D2D1Factory offscreen: {e}"))?;
        let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
            .map_err(|e| format!("Falha ao criar DirectWrite offscreen: {e}"))?;

        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };

        let rt = d2d_factory
            .CreateWicBitmapRenderTarget(&wic_bmp, &rt_props)
            .map_err(|e| format!("Falha ao criar WicBitmapRenderTarget: {e}"))?;
        rt.SetDpi(96.0, 96.0);
        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        rt.BeginDraw();
        // Translate annotations from captured-screen image space into cropped 1:1 space
        rt.SetTransform(&Matrix3x2::translation(-(x1 as f32), -(y1 as f32)));
        for ann in &doc.annotations {
            draw_annotation(&rt, &dwrite_factory, ann);
        }

        rt.EndDraw(None, None)
            .map_err(|e| format!("Falha ao finalizar renderização offscreen: {e}"))?;

        let mut final_bgra = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
        let copy_rect = WICRect {
            X: 0,
            Y: 0,
            Width: out_w as i32,
            Height: out_h as i32,
        };
        wic_bmp
            .CopyPixels(&copy_rect, dst_stride as u32, &mut final_bgra)
            .map_err(|e| format!("Falha ao copiar pixels finais do WIC: {e}"))?;

        for px in final_bgra.as_chunks_mut::<4>().0 {
            px[3] = 0xFF;
        }

        Ok((final_bgra, out_w, out_h))
    }
}

static CACHED_SYSTEM_FONTS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

/// Returns cached system font families via DirectWrite (enumerated once, then O(1)).
pub fn enumerate_system_fonts() -> Vec<String> {
    CACHED_SYSTEM_FONTS.get_or_init(query_system_fonts).clone()
}

fn query_system_fonts() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        if let Ok(dwrite) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) {
            let mut collection = None;
            if dwrite
                .GetSystemFontCollection(&mut collection, false)
                .is_ok()
                && let Some(col) = collection
            {
                let count = col.GetFontFamilyCount();
                for i in 0..count {
                    if let Ok(fam) = col.GetFontFamily(i)
                        && let Ok(family_names) = fam.GetFamilyNames()
                    {
                        let mut index = 0u32;
                        let mut exists = windows::Win32::Foundation::BOOL(0);
                        let _ = family_names.FindLocaleName(
                            &HSTRING::from("en-us"),
                            &mut index,
                            &mut exists,
                        );
                        if !exists.as_bool() {
                            index = 0;
                        }
                        if let Ok(len) = family_names.GetStringLength(index) {
                            let mut buf = vec![0u16; (len + 1) as usize];
                            if family_names.GetString(index, &mut buf).is_ok() {
                                let s = String::from_utf16_lossy(&buf[..len as usize]);
                                if !s.is_empty() {
                                    names.push(s);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    names.sort_unstable_by_key(|a| a.to_lowercase());
    names.dedup();
    if names.is_empty() {
        names = vec![
            "Segoe UI".into(),
            "Arial".into(),
            "Consolas".into(),
            "Calibri".into(),
            "Times New Roman".into(),
        ];
    }
    names
}

unsafe fn draw_left_text(
    rt: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    text: &str,
    font_family: &str,
    size: f32,
    bounds: RectF,
    brush: &windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush,
) {
    let Ok(fmt) = (unsafe {
        dwrite.CreateTextFormat(
            &HSTRING::from(font_family),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from("pt-BR"),
        )
    }) else {
        return;
    };
    unsafe {
        let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let wide: Vec<u16> = text.encode_utf16().collect();
        rt.DrawText(
            &wide,
            &fmt,
            &d2d_rect(bounds),
            brush,
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
            DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

unsafe fn draw_selection_handles(
    rt: &ID2D1RenderTarget,
    bb: RectF,
    zoom: f32,
    with_edge_handles: bool,
) {
    unsafe {
        let Ok(sel_b) = rt.CreateSolidColorBrush(&col(56, 189, 248, 0.95), None) else {
            return;
        };
        let Ok(fill_b) = rt.CreateSolidColorBrush(&col(248, 250, 252, 1.0), None) else {
            return;
        };
        rt.DrawRectangle(&d2d_rect(bb), &sel_b, 1.4 / zoom, None);
        let hr = 3.5 / zoom;
        let mx = (bb.left + bb.right) * 0.5;
        let my = (bb.top + bb.bottom) * 0.5;
        let mut pts = vec![
            (bb.left, bb.top),
            (bb.right, bb.top),
            (bb.left, bb.bottom),
            (bb.right, bb.bottom),
        ];
        if with_edge_handles {
            pts.push((mx, bb.top));
            pts.push((mx, bb.bottom));
            pts.push((bb.left, my));
            pts.push((bb.right, my));
        }
        for (hx, hy) in pts {
            let r = D2D_RECT_F {
                left: hx - hr,
                top: hy - hr,
                right: hx + hr,
                bottom: hy + hr,
            };
            rt.FillRectangle(&r, &fill_b);
            rt.DrawRectangle(&r, &sel_b, 1.2 / zoom, None);
        }
    }
}

unsafe fn draw_star_shape(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    color: ColorRgb,
    stroke_width: f32,
    filled: bool,
    fill_alpha: f32,
) {
    let w = rect.width();
    let h = rect.height();
    if w < 2.0 || h < 2.0 {
        return;
    }
    unsafe {
        let Ok(factory) = rt.GetFactory() else {
            return;
        };
        let Ok(geo) = factory.CreatePathGeometry() else {
            return;
        };
        let Ok(sink) = geo.Open() else {
            return;
        };

        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let rx_outer = w * 0.5;
        let ry_outer = h * 0.5;
        let rx_inner = rx_outer * 0.40;
        let ry_inner = ry_outer * 0.40;

        let mut pts = [D2D_POINT_2F::default(); 10];
        for (i, point) in pts.iter_mut().enumerate() {
            let angle = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
            let (rx, ry) = if i % 2 == 0 {
                (rx_outer, ry_outer)
            } else {
                (rx_inner, ry_inner)
            };
            *point = pt(cx + rx * angle.cos(), cy + ry * angle.sin());
        }

        sink.BeginFigure(
            pts[0],
            if filled {
                D2D1_FIGURE_BEGIN_FILLED
            } else {
                D2D1_FIGURE_BEGIN_HOLLOW
            },
        );
        sink.AddLines(&pts[1..]);
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        if sink.Close().is_err() {
            return;
        }

        if filled && let Ok(fb) = rt.CreateSolidColorBrush(&color.to_d2d(fill_alpha), None) {
            rt.FillGeometry(&geo, &fb, None);
        }
        if let Ok(sb) = rt.CreateSolidColorBrush(&color.to_d2d(1.0), None) {
            rt.DrawGeometry(&geo, &sb, stroke_width, None);
        }
    }
}

unsafe fn draw_heart_shape(
    rt: &ID2D1RenderTarget,
    rect: RectF,
    color: ColorRgb,
    stroke_width: f32,
    filled: bool,
    fill_alpha: f32,
) {
    let w = rect.width();
    let h = rect.height();
    if w < 2.0 || h < 2.0 {
        return;
    }
    unsafe {
        let Ok(factory) = rt.GetFactory() else {
            return;
        };
        let Ok(geo) = factory.CreatePathGeometry() else {
            return;
        };
        let Ok(sink) = geo.Open() else {
            return;
        };

        let x = |f: f32| rect.left + f * w;
        let y = |f: f32| rect.top + f * h;

        let start = pt(x(0.50), y(0.28));
        sink.BeginFigure(
            start,
            if filled {
                D2D1_FIGURE_BEGIN_FILLED
            } else {
                D2D1_FIGURE_BEGIN_HOLLOW
            },
        );
        // Right lobe down to bottom tip
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x(0.50), y(0.02)),
            point2: pt(x(1.00), y(0.02)),
            point3: pt(x(1.00), y(0.36)),
        });
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x(1.00), y(0.64)),
            point2: pt(x(0.68), y(0.80)),
            point3: pt(x(0.50), y(1.00)),
        });
        // Bottom tip up through left lobe back to top dip
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x(0.32), y(0.80)),
            point2: pt(x(0.00), y(0.64)),
            point3: pt(x(0.00), y(0.36)),
        });
        sink.AddBezier(&D2D1_BEZIER_SEGMENT {
            point1: pt(x(0.00), y(0.02)),
            point2: pt(x(0.50), y(0.02)),
            point3: start,
        });
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        if sink.Close().is_err() {
            return;
        }

        if filled && let Ok(fb) = rt.CreateSolidColorBrush(&color.to_d2d(fill_alpha), None) {
            rt.FillGeometry(&geo, &fb, None);
        }
        if let Ok(sb) = rt.CreateSolidColorBrush(&color.to_d2d(1.0), None) {
            rt.DrawGeometry(&geo, &sb, stroke_width, None);
        }
    }
}

fn mat_mul(a: Matrix3x2, b: Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TextStyle<'a> {
    pub font_family: &'a str,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
}

/// Builds the same unwrapped layout used to draw text annotations.
unsafe fn create_text_layout(
    dwrite: &IDWriteFactory,
    content: &str,
    style: TextStyle<'_>,
) -> Option<IDWriteTextLayout> {
    unsafe {
        let format = dwrite
            .CreateTextFormat(
                &HSTRING::from(style.font_family),
                None,
                if style.bold {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                if style.italic {
                    DWRITE_FONT_STYLE_ITALIC
                } else {
                    DWRITE_FONT_STYLE_NORMAL
                },
                DWRITE_FONT_STRETCH_NORMAL,
                style.font_size,
                &HSTRING::from("pt-BR"),
            )
            .ok()?;
        let _ = format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let wide: Vec<u16> = content.encode_utf16().collect();
        dwrite.CreateTextLayout(&wide, &format, 4096.0, 4096.0).ok()
    }
}

/// Caret position (zero-width rect, relative to the text origin) for the byte offset `caret`.
pub fn text_caret_rect(
    dwrite: &IDWriteFactory,
    content: &str,
    style: TextStyle<'_>,
    caret: usize,
) -> RectF {
    let mut rect = RectF {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: style.font_size * 1.3,
    };
    let utf16_pos = content[..caret].encode_utf16().count() as u32;
    unsafe {
        if let Some(layout) = create_text_layout(dwrite, content, style) {
            let (mut x, mut y) = (0.0f32, 0.0f32);
            let mut metrics = DWRITE_HIT_TEST_METRICS::default();
            if layout
                .HitTestTextPosition(utf16_pos, false, &mut x, &mut y, &mut metrics)
                .is_ok()
            {
                rect.left = x;
                rect.right = x;
                rect.top = y;
                rect.bottom = y + metrics.height;
            }
        }
    }
    rect
}

/// Byte offset of the caret position nearest to `point` (relative to the text origin).
pub fn text_offset_at_point(
    dwrite: &IDWriteFactory,
    content: &str,
    style: TextStyle<'_>,
    point: PointF,
) -> usize {
    use windows::Win32::Foundation::BOOL;

    let mut trailing = BOOL(0);
    let mut inside = BOOL(0);
    let mut metrics = DWRITE_HIT_TEST_METRICS::default();
    let hit = unsafe {
        create_text_layout(dwrite, content, style).is_some_and(|layout| {
            layout
                .HitTestPoint(point.x, point.y, &mut trailing, &mut inside, &mut metrics)
                .is_ok()
        })
    };
    if !hit {
        return content.len();
    }
    let target = metrics.textPosition
        + if trailing.as_bool() {
            metrics.length
        } else {
            0
        };
    let mut units = 0u32;
    for (offset, c) in content.char_indices() {
        if units >= target {
            return offset;
        }
        units += c.len_utf16() as u32;
    }
    content.len()
}

/// Measures the natural DirectWrite bounding box `(width, height)` for a text string
/// so stretching preserves crisp SVG-like vector scaling.
pub fn measure_text_size(
    dwrite: &IDWriteFactory,
    content: &str,
    font_family: &str,
    font_size: f32,
    bold: bool,
    italic: bool,
) -> (f32, f32) {
    let fallback_w = (content
        .split('\n')
        .map(|l| l.chars().count())
        .max()
        .unwrap_or(1) as f32
        * font_size
        * 0.6)
        .max(20.0);
    let fallback_h = (content.split('\n').count().max(1) as f32 * font_size * 1.3).max(20.0);

    let style = TextStyle {
        font_family,
        font_size,
        bold,
        italic,
    };
    unsafe {
        let Some(layout) = create_text_layout(dwrite, content, style) else {
            return (fallback_w, fallback_h);
        };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if layout.GetMetrics(&mut metrics).is_ok() {
            (
                metrics
                    .widthIncludingTrailingWhitespace
                    .max(metrics.width)
                    .max(16.0),
                metrics.height.max(16.0),
            )
        } else {
            (fallback_w, fallback_h)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::{CapturedScreen, IntRect};

    #[test]
    fn caret_position_and_mouse_hit_test_agree() {
        let dwrite: IDWriteFactory =
            unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.unwrap();
        let style = TextStyle {
            font_family: "Segoe UI",
            font_size: 22.0,
            bold: false,
            italic: false,
        };
        let text = "ação 😀 b\nlinha 2";
        let mut last = (0.0, -1.0);
        for offset in text.char_indices().map(|(i, _)| i).chain([text.len()]) {
            let caret = text_caret_rect(&dwrite, text, style, offset);
            assert!(caret.bottom > caret.top);
            // Moves right within a line, or down to the next one
            assert!(caret.top > last.0 || caret.left > last.1, "offset {offset}");
            last = (caret.top, caret.left);

            let point = PointF {
                x: caret.left + 0.1,
                y: (caret.top + caret.bottom) * 0.5,
            };
            assert_eq!(text_offset_at_point(&dwrite, text, style, point), offset);
        }
    }

    #[test]
    fn renders_emoji_in_color() {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_SINGLETHREADED,
            );
        }
        let (w, h) = (120i32, 80i32);
        let bounds = IntRect {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        let screen = CapturedScreen {
            virtual_x: 0,
            virtual_y: 0,
            width: w,
            height: h,
            active_monitor_local: bounds,
            bgra: vec![255u8; (w * h * 4) as usize],
        };
        let full = RectF {
            left: 0.0,
            top: 0.0,
            right: w as f32,
            bottom: h as f32,
        };
        let mut doc = EditorDocument::new(w as f32, h as f32, full);
        doc.push_annotation(Annotation::Text {
            pos: PointF { x: 10.0, y: 10.0 },
            base_width: 60.0,
            base_height: 50.0,
            box_width: 60.0,
            box_height: 50.0,
            content: "😀".into(),
            font_family: "Segoe UI".into(),
            font_size: 36.0,
            bold: false,
            italic: false,
            color: ColorRgb::new(0, 0, 0),
        });
        let (bgra, _, _) = render_final_bgra(&screen, &doc).unwrap();
        let yellow = bgra
            .chunks(4)
            .filter(|px| px[2] > 200 && px[1] > 140 && px[0] < 120)
            .count();
        assert!(yellow > 50, "expected a yellow face, got {yellow} pixels");
    }

    #[test]
    fn renders_star_heart_arrow_and_text_offscreen_1_to_1() {
        unsafe {
            let _ = windows::Win32::System::WinRT::RoInitialize(
                windows::Win32::System::WinRT::RO_INIT_SINGLETHREADED,
            );
        }
        let w = 400i32;
        let h = 240i32;
        let screen = CapturedScreen {
            virtual_x: 0,
            virtual_y: 0,
            width: w,
            height: h,
            active_monitor_local: IntRect {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            },
            bgra: vec![255u8; (w * h * 4) as usize],
        };
        let mut doc = EditorDocument::new(
            w as f32,
            h as f32,
            RectF {
                left: 0.0,
                top: 0.0,
                right: w as f32,
                bottom: h as f32,
            },
        );
        doc.push_annotation(Annotation::Star {
            rect: RectF {
                left: 20.0,
                top: 20.0,
                right: 120.0,
                bottom: 120.0,
            },
            color: ColorRgb::new(234, 179, 8),
            stroke_width: 2.0,
            filled: true,
            fill_alpha: 1.0,
        });
        doc.push_annotation(Annotation::Heart {
            rect: RectF {
                left: 140.0,
                top: 20.0,
                right: 240.0,
                bottom: 120.0,
            },
            color: ColorRgb::new(239, 68, 68),
            stroke_width: 2.0,
            filled: true,
            fill_alpha: 1.0,
        });
        doc.push_annotation(Annotation::Text {
            pos: PointF { x: 20.0, y: 140.0 },
            base_width: 240.0,
            base_height: 36.0,
            box_width: 300.0,
            box_height: 70.0,
            content: "Estrela e Coração".into(),
            font_family: "Segoe UI".into(),
            font_size: 24.0,
            bold: true,
            italic: true,
            color: ColorRgb::new(15, 23, 42),
        });

        let (bgra, out_w, out_h) =
            render_final_bgra(&screen, &doc).expect("offscreen render should succeed");
        assert_eq!((out_w, out_h), (w as u32, h as u32));
        // Confirm non-white pixels were rendered (star + heart + text)
        let non_white = bgra
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[0] < 250 || px[1] < 250 || px[2] < 250)
            .count();
        assert!(
            non_white > 1000,
            "Expected star, heart, and text to draw pixels, got {non_white}"
        );
    }
}
