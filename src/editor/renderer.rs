use std::ffi::c_void;

use windows::Win32::Foundation::HWND as WinHwnd;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RENDER_TARGET_PROPERTIES, D2D1_ROUNDED_RECT,
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1RenderTarget,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_ITALIC,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_ALIGNMENT_LEADING, DWriteCreateFactory,
    IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory, WICBitmapCacheOnLoad,
    WICRect,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{HSTRING, Interface};
use windows::Foundation::Numerics::Matrix3x2;

use crate::capture::CapturedScreen;

use super::icons::{draw_action_icon, draw_centered_text, draw_tool_icon};
use super::layout::{ActionButtonId, EditorLayout, ShapeFillFlags, StyleButtonId, ToolButtonId};
use super::model::{Annotation, ColorRgb, EditorDocument, PRESET_COLORS, PointF, RectF, ToolKind};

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
    pub font_size: f32,
    pub font_bold: bool,
    pub font_italic: bool,
    pub preview_annotation: Option<&'a Annotation>,
    pub crop_preview_rect: Option<RectF>,
    pub text_editing: Option<(PointF, &'a str)>,
    pub hovered_tooltip: Option<(PointF, &'a str)>,
    pub hovered_tool: Option<ToolButtonId>,
    pub hovered_action: Option<ActionButtonId>,
    pub hovered_style: Option<StyleButtonId>,
    pub status_toast: Option<&'a str>,
    pub layout: Option<&'a EditorLayout>,
    pub monitor_rect: RectF,
}

pub struct EditorRenderer {
    pub _d2d_factory: ID2D1Factory,
    pub dwrite_factory: IDWriteFactory,
    pub target: ID2D1HwndRenderTarget,
    pub screen_bitmap: ID2D1Bitmap,
    pub width: u32,
    pub height: u32,
}

impl EditorRenderer {
    pub fn new(hwnd: windows_sys::Win32::Foundation::HWND, screen: &CapturedScreen) -> Result<Self, String> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("Falha ao inicializar Direct2D: {e}"))?;
            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("Falha ao inicializar DirectWrite: {e}"))?;

            let mut rt_props = D2D1_RENDER_TARGET_PROPERTIES::default();
            rt_props.pixelFormat = D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            };
            // Force 96 DPI (1:1 physical pixels) so screen coordinates match captured pixels
            rt_props.dpiX = 96.0;
            rt_props.dpiY = 96.0;

            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: WinHwnd(hwnd),
                pixelSize: D2D_SIZE_U {
                    width: screen.width as u32,
                    height: screen.height as u32,
                },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };

            let target = d2d_factory
                .CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .map_err(|e| format!("Falha ao criar HwndRenderTarget: {e}"))?;
            target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

            let bmp_props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let screen_bitmap = target
                .CreateBitmap(
                    D2D_SIZE_U {
                        width: screen.width as u32,
                        height: screen.height as u32,
                    },
                    Some(screen.bgra.as_ptr() as *const c_void),
                    (screen.width as u32) * 4,
                    &bmp_props,
                )
                .map_err(|e| format!("Falha ao criar bitmap Direct2D: {e}"))?;

            Ok(Self {
                _d2d_factory: d2d_factory,
                dwrite_factory,
                target,
                screen_bitmap,
                width: screen.width as u32,
                height: screen.height as u32,
            })
        }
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

            // 1. Draw full captured desktop background
            rt.DrawBitmap(
                &self.screen_bitmap,
                Some(&full_rect),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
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
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            Some(&dr),
                        );
                        if let Ok(border_brush) = rt.CreateSolidColorBrush(&col(14, 165, 233, 1.0), None) {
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

                // Draw bright original pixels inside selection bounds (in image space)
                rt.DrawBitmap(
                    &self.screen_bitmap,
                    Some(&sel_d2d),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    Some(&sel_d2d),
                );

                // Draw all committed vector annotations in image space
                for ann in &doc.annotations {
                    draw_annotation(&rt, &self.dwrite_factory, ann);
                }

                // Draw selection highlight box + corner handles when an annotation is selected
                if ui.active_tool == ToolKind::Select {
                    if let Some(sel_idx) = doc.selected_annotation {
                        if let Some(ann) = doc.annotations.get(sel_idx) {
                            let bb = ann.bounding_box().expanded(5.0 / z);
                            if let Ok(sel_b) = rt.CreateSolidColorBrush(&col(56, 189, 248, 0.95), None) {
                                rt.DrawRectangle(&d2d_rect(bb), &sel_b, 1.5 / z, None);
                                let hr = 3.5 / z;
                                for &(hx, hy) in &[
                                    (bb.left, bb.top),
                                    (bb.right, bb.top),
                                    (bb.left, bb.bottom),
                                    (bb.right, bb.bottom),
                                ] {
                                    rt.FillRectangle(
                                        &D2D_RECT_F {
                                            left: hx - hr,
                                            top: hy - hr,
                                            right: hx + hr,
                                            bottom: hy + hr,
                                        },
                                        &sel_b,
                                    );
                                }
                            }
                        }
                    }
                }

                // Draw live shape preview
                if let Some(prev) = ui.preview_annotation {
                    draw_annotation(&rt, &self.dwrite_factory, prev);
                }

                // Draw inline text being typed
                if let Some((pos, content)) = ui.text_editing {
                    let preview_txt = format!("{content}|");
                    let ann = Annotation::Text {
                        pos,
                        content: preview_txt,
                        font_family: ui.font_family.to_string(),
                        font_size: ui.font_size,
                        bold: ui.font_bold,
                        italic: ui.font_italic,
                        color: ui.active_color,
                    };
                    draw_annotation(&rt, &self.dwrite_factory, &ann);
                }

                // Draw crop preview rectangle (in image space)
                if let Some(crop_r) = ui.crop_preview_rect {
                    if let Ok(crop_brush) = rt.CreateSolidColorBrush(&col(250, 204, 21, 1.0), None) {
                        rt.DrawRectangle(&d2d_rect(crop_r), &crop_brush, 2.0 / z, None);
                    }
                }

                rt.SetTransform(&Matrix3x2::identity());
                rt.PopAxisAlignedClip();

                // Crisp cyan selection border
                if let Ok(border_brush) = rt.CreateSolidColorBrush(&col(14, 165, 233, 1.0), None) {
                    rt.DrawRectangle(&sel_d2d, &border_brush, 2.0, None);
                }

                // Dimensions + Zoom badge
                let zoom_pct = (doc.viewport.zoom * 100.0).round() as u32;
                self.draw_dimensions_pill(&rt, sel, zoom_pct);

                // Draw floating panels (Tools, Actions, Style)
                if let Some(layout) = ui.layout {
                    self.draw_panels(&rt, layout, ui, zoom_pct);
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
                    &self.dwrite_factory,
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
            format!("{} × {} px", sel.width().round() as i32, sel.height().round() as i32)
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
        let top = if sel.top >= 32.0 { sel.top - h - 6.0 } else { sel.top + 8.0 };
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
                draw_centered_text(rt, &self.dwrite_factory, &label, r, 11.5, false, &txt);
            }
        }
    }

    unsafe fn draw_panels(
        &self,
        rt: &ID2D1RenderTarget,
        layout: &EditorLayout,
        ui: &LiveRenderState<'_>,
        zoom_pct: u32,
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
                draw_tool_icon(rt, &self.dwrite_factory, btn.id, btn.rect, icon_col, ui.fills);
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
                } else if btn.id == ActionButtonId::Copy {
                    if let Ok(primary_subtle) = rt.CreateSolidColorBrush(&col(14, 165, 233, 0.25), None) {
                        rt.FillRoundedRectangle(&rr, &primary_subtle);
                    }
                }
                let icon_col = if btn.id == ActionButtonId::Copy {
                    col(56, 189, 248, 1.0)
                } else {
                    col(226, 232, 240, 1.0)
                };
                draw_action_icon(rt, &self.dwrite_factory, btn.id, btn.rect, icon_col, zoom_pct);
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
                            draw_centered_text(rt, &self.dwrite_factory, "🎨", btn.rect, 13.0, false, &text_brush);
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
                            draw_centered_text(rt, &self.dwrite_factory, lbl, btn.rect, 11.0, true, &text_brush);
                        }
                        StyleButtonId::FontPrev => {
                            if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(rt, &self.dwrite_factory, "‹", btn.rect, 15.0, true, &text_brush);
                        }
                        StyleButtonId::FontNext => {
                            if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(rt, &self.dwrite_factory, "›", btn.rect, 15.0, true, &text_brush);
                        }
                        StyleButtonId::FontSizeDown => {
                            if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(rt, &self.dwrite_factory, "-", btn.rect, 15.0, true, &text_brush);
                        }
                        StyleButtonId::FontSizeUp => {
                            if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(rt, &self.dwrite_factory, "+", btn.rect, 14.0, true, &text_brush);
                        }
                        StyleButtonId::BoldToggle => {
                            if ui.font_bold {
                                rt.FillRoundedRectangle(&rr, &active_bg);
                            } else if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(rt, &self.dwrite_factory, "B", btn.rect, 13.5, true, &text_brush);
                        }
                        StyleButtonId::ItalicToggle => {
                            if ui.font_italic {
                                rt.FillRoundedRectangle(&rr, &active_bg);
                            } else if is_hover {
                                rt.FillRoundedRectangle(&rr, &hover_bg);
                            }
                            draw_centered_text(rt, &self.dwrite_factory, "I", btn.rect, 13.5, true, &text_brush);
                        }
                    }
                }

                if let Some(fr) = layout.font_label_rect {
                    let short_font: String = ui.font_family.chars().take(16).collect();
                    draw_centered_text(rt, &self.dwrite_factory, &short_font, fr, 12.0, false, &text_brush);
                }
                if let Some(sr) = layout.font_size_rect {
                    let sz_txt = format!("{}", ui.font_size.round() as i32);
                    draw_centered_text(rt, &self.dwrite_factory, &sz_txt, sr, 12.0, true, &muted_brush);
                }
            }
        }
    }

    unsafe fn draw_tooltip(&self, rt: &ID2D1RenderTarget, cursor: PointF, text: &str, monitor: RectF) {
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
                draw_centered_text(rt, &self.dwrite_factory, text, r, 12.0, false, &txt);
            }
        }
    }

    unsafe fn draw_toast(&self, rt: &ID2D1RenderTarget, monitor: RectF, text: &str) {
        let w = (text.chars().count() as f32 * 8.0 + 36.0).clamp(160.0, 420.0);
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
                draw_centered_text(rt, &self.dwrite_factory, text, r, 13.0, true, &txt);
            }
        }
    }
}

/// Unified vector annotation renderer used by BOTH the live Direct2D viewport
/// and the 1:1 offscreen WIC exporter.
pub unsafe fn draw_annotation(
    rt: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    ann: &Annotation,
) {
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
                if *filled {
                    if let Ok(fill_b) = rt.CreateSolidColorBrush(&color.to_d2d(*fill_alpha), None) {
                        rt.FillRectangle(&dr, &fill_b);
                    }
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
                    pt(end.x - ux * (head_len * 0.35), end.y - uy * (head_len * 0.35)),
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
                if *filled {
                    if let Ok(fill_b) = rt.CreateSolidColorBrush(&color.to_d2d(*fill_alpha), None) {
                        rt.FillEllipse(&ell, &fill_b);
                    }
                }
                if let Ok(stroke_b) = rt.CreateSolidColorBrush(&color.to_d2d(1.0), None) {
                    rt.DrawEllipse(&ell, &stroke_b, *stroke_width, None);
                }
            }
            Annotation::Text {
                pos,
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
                let Ok(brush) = rt.CreateSolidColorBrush(&color.to_d2d(1.0), None) else {
                    return;
                };
                let wide: Vec<u16> = content.encode_utf16().collect();
                let layout_rect = D2D_RECT_F {
                    left: pos.x,
                    top: pos.y,
                    right: pos.x + 4096.0,
                    bottom: pos.y + 4096.0,
                };
                rt.DrawText(
                    &wide,
                    &fmt,
                    &layout_rect,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_NONE,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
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

        let wic_bmp = wic
            .CreateBitmap(out_w, out_h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)
            .map_err(|e| format!("Falha ao criar WICBitmap: {e}"))?;

        let d2d_factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
            .map_err(|e| format!("Falha ao criar D2D1Factory offscreen: {e}"))?;
        let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
            .map_err(|e| format!("Falha ao criar DirectWrite offscreen: {e}"))?;

        let mut rt_props = D2D1_RENDER_TARGET_PROPERTIES::default();
        rt_props.pixelFormat = D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        };
        rt_props.dpiX = 96.0;
        rt_props.dpiY = 96.0;

        let rt = d2d_factory
            .CreateWicBitmapRenderTarget(&wic_bmp, &rt_props)
            .map_err(|e| format!("Falha ao criar WicBitmapRenderTarget: {e}"))?;
        rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);

        let bmp_props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let base_bmp = rt
            .CreateBitmap(
                D2D_SIZE_U {
                    width: out_w,
                    height: out_h,
                },
                Some(cropped.as_ptr() as *const c_void),
                dst_stride as u32,
                &bmp_props,
            )
            .map_err(|e| format!("Falha ao carregar imagem base no WIC: {e}"))?;

        rt.BeginDraw();
        rt.SetTransform(&Matrix3x2::identity());
        let dst_rect = D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: out_w as f32,
            bottom: out_h as f32,
        };
        rt.DrawBitmap(
            &base_bmp,
            Some(&dst_rect),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            None,
        );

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

        for px in final_bgra.chunks_exact_mut(4) {
            px[3] = 0xFF;
        }

        Ok((final_bgra, out_w, out_h))
    }
}

/// Enumerates installed system font families via DirectWrite (sorted alphabetically,
/// with popular UI fonts placed easily accessible).
pub fn enumerate_system_fonts() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        if let Ok(dwrite) = DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) {
            let mut collection = None;
            if dwrite.GetSystemFontCollection(&mut collection, false).is_ok() {
                if let Some(col) = collection {
                    let count = col.GetFontFamilyCount();
                    for i in 0..count {
                        if let Ok(fam) = col.GetFontFamily(i) {
                            if let Ok(family_names) = fam.GetFamilyNames() {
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
        }
    }

    names.sort_unstable_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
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
