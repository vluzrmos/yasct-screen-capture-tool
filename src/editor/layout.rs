use super::model::{RectF, ToolKind};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolButtonId {
    Tool(ToolKind),
    QrCode,
    Ocr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionButtonId {
    Undo,
    Redo,
    ClearAll,
    ZoomOut,
    ZoomReset,
    ZoomIn,
    Copy,
    Save,
    Share,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleButtonId {
    ColorSwatch(usize),
    CustomColor,
    StrokeWidth(usize), // 0 = thin, 1 = medium, 2 = thick
    FillOpacityToggle,
    FontPrev,
    FontNext,
    FontSizeDown,
    FontSizeUp,
    BoldToggle,
    ItalicToggle,
}

#[derive(Debug, Clone, Copy)]
pub struct ShapeFillFlags {
    pub rect: bool,
    pub circle: bool,
    pub ellipse: bool,
}

impl ShapeFillFlags {
    pub fn is_filled(self, tool: ToolKind) -> bool {
        match tool {
            ToolKind::Rect => self.rect,
            ToolKind::Circle => self.circle,
            ToolKind::Ellipse => self.ellipse,
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ButtonRect<T: Copy> {
    pub id: T,
    pub rect: RectF,
    pub tooltip: String,
}

#[derive(Debug, Clone)]
pub struct EditorLayout {
    pub tools_panel: RectF,
    #[cfg_attr(not(test), allow(dead_code))]
    pub tools_inside: bool,
    pub tool_buttons: Vec<ButtonRect<ToolButtonId>>,

    pub actions_panel: RectF,
    #[cfg_attr(not(test), allow(dead_code))]
    pub actions_inside: bool,
    pub action_buttons: Vec<ButtonRect<ActionButtonId>>,

    pub style_panel: Option<RectF>,
    pub style_buttons: Vec<ButtonRect<StyleButtonId>>,
    pub font_label_rect: Option<RectF>,
    pub font_size_rect: Option<RectF>,
}

const OUTER_GAP: f32 = 8.0;
const INNER_GAP: f32 = 8.0;
const EDGE_MARGIN: f32 = 8.0;

// Compact Tools & Actions bars
const PANEL_PAD: f32 = 4.0;
const BTN_SIZE: f32 = 26.0;
const BTN_GAP: f32 = 3.0;

// Keep Style bar (colors / thickness / font) comfortable as requested
const STYLE_PAD: f32 = 6.0;

pub fn compute_layout(
    selection: RectF,
    monitor: RectF,
    active_tool: ToolKind,
    fills: ShapeFillFlags,
    ocr_available: bool,
    zoom_percent: u32,
) -> EditorLayout {
    // 1. Tools bar (vertical strip on the RIGHT side of selection)
    let mut tool_items: Vec<(ToolButtonId, &str)> = vec![
        (ToolButtonId::Tool(ToolKind::Select), ToolKind::Select.tooltip(false)),
        (ToolButtonId::Tool(ToolKind::Rect), ToolKind::Rect.tooltip(fills.rect)),
        (ToolButtonId::Tool(ToolKind::Arrow), ToolKind::Arrow.tooltip(false)),
        (ToolButtonId::Tool(ToolKind::Circle), ToolKind::Circle.tooltip(fills.circle)),
        (ToolButtonId::Tool(ToolKind::Ellipse), ToolKind::Ellipse.tooltip(fills.ellipse)),
        (ToolButtonId::Tool(ToolKind::Text), ToolKind::Text.tooltip(false)),
        (ToolButtonId::Tool(ToolKind::Crop), ToolKind::Crop.tooltip(false)),
        (ToolButtonId::QrCode, "Ler QR Code"),
    ];
    if ocr_available {
        tool_items.push((ToolButtonId::Ocr, "Detectar texto (OCR offline)"));
    }

    let tools_w = BTN_SIZE + PANEL_PAD * 2.0;
    let tools_h = PANEL_PAD * 2.0
        + (tool_items.len() as f32) * BTN_SIZE
        + (tool_items.len().saturating_sub(1) as f32) * BTN_GAP;

    let outside_tools_left = selection.right + OUTER_GAP;
    let (tools_left, tools_inside) = if outside_tools_left + tools_w <= monitor.right - EDGE_MARGIN {
        (outside_tools_left, false)
    } else {
        (
            (selection.right - tools_w - INNER_GAP)
                .clamp(monitor.left + EDGE_MARGIN, monitor.right - tools_w - EDGE_MARGIN),
            true,
        )
    };

    let max_tools_top = (monitor.bottom - tools_h - EDGE_MARGIN).max(monitor.top + EDGE_MARGIN);
    let tools_top = selection.top.clamp(monitor.top + EDGE_MARGIN, max_tools_top);
    let tools_panel = RectF {
        left: tools_left,
        top: tools_top,
        right: tools_left + tools_w,
        bottom: tools_top + tools_h,
    };

    let mut tool_buttons = Vec::with_capacity(tool_items.len());
    for (idx, (id, tip)) in tool_items.into_iter().enumerate() {
        let bx = tools_panel.left + PANEL_PAD;
        let by = tools_panel.top + PANEL_PAD + (idx as f32) * (BTN_SIZE + BTN_GAP);
        tool_buttons.push(ButtonRect {
            id,
            rect: RectF {
                left: bx,
                top: by,
                right: bx + BTN_SIZE,
                bottom: by + BTN_SIZE,
            },
            tooltip: tip.to_string(),
        });
    }

    // 2. Actions bar (horizontal strip BELOW bottom corner of selection)
    let zoom_tip = format!("Redefinir zoom ({zoom_percent}% -> 100%)");
    let action_items: Vec<(ActionButtonId, String, f32)> = vec![
        (ActionButtonId::Undo, "Desfazer (Ctrl+Z)".into(), BTN_SIZE),
        (ActionButtonId::Redo, "Refazer (Ctrl+Y)".into(), BTN_SIZE),
        (ActionButtonId::ClearAll, "Limpar todas as marcações".into(), BTN_SIZE),
        (ActionButtonId::ZoomOut, "Diminuir zoom (-)".into(), BTN_SIZE),
        (ActionButtonId::ZoomReset, zoom_tip, 40.0),
        (ActionButtonId::ZoomIn, "Aumentar zoom (+)".into(), BTN_SIZE),
        (ActionButtonId::Copy, "Copiar imagem (Ctrl+C)".into(), BTN_SIZE),
        (ActionButtonId::Save, "Salvar como arquivo (Ctrl+S)".into(), BTN_SIZE),
        (ActionButtonId::Share, "Compartilhar (Windows)".into(), BTN_SIZE),
        (ActionButtonId::Close, "Fechar (ESC)".into(), BTN_SIZE),
    ];

    let actions_w = PANEL_PAD * 2.0
        + action_items.iter().map(|a| a.2).sum::<f32>()
        + (action_items.len().saturating_sub(1) as f32) * BTN_GAP;
    let actions_h = BTN_SIZE + PANEL_PAD * 2.0;

    let outside_actions_top = selection.bottom + OUTER_GAP;
    let (actions_top, actions_inside) =
        if outside_actions_top + actions_h <= monitor.bottom - EDGE_MARGIN {
            (outside_actions_top, false)
        } else {
            (
                (selection.bottom - actions_h - INNER_GAP)
                    .clamp(monitor.top + EDGE_MARGIN, monitor.bottom - actions_h - EDGE_MARGIN),
                true,
            )
        };

    let preferred_right = if tools_inside && actions_inside {
        tools_panel.left - 8.0
    } else {
        selection.right
    };
    let max_actions_left = (monitor.right - actions_w - EDGE_MARGIN).max(monitor.left + EDGE_MARGIN);
    let actions_left =
        (preferred_right - actions_w).clamp(monitor.left + EDGE_MARGIN, max_actions_left);

    let actions_panel = RectF {
        left: actions_left,
        top: actions_top,
        right: actions_left + actions_w,
        bottom: actions_top + actions_h,
    };

    let mut action_buttons = Vec::with_capacity(action_items.len());
    let mut cursor_x = actions_panel.left + PANEL_PAD;
    let by = actions_panel.top + PANEL_PAD;
    for (id, tip, w) in action_items {
        action_buttons.push(ButtonRect {
            id,
            rect: RectF {
                left: cursor_x,
                top: by,
                right: cursor_x + w,
                bottom: by + BTN_SIZE,
            },
            tooltip: tip,
        });
        cursor_x += w + BTN_GAP;
    }

    // 3. Contextual Style Bar (keeps original comfortable size)
    let mut style_panel = None;
    let mut style_buttons = Vec::new();
    let mut font_label_rect = None;
    let mut font_size_rect = None;

    if active_tool.shows_style_bar() {
        let swatch_sz = 22.0;
        let swatch_gap = 5.0;
        let bar_h = 36.0;
        let active_filled = fills.is_filled(active_tool);

        let colors_w = 8.0 * swatch_sz + 7.0 * swatch_gap + swatch_gap + 26.0;
        let extra_w = if active_tool == ToolKind::Text {
            10.0 + 24.0 + 132.0 + 24.0 + 8.0 + 24.0 + 34.0 + 24.0 + 8.0 + 26.0 + 4.0 + 26.0
        } else if active_filled {
            10.0 + 3.0 * 26.0 + 2.0 * 4.0 + 8.0 + 44.0
        } else {
            10.0 + 3.0 * 26.0 + 2.0 * 4.0
        };

        let bar_w = STYLE_PAD * 2.0 + colors_w + extra_w;
        let outside_top = selection.top - bar_h - OUTER_GAP;
        let bar_top = if outside_top >= monitor.top + EDGE_MARGIN {
            outside_top
        } else {
            (selection.top + INNER_GAP)
                .clamp(monitor.top + EDGE_MARGIN, monitor.bottom - bar_h - EDGE_MARGIN)
        };
        let max_left = (monitor.right - bar_w - EDGE_MARGIN).max(monitor.left + EDGE_MARGIN);
        let bar_left = selection.left.clamp(monitor.left + EDGE_MARGIN, max_left);

        let panel = RectF {
            left: bar_left,
            top: bar_top,
            right: bar_left + bar_w,
            bottom: bar_top + bar_h,
        };
        style_panel = Some(panel);

        let mut x = panel.left + STYLE_PAD;
        let cy = panel.top + bar_h * 0.5;

        for i in 0..8 {
            style_buttons.push(ButtonRect {
                id: StyleButtonId::ColorSwatch(i),
                rect: RectF {
                    left: x,
                    top: cy - swatch_sz * 0.5,
                    right: x + swatch_sz,
                    bottom: cy + swatch_sz * 0.5,
                },
                tooltip: "Selecionar cor".into(),
            });
            x += swatch_sz + swatch_gap;
        }
        style_buttons.push(ButtonRect {
            id: StyleButtonId::CustomColor,
            rect: RectF {
                left: x,
                top: cy - 13.0,
                right: x + 26.0,
                bottom: cy + 13.0,
            },
            tooltip: "Mais cores...".into(),
        });
        x += 26.0 + 10.0;

        if active_tool == ToolKind::Text {
            style_buttons.push(ButtonRect {
                id: StyleButtonId::FontPrev,
                rect: RectF {
                    left: x,
                    top: cy - 13.0,
                    right: x + 24.0,
                    bottom: cy + 13.0,
                },
                tooltip: "Fonte anterior".into(),
            });
            x += 24.0;
            font_label_rect = Some(RectF {
                left: x,
                top: cy - 13.0,
                right: x + 132.0,
                bottom: cy + 13.0,
            });
            x += 132.0;
            style_buttons.push(ButtonRect {
                id: StyleButtonId::FontNext,
                rect: RectF {
                    left: x,
                    top: cy - 13.0,
                    right: x + 24.0,
                    bottom: cy + 13.0,
                },
                tooltip: "Próxima fonte do sistema".into(),
            });
            x += 24.0 + 8.0;

            style_buttons.push(ButtonRect {
                id: StyleButtonId::FontSizeDown,
                rect: RectF {
                    left: x,
                    top: cy - 13.0,
                    right: x + 24.0,
                    bottom: cy + 13.0,
                },
                tooltip: "Diminuir tamanho da fonte".into(),
            });
            x += 24.0;
            font_size_rect = Some(RectF {
                left: x,
                top: cy - 13.0,
                right: x + 34.0,
                bottom: cy + 13.0,
            });
            x += 34.0;
            style_buttons.push(ButtonRect {
                id: StyleButtonId::FontSizeUp,
                rect: RectF {
                    left: x,
                    top: cy - 13.0,
                    right: x + 24.0,
                    bottom: cy + 13.0,
                },
                tooltip: "Aumentar tamanho da fonte".into(),
            });
            x += 24.0 + 8.0;

            style_buttons.push(ButtonRect {
                id: StyleButtonId::BoldToggle,
                rect: RectF {
                    left: x,
                    top: cy - 13.0,
                    right: x + 26.0,
                    bottom: cy + 13.0,
                },
                tooltip: "Negrito".into(),
            });
            x += 26.0 + 4.0;
            style_buttons.push(ButtonRect {
                id: StyleButtonId::ItalicToggle,
                rect: RectF {
                    left: x,
                    top: cy - 13.0,
                    right: x + 26.0,
                    bottom: cy + 13.0,
                },
                tooltip: "Itálico".into(),
            });
        } else {
            let labels = ["Traço fino", "Traço médio", "Traço grosso"];
            for (idx, tip) in labels.iter().enumerate() {
                style_buttons.push(ButtonRect {
                    id: StyleButtonId::StrokeWidth(idx),
                    rect: RectF {
                        left: x,
                        top: cy - 13.0,
                        right: x + 26.0,
                        bottom: cy + 13.0,
                    },
                    tooltip: (*tip).into(),
                });
                x += 26.0 + 4.0;
            }
            if active_filled {
                x += 4.0;
                style_buttons.push(ButtonRect {
                    id: StyleButtonId::FillOpacityToggle,
                    rect: RectF {
                        left: x,
                        top: cy - 13.0,
                        right: x + 44.0,
                        bottom: cy + 13.0,
                    },
                    tooltip: "Alternar opacidade do preenchimento (100% / 35%)".into(),
                });
            }
        }
    }

    EditorLayout {
        tools_panel,
        tools_inside,
        tool_buttons,
        actions_panel,
        actions_inside,
        action_buttons,
        style_panel,
        style_buttons,
        font_label_rect,
        font_size_rect,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn centered_selection_places_bars_outside_image() {
        let monitor = RectF {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let sel = RectF {
            left: 400.0,
            top: 200.0,
            right: 1100.0,
            bottom: 700.0,
        };
        let fills = ShapeFillFlags {
            rect: false,
            circle: false,
            ellipse: false,
        };
        let layout = compute_layout(sel, monitor, ToolKind::Rect, fills, true, 100);
        assert!(!layout.tools_inside);
        assert!(layout.tools_panel.left > sel.right);
        assert!(!layout.actions_inside);
        assert!(layout.actions_panel.top > sel.bottom);
        assert!(layout.tool_buttons.iter().any(|b| b.id == ToolButtonId::Ocr));
        assert!(layout.action_buttons.iter().any(|b| b.id == ActionButtonId::ClearAll));
    }

    #[test]
    fn fullscreen_selection_flips_bars_inside_over_image() {
        let monitor = RectF {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let fills = ShapeFillFlags {
            rect: true,
            circle: false,
            ellipse: false,
        };
        let layout = compute_layout(monitor, monitor, ToolKind::Arrow, fills, false, 100);
        assert!(layout.tools_inside);
        assert!(layout.tools_panel.right <= monitor.right);
        assert!(layout.actions_inside);
        assert!(layout.actions_panel.bottom <= monitor.bottom);
        assert!(layout.actions_panel.right < layout.tools_panel.left);
        assert!(!layout.tool_buttons.iter().any(|b| b.id == ToolButtonId::Ocr));
    }
}
