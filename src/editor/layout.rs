use super::model::{PointF, RectF, ToolKind, ViewportTransform};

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
    Copy,
    Save,
    Share,
    Minimize,
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StyleButtonId {
    ColorSwatch(usize),
    CustomColor,
    StrokeWidth(usize), // 0 = thin, 1 = medium, 2 = thick
    FillOpacityToggle,
    FontDropdown,
    FontSizeDown,
    FontSizeUp,
    BoldToggle,
    ItalicToggle,
}

#[derive(Debug, Clone)]
pub struct FontDropdownLayout {
    pub panel: RectF,
    pub search_rect: RectF,
    pub rows: Vec<(usize, RectF)>,
    pub scrollbar_track: Option<RectF>,
    pub scrollbar_thumb: Option<RectF>,
    pub total_filtered: usize,
    pub visible_count: usize,
    #[cfg_attr(not(test), allow(dead_code))]
    pub scroll_offset: usize,
}

impl FontDropdownLayout {
    pub fn scroll_offset_for_y(&self, y: f32) -> usize {
        let Some(track) = self.scrollbar_track else {
            return 0;
        };
        let max_scroll = self.total_filtered.saturating_sub(self.visible_count);
        if max_scroll == 0 {
            return 0;
        }
        let thumb_h = self.scrollbar_thumb.map(|t| t.height()).unwrap_or(20.0);
        let usable = (track.height() - thumb_h).max(1.0);
        let ratio = ((y - track.top - thumb_h * 0.5) / usable).clamp(0.0, 1.0);
        (ratio * max_scroll as f32).round() as usize
    }
}

pub fn filter_font_indices(fonts: &[String], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..fonts.len()).collect();
    }
    fonts
        .iter()
        .enumerate()
        .filter(|(_, name)| name.to_lowercase().contains(&q))
        .map(|(idx, _)| idx)
        .collect()
}

pub fn compute_font_dropdown(
    anchor: RectF,
    monitor: RectF,
    filtered_indices: &[usize],
    scroll_offset: usize,
) -> FontDropdownLayout {
    const ROW_H: f32 = 28.0;
    const SEARCH_H: f32 = 26.0;
    const SEARCH_GAP: f32 = 6.0;
    const PAD: f32 = 6.0;
    const MAX_VISIBLE: usize = 10;
    const DROPDOWN_W: f32 = 296.0;
    const SCROLLBAR_W: f32 = 14.0;

    let total_filtered = filtered_indices.len();
    let visible_count = total_filtered.clamp(1, MAX_VISIBLE);
    let max_scroll = total_filtered.saturating_sub(visible_count);
    let scroll = scroll_offset.min(max_scroll);

    let list_h = (visible_count as f32) * ROW_H;
    let h = PAD * 2.0 + SEARCH_H + SEARCH_GAP + list_h;
    let left = anchor.left.clamp(
        monitor.left + EDGE_MARGIN,
        (monitor.right - DROPDOWN_W - EDGE_MARGIN).max(monitor.left + EDGE_MARGIN),
    );
    let below_top = anchor.bottom + 4.0;
    let top = if below_top + h <= monitor.bottom - EDGE_MARGIN {
        below_top
    } else {
        (anchor.top - h - 4.0).clamp(
            monitor.top + EDGE_MARGIN,
            (monitor.bottom - h - EDGE_MARGIN).max(monitor.top + EDGE_MARGIN),
        )
    };

    let panel = RectF {
        left,
        top,
        right: left + DROPDOWN_W,
        bottom: top + h,
    };

    let search_rect = RectF {
        left: panel.left + PAD,
        top: panel.top + PAD,
        right: panel.right - PAD,
        bottom: panel.top + PAD + SEARCH_H,
    };

    let list_top = search_rect.bottom + SEARCH_GAP;
    let has_scroll = total_filtered > visible_count;
    let rows_right = if has_scroll {
        panel.right - PAD - SCROLLBAR_W
    } else {
        panel.right - PAD
    };

    let mut rows = Vec::with_capacity(visible_count);
    for i in 0..visible_count {
        let Some(&font_idx) = filtered_indices.get(scroll + i) else {
            break;
        };
        let ry = list_top + (i as f32) * ROW_H;
        rows.push((
            font_idx,
            RectF {
                left: panel.left + PAD,
                top: ry,
                right: rows_right,
                bottom: ry + ROW_H,
            },
        ));
    }

    let (scrollbar_track, scrollbar_thumb) = if has_scroll {
        let track = RectF {
            left: panel.right - PAD - SCROLLBAR_W + 2.0,
            top: list_top + 2.0,
            right: panel.right - PAD,
            bottom: panel.bottom - PAD - 2.0,
        };
        let track_h = track.height().max(20.0);
        let thumb_h = ((visible_count as f32 / total_filtered as f32) * track_h).max(20.0);
        let thumb_top =
            track.top + (scroll as f32 / max_scroll.max(1) as f32) * (track_h - thumb_h);
        let thumb = RectF {
            left: track.left + 2.0,
            top: thumb_top,
            right: track.right - 2.0,
            bottom: thumb_top + thumb_h,
        };
        (Some(track), Some(thumb))
    } else {
        (None, None)
    };

    FontDropdownLayout {
        panel,
        search_rect,
        rows,
        scrollbar_track,
        scrollbar_thumb,
        total_filtered,
        visible_count,
        scroll_offset: scroll,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ShapeFillFlags {
    pub rect: bool,
    pub circle: bool,
    pub ellipse: bool,
    pub star: bool,
    pub heart: bool,
}

impl ShapeFillFlags {
    pub fn is_filled(self, tool: ToolKind) -> bool {
        match tool {
            ToolKind::Rect => self.rect,
            ToolKind::Circle => self.circle,
            ToolKind::Ellipse => self.ellipse,
            ToolKind::Star => self.star,
            ToolKind::Heart => self.heart,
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
    pub font_dropdown_btn_rect: Option<RectF>,
    pub font_size_rect: Option<RectF>,
}

const OUTER_GAP: f32 = 8.0;
const INNER_GAP: f32 = 8.0;
const EDGE_MARGIN: f32 = 8.0;

fn rects_overlap(a: RectF, b: RectF) -> bool {
    a.left < b.right && a.right > b.left && a.top < b.bottom && a.bottom > b.top
}

fn shift_rect(r: RectF, dx: f32, dy: f32) -> RectF {
    RectF {
        left: r.left + dx,
        top: r.top + dy,
        right: r.right + dx,
        bottom: r.bottom + dy,
    }
}

// Compact Tools & Actions bars
const PANEL_PAD: f32 = 4.0;
const BTN_SIZE: f32 = 26.0;
const BTN_GAP: f32 = 3.0;

// Keep Style bar (colors / thickness / font) comfortable as requested
const STYLE_PAD: f32 = 6.0;

/// Computes the screen-space rect for the small circular delete button (`×`)
/// attached to the top-right corner of a selected annotation's bounding box.
pub fn compute_selected_delete_button(
    ann_bb_img: RectF,
    selection: RectF,
    viewport: ViewportTransform,
) -> RectF {
    const BTN_D: f32 = 18.0;
    let tr_screen = viewport.image_to_screen(
        PointF {
            x: ann_bb_img.right,
            y: ann_bb_img.top,
        },
        selection,
    );
    let cx = (tr_screen.x + 12.0).clamp(selection.left + 12.0, selection.right - 12.0);
    let cy = (tr_screen.y - 12.0).clamp(selection.top + 12.0, selection.bottom - 12.0);
    let r = BTN_D * 0.5;
    RectF {
        left: cx - r,
        top: cy - r,
        right: cx + r,
        bottom: cy + r,
    }
}

pub fn compute_layout(
    selection: RectF,
    monitor: RectF,
    active_tool: ToolKind,
    fills: ShapeFillFlags,
    selected_is_text: bool,
    ocr_available: bool,
    zoom_percent: u32,
) -> EditorLayout {
    // 1. Tools bar (vertical strip on the RIGHT side of selection)
    let mut tool_items: Vec<(ToolButtonId, &str)> = vec![
        (
            ToolButtonId::Tool(ToolKind::Select),
            ToolKind::Select.tooltip(false),
        ),
        (
            ToolButtonId::Tool(ToolKind::Rect),
            ToolKind::Rect.tooltip(fills.rect),
        ),
        (
            ToolButtonId::Tool(ToolKind::Arrow),
            ToolKind::Arrow.tooltip(false),
        ),
        (
            ToolButtonId::Tool(ToolKind::Circle),
            ToolKind::Circle.tooltip(fills.circle),
        ),
        (
            ToolButtonId::Tool(ToolKind::Ellipse),
            ToolKind::Ellipse.tooltip(fills.ellipse),
        ),
        (
            ToolButtonId::Tool(ToolKind::Star),
            ToolKind::Star.tooltip(fills.star),
        ),
        (
            ToolButtonId::Tool(ToolKind::Heart),
            ToolKind::Heart.tooltip(fills.heart),
        ),
        (
            ToolButtonId::Tool(ToolKind::Text),
            ToolKind::Text.tooltip(false),
        ),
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
    let (tools_left, tools_inside) = if outside_tools_left + tools_w <= monitor.right - EDGE_MARGIN
    {
        (outside_tools_left, false)
    } else {
        (
            (selection.right - tools_w - INNER_GAP).clamp(
                monitor.left + EDGE_MARGIN,
                monitor.right - tools_w - EDGE_MARGIN,
            ),
            true,
        )
    };

    let max_tools_top = (monitor.bottom - tools_h - EDGE_MARGIN).max(monitor.top + EDGE_MARGIN);
    let tools_top = selection
        .top
        .clamp(monitor.top + EDGE_MARGIN, max_tools_top);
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
    let _ = zoom_percent;
    let action_items: Vec<(ActionButtonId, String, f32)> = vec![
        (ActionButtonId::Undo, "Desfazer (Ctrl+Z)".into(), BTN_SIZE),
        (ActionButtonId::Redo, "Refazer (Ctrl+Y)".into(), BTN_SIZE),
        (
            ActionButtonId::ClearAll,
            "Limpar todas as marcações".into(),
            BTN_SIZE,
        ),
        (
            ActionButtonId::Copy,
            "Copiar imagem (Ctrl+C)".into(),
            BTN_SIZE,
        ),
        (
            ActionButtonId::Save,
            "Salvar como arquivo (Ctrl+S)".into(),
            BTN_SIZE,
        ),
        (
            ActionButtonId::Share,
            "Compartilhar (Windows)".into(),
            BTN_SIZE,
        ),
        (
            ActionButtonId::Minimize,
            "Minimizar para a barra de tarefas".into(),
            BTN_SIZE,
        ),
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
                (selection.bottom - actions_h - INNER_GAP).clamp(
                    monitor.top + EDGE_MARGIN,
                    monitor.bottom - actions_h - EDGE_MARGIN,
                ),
                true,
            )
        };

    let preferred_right = if tools_inside && actions_inside {
        tools_panel.left - 8.0
    } else {
        selection.right
    };
    let max_actions_left =
        (monitor.right - actions_w - EDGE_MARGIN).max(monitor.left + EDGE_MARGIN);
    let actions_left =
        (preferred_right - actions_w).clamp(monitor.left + EDGE_MARGIN, max_actions_left);

    let mut actions_panel = RectF {
        left: actions_left,
        top: actions_top,
        right: actions_left + actions_w,
        bottom: actions_top + actions_h,
    };

    // Guarantee Actions panel NEVER overlaps Tools panel (e.g. small selection near right edge)
    if rects_overlap(actions_panel, tools_panel) {
        let shifted_left = (tools_panel.left - 8.0 - actions_w).max(monitor.left + EDGE_MARGIN);
        let candidate = RectF {
            left: shifted_left,
            top: actions_panel.top,
            right: shifted_left + actions_w,
            bottom: actions_panel.bottom,
        };
        if !rects_overlap(candidate, tools_panel) {
            actions_panel = candidate;
        } else {
            // Fallback: place below tools_panel (or above if near bottom)
            let below = tools_panel.bottom + 8.0;
            let new_top = if below + actions_h <= monitor.bottom - EDGE_MARGIN {
                below
            } else {
                (tools_panel.top - actions_h - 8.0).max(monitor.top + EDGE_MARGIN)
            };
            actions_panel = RectF {
                left: actions_left,
                top: new_top,
                right: actions_left + actions_w,
                bottom: new_top + actions_h,
            };
        }
    }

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
    let mut font_dropdown_btn_rect = None;
    let mut font_size_rect = None;

    let text_style_mode = active_tool == ToolKind::Text || selected_is_text;
    if active_tool.shows_style_bar() || selected_is_text {
        let swatch_sz = 22.0;
        let swatch_gap = 5.0;
        let bar_h = 36.0;
        let active_filled = fills.is_filled(active_tool);

        let colors_w = 8.0 * swatch_sz + 7.0 * swatch_gap + swatch_gap + 26.0;
        let extra_w = if text_style_mode {
            10.0 + 170.0 + 8.0 + 24.0 + 34.0 + 24.0 + 8.0 + 26.0 + 4.0 + 26.0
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
            (selection.top + INNER_GAP).clamp(
                monitor.top + EDGE_MARGIN,
                monitor.bottom - bar_h - EDGE_MARGIN,
            )
        };
        let max_left = (monitor.right - bar_w - EDGE_MARGIN).max(monitor.left + EDGE_MARGIN);
        let bar_left = selection.left.clamp(monitor.left + EDGE_MARGIN, max_left);

        let mut panel = RectF {
            left: bar_left,
            top: bar_top,
            right: bar_left + bar_w,
            bottom: bar_top + bar_h,
        };

        // Avoid overlapping Tools panel when selection is small or near right/top-right edge
        if rects_overlap(panel, tools_panel) {
            let shifted_left = (tools_panel.left - 8.0 - bar_w).max(monitor.left + EDGE_MARGIN);
            let cand = shift_rect(panel, shifted_left - panel.left, 0.0);
            if !rects_overlap(cand, tools_panel) {
                panel = cand;
            }
        }
        // Also avoid overlapping Actions panel on very small selections
        if rects_overlap(panel, actions_panel) {
            let above = actions_panel.top - bar_h - 8.0;
            if above >= monitor.top + EDGE_MARGIN {
                panel = shift_rect(panel, 0.0, above - panel.top);
            }
        }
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

        if text_style_mode {
            let dd_rect = RectF {
                left: x,
                top: cy - 13.0,
                right: x + 170.0,
                bottom: cy + 13.0,
            };
            font_dropdown_btn_rect = Some(dd_rect);
            style_buttons.push(ButtonRect {
                id: StyleButtonId::FontDropdown,
                rect: dd_rect,
                tooltip: "Escolher fonte do sistema".into(),
            });
            x += 170.0 + 8.0;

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
        font_dropdown_btn_rect,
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
            star: false,
            heart: false,
        };
        let layout = compute_layout(sel, monitor, ToolKind::Rect, fills, false, true, 100);
        assert!(!layout.tools_inside);
        assert!(layout.tools_panel.left > sel.right);
        assert!(!layout.actions_inside);
        assert!(layout.actions_panel.top > sel.bottom);
        assert!(
            layout
                .tool_buttons
                .iter()
                .any(|b| b.id == ToolButtonId::Ocr)
        );
        assert!(
            layout
                .action_buttons
                .iter()
                .any(|b| b.id == ActionButtonId::ClearAll)
        );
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
            star: false,
            heart: false,
        };
        let layout = compute_layout(monitor, monitor, ToolKind::Arrow, fills, false, false, 100);
        assert!(layout.tools_inside);
        assert!(layout.tools_panel.right <= monitor.right);
        assert!(layout.actions_inside);
        assert!(layout.actions_panel.bottom <= monitor.bottom);
        assert!(layout.actions_panel.right < layout.tools_panel.left);
        assert!(
            !layout
                .tool_buttons
                .iter()
                .any(|b| b.id == ToolButtonId::Ocr)
        );
    }

    #[test]
    fn font_dropdown_scrolls_clamps_and_flips_near_bottom() {
        let monitor = RectF {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        // Normal anchor near top -> opens below
        let anchor_top = RectF {
            left: 200.0,
            top: 80.0,
            right: 370.0,
            bottom: 106.0,
        };
        let indices: Vec<usize> = (0..50).collect();
        let dd_below = compute_font_dropdown(anchor_top, monitor, &indices, 999);
        assert!(dd_below.panel.top >= anchor_top.bottom);
        assert_eq!(dd_below.visible_count, 10);
        assert_eq!(dd_below.scroll_offset, 40); // clamped to total - visible
        assert_eq!(dd_below.rows.first().unwrap().0, 40);
        assert_eq!(dd_below.rows.last().unwrap().0, 49);
        assert!(dd_below.scrollbar_track.is_some());
        let track = dd_below.scrollbar_track.unwrap();
        assert_eq!(dd_below.scroll_offset_for_y(track.top), 0);
        assert_eq!(dd_below.scroll_offset_for_y(track.bottom), 40);

        // Anchor near bottom edge -> flips above
        let anchor_bot = RectF {
            left: 200.0,
            top: 1020.0,
            right: 370.0,
            bottom: 1046.0,
        };
        let dd_above = compute_font_dropdown(anchor_bot, monitor, &indices, 5);
        assert!(dd_above.panel.bottom <= anchor_bot.top);

        // Substring font filter (case-insensitive)
        let sample = vec![
            "Arial".into(),
            "Consolas".into(),
            "Segoe UI".into(),
            "Times New Roman".into(),
        ];
        assert_eq!(filter_font_indices(&sample, "ola"), vec![1]);
        assert_eq!(filter_font_indices(&sample, "SEGOE"), vec![2]);
        assert_eq!(filter_font_indices(&sample, ""), vec![0, 1, 2, 3]);
    }

    #[test]
    fn selected_text_shows_font_dropdown_even_in_select_tool() {
        let monitor = RectF {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let sel = RectF {
            left: 300.0,
            top: 200.0,
            right: 1000.0,
            bottom: 700.0,
        };
        let fills = ShapeFillFlags {
            rect: false,
            circle: false,
            ellipse: false,
            star: false,
            heart: false,
        };
        let layout = compute_layout(sel, monitor, ToolKind::Select, fills, true, true, 100);
        assert!(layout.style_panel.is_some());
        assert!(layout.font_dropdown_btn_rect.is_some());
        assert!(
            layout
                .tool_buttons
                .iter()
                .any(|b| b.id == ToolButtonId::Tool(ToolKind::Star))
        );
        assert!(
            layout
                .tool_buttons
                .iter()
                .any(|b| b.id == ToolButtonId::Tool(ToolKind::Heart))
        );
    }

    #[test]
    fn small_selection_at_right_edge_never_overlaps_panels() {
        let monitor = RectF {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let fills = ShapeFillFlags {
            rect: false,
            circle: false,
            ellipse: false,
            star: false,
            heart: false,
        };

        // Test tiny selections in top-right, middle-right, and bottom-right corners
        let cases = [
            RectF {
                left: 1840.0,
                top: 20.0,
                right: 1915.0,
                bottom: 80.0,
            },
            RectF {
                left: 1820.0,
                top: 450.0,
                right: 1910.0,
                bottom: 510.0,
            },
            RectF {
                left: 1840.0,
                top: 1000.0,
                right: 1915.0,
                bottom: 1070.0,
            },
            RectF {
                left: 900.0,
                top: 500.0,
                right: 940.0,
                bottom: 540.0,
            },
        ];
        for sel in cases {
            let layout = compute_layout(sel, monitor, ToolKind::Rect, fills, false, true, 100);
            assert!(
                !rects_overlap(layout.tools_panel, layout.actions_panel),
                "Tools {:?} overlapped Actions {:?} for selection {:?}",
                layout.tools_panel,
                layout.actions_panel,
                sel
            );
            if let Some(sp) = layout.style_panel {
                assert!(
                    !rects_overlap(sp, layout.tools_panel),
                    "Style {:?} overlapped Tools {:?} for selection {:?}",
                    sp,
                    layout.tools_panel,
                    sel
                );
                assert!(
                    !rects_overlap(sp, layout.actions_panel),
                    "Style {:?} overlapped Actions {:?} for selection {:?}",
                    sp,
                    layout.actions_panel,
                    sel
                );
            }
        }
    }

    #[test]
    fn selected_delete_button_clamps_inside_selection() {
        let sel = RectF {
            left: 100.0,
            top: 100.0,
            right: 500.0,
            bottom: 400.0,
        };
        let vp = ViewportTransform::default();
        let bb = RectF {
            left: 440.0,
            top: 100.0,
            right: 500.0,
            bottom: 160.0,
        };
        let btn = compute_selected_delete_button(bb, sel, vp);
        assert!(btn.left >= sel.left && btn.right <= sel.right);
        assert!(btn.top >= sel.top && btn.bottom <= sel.bottom);
        assert!((btn.width() - 18.0).abs() < 1e-3);
    }
}
