use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, IDWriteFactory,
};
use windows::core::HSTRING;

use super::layout::{ActionButtonId, ToolButtonId};
use super::model::{RectF, ToolKind};

fn pt(x: f32, y: f32) -> D2D_POINT_2F {
    D2D_POINT_2F { x, y }
}

fn rect_f(l: f32, t: f32, r: f32, b: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: l,
        top: t,
        right: r,
        bottom: b,
    }
}

pub unsafe fn draw_centered_text(
    rt: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    text: &str,
    bounds: RectF,
    size: f32,
    bold: bool,
    brush: &ID2D1SolidColorBrush,
) {
    let weight = if bold {
        DWRITE_FONT_WEIGHT_BOLD
    } else {
        windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT_SEMI_BOLD
    };
    let Ok(fmt) = (unsafe {
        dwrite.CreateTextFormat(
            &HSTRING::from("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from("pt-BR"),
        )
    }) else {
        return;
    };
    unsafe {
        let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        let wide: Vec<u16> = text.encode_utf16().collect();
        rt.DrawText(
            &wide,
            &fmt,
            &rect_f(bounds.left, bounds.top, bounds.right, bounds.bottom),
            brush,
            windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_NONE,
            windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
        );
    }
}

pub unsafe fn draw_tool_icon(
    rt: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    id: ToolButtonId,
    bounds: RectF,
    color: D2D1_COLOR_F,
) {
    let Ok(brush) = (unsafe { rt.CreateSolidColorBrush(&color, None) }) else {
        return;
    };
    let cx = (bounds.left + bounds.right) * 0.5;
    let cy = (bounds.top + bounds.bottom) * 0.5;
    let r = (bounds.width().min(bounds.height())) * 0.30;

    unsafe {
        match id {
            ToolButtonId::Tool(ToolKind::RectOutline) => {
                rt.DrawRectangle(&rect_f(cx - r, cy - r * 0.78, cx + r, cy + r * 0.78), &brush, 1.8, None);
            }
            ToolButtonId::Tool(ToolKind::RectFilled) => {
                rt.FillRectangle(&rect_f(cx - r, cy - r * 0.78, cx + r, cy + r * 0.78), &brush);
            }
            ToolButtonId::Tool(ToolKind::Arrow) => {
                let x1 = cx - r * 0.85;
                let y1 = cy + r * 0.85;
                let x2 = cx + r * 0.85;
                let y2 = cy - r * 0.85;
                rt.DrawLine(pt(x1, y1), pt(x2, y2), &brush, 2.0, None);
                rt.DrawLine(pt(x2, y2), pt(x2 - r * 0.75, y2), &brush, 2.0, None);
                rt.DrawLine(pt(x2, y2), pt(x2, y2 + r * 0.75), &brush, 2.0, None);
            }
            ToolButtonId::Tool(ToolKind::CircleOutline) => {
                let ell = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: r * 0.88,
                    radiusY: r * 0.88,
                };
                rt.DrawEllipse(&ell, &brush, 1.8, None);
            }
            ToolButtonId::Tool(ToolKind::CircleFilled) => {
                let ell = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: r * 0.88,
                    radiusY: r * 0.88,
                };
                rt.FillEllipse(&ell, &brush);
            }
            ToolButtonId::Tool(ToolKind::EllipseOutline) => {
                let ell = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: r * 1.05,
                    radiusY: r * 0.62,
                };
                rt.DrawEllipse(&ell, &brush, 1.8, None);
            }
            ToolButtonId::Tool(ToolKind::EllipseFilled) => {
                let ell = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: r * 1.05,
                    radiusY: r * 0.62,
                };
                rt.FillEllipse(&ell, &brush);
            }
            ToolButtonId::Tool(ToolKind::Text) => {
                draw_centered_text(rt, dwrite, "T", bounds, 16.0, true, &brush);
            }
            ToolButtonId::Tool(ToolKind::Crop) => {
                // Classic overlapping crop corner brackets
                let d = r * 0.85;
                let ext = r * 0.35;
                // Vertical left + horizontal bottom
                rt.DrawLine(pt(cx - d * 0.55, cy - d - ext), pt(cx - d * 0.55, cy + d * 0.55), &brush, 1.8, None);
                rt.DrawLine(pt(cx - d * 0.55, cy + d * 0.55), pt(cx + d + ext, cy + d * 0.55), &brush, 1.8, None);
                // Horizontal top + vertical right
                rt.DrawLine(pt(cx - d - ext, cy - d * 0.55), pt(cx + d * 0.55, cy - d * 0.55), &brush, 1.8, None);
                rt.DrawLine(pt(cx + d * 0.55, cy - d * 0.55), pt(cx + d * 0.55, cy + d + ext), &brush, 1.8, None);
            }
            ToolButtonId::QrCode => {
                // 3 finder squares + bottom-right data dots
                let s = r * 0.68;
                let g = r * 0.22;
                rt.DrawRectangle(&rect_f(cx - g - s, cy - g - s, cx - g, cy - g), &brush, 1.6, None);
                rt.DrawRectangle(&rect_f(cx + g, cy - g - s, cx + g + s, cy - g), &brush, 1.6, None);
                rt.DrawRectangle(&rect_f(cx - g - s, cy + g, cx - g, cy + g + s), &brush, 1.6, None);
                // Bottom-right data modules
                let m = s * 0.42;
                rt.FillRectangle(&rect_f(cx + g, cy + g, cx + g + m, cy + g + m), &brush);
                rt.FillRectangle(&rect_f(cx + g + m + 1.5, cy + g + m + 1.5, cx + g + s, cy + g + s), &brush);
            }
            ToolButtonId::Ocr => {
                // Viewfinder corners with "A" inside
                let d = r * 0.98;
                let arm = r * 0.45;
                // TL
                rt.DrawLine(pt(cx - d, cy - d + arm), pt(cx - d, cy - d), &brush, 1.6, None);
                rt.DrawLine(pt(cx - d, cy - d), pt(cx - d + arm, cy - d), &brush, 1.6, None);
                // TR
                rt.DrawLine(pt(cx + d - arm, cy - d), pt(cx + d, cy - d), &brush, 1.6, None);
                rt.DrawLine(pt(cx + d, cy - d), pt(cx + d, cy - d + arm), &brush, 1.6, None);
                // BL
                rt.DrawLine(pt(cx - d, cy + d - arm), pt(cx - d, cy + d), &brush, 1.6, None);
                rt.DrawLine(pt(cx - d, cy + d), pt(cx - d + arm, cy + d), &brush, 1.6, None);
                // BR
                rt.DrawLine(pt(cx + d - arm, cy + d), pt(cx + d, cy + d), &brush, 1.6, None);
                rt.DrawLine(pt(cx + d, cy + d), pt(cx + d, cy + d - arm), &brush, 1.6, None);
                draw_centered_text(rt, dwrite, "A", bounds, 12.0, true, &brush);
            }
        }
    }
}

pub unsafe fn draw_action_icon(
    rt: &ID2D1RenderTarget,
    dwrite: &IDWriteFactory,
    id: ActionButtonId,
    bounds: RectF,
    color: D2D1_COLOR_F,
    zoom_percent: u32,
) {
    let Ok(brush) = (unsafe { rt.CreateSolidColorBrush(&color, None) }) else {
        return;
    };
    let cx = (bounds.left + bounds.right) * 0.5;
    let cy = (bounds.top + bounds.bottom) * 0.5;
    let r = (bounds.width().min(bounds.height())) * 0.28;

    unsafe {
        match id {
            ActionButtonId::Undo => {
                // Curved-style left undo arrow
                rt.DrawLine(pt(cx - r * 0.7, cy - r * 0.2), pt(cx + r * 0.5, cy - r * 0.2), &brush, 1.8, None);
                rt.DrawLine(pt(cx + r * 0.5, cy - r * 0.2), pt(cx + r * 0.5, cy + r * 0.55), &brush, 1.8, None);
                rt.DrawLine(pt(cx + r * 0.5, cy + r * 0.55), pt(cx - r * 0.3, cy + r * 0.55), &brush, 1.8, None);
                rt.DrawLine(pt(cx - r * 0.7, cy - r * 0.2), pt(cx - r * 0.2, cy - r * 0.7), &brush, 1.8, None);
                rt.DrawLine(pt(cx - r * 0.7, cy - r * 0.2), pt(cx - r * 0.2, cy + r * 0.3), &brush, 1.8, None);
            }
            ActionButtonId::Redo => {
                rt.DrawLine(pt(cx + r * 0.7, cy - r * 0.2), pt(cx - r * 0.5, cy - r * 0.2), &brush, 1.8, None);
                rt.DrawLine(pt(cx - r * 0.5, cy - r * 0.2), pt(cx - r * 0.5, cy + r * 0.55), &brush, 1.8, None);
                rt.DrawLine(pt(cx - r * 0.5, cy + r * 0.55), pt(cx + r * 0.3, cy + r * 0.55), &brush, 1.8, None);
                rt.DrawLine(pt(cx + r * 0.7, cy - r * 0.2), pt(cx + r * 0.2, cy - r * 0.7), &brush, 1.8, None);
                rt.DrawLine(pt(cx + r * 0.7, cy - r * 0.2), pt(cx + r * 0.2, cy + r * 0.3), &brush, 1.8, None);
            }
            ActionButtonId::ZoomOut => {
                rt.DrawLine(pt(cx - r * 0.65, cy), pt(cx + r * 0.65, cy), &brush, 2.0, None);
            }
            ActionButtonId::ZoomReset => {
                let lbl = format!("{zoom_percent}%");
                draw_centered_text(rt, dwrite, &lbl, bounds, 11.5, true, &brush);
            }
            ActionButtonId::ZoomIn => {
                rt.DrawLine(pt(cx - r * 0.65, cy), pt(cx + r * 0.65, cy), &brush, 2.0, None);
                rt.DrawLine(pt(cx, cy - r * 0.65), pt(cx, cy + r * 0.65), &brush, 2.0, None);
            }
            ActionButtonId::Copy => {
                // Two overlapping documents
                let w = r * 1.15;
                let h = r * 1.45;
                let back = D2D1_ROUNDED_RECT {
                    rect: rect_f(cx - w * 0.75, cy - h * 0.65, cx + w * 0.25, cy + h * 0.35),
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                rt.DrawRoundedRectangle(&back, &brush, 1.5, None);
                let front = D2D1_ROUNDED_RECT {
                    rect: rect_f(cx - w * 0.25, cy - h * 0.35, cx + w * 0.75, cy + h * 0.65),
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                rt.DrawRoundedRectangle(&front, &brush, 1.6, None);
            }
            ActionButtonId::Save => {
                // Floppy disk mnemonic icon
                let d = r * 0.92;
                let outer = D2D1_ROUNDED_RECT {
                    rect: rect_f(cx - d, cy - d, cx + d, cy + d),
                    radiusX: 1.8,
                    radiusY: 1.8,
                };
                rt.DrawRoundedRectangle(&outer, &brush, 1.6, None);
                // Top shutter
                rt.DrawRectangle(&rect_f(cx - d * 0.55, cy - d, cx + d * 0.45, cy - d * 0.25), &brush, 1.4, None);
                // Bottom label
                rt.DrawRectangle(&rect_f(cx - d * 0.55, cy + d * 0.15, cx + d * 0.55, cy + d), &brush, 1.4, None);
            }
            ActionButtonId::Share => {
                // 3 connected nodes (universal Share icon)
                let p_left = pt(cx - r * 0.68, cy);
                let p_top = pt(cx + r * 0.62, cy - r * 0.68);
                let p_bot = pt(cx + r * 0.62, cy + r * 0.68);
                rt.DrawLine(p_left, p_top, &brush, 1.6, None);
                rt.DrawLine(p_left, p_bot, &brush, 1.6, None);
                let nr = 2.6;
                rt.FillEllipse(&D2D1_ELLIPSE { point: p_left, radiusX: nr, radiusY: nr }, &brush);
                rt.FillEllipse(&D2D1_ELLIPSE { point: p_top, radiusX: nr, radiusY: nr }, &brush);
                rt.FillEllipse(&D2D1_ELLIPSE { point: p_bot, radiusX: nr, radiusY: nr }, &brush);
            }
            ActionButtonId::Close => {
                let d = r * 0.68;
                rt.DrawLine(pt(cx - d, cy - d), pt(cx + d, cy + d), &brush, 2.0, None);
                rt.DrawLine(pt(cx + d, cy - d), pt(cx - d, cy + d), &brush, 2.0, None);
            }
        }
    }
}
