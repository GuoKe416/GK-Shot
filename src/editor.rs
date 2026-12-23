//! Annotation editor: tools, undo/redo, crop, live preview (software rasterized) and export baking.

use std::sync::Arc;
use std::time::Instant;

use cpui::{Color, Frame, IconName, Key, Rect, Ui};
use image::RgbaImage;

use crate::config::Lang;
use crate::i18n::t;
use crate::input::UiInput;
use crate::shape::{self, Shape, ShapeKind};
use crate::util::{Pt, RectPx};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Rect,
    Ellipse,
    Arrow,
    Line,
    Pen,
    Highlight,
    Text,
    Number,
    Mosaic,
    Blur,
    Crop,
    Eraser,
}

impl Tool {
    fn icon(self) -> IconName {
        match self {
            Self::Rect => IconName::WindowMaximize,
            Self::Ellipse => IconName::Circle,
            Self::Arrow => IconName::ArrowUpRight,
            Self::Line => IconName::Minus,
            Self::Pen => IconName::PenTool,
            Self::Highlight => IconName::Highlight,
            Self::Text => IconName::Type,
            Self::Number => IconName::Hash,
            Self::Mosaic => IconName::Table,
            Self::Blur => IconName::Droplet,
            Self::Crop => IconName::Crop,
            Self::Eraser => IconName::Eraser,
        }
    }

    pub const ALL: [Tool; 12] = [
        Tool::Rect,
        Tool::Ellipse,
        Tool::Arrow,
        Tool::Line,
        Tool::Pen,
        Tool::Highlight,
        Tool::Text,
        Tool::Number,
        Tool::Mosaic,
        Tool::Blur,
        Tool::Crop,
        Tool::Eraser,
    ];

    pub fn i18n_key(self) -> &'static str {
        match self {
            Tool::Rect => "tool.rect",
            Tool::Ellipse => "tool.ellipse",
            Tool::Arrow => "tool.arrow",
            Tool::Line => "tool.line",
            Tool::Pen => "tool.pen",
            Tool::Highlight => "tool.highlight",
            Tool::Text => "tool.text",
            Tool::Number => "tool.number",
            Tool::Mosaic => "tool.mosaic",
            Tool::Blur => "tool.blur",
            Tool::Crop => "tool.crop",
            Tool::Eraser => "tool.eraser",
        }
    }

    pub fn is_shape(self) -> bool {
        !matches!(self, Tool::Text | Tool::Number | Tool::Crop | Tool::Eraser)
    }
}

pub const COLOR_PRESETS: [Color; 9] = [
    Color {
        r: 1.0,
        g: 0.23,
        b: 0.19,
        a: 1.0,
    }, // red
    Color {
        r: 1.0,
        g: 0.58,
        b: 0.0,
        a: 1.0,
    }, // orange
    Color {
        r: 1.0,
        g: 0.8,
        b: 0.0,
        a: 1.0,
    }, // yellow
    Color {
        r: 0.2,
        g: 0.78,
        b: 0.35,
        a: 1.0,
    }, // green
    Color {
        r: 0.2,
        g: 0.68,
        b: 0.9,
        a: 1.0,
    }, // cyan
    Color {
        r: 0.04,
        g: 0.52,
        b: 1.0,
        a: 1.0,
    }, // blue
    Color {
        r: 0.69,
        g: 0.32,
        b: 0.87,
        a: 1.0,
    }, // purple
    Color {
        r: 1.0,
        g: 1.0,
        b: 1.0,
        a: 1.0,
    }, // white
    Color {
        r: 0.07,
        g: 0.07,
        b: 0.07,
        a: 1.0,
    }, // black
];

#[derive(Clone, Debug)]
pub struct Style {
    pub color: Color,
    pub width: f32,
    pub font_size: f32,
    pub mosaic_block: u32,
    pub blur_radius: u32,
    pub filled: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            color: COLOR_PRESETS[0],
            width: 3.0,
            font_size: 20.0,
            mosaic_block: 12,
            blur_radius: 8,
            filled: false,
        }
    }
}

#[derive(Clone)]
struct Snapshot {
    base: Arc<RgbaImage>,
    shapes: Vec<Shape>,
}

pub struct CopyCheckpoint { snapshot: Snapshot, number_next: u32 }

struct ActiveDraw {
    tool: Tool,
    start: Pt,
    cur: Pt,
    points: Vec<Pt>,
}

pub struct TextEditState {
    pub pos: Pt,
    pub text: String,
    pub size: f32,
    pub color: Color,
    pub panel_at: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorCmd {
    Copy,
    Save,
    Pin,
    Ocr,
    Translate,
    Qr,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    None,
    Pin,
    Copy,
    Save,
    Close,
    Undo,
    Redo,
}

pub struct Editor {
    pub scanning: Option<Instant>,
    pub scan_label: String,
    pub message: String,
    pub base: Arc<RgbaImage>,
    pub shapes: Vec<Shape>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    pub tool: Tool,
    pub style: Style,
    active: Option<ActiveDraw>,
    pub text_edit: Option<TextEditState>,
    crop_preview: Option<RectPx>,
    pub number_next: u32,
    pub dirty: bool,
    version: u64,
    preview: Option<RgbaImage>,
    preview_version: u64,
}

impl Editor {
    pub fn copy_checkpoint(&self) -> CopyCheckpoint {
        CopyCheckpoint { snapshot: Snapshot { base: self.base.clone(), shapes: self.shapes.clone() }, number_next: self.number_next }
    }
    pub fn restore_for_copy(&mut self, checkpoint: CopyCheckpoint) {
        self.base = checkpoint.snapshot.base;
        self.shapes = checkpoint.snapshot.shapes;
        self.number_next = checkpoint.number_next;
        self.active = None;
        self.text_edit = None;
        self.crop_preview = None;
        self.bump();
    }
    pub fn new(base: RgbaImage) -> Self {
        Self {
            scanning: None,
            scan_label: String::new(),
            message: String::new(),
            base: Arc::new(base),
            shapes: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            tool: Tool::Rect,
            style: Style::default(),
            active: None,
            text_edit: None,
            crop_preview: None,
            number_next: 1,
            dirty: false,
            version: 0,
            preview: None,
            preview_version: u64::MAX,
        }
    }

    pub fn width(&self) -> u32 {
        self.base.width()
    }
    pub fn height(&self) -> u32 {
        self.base.height()
    }

    fn bump(&mut self) {
        self.version = self.version.wrapping_add(1);
        self.dirty = true;
    }

    fn push_undo(&mut self) {
        self.undo.push(Snapshot {
            base: self.base.clone(),
            shapes: self.shapes.clone(),
        });
        if self.undo.len() > 60 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) {
        if let Some(s) = self.undo.pop() {
            self.redo.push(Snapshot {
                base: self.base.clone(),
                shapes: self.shapes.clone(),
            });
            if !Arc::ptr_eq(&s.base, &self.base) {
                self.base = s.base;
                self.bump();
            } else {
                self.base = s.base;
            }
            self.shapes = s.shapes;
            self.bump();
        }
    }

    pub fn redo(&mut self) {
        if let Some(s) = self.redo.pop() {
            self.undo.push(Snapshot {
                base: self.base.clone(),
                shapes: self.shapes.clone(),
            });
            if !Arc::ptr_eq(&s.base, &self.base) {
                self.base = s.base;
                self.bump();
            } else {
                self.base = s.base;
            }
            self.shapes = s.shapes;
            self.bump();
        }
    }

    pub fn is_editing_text(&self) -> bool {
        self.text_edit.is_some()
    }

    pub fn has_active(&self) -> bool {
        self.active.is_some() || self.text_edit.is_some()
    }

    /// Export image: base + all committed shapes.
    pub fn bake(&self) -> RgbaImage {
        shape::render_shapes(&self.base, &self.shapes)
    }

    /// Live preview (base + committed shapes + the shape being drawn). Cached by version.
    pub fn preview_image(&mut self) -> &RgbaImage {
        if self.preview_version != self.version || self.preview.is_none() {
            let mut img = (*self.base).clone();
            for s in &self.shapes {
                shape::apply_shape(&mut img, s);
            }
            if let Some(a) = &self.active {
                if let Some(s) = Self::active_shape_of(a, &self.style) {
                    shape::apply_shape(&mut img, &s);
                }
            }
            self.preview = Some(img);
            self.preview_version = self.version;
        }
        self.preview.as_ref().expect("preview built above")
    }

    fn active_shape_of(a: &ActiveDraw, style: &Style) -> Option<Shape> {
        let color = style.color;
        let w = style.width;
        let kind = match a.tool {
            Tool::Rect => ShapeKind::Rect {
                rect: RectPx::from_pts(a.start, a.cur),
                filled: style.filled,
            },
            Tool::Ellipse => ShapeKind::Ellipse {
                rect: RectPx::from_pts(a.start, a.cur),
                filled: false,
            },
            Tool::Arrow => ShapeKind::Arrow { from: a.start, to: a.cur },
            Tool::Line => ShapeKind::Line { from: a.start, to: a.cur },
            Tool::Pen => ShapeKind::Pen {
                points: a.points.clone(),
                width: w,
            },
            Tool::Highlight => ShapeKind::Highlight {
                points: a.points.clone(),
                width: w * 4.5,
            },
            Tool::Mosaic => ShapeKind::Mosaic {
                rect: RectPx::from_pts(a.start, a.cur),
                block: style.mosaic_block,
            },
            Tool::Blur => ShapeKind::Blur {
                rect: RectPx::from_pts(a.start, a.cur),
                radius: style.blur_radius,
            },
            _ => return None,
        };
        Some(Shape::new(kind, color, w))
    }

    // -----------------------------------------------------------------------
    // Pointer input (pixel coordinates in image space)
    // -----------------------------------------------------------------------

    pub fn handle_input(&mut self, input: &UiInput, px: Option<Pt>) {
        if self.text_edit.is_some() {
            return;
        }
        let bounds = RectPx::new(0, 0, self.width() as i32, self.height() as i32);
        let pointer = px.filter(|p| bounds.contains(*p));

        if input.pressed {
            if let Some(p) = pointer {
                match self.tool {
                    Tool::Text => {
                        self.text_edit = Some(TextEditState {
                            pos: p,
                            text: String::new(),
                            size: self.style.font_size,
                            color: self.style.color,
                            panel_at: None,
                        });
                    }
                    Tool::Number => {
                        self.push_undo();
                        let n = self.number_next;
                        self.number_next += 1;
                        let radius = (self.style.width * 3.2 + 4.0).max(11.0);
                        self.shapes.push(Shape::new(
                            ShapeKind::Number { center: p, n, radius },
                            self.style.color,
                            self.style.width,
                        ));
                        self.bump();
                    }
                    Tool::Eraser => {
                        self.push_undo();
                        let before = self.shapes.len();
                        self.erase_at(p);
                        if self.shapes.len() == before {
                            self.undo.pop();
                        } else {
                            self.bump();
                        }
                        self.active = Some(ActiveDraw {
                            tool: Tool::Eraser,
                            start: p,
                            cur: p,
                            points: vec![p],
                        });
                    }
                    _ => {
                        self.active = Some(ActiveDraw {
                            tool: self.tool,
                            start: p,
                            cur: p,
                            points: vec![p],
                        });
                        self.bump();
                    }
                }
            }
        }

        if input.down {
            let mut erase_pt: Option<Pt> = None;
            let mut crop_rect: Option<RectPx> = None;
            if let Some(a) = self.active.as_mut() {
                if let Some(p) = pointer {
                    a.cur = p;
                    if matches!(a.tool, Tool::Pen | Tool::Highlight) {
                        let last = *a.points.last().unwrap_or(&p);
                        if last.dist(p) > 1.2 {
                            a.points.push(p);
                        }
                    }
                }
                if a.tool == Tool::Eraser {
                    erase_pt = Some(a.cur);
                }
                if a.tool == Tool::Crop {
                    crop_rect = Some(RectPx::from_pts(a.start, a.cur));
                }
            }
            if let Some(ep) = erase_pt {
                self.erase_at(ep);
            }
            if crop_rect.is_some() {
                self.crop_preview = crop_rect;
            }
            if self.active.is_some() {
                self.bump();
            }
        }

        if input.released {
            if let Some(a) = self.active.take() {
                self.crop_preview = None;
                let mut created: Option<ShapeKind> = None;
                match a.tool {
                    Tool::Rect | Tool::Ellipse => {
                        let r = RectPx::from_pts(a.start, a.cur);
                        if r.w >= 3 && r.h >= 3 {
                            created = Some(if a.tool == Tool::Rect {
                                ShapeKind::Rect {
                                    rect: r,
                                    filled: self.style.filled,
                                }
                            } else {
                                ShapeKind::Ellipse {
                                    rect: r,
                                    filled: false,
                                }
                            });
                        }
                    }
                    Tool::Arrow | Tool::Line => {
                        if a.start.dist(a.cur) >= 4.0 {
                            created = Some(if a.tool == Tool::Arrow {
                                ShapeKind::Arrow { from: a.start, to: a.cur }
                            } else {
                                ShapeKind::Line { from: a.start, to: a.cur }
                            });
                        }
                    }
                    Tool::Pen => {
                        if !a.points.is_empty() {
                            created = Some(ShapeKind::Pen {
                                points: a.points.clone(),
                                width: self.style.width,
                            });
                        }
                    }
                    Tool::Highlight => {
                        if !a.points.is_empty() {
                            created = Some(ShapeKind::Highlight {
                                points: a.points.clone(),
                                width: self.style.width * 4.5,
                            });
                        }
                    }
                    Tool::Mosaic => {
                        let r = RectPx::from_pts(a.start, a.cur);
                        if r.w >= 4 && r.h >= 4 {
                            created = Some(ShapeKind::Mosaic {
                                rect: r,
                                block: self.style.mosaic_block,
                            });
                        }
                    }
                    Tool::Blur => {
                        let r = RectPx::from_pts(a.start, a.cur);
                        if r.w >= 4 && r.h >= 4 {
                            created = Some(ShapeKind::Blur {
                                rect: r,
                                radius: self.style.blur_radius,
                            });
                        }
                    }
                    Tool::Crop => {
                        let r = RectPx::from_pts(a.start, a.cur).clamp_to(self.width() as i32, self.height() as i32);
                        if r.w >= 8 && r.h >= 8 {
                            self.push_undo();
                            self.apply_crop(r);
                        }
                    }
                    _ => {}
                }
                if let Some(kind) = created {
                    self.push_undo();
                    self.shapes.push(Shape::new(kind, self.style.color, self.style.width));
                    self.bump();
                }
            }
        }

        if input.secondary {
            if self.active.take().is_some() {
                self.crop_preview = None;
                self.bump();
            }
        }
    }

    fn erase_at(&mut self, p: Pt) {
        let tol = (self.style.width * 2.0 + 6.0).max(12.0);
        let before = self.shapes.len();
        self.shapes.retain(|s| !s.hits(p, tol));
        if self.shapes.len() != before {
            self.dirty = true;
        }
    }

    fn apply_crop(&mut self, r: RectPx) {
        let r = r.clamp_to(self.width() as i32, self.height() as i32);
        if r.w < 1 || r.h < 1 {
            return;
        }
        let new_base = image::imageops::crop_imm(&*self.base, r.x as u32, r.y as u32, r.w as u32, r.h as u32).to_image();
        for s in &mut self.shapes {
            translate_shape(s, -r.x as f32, -r.y as f32);
        }
        let new_bounds = RectPx::new(0, 0, r.w, r.h);
        self.shapes.retain(|s| s.bbox().intersects(&new_bounds));
        self.base = Arc::new(new_base);
        self.bump();
    }

    // -----------------------------------------------------------------------
    // Text popup
    // -----------------------------------------------------------------------

    pub fn commit_text(&mut self) {
        if let Some(te) = self.text_edit.take() {
            let text = te.text.trim_end().to_string();
            if !text.is_empty() {
                self.push_undo();
                self.shapes.push(Shape::new(
                    ShapeKind::Text {
                        pos: te.pos,
                        text,
                        size: te.size,
                    },
                    te.color,
                    self.style.width,
                ));
                self.bump();
            }
        }
    }

    /// Draw the text tool's floating input panel (call only when `is_editing_text()`).
    pub fn text_popup_ui(&mut self, ui: &mut Ui<'_>, lang: Lang) {
        let Some(te) = self.text_edit.as_mut() else { return };
        let mut at = te.panel_at.unwrap_or((48.0, 48.0));
        let mut commit = false;
        let mut cancel = false;
        ui.floating_panel(&mut at).w(280.0).children(|ui| {
            ui.text(t(lang, "editor.text_hint")).muted();
            let resp = ui
                .text_input(&mut te.text)
                .placeholder(t(lang, "editor.text_placeholder"))
                .autofocus();
            if resp.submitted() {
                commit = true;
            }
            ui.row().gap(6).children(|ui| {
                if ui.button(t(lang, "editor.text_done")).primary().small().clicked() {
                    commit = true;
                }
                if ui.button(t(lang, "common.cancel")).ghost().small().clicked() {
                    cancel = true;
                }
            });
            if ui.key_pressed(Key::Escape) {
                cancel = true;
            }
        });
        te.panel_at = Some(at);
        if cancel {
            self.text_edit = None;
        } else if commit {
            self.commit_text();
        }
    }

    // -----------------------------------------------------------------------
    // Keyboard shortcuts
    // -----------------------------------------------------------------------

    pub fn handle_keys(&mut self, input: &UiInput) -> KeyAction {
        if self.text_edit.is_some() {
            return KeyAction::None;
        }
        if input.ctrl_char('t') || (input.key(Key::Enter) && input.shift) {
            return KeyAction::Pin;
        }
        if input.ctrl_char('c') || (input.key(Key::Enter) && !input.shift) {
            return KeyAction::Copy;
        }
        if input.ctrl_char('s') {
            return KeyAction::Save;
        }
        if input.ctrl_char('z') && !input.shift {
            self.undo();
            return KeyAction::Undo;
        }
        if (input.ctrl_char('z') && input.shift) || input.ctrl_char('y') || input.key(Key::Redo) {
            self.redo();
            return KeyAction::Redo;
        }
        // Tool hotkeys (no modifiers).
        let tools = [
            ('r', Tool::Rect),
            ('e', Tool::Ellipse),
            ('a', Tool::Arrow),
            ('l', Tool::Line),
            ('p', Tool::Pen),
            ('h', Tool::Highlight),
            ('t', Tool::Text),
            ('n', Tool::Number),
            ('m', Tool::Mosaic),
            ('b', Tool::Blur),
            ('x', Tool::Eraser),
            ('c', Tool::Crop),
        ];
        for (ch, tool) in tools {
            if input.plain_char(ch) {
                self.tool = tool;
                self.crop_preview = None;
            }
        }
        KeyAction::None
    }

    // -----------------------------------------------------------------------
    // Painting into a cpui-render Frame
    // -----------------------------------------------------------------------

    /// Paint the preview image at `origin` (logical) with `k` logical pixels per image pixel, clipped to `clip`.
    pub fn paint(&mut self, frame: &mut Frame<'_>, origin: (f32, f32), k: f32, clip: Rect) {
        let (w, h) = (self.width() as f32, self.height() as f32);
        let img_rect = Rect::new(origin.0, origin.1, w * k, h * k);
        let img = self.preview_image();
        frame.pixels_scaled(img_rect, img.width(), img.height(), img.as_raw(), clip);
        if let Some(started) = self.scanning {
            crate::theme::paint_scan(frame, img_rect, started.elapsed().as_secs_f32(), &self.scan_label, clip);
        }

        if let Some(crop) = self.crop_preview {
            let r = Rect::new(
                origin.0 + crop.x as f32 * k,
                origin.1 + crop.y as f32 * k,
                crop.w as f32 * k,
                crop.h as f32 * k,
            );
            let dim = Color::hex(0x000000).alpha(0.35);
            // Dim outside the crop rectangle inside the image.
            let parts = [
                Rect::new(img_rect.x, img_rect.y, img_rect.w, (r.y - img_rect.y).max(0.0)),
                Rect::new(img_rect.x, r.y + r.h, img_rect.w, (img_rect.y + img_rect.h - r.y - r.h).max(0.0)),
                Rect::new(img_rect.x, r.y, (r.x - img_rect.x).max(0.0), r.h),
                Rect::new(r.x + r.w, r.y, (img_rect.x + img_rect.w - r.x - r.w).max(0.0), r.h),
            ];
            for p in parts {
                frame.within(clip, |f| f.rect(p, dim));
            }
            let white = Color::hex(0xFFFFFF);
            let bw = (1.5 / k).max(1.0);
            frame.within(clip, |f| {
                f.rect(Rect::new(r.x, r.y, r.w, bw), white);
                f.rect(Rect::new(r.x, r.y + r.h - bw, r.w, bw), white);
                f.rect(Rect::new(r.x, r.y, bw, r.h), white);
                f.rect(Rect::new(r.x + r.w - bw, r.y, bw, r.h), white);
            });
        }
    }

    // -----------------------------------------------------------------------
    // Toolbar widgets
    // -----------------------------------------------------------------------

    pub fn toolbar_ui(&mut self, ui: &mut Ui<'_>, lang: Lang) -> Vec<EditorCmd> {
        let mut cmds = Vec::new();

        // Row 1: tools.
        ui.flow().w_fill().gap(4).children(|ui| {
            for tool in Tool::ALL {
                let mut btn = ui.button(t(lang, tool.i18n_key())).icon(tool.icon()).icon_only()
                    .tooltip(t(lang, tool.i18n_key())).small().disabled(self.scanning.is_some());
                btn = if self.tool == tool { btn.primary() } else { btn.ghost() };
                if btn.clicked() {
                    self.tool = tool;
                    self.crop_preview = None;
                }
            }
            ui.vertical_separator();
            let qr_icon = crate::theme::qr_icon();
            for (cmd, key, icon) in [
                (EditorCmd::Pin, "editor.pin", IconName::Pin),
                (EditorCmd::Ocr, "editor.ocr", IconName::FileText),
                (EditorCmd::Translate, "tr.action", IconName::Globe),
                (EditorCmd::Qr, "editor.qr", IconName::Table),
            ] {
                let icon: cpui::IconSource = if cmd == EditorCmd::Qr { (&qr_icon).into() } else { icon.into() };
                if ui.button(t(lang, key)).icon(icon).icon_only().small().ghost()
                    .tooltip(t(lang, key)).disabled(self.scanning.is_some()).clicked() { cmds.push(cmd); }
            }
        });

        // Row 2: style controls.
        ui.row().w_fill().gap(6).items_center().children(|ui| {
            for (i, &c) in COLOR_PRESETS.iter().enumerate() {
                let selected = self.style.color == c;
                let resp = ui.key(("ed-swatch", i), |ui| {
                    ui.canvas(18.0, 18.0).rounded(5.0).paint(|p| {
                        let (w, h) = p.size();
                        if selected {
                            let accent = p.theme().accent;
                            p.rounded(Rect::new(0.0, 0.0, w, h), 5.0, accent);
                            p.rounded(Rect::new(2.0, 2.0, w - 4.0, h - 4.0), 4.0, c);
                        } else {
                            p.rounded(Rect::new(0.5, 0.5, w - 1.0, h - 1.0), 5.0, c);
                        }
                    })
                });
                if resp.clicked() {
                    self.style.color = c;
                }
            }
            ui.vertical_separator();
            match self.tool {
                Tool::Text => {
                    ui.text(t(lang, "style.size")).muted();
                    ui.slider(&mut self.style.font_size, 10.0..=72.0).w(120.0);
                    ui.text(format!("{:.0}", self.style.font_size)).muted();
                }
                Tool::Mosaic => {
                    ui.text(t(lang, "style.block")).muted();
                    ui.slider(&mut self.style.mosaic_block, 4..=40).w(100.0);
                    ui.text(format!("{:.0}", self.style.mosaic_block)).muted();
                }
                Tool::Blur => {
                    ui.text(t(lang, "style.radius")).muted();
                    ui.slider(&mut self.style.blur_radius, 2..=30).w(100.0);
                    ui.text(format!("{:.0}", self.style.blur_radius)).muted();
                }
                tool if tool.is_shape() => {
                    ui.text(t(lang, "style.width")).muted();
                    ui.slider(&mut self.style.width, 1.0..=16.0).w(100.0);
                    ui.text(format!("{:.0}", self.style.width)).muted();
                    if self.tool == Tool::Rect {
                        ui.checkbox(&mut self.style.filled, t(lang, "style.fill"));
                    }
                }
                _ => {}
            }
            ui.vertical_separator();
            if ui.button(t(lang, "common.undo")).small().ghost().disabled(self.scanning.is_some() || !self.can_undo()).clicked() {
                self.undo();
            }
            if ui.button(t(lang, "common.redo")).small().ghost().disabled(self.scanning.is_some() || !self.can_redo()).clicked() {
                self.redo();
            }
        });

        // Row 3: file actions.
        ui.flow().w_fill().gap(6).items_center().children(|ui| {
            if ui.button(t(lang, "editor.copy")).small().primary().clicked() {
                cmds.push(EditorCmd::Copy);
            }
            if ui.button(t(lang, "editor.save")).small().outline().clicked() {
                cmds.push(EditorCmd::Save);
            }
            ui.spacer();
            if ui.button(t(lang, "common.close")).small().ghost().clicked() {
                cmds.push(EditorCmd::Close);
            }
        });

        ui.text(if self.message.is_empty() { "Esc · Shift + Enter / Ctrl + T" } else { &self.message }).muted().text_size(11.0);
        cmds
    }
}

fn translate_shape(s: &mut Shape, dx: f32, dy: f32) {
    let off = Pt::new(dx, dy);
    match &mut s.kind {
        ShapeKind::Rect { rect, .. }
        | ShapeKind::Ellipse { rect, .. }
        | ShapeKind::Mosaic { rect, .. }
        | ShapeKind::Blur { rect, .. } => {
            rect.x += dx.round() as i32;
            rect.y += dy.round() as i32;
        }
        ShapeKind::Arrow { from, to } | ShapeKind::Line { from, to } => {
            *from = *from + off;
            *to = *to + off;
        }
        ShapeKind::Pen { points, .. } | ShapeKind::Highlight { points, .. } => {
            for p in points {
                *p = *p + off;
            }
        }
        ShapeKind::Text { pos, .. } => {
            *pos = *pos + off;
        }
        ShapeKind::Number { center, .. } => {
            *center = *center + off;
        }
    }
}

/// Rotate an RGBA image 90° clockwise.
pub fn rotate90_cw(img: &RgbaImage) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    let mut out = RgbaImage::new(h, w);
    for y in 0..h {
        for x in 0..w {
            let p = *img.get_pixel(x, y);
            out.put_pixel(h - 1 - y, x, p);
        }
    }
    out
}

/// Flip horizontally / vertically.
pub fn flip(img: &RgbaImage, horizontal: bool) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    let mut out = img.clone();
    if horizontal {
        for y in 0..h {
            for x in 0..w {
                out.put_pixel(w - 1 - x, y, *img.get_pixel(x, y));
            }
        }
    } else {
        for y in 0..h {
            for x in 0..w {
                out.put_pixel(x, h - 1 - y, *img.get_pixel(x, y));
            }
        }
    }
    out
}
