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
    ColorRgb::new(239, 68, 68),  // Red #EF4444
    ColorRgb::new(249, 115, 22), // Orange #F97316
    ColorRgb::new(234, 179, 8),  // Yellow #EAB308
    ColorRgb::new(34, 197, 94),  // Green #22C55E
    ColorRgb::new(14, 165, 233), // Sky #0EA5E9
    ColorRgb::new(168, 85, 247), // Purple #A855F7
    ColorRgb::new(248, 250, 252), // White #F8FAFC
    ColorRgb::new(15, 23, 42),   // Dark Slate #0F172A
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
    RectOutline,
    RectFilled,
    Arrow,
    CircleOutline,
    CircleFilled,
    EllipseOutline,
    EllipseFilled,
    Text,
    Crop,
}

impl ToolKind {
    pub fn is_filled_shape(self) -> bool {
        matches!(
            self,
            ToolKind::RectFilled | ToolKind::CircleFilled | ToolKind::EllipseFilled
        )
    }

    pub fn shows_style_bar(self) -> bool {
        !matches!(self, ToolKind::Crop)
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            ToolKind::RectOutline => "Retângulo sem preenchimento",
            ToolKind::RectFilled => "Retângulo com preenchimento",
            ToolKind::Arrow => "Seta",
            ToolKind::CircleOutline => "Círculo sem preenchimento",
            ToolKind::CircleFilled => "Círculo com preenchimento",
            ToolKind::EllipseOutline => "Elipse sem preenchimento",
            ToolKind::EllipseFilled => "Elipse com preenchimento",
            ToolKind::Text => "Inserir texto",
            ToolKind::Crop => "Recortar área",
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
    Text {
        pos: PointF,
        content: String,
        font_family: String,
        font_size: f32,
        bold: bool,
        italic: bool,
        color: ColorRgb,
    },
}

#[derive(Debug, Clone)]
pub enum HistoryEntry {
    AddAnnotation(Annotation),
    ChangeSelection { prev: RectF, next: RectF },
}

#[derive(Debug, Clone, Copy)]
pub struct ViewportTransform {
    pub zoom: f32,
    /// Pan offset in image-space pixels relative to `selection.left / selection.top`.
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

    /// Converts a point in captured-screen image coordinates into overlay screen coordinates.
    pub fn image_to_screen(&self, pt: PointF, selection: RectF) -> PointF {
        PointF {
            x: selection.left + (pt.x - selection.left - self.pan_x) * self.zoom,
            y: selection.top + (pt.y - selection.top - self.pan_y) * self.zoom,
        }
    }

    /// Converts an overlay screen coordinate into captured-screen image coordinates.
    pub fn screen_to_image(&self, pt: PointF, selection: RectF) -> PointF {
        PointF {
            x: selection.left + self.pan_x + (pt.x - selection.left) / self.zoom,
            y: selection.top + self.pan_y + (pt.y - selection.top) / self.zoom,
        }
    }

    /// Zooms by `factor` while keeping the image pixel under `cursor_screen` fixed in place.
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
            // Center horizontally when zoomed out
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

/// Builds a circle annotation (1:1 aspect ratio) from drag start & end points in image space.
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
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    pub fn push_annotation(&mut self, ann: Annotation) {
        self.annotations.push(ann.clone());
        self.undo_stack.push(HistoryEntry::AddAnnotation(ann));
        self.redo_stack.clear();
    }

    pub fn apply_crop(&mut self, new_sel: RectF) {
        let clamped = new_sel.clamp_to(self.screen_bounds);
        if clamped.width() < 8.0 || clamped.height() < 8.0 {
            return;
        }
        let prev = self.selection;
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
    fn crop_and_undo_redo_preserve_annotations_in_image_space() {
        let initial = RectF {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let mut doc = EditorDocument::new(1920.0, 1080.0, initial);
        let ann = Annotation::Arrow {
            start: PointF { x: 300.0, y: 300.0 },
            end: PointF { x: 450.0, y: 400.0 },
            color: PRESET_COLORS[0],
            stroke_width: 3.0,
        };
        doc.push_annotation(ann.clone());

        let cropped = RectF {
            left: 200.0,
            top: 200.0,
            right: 800.0,
            bottom: 600.0,
        };
        doc.apply_crop(cropped);
        assert_eq!(doc.selection, cropped);
        // Annotation coordinates remain untouched in image space
        assert_eq!(doc.annotations, vec![ann.clone()]);

        // Undo crop restores full screen selection while keeping annotation
        assert!(doc.undo());
        assert_eq!(doc.selection, initial);
        assert_eq!(doc.annotations.len(), 1);

        // Undo annotation removes it
        assert!(doc.undo());
        assert!(doc.annotations.is_empty());

        // Redo restores annotation and crop
        assert!(doc.redo());
        assert_eq!(doc.annotations.len(), 1);
        assert!(doc.redo());
        assert_eq!(doc.selection, cropped);
    }
}
