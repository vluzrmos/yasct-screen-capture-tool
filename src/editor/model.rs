#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ColorRgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl ColorRgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub fn to_d2d(self, alpha: f32) -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
        windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
            r: self.r as f32 / 255.0,
            g: self.g as f32 / 255.0,
            b: self.b as f32 / 255.0,
            a: alpha,
        }
    }
}

pub const PRESET_COLORS: [ColorRgb; 8] = [
    ColorRgb::new(239, 68, 68),   // Red #EF4444
    ColorRgb::new(249, 115, 22),  // Orange #F97316
    ColorRgb::new(234, 179, 8),   // Yellow #EAB308
    ColorRgb::new(34, 197, 94),   // Green #22C55E
    ColorRgb::new(14, 165, 233),  // Sky #0EA5E9
    ColorRgb::new(168, 85, 247),  // Purple #A855F7
    ColorRgb::new(248, 250, 252), // White #F8FAFC
    ColorRgb::new(15, 23, 42),    // Dark Slate #0F172A
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PointF {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectF {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

impl RectF {
    pub fn from_points(a: PointF, b: PointF) -> Self {
        Self {
            left: a.x.min(b.x),
            top: a.y.min(b.y),
            right: a.x.max(b.x),
            bottom: a.y.max(b.y),
        }
    }

    pub fn width(&self) -> f32 {
        (self.right - self.left).max(0.0)
    }

    pub fn height(&self) -> f32 {
        (self.bottom - self.top).max(0.0)
    }

    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.left && x <= self.right && y >= self.top && y <= self.bottom
    }

    pub fn expanded(&self, pad: f32) -> Self {
        Self {
            left: self.left - pad,
            top: self.top - pad,
            right: self.right + pad,
            bottom: self.bottom + pad,
        }
    }

    pub fn clamp_to(&self, bounds: RectF) -> Self {
        let left = self.left.clamp(bounds.left, bounds.right);
        let top = self.top.clamp(bounds.top, bounds.bottom);
        let right = self.right.clamp(bounds.left, bounds.right);
        let bottom = self.bottom.clamp(bounds.top, bounds.bottom);
        Self {
            left: left.min(right),
            top: top.min(bottom),
            right: left.max(right),
            bottom: top.max(bottom),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Select,
    Rect,
    Arrow,
    Circle,
    Ellipse,
    Star,
    Heart,
    Text,
}

impl ToolKind {
    pub fn shows_style_bar(self) -> bool {
        !matches!(self, ToolKind::Select)
    }

    pub fn tooltip(self, filled: bool) -> &'static str {
        match self {
            ToolKind::Select => "Selecionar / Mover / Redimensionar (Del para remover)",
            ToolKind::Rect if filled => "Retângulo preenchido (clique novamente para vazado)",
            ToolKind::Rect => "Retângulo vazado (clique novamente para preenchido)",
            ToolKind::Arrow => "Seta",
            ToolKind::Circle if filled => "Círculo preenchido (clique novamente para vazado)",
            ToolKind::Circle => "Círculo vazado (clique novamente para preenchido)",
            ToolKind::Ellipse if filled => "Elipse preenchida (clique novamente para vazada)",
            ToolKind::Ellipse => "Elipse vazada (clique novamente para preenchida)",
            ToolKind::Star if filled => "Estrela preenchida (clique novamente para vazada)",
            ToolKind::Star => "Estrela vazada (clique novamente para preenchida)",
            ToolKind::Heart if filled => "Coração preenchido (clique novamente para vazado)",
            ToolKind::Heart => "Coração vazado (clique novamente para preenchido)",
            ToolKind::Text => "Inserir texto",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Annotation {
    Rect {
        rect: RectF,
        color: ColorRgb,
        stroke_width: f32,
        filled: bool,
        fill_alpha: f32,
    },
    Arrow {
        start: PointF,
        end: PointF,
        color: ColorRgb,
        stroke_width: f32,
    },
    Ellipse {
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        color: ColorRgb,
        stroke_width: f32,
        filled: bool,
        fill_alpha: f32,
    },
    Star {
        rect: RectF,
        color: ColorRgb,
        stroke_width: f32,
        filled: bool,
        fill_alpha: f32,
    },
    Heart {
        rect: RectF,
        color: ColorRgb,
        stroke_width: f32,
        filled: bool,
        fill_alpha: f32,
    },
    Text {
        pos: PointF,
        base_width: f32,
        base_height: f32,
        box_width: f32,
        box_height: f32,
        content: String,
        font_family: String,
        font_size: f32,
        bold: bool,
        italic: bool,
        color: ColorRgb,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeHandle {
    TopLeft,
    Top,
    TopRight,
    Right,
    BottomRight,
    Bottom,
    BottomLeft,
    Left,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderHit {
    Resize(ResizeHandle),
    Move,
}

impl ResizeHandle {
    /// Checks only the 8 explicit handle points (4 corners + 4 edge midpoints)
    /// and returns `BorderHit::Move` when clicking along a border edge between handle points.
    pub fn hit_test_border(rect: RectF, pt: PointF, tol: f32) -> Option<BorderHit> {
        let mx = (rect.left + rect.right) * 0.5;
        let my = (rect.top + rect.bottom) * 0.5;
        let near = |x: f32, y: f32| (pt.x - x).abs() <= tol && (pt.y - y).abs() <= tol;

        // 1. Check the 8 handle points first (4 corners + 4 edge midpoints)
        if near(rect.left, rect.top) {
            return Some(BorderHit::Resize(Self::TopLeft));
        }
        if near(rect.right, rect.top) {
            return Some(BorderHit::Resize(Self::TopRight));
        }
        if near(rect.left, rect.bottom) {
            return Some(BorderHit::Resize(Self::BottomLeft));
        }
        if near(rect.right, rect.bottom) {
            return Some(BorderHit::Resize(Self::BottomRight));
        }
        if near(mx, rect.top) {
            return Some(BorderHit::Resize(Self::Top));
        }
        if near(mx, rect.bottom) {
            return Some(BorderHit::Resize(Self::Bottom));
        }
        if near(rect.left, my) {
            return Some(BorderHit::Resize(Self::Left));
        }
        if near(rect.right, my) {
            return Some(BorderHit::Resize(Self::Right));
        }

        // 2. Otherwise check the 4 border edges (arestas) between handle dots -> Move!
        let in_x = pt.x >= rect.left - tol && pt.x <= rect.right + tol;
        let in_y = pt.y >= rect.top - tol && pt.y <= rect.bottom + tol;
        let on_edge = ((pt.x - rect.left).abs() <= tol && in_y)
            || ((pt.x - rect.right).abs() <= tol && in_y)
            || ((pt.y - rect.top).abs() <= tol && in_x)
            || ((pt.y - rect.bottom).abs() <= tol && in_x);
        if on_edge { Some(BorderHit::Move) } else { None }
    }

    #[cfg(test)]
    pub fn hit_test(rect: RectF, pt: PointF, tol: f32) -> Option<Self> {
        match Self::hit_test_border(rect, pt, tol) {
            Some(BorderHit::Resize(h)) => Some(h),
            _ => None,
        }
    }

    pub fn apply_to_rect(
        self,
        orig: RectF,
        dx: f32,
        dy: f32,
        min_w: f32,
        min_h: f32,
        keep_aspect: bool,
    ) -> RectF {
        let mut r = orig;
        match self {
            Self::Left | Self::TopLeft | Self::BottomLeft => {
                r.left = (orig.left + dx).min(orig.right - min_w);
            }
            Self::Right | Self::TopRight | Self::BottomRight => {
                r.right = (orig.right + dx).max(orig.left + min_w);
            }
            _ => {}
        }
        match self {
            Self::Top | Self::TopLeft | Self::TopRight => {
                r.top = (orig.top + dy).min(orig.bottom - min_h);
            }
            Self::Bottom | Self::BottomLeft | Self::BottomRight => {
                r.bottom = (orig.bottom + dy).max(orig.top + min_h);
            }
            _ => {}
        }

        if keep_aspect {
            let aspect = (orig.width().max(1.0)) / (orig.height().max(1.0));
            match self {
                Self::TopLeft | Self::TopRight | Self::BottomLeft | Self::BottomRight => {
                    let cur_w = r.width().max(min_w);
                    let cur_h = r.height().max(min_h);
                    let scale_w = cur_w / orig.width().max(1.0);
                    let scale_h = cur_h / orig.height().max(1.0);
                    let (new_w, new_h) = if (scale_w - 1.0).abs() >= (scale_h - 1.0).abs() {
                        let w = cur_w.max(min_w).max(min_h * aspect);
                        (w, w / aspect)
                    } else {
                        let h = cur_h.max(min_h).max(min_w / aspect);
                        (h * aspect, h)
                    };
                    match self {
                        Self::TopLeft => {
                            r.left = orig.right - new_w;
                            r.top = orig.bottom - new_h;
                        }
                        Self::TopRight => {
                            r.right = orig.left + new_w;
                            r.top = orig.bottom - new_h;
                        }
                        Self::BottomLeft => {
                            r.left = orig.right - new_w;
                            r.bottom = orig.top + new_h;
                        }
                        Self::BottomRight => {
                            r.right = orig.left + new_w;
                            r.bottom = orig.top + new_h;
                        }
                        _ => {}
                    }
                }
                Self::Left | Self::Right => {
                    let new_w = r.width().max(min_w).max(min_h * aspect);
                    let new_h = new_w / aspect;
                    let cy = (orig.top + orig.bottom) * 0.5;
                    r.top = cy - new_h * 0.5;
                    r.bottom = cy + new_h * 0.5;
                }
                Self::Top | Self::Bottom => {
                    let new_h = r.height().max(min_h).max(min_w / aspect);
                    let new_w = new_h * aspect;
                    let cx = (orig.left + orig.right) * 0.5;
                    r.left = cx - new_w * 0.5;
                    r.right = cx + new_w * 0.5;
                }
            }
        }
        r
    }
}

impl Annotation {
    pub fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            Annotation::Rect { rect, .. } => {
                rect.left += dx;
                rect.right += dx;
                rect.top += dy;
                rect.bottom += dy;
            }
            Annotation::Arrow { start, end, .. } => {
                start.x += dx;
                start.y += dy;
                end.x += dx;
                end.y += dy;
            }
            Annotation::Ellipse { cx, cy, .. } => {
                *cx += dx;
                *cy += dy;
            }
            Annotation::Star { rect, .. } | Annotation::Heart { rect, .. } => {
                rect.left += dx;
                rect.right += dx;
                rect.top += dy;
                rect.bottom += dy;
            }
            Annotation::Text { pos, .. } => {
                pos.x += dx;
                pos.y += dy;
            }
        }
    }

    pub fn resize_from(&mut self, orig: &Annotation, new_rect: RectF) {
        match (self, orig) {
            (Annotation::Rect { rect, .. }, _) => *rect = new_rect,
            (Annotation::Star { rect, .. }, _) => *rect = new_rect,
            (Annotation::Heart { rect, .. }, _) => *rect = new_rect,
            (Annotation::Ellipse { cx, cy, rx, ry, .. }, _) => {
                *cx = (new_rect.left + new_rect.right) * 0.5;
                *cy = (new_rect.top + new_rect.bottom) * 0.5;
                *rx = (new_rect.width() * 0.5).max(4.0);
                *ry = (new_rect.height() * 0.5).max(4.0);
            }
            (
                Annotation::Arrow { start, end, .. },
                Annotation::Arrow {
                    start: o_start,
                    end: o_end,
                    ..
                },
            ) => {
                let obb = RectF::from_points(*o_start, *o_end);
                let ow = obb.width().max(1.0);
                let oh = obb.height().max(1.0);
                let sx = (o_start.x - obb.left) / ow;
                let sy = (o_start.y - obb.top) / oh;
                let ex = (o_end.x - obb.left) / ow;
                let ey = (o_end.y - obb.top) / oh;
                start.x = new_rect.left + sx * new_rect.width();
                start.y = new_rect.top + sy * new_rect.height();
                end.x = new_rect.left + ex * new_rect.width();
                end.y = new_rect.top + ey * new_rect.height();
            }
            (
                Annotation::Text {
                    pos,
                    box_width,
                    box_height,
                    ..
                },
                _,
            ) => {
                pos.x = new_rect.left;
                pos.y = new_rect.top;
                *box_width = new_rect.width().max(30.0);
                *box_height = new_rect.height().max(24.0);
            }
            _ => {}
        }
    }

    pub fn bounding_box(&self) -> RectF {
        match self {
            Annotation::Rect { rect, .. } => *rect,
            Annotation::Arrow { start, end, .. } => RectF::from_points(*start, *end).expanded(6.0),
            Annotation::Ellipse { cx, cy, rx, ry, .. } => RectF {
                left: cx - rx,
                top: cy - ry,
                right: cx + rx,
                bottom: cy + ry,
            },
            Annotation::Star { rect, .. } | Annotation::Heart { rect, .. } => *rect,
            Annotation::Text {
                pos,
                box_width,
                box_height,
                ..
            } => RectF {
                left: pos.x,
                top: pos.y,
                right: pos.x + *box_width,
                bottom: pos.y + *box_height,
            },
        }
    }

    pub fn hit_test(&self, pt: PointF, tolerance: f32) -> bool {
        match self {
            Annotation::Rect {
                rect,
                stroke_width,
                filled,
                ..
            } => {
                let tol = tolerance.max(*stroke_width * 0.5 + 4.0);
                if *filled {
                    rect.expanded(tol).contains(pt.x, pt.y)
                } else {
                    let outer = rect.expanded(tol);
                    if !outer.contains(pt.x, pt.y) {
                        return false;
                    }
                    // If small rectangle, allow clicking anywhere inside; otherwise check border proximity
                    if rect.width() <= tol * 3.0 || rect.height() <= tol * 3.0 {
                        return true;
                    }
                    let inner = RectF {
                        left: rect.left + tol,
                        top: rect.top + tol,
                        right: rect.right - tol,
                        bottom: rect.bottom - tol,
                    };
                    !inner.contains(pt.x, pt.y)
                }
            }
            Annotation::Arrow {
                start,
                end,
                stroke_width,
                ..
            } => {
                let tol = tolerance.max(*stroke_width * 0.5 + 6.0);
                point_to_segment_dist(pt, *start, *end) <= tol
            }
            Annotation::Ellipse {
                cx,
                cy,
                rx,
                ry,
                stroke_width,
                filled,
                ..
            } => {
                let rx_s = rx.max(1.0);
                let ry_s = ry.max(1.0);
                let tol = tolerance.max(*stroke_width * 0.5 + 5.0);
                let nx = (pt.x - cx) / (rx_s + tol);
                let ny = (pt.y - cy) / (ry_s + tol);
                if nx * nx + ny * ny > 1.0 {
                    return false;
                }
                if *filled || rx_s <= tol * 1.5 || ry_s <= tol * 1.5 {
                    return true;
                }
                let ix = (pt.x - cx) / (rx_s - tol).max(1.0);
                let iy = (pt.y - cy) / (ry_s - tol).max(1.0);
                ix * ix + iy * iy >= 1.0
            }
            Annotation::Star { rect, .. } | Annotation::Heart { rect, .. } => {
                rect.expanded(tolerance).contains(pt.x, pt.y)
            }
            Annotation::Text { .. } => self.bounding_box().expanded(tolerance).contains(pt.x, pt.y),
        }
    }
}

fn point_to_segment_dist(p: PointF, a: PointF, b: PointF) -> f32 {
    let abx = b.x - a.x;
    let aby = b.y - a.y;
    let len_sq = abx * abx + aby * aby;
    if len_sq < 1e-4 {
        return ((p.x - a.x).powi(2) + (p.y - a.y).powi(2)).sqrt();
    }
    let t = (((p.x - a.x) * abx + (p.y - a.y) * aby) / len_sq).clamp(0.0, 1.0);
    let proj_x = a.x + t * abx;
    let proj_y = a.y + t * aby;
    ((p.x - proj_x).powi(2) + (p.y - proj_y).powi(2)).sqrt()
}

#[derive(Debug, Clone)]
pub enum HistoryEntry {
    AddAnnotation(Annotation),
    MoveAnnotation {
        index: usize,
        dx: f32,
        dy: f32,
    },
    ReplaceAnnotation {
        index: usize,
        prev: Annotation,
        next: Annotation,
    },
    RemoveAnnotation {
        index: usize,
        annotation: Annotation,
    },
    ClearAll(Vec<Annotation>),
    ChangeSelection {
        prev: RectF,
        next: RectF,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct ViewportTransform {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
}

impl Default for ViewportTransform {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }
}

impl ViewportTransform {
    pub const MIN_ZOOM: f32 = 0.25;
    pub const MAX_ZOOM: f32 = 8.0;

    pub fn image_to_screen(&self, pt: PointF, selection: RectF) -> PointF {
        PointF {
            x: selection.left + (pt.x - selection.left - self.pan_x) * self.zoom,
            y: selection.top + (pt.y - selection.top - self.pan_y) * self.zoom,
        }
    }

    pub fn screen_to_image(&self, pt: PointF, selection: RectF) -> PointF {
        PointF {
            x: selection.left + self.pan_x + (pt.x - selection.left) / self.zoom,
            y: selection.top + self.pan_y + (pt.y - selection.top) / self.zoom,
        }
    }

    pub fn zoom_at(&mut self, cursor_screen: PointF, selection: RectF, factor: f32) {
        let img_before = self.screen_to_image(cursor_screen, selection);
        let new_zoom = (self.zoom * factor).clamp(Self::MIN_ZOOM, Self::MAX_ZOOM);
        self.zoom = new_zoom;
        self.pan_x = img_before.x - selection.left - (cursor_screen.x - selection.left) / new_zoom;
        self.pan_y = img_before.y - selection.top - (cursor_screen.y - selection.top) / new_zoom;
        self.clamp_pan(selection);
    }

    pub fn reset(&mut self) {
        self.zoom = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    pub fn pan_by_screen_delta(&mut self, dx: f32, dy: f32, selection: RectF) {
        self.pan_x -= dx / self.zoom;
        self.pan_y -= dy / self.zoom;
        self.clamp_pan(selection);
    }

    pub fn clamp_pan(&mut self, selection: RectF) {
        let vw = selection.width();
        let vh = selection.height();
        let visible_w = vw / self.zoom;
        let visible_h = vh / self.zoom;
        if visible_w >= vw {
            self.pan_x = (vw - visible_w) * 0.5;
        } else {
            self.pan_x = self.pan_x.clamp(0.0, vw - visible_w);
        }
        if visible_h >= vh {
            self.pan_y = (vh - visible_h) * 0.5;
        } else {
            self.pan_y = self.pan_y.clamp(0.0, vh - visible_h);
        }
    }
}

pub fn make_circle_annotation(
    start: PointF,
    end: PointF,
    color: ColorRgb,
    stroke_width: f32,
    filled: bool,
    fill_alpha: f32,
) -> Annotation {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let side = dx.abs().max(dy.abs());
    let sx = if dx >= 0.0 { 1.0 } else { -1.0 };
    let sy = if dy >= 0.0 { 1.0 } else { -1.0 };
    let x2 = start.x + side * sx;
    let y2 = start.y + side * sy;
    let cx = (start.x + x2) * 0.5;
    let cy = (start.y + y2) * 0.5;
    let r = side * 0.5;
    Annotation::Ellipse {
        cx,
        cy,
        rx: r,
        ry: r,
        color,
        stroke_width,
        filled,
        fill_alpha,
    }
}

pub fn make_ellipse_annotation(
    start: PointF,
    end: PointF,
    color: ColorRgb,
    stroke_width: f32,
    filled: bool,
    fill_alpha: f32,
) -> Annotation {
    let rect = RectF::from_points(start, end);
    Annotation::Ellipse {
        cx: (rect.left + rect.right) * 0.5,
        cy: (rect.top + rect.bottom) * 0.5,
        rx: rect.width() * 0.5,
        ry: rect.height() * 0.5,
        color,
        stroke_width,
        filled,
        fill_alpha,
    }
}

pub struct EditorDocument {
    pub screen_bounds: RectF,
    pub selection: RectF,
    pub viewport: ViewportTransform,
    pub annotations: Vec<Annotation>,
    pub selected_annotation: Option<usize>,
    pub undo_stack: Vec<HistoryEntry>,
    pub redo_stack: Vec<HistoryEntry>,
}

impl EditorDocument {
    pub fn new(screen_w: f32, screen_h: f32, initial_selection: RectF) -> Self {
        Self {
            screen_bounds: RectF {
                left: 0.0,
                top: 0.0,
                right: screen_w,
                bottom: screen_h,
            },
            selection: initial_selection,
            viewport: ViewportTransform::default(),
            annotations: Vec::new(),
            selected_annotation: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn hit_test_topmost(&self, img_pt: PointF, tolerance: f32) -> Option<usize> {
        (0..self.annotations.len())
            .rev()
            .find(|&i| self.annotations[i].hit_test(img_pt, tolerance))
    }

    pub fn push_annotation(&mut self, ann: Annotation) {
        self.annotations.push(ann.clone());
        self.selected_annotation = Some(self.annotations.len() - 1);
        self.undo_stack.push(HistoryEntry::AddAnnotation(ann));
        self.redo_stack.clear();
    }

    pub fn commit_move(&mut self, index: usize, total_dx: f32, total_dy: f32) {
        if index < self.annotations.len() && (total_dx.abs() > 0.2 || total_dy.abs() > 0.2) {
            self.undo_stack.push(HistoryEntry::MoveAnnotation {
                index,
                dx: total_dx,
                dy: total_dy,
            });
            self.redo_stack.clear();
        }
    }

    pub fn commit_replace(&mut self, index: usize, prev: Annotation, next: Annotation) {
        if index < self.annotations.len() && prev != next {
            self.annotations[index] = next.clone();
            self.undo_stack
                .push(HistoryEntry::ReplaceAnnotation { index, prev, next });
            self.redo_stack.clear();
        }
    }

    pub fn remove_selected(&mut self) -> bool {
        let Some(idx) = self.selected_annotation else {
            return false;
        };
        if idx >= self.annotations.len() {
            self.selected_annotation = None;
            return false;
        }
        let ann = self.annotations.remove(idx);
        self.selected_annotation = None;
        self.undo_stack.push(HistoryEntry::RemoveAnnotation {
            index: idx,
            annotation: ann,
        });
        self.redo_stack.clear();
        true
    }

    pub fn clear_all_annotations(&mut self) -> bool {
        if self.annotations.is_empty() {
            return false;
        }
        let old = std::mem::take(&mut self.annotations);
        self.selected_annotation = None;
        self.undo_stack.push(HistoryEntry::ClearAll(old));
        self.redo_stack.clear();
        true
    }

    pub fn commit_selection_resize(&mut self, prev: RectF, next: RectF) {
        let clamped = next.clamp_to(self.screen_bounds);
        if clamped.width() < 16.0 || clamped.height() < 16.0 || clamped == prev {
            return;
        }
        self.selection = clamped;
        self.viewport.reset();
        self.undo_stack.push(HistoryEntry::ChangeSelection {
            prev,
            next: clamped,
        });
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(entry) = self.undo_stack.pop() else {
            return false;
        };
        match &entry {
            HistoryEntry::AddAnnotation(_) => {
                self.annotations.pop();
                self.selected_annotation = None;
            }
            HistoryEntry::MoveAnnotation { index, dx, dy } => {
                if let Some(ann) = self.annotations.get_mut(*index) {
                    ann.translate(-dx, -dy);
                    self.selected_annotation = Some(*index);
                }
            }
            HistoryEntry::ReplaceAnnotation { index, prev, .. } => {
                if let Some(ann) = self.annotations.get_mut(*index) {
                    *ann = prev.clone();
                    self.selected_annotation = Some(*index);
                }
            }
            HistoryEntry::RemoveAnnotation { index, annotation } => {
                let pos = (*index).min(self.annotations.len());
                self.annotations.insert(pos, annotation.clone());
                self.selected_annotation = Some(pos);
            }
            HistoryEntry::ClearAll(old) => {
                self.annotations = old.clone();
                self.selected_annotation = None;
            }
            HistoryEntry::ChangeSelection { prev, .. } => {
                self.selection = *prev;
                self.viewport.reset();
            }
        }
        self.redo_stack.push(entry);
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(entry) = self.redo_stack.pop() else {
            return false;
        };
        match &entry {
            HistoryEntry::AddAnnotation(ann) => {
                self.annotations.push(ann.clone());
                self.selected_annotation = Some(self.annotations.len() - 1);
            }
            HistoryEntry::MoveAnnotation { index, dx, dy } => {
                if let Some(ann) = self.annotations.get_mut(*index) {
                    ann.translate(*dx, *dy);
                    self.selected_annotation = Some(*index);
                }
            }
            HistoryEntry::ReplaceAnnotation { index, next, .. } => {
                if let Some(ann) = self.annotations.get_mut(*index) {
                    *ann = next.clone();
                    self.selected_annotation = Some(*index);
                }
            }
            HistoryEntry::RemoveAnnotation { index, .. } => {
                if *index < self.annotations.len() {
                    self.annotations.remove(*index);
                }
                self.selected_annotation = None;
            }
            HistoryEntry::ClearAll(_) => {
                self.annotations.clear();
                self.selected_annotation = None;
            }
            HistoryEntry::ChangeSelection { next, .. } => {
                self.selection = *next;
                self.viewport.reset();
            }
        }
        self.undo_stack.push(entry);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_and_image_roundtrip_is_invariant_under_zoom_and_pan() {
        let sel = RectF {
            left: 100.0,
            top: 80.0,
            right: 700.0,
            bottom: 480.0,
        };
        let mut vp = ViewportTransform::default();
        let original_pt = PointF { x: 350.0, y: 260.0 };

        for &(factor, cursor) in &[
            (2.0, PointF { x: 300.0, y: 200.0 }),
            (1.5, PointF { x: 500.0, y: 350.0 }),
            (0.5, PointF { x: 250.0, y: 150.0 }),
            (3.0, PointF { x: 400.0, y: 300.0 }),
        ] {
            vp.zoom_at(cursor, sel, factor);
            let screen_pt = vp.image_to_screen(original_pt, sel);
            let back_pt = vp.screen_to_image(screen_pt, sel);
            assert!((back_pt.x - original_pt.x).abs() < 1e-3);
            assert!((back_pt.y - original_pt.y).abs() < 1e-3);
        }
    }

    #[test]
    fn zoom_at_cursor_keeps_point_under_cursor_fixed() {
        let sel = RectF {
            left: 50.0,
            top: 50.0,
            right: 850.0,
            bottom: 650.0,
        };
        let mut vp = ViewportTransform::default();
        let cursor = PointF { x: 420.0, y: 310.0 };
        let img_before = vp.screen_to_image(cursor, sel);
        vp.zoom_at(cursor, sel, 2.5);
        let img_after = vp.screen_to_image(cursor, sel);
        assert!((img_before.x - img_after.x).abs() < 1e-3);
        assert!((img_before.y - img_after.y).abs() < 1e-3);
    }

    #[test]
    fn move_remove_and_clear_all_support_undo_redo() {
        let initial = RectF {
            left: 0.0,
            top: 0.0,
            right: 1280.0,
            bottom: 720.0,
        };
        let mut doc = EditorDocument::new(1280.0, 720.0, initial);
        doc.push_annotation(Annotation::Rect {
            rect: RectF {
                left: 100.0,
                top: 100.0,
                right: 200.0,
                bottom: 200.0,
            },
            color: PRESET_COLORS[0],
            stroke_width: 2.0,
            filled: true,
            fill_alpha: 1.0,
        });
        doc.push_annotation(Annotation::Arrow {
            start: PointF { x: 300.0, y: 300.0 },
            end: PointF { x: 400.0, y: 400.0 },
            color: PRESET_COLORS[1],
            stroke_width: 2.0,
        });

        // Hit-test topmost rect and move it
        assert_eq!(
            doc.hit_test_topmost(PointF { x: 150.0, y: 150.0 }, 6.0),
            Some(0)
        );
        doc.annotations[0].translate(50.0, 25.0);
        doc.commit_move(0, 50.0, 25.0);
        assert_eq!(
            doc.hit_test_topmost(PointF { x: 200.0, y: 175.0 }, 6.0),
            Some(0)
        );

        // Undo move restores original position
        assert!(doc.undo());
        assert_eq!(
            doc.hit_test_topmost(PointF { x: 150.0, y: 150.0 }, 6.0),
            Some(0)
        );

        // Remove selected annotation
        doc.selected_annotation = Some(0);
        assert!(doc.remove_selected());
        assert_eq!(doc.annotations.len(), 1);
        assert!(doc.undo());
        assert_eq!(doc.annotations.len(), 2);

        // Clear all annotations and undo
        assert!(doc.clear_all_annotations());
        assert!(doc.annotations.is_empty());
        assert!(doc.undo());
        assert_eq!(doc.annotations.len(), 2);
        assert!(doc.redo());
        assert!(doc.annotations.is_empty());
    }

    #[test]
    fn resizes_text_box_and_shapes_with_undo_redo() {
        let initial = RectF {
            left: 0.0,
            top: 0.0,
            right: 1280.0,
            bottom: 720.0,
        };
        let mut doc = EditorDocument::new(1280.0, 720.0, initial);

        // 1. Text box resize via BottomRight handle
        let text_ann = Annotation::Text {
            pos: PointF { x: 100.0, y: 100.0 },
            base_width: 200.0,
            base_height: 60.0,
            box_width: 200.0,
            box_height: 60.0,
            content: "Texto editável".into(),
            font_family: "Segoe UI".into(),
            font_size: 20.0,
            bold: false,
            italic: false,
            color: PRESET_COLORS[0],
        };
        doc.push_annotation(text_ann.clone());
        let bb = doc.annotations[0].bounding_box();
        let handle = ResizeHandle::hit_test(bb, PointF { x: 300.0, y: 160.0 }, 8.0);
        assert_eq!(handle, Some(ResizeHandle::BottomRight));

        let resized_rect = handle
            .unwrap()
            .apply_to_rect(bb, 80.0, 40.0, 30.0, 24.0, false);
        let mut next_text = text_ann.clone();
        next_text.resize_from(&text_ann, resized_rect);
        doc.commit_replace(0, text_ann.clone(), next_text);
        assert_eq!(doc.annotations[0].bounding_box().width(), 280.0);
        assert_eq!(doc.annotations[0].bounding_box().height(), 100.0);

        // Shift proportional resize preserves aspect ratio (200:60)
        let prop_rect = handle
            .unwrap()
            .apply_to_rect(bb, 100.0, 10.0, 30.0, 24.0, true);
        let orig_ratio = bb.width() / bb.height();
        let prop_ratio = prop_rect.width() / prop_rect.height();
        assert!((orig_ratio - prop_ratio).abs() < 1e-3);

        // Undo restores original text box size
        assert!(doc.undo());
        assert_eq!(doc.annotations[0].bounding_box().width(), 200.0);
        assert!(doc.redo());
        assert_eq!(doc.annotations[0].bounding_box().width(), 280.0);

        // 2. Arrow, Star, Heart resize + hit-test
        let arrow = Annotation::Arrow {
            start: PointF { x: 50.0, y: 50.0 },
            end: PointF { x: 150.0, y: 150.0 },
            color: PRESET_COLORS[2],
            stroke_width: 2.0,
        };
        let mut resized_arrow = arrow.clone();
        resized_arrow.resize_from(
            &arrow,
            RectF {
                left: 50.0,
                top: 50.0,
                right: 250.0,
                bottom: 250.0,
            },
        );
        assert_eq!(
            resized_arrow,
            Annotation::Arrow {
                start: PointF { x: 50.0, y: 50.0 },
                end: PointF { x: 250.0, y: 250.0 },
                color: PRESET_COLORS[2],
                stroke_width: 2.0,
            }
        );

        let star = Annotation::Star {
            rect: RectF {
                left: 20.0,
                top: 20.0,
                right: 100.0,
                bottom: 100.0,
            },
            color: PRESET_COLORS[3],
            stroke_width: 2.0,
            filled: true,
            fill_alpha: 1.0,
        };
        let heart = Annotation::Heart {
            rect: RectF {
                left: 120.0,
                top: 20.0,
                right: 200.0,
                bottom: 100.0,
            },
            color: PRESET_COLORS[0],
            stroke_width: 2.0,
            filled: false,
            fill_alpha: 1.0,
        };
        assert!(star.hit_test(PointF { x: 60.0, y: 60.0 }, 4.0));
        assert!(heart.hit_test(PointF { x: 160.0, y: 60.0 }, 4.0));
    }

    #[test]
    fn updates_selected_text_style_with_undo_redo() {
        let mut doc = EditorDocument::new(
            800.0,
            600.0,
            RectF {
                left: 0.0,
                top: 0.0,
                right: 800.0,
                bottom: 600.0,
            },
        );
        let orig = Annotation::Text {
            pos: PointF { x: 40.0, y: 40.0 },
            base_width: 220.0,
            base_height: 60.0,
            box_width: 220.0,
            box_height: 60.0,
            content: "YASCT".into(),
            font_family: "Segoe UI".into(),
            font_size: 22.0,
            bold: false,
            italic: false,
            color: PRESET_COLORS[0],
        };
        doc.push_annotation(orig.clone());

        let updated = Annotation::Text {
            pos: PointF { x: 40.0, y: 40.0 },
            base_width: 220.0,
            base_height: 60.0,
            box_width: 220.0,
            box_height: 60.0,
            content: "YASCT".into(),
            font_family: "Consolas".into(),
            font_size: 32.0,
            bold: true,
            italic: true,
            color: PRESET_COLORS[4],
        };
        doc.commit_replace(0, orig.clone(), updated.clone());
        assert_eq!(doc.annotations[0], updated);
        assert!(doc.undo());
        assert_eq!(doc.annotations[0], orig);
        assert!(doc.redo());
        assert_eq!(doc.annotations[0], updated);
    }

    #[test]
    fn resizes_selection_area_via_border_handles_with_undo_redo() {
        let full = RectF {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let mut doc = EditorDocument::new(1920.0, 1080.0, full);
        // Grab midpoint handle on right border of full-screen capture -> Resize(Right)
        let h = ResizeHandle::hit_test(
            doc.selection,
            PointF {
                x: 1918.0,
                y: 540.0,
            },
            8.0,
        );
        assert_eq!(h, Some(ResizeHandle::Right));
        // Grabbing edge between midpoint and corner -> Move!
        let edge_hit = ResizeHandle::hit_test_border(
            doc.selection,
            PointF {
                x: 1918.0,
                y: 200.0,
            },
            8.0,
        );
        assert_eq!(edge_hit, Some(BorderHit::Move));
        let trimmed = h
            .unwrap()
            .apply_to_rect(full, -400.0, 0.0, 24.0, 24.0, false);
        doc.commit_selection_resize(full, trimmed);
        assert_eq!(doc.selection.right, 1520.0);
        assert!(doc.undo());
        assert_eq!(doc.selection, full);
        assert!(doc.redo());
        assert_eq!(doc.selection.right, 1520.0);
    }
}
