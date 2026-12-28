use windows::Win32::Graphics::Direct2D::Common::{D2D_POINT_2F, D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1RenderTarget, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, IDWriteFactory,
};
use windows::core::HSTRING;

use super::layout::{ActionButtonId, ShapeFillFlags, ToolButtonId};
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
    fills: ShapeFillFlags,
) {
    let Ok(brush) = (unsafe { rt.CreateSolidColorBrush(&color, None) }) else {
        return;
    };
    let cx = (bounds.left + bounds.right) * 0.5;
    let cy = (bounds.top + bounds.bottom) * 0.5;
    let r = (bounds.width().min(bounds.height())) * 0.30;

    unsafe {
        match id {
            ToolButtonId::Tool(ToolKind::Select) => {
                // Classic pointer arrow
                let tip = pt(cx - r * 0.55, cy - r * 0.85);
                let bot = pt(cx - r * 0.55, cy + r * 0.78);
                let notch = pt(cx - r * 0.05, cy + r * 0.32);
                let right = pt(cx + r * 0.65, cy + r * 0.25);
                let tail = pt(cx + r * 0.38, cy + r * 0.90);
                rt.DrawLine(tip, bot, &brush, 1.5, None);
                rt.DrawLine(tip, right, &brush, 1.5, None);
                rt.DrawLine(bot, notch, &brush, 1.5, None);
                rt.DrawLine(notch, right, &brush, 1.5, None);
                rt.DrawLine(notch, tail, &brush, 1.6, None);
            }
            ToolButtonId::Tool(ToolKind::Rect) => {
                let rr = rect_f(cx - r, cy - r * 0.78, cx + r, cy + r * 0.78);
                if fills.rect {
                    rt.FillRectangle(&rr, &brush);
                } else {
                    rt.DrawRectangle(&rr, &brush, 1.6, None);
                }
            }
            ToolButtonId::Tool(ToolKind::Arrow) => {
                let x1 = cx - r * 0.85;
                let y1 = cy + r * 0.85;
                let x2 = cx + r * 0.85;
                let y2 = cy - r * 0.85;
                rt.DrawLine(pt(x1, y1), pt(x2, y2), &brush, 1.7, None);
                rt.DrawLine(pt(x2, y2), pt(x2 - r * 0.75, y2), &brush, 1.7, None);
                rt.DrawLine(pt(x2, y2), pt(x2, y2 + r * 0.75), &brush, 1.7, None);
            }
            ToolButtonId::Tool(ToolKind::Circle) => {
                let ell = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: r * 0.88,
                    radiusY: r * 0.88,
                };
                if fills.circle {
                    rt.FillEllipse(&ell, &brush);
                } else {
                    rt.DrawEllipse(&ell, &brush, 1.6, None);
                }
            }
            ToolButtonId::Tool(ToolKind::Ellipse) => {
                let ell = D2D1_ELLIPSE {
                    point: pt(cx, cy),
                    radiusX: r * 1.05,
                    radiusY: r * 0.62,
                };
                if fills.ellipse {
                    rt.FillEllipse(&ell, &brush);
                } else {
                    rt.DrawEllipse(&ell, &brush, 1.6, None);
                }
            }
            ToolButtonId::Tool(ToolKind::Star) => {
                let glyph = if fills.star { "★" } else { "☆" };
                draw_centered_text(rt, dwrite, glyph, bounds, 14.5, false, &brush);
            }
            ToolButtonId::Tool(ToolKind::Heart) => {
                let glyph = if fills.heart { "♥" } else { "♡" };
                draw_centered_text(rt, dwrite, glyph, bounds, 14.5, false, &brush);
            }
            ToolButtonId::Tool(ToolKind::Text) => {
                draw_centered_text(rt, dwrite, "T", bounds, 13.5, true, &brush);
            }
            ToolButtonId::QrCode => {
                let s = r * 0.68;
                let g = r * 0.22;
                rt.DrawRectangle(
                    &rect_f(cx - g - s, cy - g - s, cx - g, cy - g),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawRectangle(
                    &rect_f(cx + g, cy - g - s, cx + g + s, cy - g),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawRectangle(
                    &rect_f(cx - g - s, cy + g, cx - g, cy + g + s),
                    &brush,
                    1.4,
                    None,
                );
                let m = s * 0.44;
                rt.FillRectangle(&rect_f(cx + g, cy + g, cx + g + m, cy + g + m), &brush);
                rt.FillRectangle(
                    &rect_f(cx + g + m + 1.2, cy + g + m + 1.2, cx + g + s, cy + g + s),
                    &brush,
                );
            }
            ToolButtonId::Ocr => {
                let d = r * 1.0;
                let arm = r * 0.45;
                rt.DrawLine(
                    pt(cx - d, cy - d + arm),
                    pt(cx - d, cy - d),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawLine(
                    pt(cx - d, cy - d),
                    pt(cx - d + arm, cy - d),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawLine(
                    pt(cx + d - arm, cy - d),
                    pt(cx + d, cy - d),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawLine(
                    pt(cx + d, cy - d),
                    pt(cx + d, cy - d + arm),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawLine(
                    pt(cx - d, cy + d - arm),
                    pt(cx - d, cy + d),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawLine(
                    pt(cx - d, cy + d),
                    pt(cx - d + arm, cy + d),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawLine(
                    pt(cx + d - arm, cy + d),
                    pt(cx + d, cy + d),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawLine(
                    pt(cx + d, cy + d),
                    pt(cx + d, cy + d - arm),
                    &brush,
                    1.4,
                    None,
                );
                draw_centered_text(rt, dwrite, "A", bounds, 10.0, true, &brush);
            }
        }
    }
}

pub unsafe fn draw_action_icon(
    rt: &ID2D1RenderTarget,
    _dwrite: &IDWriteFactory,
    id: ActionButtonId,
    bounds: RectF,
    color: D2D1_COLOR_F,
) {
    let Ok(brush) = (unsafe { rt.CreateSolidColorBrush(&color, None) }) else {
        return;
    };
    let cx = (bounds.left + bounds.right) * 0.5;
    let cy = (bounds.top + bounds.bottom) * 0.5;
    let r = (bounds.width().min(bounds.height())) * 0.29;

    unsafe {
        match id {
            ActionButtonId::Undo => {
                rt.DrawLine(
                    pt(cx - r * 0.7, cy - r * 0.2),
                    pt(cx + r * 0.5, cy - r * 0.2),
                    &brush,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx + r * 0.5, cy - r * 0.2),
                    pt(cx + r * 0.5, cy + r * 0.55),
                    &brush,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx + r * 0.5, cy + r * 0.55),
                    pt(cx - r * 0.3, cy + r * 0.55),
                    &brush,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx - r * 0.7, cy - r * 0.2),
                    pt(cx - r * 0.2, cy - r * 0.7),
                    &brush,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx - r * 0.7, cy - r * 0.2),
                    pt(cx - r * 0.2, cy + r * 0.3),
                    &brush,
                    1.5,
                    None,
                );
            }
            ActionButtonId::Redo => {
                rt.DrawLine(
                    pt(cx + r * 0.7, cy - r * 0.2),
                    pt(cx - r * 0.5, cy - r * 0.2),
                    &brush,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx - r * 0.5, cy - r * 0.2),
                    pt(cx - r * 0.5, cy + r * 0.55),
                    &brush,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx - r * 0.5, cy + r * 0.55),
                    pt(cx + r * 0.3, cy + r * 0.55),
                    &brush,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx + r * 0.7, cy - r * 0.2),
                    pt(cx + r * 0.2, cy - r * 0.7),
                    &brush,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx + r * 0.7, cy - r * 0.2),
                    pt(cx + r * 0.2, cy + r * 0.3),
                    &brush,
                    1.5,
                    None,
                );
            }
            ActionButtonId::ClearAll => {
                let w = r * 0.72;
                let top_y = cy - r * 0.45;
                let bot_y = cy + r * 0.85;
                rt.DrawLine(
                    pt(cx - w * 1.2, top_y),
                    pt(cx + w * 1.2, top_y),
                    &brush,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx - w * 0.45, top_y - r * 0.35),
                    pt(cx + w * 0.45, top_y - r * 0.35),
                    &brush,
                    1.4,
                    None,
                );
                rt.DrawRectangle(&rect_f(cx - w, top_y, cx + w, bot_y), &brush, 1.4, None);
                rt.DrawLine(
                    pt(cx - w * 0.35, top_y + r * 0.28),
                    pt(cx - w * 0.35, bot_y - r * 0.22),
                    &brush,
                    1.2,
                    None,
                );
                rt.DrawLine(
                    pt(cx + w * 0.35, top_y + r * 0.28),
                    pt(cx + w * 0.35, bot_y - r * 0.22),
                    &brush,
                    1.2,
                    None,
                );
            }
            ActionButtonId::Copy => {
                let w = r * 1.15;
                let h = r * 1.45;
                let back = D2D1_ROUNDED_RECT {
                    rect: rect_f(cx - w * 0.75, cy - h * 0.65, cx + w * 0.25, cy + h * 0.35),
                    radiusX: 1.4,
                    radiusY: 1.4,
                };
                rt.DrawRoundedRectangle(&back, &brush, 1.3, None);
                let front = D2D1_ROUNDED_RECT {
                    rect: rect_f(cx - w * 0.25, cy - h * 0.35, cx + w * 0.75, cy + h * 0.65),
                    radiusX: 1.4,
                    radiusY: 1.4,
                };
                rt.DrawRoundedRectangle(&front, &brush, 1.4, None);
            }
            ActionButtonId::Save => {
                let d = r * 0.92;
                let outer = D2D1_ROUNDED_RECT {
                    rect: rect_f(cx - d, cy - d, cx + d, cy + d),
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                rt.DrawRoundedRectangle(&outer, &brush, 1.4, None);
                rt.DrawRectangle(
                    &rect_f(cx - d * 0.55, cy - d, cx + d * 0.45, cy - d * 0.25),
                    &brush,
                    1.2,
                    None,
                );
                rt.DrawRectangle(
                    &rect_f(cx - d * 0.55, cy + d * 0.15, cx + d * 0.55, cy + d),
                    &brush,
                    1.2,
                    None,
                );
            }
            ActionButtonId::Share => {
                let p_left = pt(cx - r * 0.68, cy);
                let p_top = pt(cx + r * 0.62, cy - r * 0.68);
                let p_bot = pt(cx + r * 0.62, cy + r * 0.68);
                rt.DrawLine(p_left, p_top, &brush, 1.4, None);
                rt.DrawLine(p_left, p_bot, &brush, 1.4, None);
                let nr = 2.2;
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: p_left,
                        radiusX: nr,
                        radiusY: nr,
                    },
                    &brush,
                );
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: p_top,
                        radiusX: nr,
                        radiusY: nr,
                    },
                    &brush,
                );
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: p_bot,
                        radiusX: nr,
                        radiusY: nr,
                    },
                    &brush,
                );
            }
            ActionButtonId::Minimize => {
                rt.DrawLine(
                    pt(cx - r * 0.65, cy + r * 0.35),
                    pt(cx + r * 0.65, cy + r * 0.35),
                    &brush,
                    1.8,
                    None,
                );
            }
            ActionButtonId::Close => {
                let d = r * 0.68;
                rt.DrawLine(pt(cx - d, cy - d), pt(cx + d, cy + d), &brush, 1.7, None);
                rt.DrawLine(pt(cx + d, cy - d), pt(cx - d, cy + d), &brush, 1.7, None);
            }
        }
    }
}
