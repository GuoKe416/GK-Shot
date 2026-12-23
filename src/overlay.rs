//! Fullscreen capture overlay (CPUI): region / window selection, annotation edit phase,
//! OCR / long-shot / record region pick, color picker with magnifier, and on-screen ruler.

use std::sync::Arc;
use std::time::{Duration, Instant};

use cpui::{Color, Font, Frame, Key, Options, Rect, Ui};
use image::RgbaImage;

use crate::capture;
use crate::config::Lang;
use crate::editor::{Editor, EditorCmd, KeyAction, Tool};
use crate::i18n::t;
use crate::input::UiInput;
use crate::theme::{self, ACCENT};
use crate::util::{self, Pt, RectPx};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayMode {
    Screenshot,
    LongShot,
    Record,
    Ocr,
    ColorPicker,
    Ruler,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Select,
    Edit,
}

#[derive(Clone, Debug)]
pub enum OverlayOutcome {
    Cancel,
    LongShot(RectPx),
    Record(RectPx),
    Ocr(RectPx),
    Editor(EditorCmd),
    ColorPicked {
        color: Color,
        screen: (i32, i32),
        pin: bool,
    },
    /// Non-terminal toast text (ruler copy).
    Copied(String),
}

#[derive(Default)]
struct RulerState {
    start: Option<Pt>,
    end: Option<Pt>,
    drag: Option<u8>,
    pointer: Option<Pt>,
}

pub fn overlay_window() -> cpui::Window {
    cpui::Window::named("gk-shot-overlay")
}

pub struct CaptureOverlay {
    pub mode: OverlayMode,
    pub image: Arc<RgbaImage>,
    pub lang: Lang,
    pub origin: (i32, i32),
    pub screen_w: u32,
    pub screen_h: u32,
    pub scale: f32,
    phase: Phase,
    selection: Option<RectPx>,
    drag_start: Option<Pt>,
    hover_rect: Option<RectPx>,
    hover_title: String,
    last_hover_px: (i32, i32),
    pub editor: Option<Editor>,
    pub toolbar_at: (f32, f32),
    pub toolbar_bounds: Option<Rect>,
    ruler: RulerState,
    last_pointer_phys: Option<Pt>,
    pub pointer_over_controls: bool,
    copy_click: Option<CopyClick>,
    selection_drag: Option<SelectionDrag>,
}

struct CopyClick { at: Instant, point: Pt, released: bool, before: crate::editor::CopyCheckpoint }
struct SelectionDrag { start: Pt, rect: RectPx, handle: (i8,i8), before: crate::editor::ReframeCheckpoint }

impl CaptureOverlay {
    pub fn new(mode: OverlayMode, image: RgbaImage, origin: (i32, i32), screen_w: u32, screen_h: u32, scale: f32) -> Self {
        Self {
            mode,
            image: Arc::new(image),
            lang: Lang::Zh,
            origin,
            screen_w: screen_w.max(1),
            screen_h: screen_h.max(1),
            scale: scale.max(0.5),
            phase: Phase::Select,
            selection: None,
            drag_start: None,
            hover_rect: None,
            hover_title: String::new(),
            last_hover_px: (i32::MIN, i32::MIN),
            editor: None,
            toolbar_at: (24.0, 24.0),
            toolbar_bounds: None,
            ruler: RulerState::default(),
            last_pointer_phys: None,
            pointer_over_controls: false,
            copy_click: None,
            selection_drag: None,
        }
    }

    pub fn options(&self) -> Options {
        let s = self.scale.max(0.5);
        let mut o = Options::new("GK-Shot Overlay")
            .app_id("com.gk-shot.overlay")
            .theme(theme::app_theme())
            .size(self.screen_w as f32 / s, self.screen_h as f32 / s)
            .position(self.origin.0 as f32 / s, self.origin.1 as f32 / s)
            .decorations(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(true);
        o = o.visible(true);
        o
    }

    pub fn selection(&self) -> Option<RectPx> {
        self.selection
    }

    pub fn phase_is_edit(&self) -> bool {
        matches!(self.phase, Phase::Edit)
    }

    pub fn sync_scale(&mut self, scale: f32) {
        let scale = scale.max(0.5);
        if (self.scale - scale).abs() > 0.001 {
            self.scale = scale;
            if self.phase_is_edit() { self.toolbar_at = self.initial_toolbar_pos(); }
        }
    }

    fn enter_edit(&mut self, sel: RectPx) {
        let sel = sel.clamp_to(self.screen_w as i32, self.screen_h as i32);
        if !sel.is_valid() {
            return;
        }
        let base = image::imageops::crop_imm(&*self.image, sel.x as u32, sel.y as u32, sel.w as u32, sel.h as u32).to_image();
        self.editor = Some(Editor::new(base));
        self.editor.as_mut().unwrap().allow_longshot = true;
        self.selection = Some(sel);
        self.phase = Phase::Edit;
        self.hover_rect = None;
        self.toolbar_at = self.initial_toolbar_pos();
    }

    fn initial_toolbar_pos(&self) -> (f32, f32) {
        let Some(sel) = self.selection else { return (24.0, 24.0) };
        let s = self.scale.max(0.5);
        let (sw, sh) = (self.screen_w as f32 / s, self.screen_h as f32 / s);
        let (sx, sy, ew, eh) = (sel.x as f32 / s, sel.y as f32 / s, sel.w as f32 / s, sel.h as f32 / s);
        let _ = (ew, eh);
        let tb_w = self.toolbar_width();
        let tb_h = self.editor.as_ref().map_or(40.,|ed| ed.toolbar_height(tb_w));
        let below = sy + eh + 10.0;
        let y = if below + tb_h <= sh { below } else { (sy - tb_h - 10.0).max(8.0) };
        let x = sx.clamp(8.0, (sw - tb_w - 8.0).max(8.0));
        (x, y)
    }

    pub fn place_toolbar(&mut self) { self.toolbar_at=self.initial_toolbar_pos(); }

    pub fn toolbar_width(&self) -> f32 { 650_f32.min(self.screen_w as f32/self.scale-16.).max(200.) }

    pub fn toolbar_rect(&self) -> Rect {
        Rect::new(self.toolbar_at.0,self.toolbar_at.1,self.toolbar_width(),
            self.editor.as_ref().map_or(40.,|ed| ed.toolbar_height(self.toolbar_width())))
    }

    pub fn editor_rect(&self) -> Rect {
        let Some(sel)=self.selection else {return Rect::default()};
        let r=logical(sel,self.scale);
        let Some(ed)=self.editor.as_ref() else {return r};
        let k=(r.w/ed.width() as f32).min(r.h/ed.height() as f32);
        Rect::new(r.x+(r.w-ed.width() as f32*k)/2.,r.y+(r.h-ed.height() as f32*k)/2.,ed.width() as f32*k,ed.height() as f32*k)
    }

    pub fn rotate_clockwise(&mut self) {
        let Some(ed)=self.editor.as_mut() else {return};
        ed.rotate_clockwise();
        let Some(sel)=self.selection else {return};
        let scale=(self.screen_w as f32/ed.width() as f32).min(self.screen_h as f32/ed.height() as f32).min(1.);
        let (w,h)=((ed.width() as f32*scale).round() as i32,(ed.height() as f32*scale).round() as i32);
        self.selection=Some(RectPx::new((sel.x+(sel.w-w)/2).clamp(0,self.screen_w as i32-w),
            (sel.y+(sel.h-h)/2).clamp(0,self.screen_h as i32-h),w,h));
        self.toolbar_at=self.initial_toolbar_pos();
        self.toolbar_bounds=None;
        self.copy_click=None;
    }

    fn selection_handle(&self,p:Pt) -> Option<(i8,i8)> {
        let r=self.selection?;
        let tolerance=6.*self.scale;
        if p.x<r.x as f32-tolerance || p.x>r.right() as f32+tolerance || p.y<r.y as f32-tolerance || p.y>r.bottom() as f32+tolerance {return None;}
        let hx=if (p.x-r.x as f32).abs()<=tolerance {-1} else if (p.x-r.right() as f32).abs()<=tolerance {1} else {0};
        let hy=if (p.y-r.y as f32).abs()<=tolerance {-1} else if (p.y-r.bottom() as f32).abs()<=tolerance {1} else {0};
        if hx!=0 || hy!=0 || self.editor.as_ref().is_some_and(|ed| ed.tool==Tool::Select) {Some((hx,hy))} else {None}
    }

    pub fn is_adjusting_selection(&self) -> bool {self.selection_drag.is_some()}

    pub fn selection_cursor(&self) -> Option<cpui::CursorIcon> {
        if self.pointer_over_controls || self.editor.as_ref().is_some_and(|ed| ed.is_editing_text() || ed.scanning.is_some()) {return None;}
        let handle=self.selection_drag.as_ref().map(|d| d.handle).or_else(||self.last_pointer_phys.and_then(|p|self.selection_handle(p)))?;
        use cpui::CursorIcon::*;
        Some(match handle { (0,0)=>Move,(0,_)=>ResizeVertical,(_,0)=>ResizeHorizontal,(-1,-1)|(1,1)=>ResizeNwse,_=>ResizeNesw })
    }

    fn drag_selection(&mut self,input:&UiInput,pointer:Option<Pt>) -> bool {
        if input.pressed {
            if let Some((p,handle))=pointer.and_then(|p|self.selection_handle(p).map(|h|(p,h))) {
                self.selection_drag=Some(SelectionDrag {start:p,rect:self.selection.unwrap(),handle,before:self.editor.as_ref().unwrap().reframe_checkpoint()});
            }
        }
        let Some(drag)=self.selection_drag.as_ref() else {return false};
        if let Some(p)=pointer {
            let next=adjust_selection(drag.rect,drag.handle,p-drag.start,(self.screen_w as i32,self.screen_h as i32));
            if self.selection!=Some(next) && (input.down || input.released) {
                let background=image::imageops::crop_imm(&*self.image,next.x as u32,next.y as u32,next.w as u32,next.h as u32).to_image();
                self.editor.as_mut().unwrap().reframe(&drag.before,background,(drag.rect.x-next.x) as f32,(drag.rect.y-next.y) as f32,(drag.rect.w as u32,drag.rect.h as u32));
                self.selection=Some(next);
                self.toolbar_at=self.initial_toolbar_pos();
                self.toolbar_bounds=None;
                self.copy_click=None;
            }
        }
        if input.released || (!input.down && !input.pressed) {self.selection_drag=None;}
        true
    }

    fn finish_selection(&mut self, sel: RectPx) -> Option<OverlayOutcome> {
        let sel = sel.clamp_to(self.screen_w as i32, self.screen_h as i32);
        if !sel.is_valid() {
            return None;
        }
        match self.mode {
            OverlayMode::Screenshot => {
                self.enter_edit(sel);
                None
            }
            OverlayMode::LongShot => Some(OverlayOutcome::LongShot(sel)),
            OverlayMode::Record => Some(OverlayOutcome::Record(sel)),
            OverlayMode::Ocr => {
                self.enter_edit(sel);
                Some(OverlayOutcome::Ocr(sel))
            },
            _ => None,
        }
    }

    // -----------------------------------------------------------------------
    // Input
    // -----------------------------------------------------------------------

    pub fn handle_input(&mut self, input: &UiInput) -> Option<OverlayOutcome> {
        if input.key(Key::Escape) { return Some(OverlayOutcome::Cancel); }
        if self.editor.as_ref().is_some_and(|ed| ed.scanning.is_some()) { return None; }
        let scale = self.scale.max(0.5);
        let pointer_phys = input.pointer.map(|(x, y)| Pt::new(x * scale, y * scale));
        if pointer_phys.is_some() {
            self.last_pointer_phys = pointer_phys;
        }
        match self.mode {
            OverlayMode::ColorPicker => return self.handle_color_picker(input, pointer_phys),
            OverlayMode::Ruler => return self.handle_ruler(input, pointer_phys),
            _ => {}
        }
        match self.phase {
            Phase::Select => self.handle_select(input, pointer_phys),
            Phase::Edit => self.handle_edit(input, pointer_phys),
        }
    }

    fn handle_select(&mut self, input: &UiInput, pointer: Option<Pt>) -> Option<OverlayOutcome> {
        let w = self.screen_w as i32;
        let h = self.screen_h as i32;

        if let Some(p) = pointer {
            if self.drag_start.is_none() {
                let ip = (p.x.round() as i32, p.y.round() as i32);
                if ip != self.last_hover_px {
                    self.last_hover_px = ip;
                    match capture::window_hit_at(self.origin.0 + ip.0, self.origin.1 + ip.1) {
                        Some(hit) => {
                            let r = RectPx::new(hit.rect.x - self.origin.0, hit.rect.y - self.origin.1, hit.rect.w, hit.rect.h)
                                .clamp_to(w, h);
                            self.hover_rect = Some(r);
                            self.hover_title = hit.title;
                        }
                        None => {
                            self.hover_rect = None;
                            self.hover_title.clear();
                        }
                    }
                }
            }
        }

        if input.key(Key::Escape) || input.secondary {
            return Some(OverlayOutcome::Cancel);
        }

        if input.pressed {
            if let Some(p) = pointer {
                if p.x >= 0.0 && p.y >= 0.0 && p.x < w as f32 && p.y < h as f32 {
                    self.drag_start = Some(p);
                    self.selection = None;
                }
            }
        }
        if input.down {
            if let (Some(a), Some(p)) = (self.drag_start, pointer) {
                self.selection = Some(RectPx::from_pts(a, p).clamp_to(w, h));
            }
        }
        if input.released {
            if let Some(a) = self.drag_start.take() {
                // A release can carry the final pointer move without a separate held frame.
                let final_rect = pointer.map(|p| RectPx::from_pts(a, p).clamp_to(w, h));
                let mut sel = final_rect.or(self.selection).filter(|s| s.w >= 4 && s.h >= 4);
                if sel.is_none() {
                    // Treat as a click: pick the window under the pointer, or the full screen.
                    let p = pointer.unwrap_or(a);
                    let hit = capture::window_hit_at(self.origin.0 + p.x.round() as i32, self.origin.1 + p.y.round() as i32);
                    sel = Some(match hit {
                        Some(hit) => {
                            RectPx::new(hit.rect.x - self.origin.0, hit.rect.y - self.origin.1, hit.rect.w, hit.rect.h).clamp_to(w, h)
                        }
                        None => RectPx::new(0, 0, w, h),
                    });
                }
                if let Some(s) = sel {
                    self.selection = Some(s);
                    return self.finish_selection(s);
                }
            }
        }
        None
    }

    fn handle_edit(&mut self, input: &UiInput, pointer: Option<Pt>) -> Option<OverlayOutcome> {
        self.handle_edit_at(input, pointer, Instant::now())
    }

    fn handle_edit_at(&mut self, input: &UiInput, pointer: Option<Pt>, now: Instant) -> Option<OverlayOutcome> {
        if self.pointer_over_controls || input.secondary || !input.keys.is_empty() || !input.shortcuts.is_empty() {
            self.copy_click = None;
        }
        if self.pointer_over_controls {
            return self.editor.as_mut().and_then(|ed| match ed.handle_keys(input) {
                KeyAction::Copy => Some(OverlayOutcome::Editor(EditorCmd::Copy)),
                KeyAction::Save => Some(OverlayOutcome::Editor(EditorCmd::Save)),
                KeyAction::Pin => Some(OverlayOutcome::Editor(EditorCmd::Pin)),
                _ => None,
            });
        }
        let timeout = Duration::from_millis(unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } as u64);
        let tolerance = unsafe {
            use windows_sys::Win32::UI::WindowsAndMessaging::*;
            (GetSystemMetrics(SM_CXDOUBLECLK).max(4) as f32, GetSystemMetrics(SM_CYDOUBLECLK).max(4) as f32)
        };
        let near = |a: Pt, b: Pt| (a.x-b.x).abs() <= tolerance.0 && (a.y-b.y).abs() <= tolerance.1;
        if self.copy_click.as_ref().is_some_and(|c| now.duration_since(c.at) > timeout || pointer.is_some_and(|p| !near(c.point,p))) {
            self.copy_click = None;
        }
        if self.editor.as_ref().and_then(|ed|ed.text_edit.as_ref()).is_some_and(|te|!te.text.is_empty()) {self.copy_click=None;}
        if input.pressed && self.copy_click.as_ref().is_some_and(|c| c.released) {
            if let (Some(click), Some(ed)) = (self.copy_click.take(), self.editor.as_mut()) {
                ed.restore_for_copy(click.before);
                return Some(OverlayOutcome::Editor(EditorCmd::Copy));
            }
        }
        if self.editor.as_ref().is_some_and(|ed|ed.is_editing_text()) {
            if input.released {if let Some(click)=self.copy_click.as_mut() {click.released=true;}}
            return None;
        }
        if self.selection.is_none() || self.editor.is_none() { return Some(OverlayOutcome::Cancel); }
        if input.pressed {
            if let Some(point)=pointer {
                self.copy_click=Some(CopyClick {at:now,point,released:false,before:self.editor.as_ref().unwrap().copy_checkpoint()});
            }
        }
        if input.released {
            if let Some(click)=self.copy_click.as_mut() {click.released=true;}
        }
        if self.drag_selection(input,pointer) {return None;}
        let view=self.editor_rect();
        let ed=self.editor.as_mut().unwrap();
        let k=view.w/ed.width() as f32;
        let px=pointer.map(|p|Pt::new((p.x/self.scale-view.x)/k,(p.y/self.scale-view.y)/k));
        ed.handle_input(input, px);
        match ed.handle_keys(input) {
            KeyAction::Copy => return Some(OverlayOutcome::Editor(EditorCmd::Copy)),
            KeyAction::Save => return Some(OverlayOutcome::Editor(EditorCmd::Save)),
            KeyAction::Pin => return Some(OverlayOutcome::Editor(EditorCmd::Pin)),
            _ => {}
        }
        if input.key(Key::Escape) {
            return Some(OverlayOutcome::Cancel);
        }
        None
    }

    fn handle_color_picker(&mut self, input: &UiInput, pointer: Option<Pt>) -> Option<OverlayOutcome> {
        if input.key(Key::Escape) || input.secondary {
            return Some(OverlayOutcome::Cancel);
        }
        let p = pointer?;
        let ix = (p.x.floor() as i32).clamp(0, self.image.width() as i32 - 1);
        let iy = (p.y.floor() as i32).clamp(0, self.image.height() as i32 - 1);
        let color = util::pixel_at(&self.image, ix, iy)?;
        let screen = (self.origin.0 + ix, self.origin.1 + iy);
        if input.plain_char('p') {
            return Some(OverlayOutcome::ColorPicked { color, screen, pin: true });
        }
        if input.pressed {
            return Some(OverlayOutcome::ColorPicked {
                color,
                screen,
                pin: false,
            });
        }
        None
    }

    fn handle_ruler(&mut self, input: &UiInput, pointer: Option<Pt>) -> Option<OverlayOutcome> {
        if input.key(Key::Escape) || input.secondary {
            return Some(OverlayOutcome::Cancel);
        }
        self.ruler.pointer = pointer;
        if let Some(p) = pointer {
            if input.pressed {
                let near = |q: Option<Pt>| q.map(|q| q.dist(p) < 14.0).unwrap_or(false);
                if near(self.ruler.start) {
                    self.ruler.drag = Some(0);
                } else if near(self.ruler.end) {
                    self.ruler.drag = Some(1);
                } else {
                    self.ruler.start = Some(p);
                    self.ruler.end = Some(p);
                    self.ruler.drag = Some(1);
                }
            }
            if input.down {
                match self.ruler.drag {
                    Some(0) => self.ruler.start = Some(p),
                    Some(1) => self.ruler.end = Some(p),
                    _ => {}
                }
            }
        }
        if input.released || !input.down {
            self.ruler.drag = None;
        }
        if let (Some(a), Some(b)) = (self.ruler.start, self.ruler.end) {
            if input.plain_char('c') || input.key(Key::Enter) {
                let dx = (b.x - a.x).abs();
                let dy = (b.y - a.y).abs();
                let len = a.dist(b);
                let dpi = 96.0 * self.scale.max(0.5);
                let mm = |px: f32| px * 25.4 / dpi;
                let text = format!("{:.0}x{:.0} px, {:.1} px, {:.1}x{:.1} mm", dx, dy, len, mm(dx), mm(dy));
                let _ = crate::clipboard::copy_text(&text);
                return Some(OverlayOutcome::Copied(t(self.lang, "ruler.copied").to_string()));
            }
        }
        None
    }

    // -----------------------------------------------------------------------
    // Painting (called from App::paint with the custom area's logical rect)
    // -----------------------------------------------------------------------

    pub fn paint(&mut self, frame: &mut Frame<'_>, bounds: Rect) {
        frame.pixels_scaled(bounds, self.image.width(), self.image.height(), self.image.as_raw(), bounds);
        let scale = self.scale.max(0.5);
        match self.mode {
            OverlayMode::ColorPicker => self.paint_color_picker(frame, bounds, scale),
            OverlayMode::Ruler => self.paint_ruler(frame, bounds, scale),
            _ => match self.phase {
                Phase::Select => self.paint_select(frame, bounds, scale),
                Phase::Edit => self.paint_edit(frame, bounds, scale),
            },
        }
    }

    fn paint_select(&self, frame: &mut Frame<'_>, bounds: Rect, scale: f32) {
        let active = if self.drag_start.is_some() || self.selection.is_some() {
            self.selection
        } else {
            self.hover_rect
        };
        let active_rect = active.map(|r| logical(r, scale));

        let dim = Color::hex(0x000000).alpha(0.45);
        paint_dim(frame, bounds, active_rect, dim);

        if let Some(sel) = active {
            let r = logical(sel, scale);
            let accent = Color::hex(ACCENT);
            stroke_rect_frame(frame, r, 2.0, accent, bounds);
            for (x, y) in [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)] {
                frame.rect(Rect::new(x - 4.0, y - 4.0, 8.0, 8.0), accent);
                frame.rect(Rect::new(x - 2.5, y - 2.5, 5.0, 5.0), Color::hex(0xFFFFFF));
            }
            let label = format!("{} × {}", sel.w, sel.h);
            let ly = if r.y + r.h + 30.0 < bounds.y + bounds.h { r.y + r.h + 6.0 } else { (r.y + r.h - 26.0).max(2.0) };
            draw_badge(frame, (r.x, ly), &label, Color::hex(0x000000).alpha(0.78), Color::hex(0xFFFFFF), bounds);

            if self.drag_start.is_none() && self.hover_rect == active && !self.hover_title.is_empty() {
                let hr = logical(self.hover_rect.unwrap_or(sel), scale);
                let short: String = self.hover_title.chars().take(48).collect();
                let title = format!("{}  ·  {}×{}", short, sel.w, sel.h);
                let ty = if hr.y - 30.0 > 4.0 { hr.y - 28.0 } else { hr.y + 6.0 };
                draw_badge(frame, (hr.x, ty), &title, Color::hex(0x000000).alpha(0.80), Color::hex(0xFFFFFF), bounds);
            }
        }

        // Guide lines.
        if let Some(p) = self.last_pointer_phys {
            let lp = (p.x / scale, p.y / scale);
            let c = Color::hex(0xFFFFFF).alpha(0.35);
            frame.rect(Rect::new(lp.0, bounds.y, 1.0, bounds.h), c);
            frame.rect(Rect::new(bounds.x, lp.1, bounds.w, 1.0), c);
        }

        // Hint at top center.
        let hint = t(self.lang, "editor.select_hint");
        let w = frame.measure(Font::ui(12.0), hint) + 20.0;
        let badge = Rect::new((bounds.x + (bounds.w - w) * 0.5).max(bounds.x + 4.0), bounds.y + 12.0, w, 26.0);
        frame.rounded(badge, 6.0, Color::hex(0x000000).alpha(0.72));
        frame.text(Font::ui(12.0), (badge.x + 10.0, badge.y + 17.5), hint, Color::hex(0xFFFFFF), bounds);
    }

    fn paint_edit(&mut self, frame: &mut Frame<'_>, bounds: Rect, scale: f32) {
        let Some(sel) = self.selection else { return };
        let r = logical(sel, scale);
        paint_dim(frame, bounds, Some(r), Color::hex(0x000000).alpha(0.42));
        let view=self.editor_rect();
        frame.within(r, |f| {
            if let Some(ed)=self.editor.as_mut() {
                ed.paint(f,(view.x,view.y),view.w/ed.width() as f32,r);
            }
        });
        stroke_rect_frame(frame,r,1.5,Color::hex(ACCENT),bounds);
        for x in [r.x,r.x+r.w/2.,r.x+r.w] {
            for y in [r.y,r.y+r.h/2.,r.y+r.h] {
                if x==r.x+r.w/2. && y==r.y+r.h/2. {continue;}
                frame.rect(Rect::new(x-3.,y-3.,6.,6.),Color::hex(ACCENT));
                frame.rect(Rect::new(x-1.5,y-1.5,3.,3.),Color::hex(0xFFFFFF));
            }
        }
        draw_badge(frame,(r.x,(r.y-30.).max(bounds.y+4.)),&format!("{} × {}",sel.w,sel.h),
            Color::hex(0x111827).alpha(0.8),Color::hex(0xFFFFFF),bounds);
    }

    fn paint_color_picker(&mut self, frame: &mut Frame<'_>, bounds: Rect, scale: f32) {
        frame.rect(bounds, Color::hex(0x000000).alpha(0.25));
        let Some(p) = self.last_pointer_phys else { return };
        let ix = (p.x.floor() as i32).clamp(0, self.image.width() as i32 - 1);
        let iy = (p.y.floor() as i32).clamp(0, self.image.height() as i32 - 1);
        let Some(color) = util::pixel_at(&self.image, ix, iy) else { return };

        let pt_logical = (p.x / scale, p.y / scale);
        let n: i32 = 15;
        let cell = 11.0_f32;
        let mag_size = n as f32 * cell;
        let src_x0 = (ix - n / 2).clamp(0, (self.image.width() as i32 - n).max(0));
        let src_y0 = (iy - n / 2).clamp(0, (self.image.height() as i32 - n).max(0));
        let mut mag = Rect::new(pt_logical.0 + 28.0, pt_logical.1 + 28.0, mag_size, mag_size);
        if mag.x + mag_size > bounds.x + bounds.w - 8.0 {
            mag.x = (pt_logical.0 - 28.0 - mag_size).max(bounds.x + 8.0);
        }
        if mag.y + mag_size + 96.0 > bounds.y + bounds.h - 8.0 {
            mag.y = (pt_logical.1 - 28.0 - mag_size - 96.0).max(bounds.y + 8.0);
        }

        // Crop the 15×15 neighbourhood into a small RGBA buffer and blit it unfiltered.
        let mut crop = Vec::with_capacity((n * n * 4) as usize);
        for dy in 0..n {
            for dx in 0..n {
                let sx = (src_x0 + dx).clamp(0, self.image.width() as i32 - 1) as u32;
                let sy = (src_y0 + dy).clamp(0, self.image.height() as i32 - 1) as u32;
                let px = self.image.get_pixel(sx, sy);
                crop.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
        }
        // Panel behind the magnifier.
        frame.rounded(Rect::new(mag.x - 6.0, mag.y - 6.0, mag_size + 12.0, mag_size + 12.0), 8.0, Color::hex(0xFFFFFF));
        stroke_rect_frame(
            frame,
            Rect::new(mag.x - 6.0, mag.y - 6.0, mag_size + 12.0, mag_size + 12.0),
            1.0,
            Color::hex(0xC5CBD9),
            bounds,
        );
        frame.pixels_scaled(mag, n as u32, n as u32, &crop, bounds);
        // Grid.
        let grid = Color::hex(0x000000).alpha(0.12);
        for i in 1..n {
            let x = mag.x + i as f32 * cell;
            let y = mag.y + i as f32 * cell;
            frame.rect(Rect::new(x, mag.y, 1.0, mag_size), grid);
            frame.rect(Rect::new(mag.x, y, mag_size, 1.0), grid);
        }
        // Center pixel highlight.
        let cx = mag.x + (ix - src_x0) as f32 * cell;
        let cy = mag.y + (iy - src_y0) as f32 * cell;
        stroke_rect_frame(frame, Rect::new(cx, cy, cell, cell), 2.0, Color::hex(0xFFFFFF), bounds);
        stroke_rect_frame(frame, Rect::new(cx + 0.5, cy + 0.5, cell - 1.0, cell - 1.0), 1.0, Color::hex(0x000000), bounds);

        // Info card.
        let card = Rect::new(mag.x, mag.y + mag_size + 14.0, mag_size, 82.0);
        frame.rounded(card, 8.0, Color::hex(0xFFFFFF));
        stroke_rect_frame(frame, card, 1.0, Color::hex(0xC5CBD9), bounds);
        frame.rounded(Rect::new(card.x + 10.0, card.y + 10.0, 28.0, 28.0), 6.0, color);
        stroke_rect_frame(frame, Rect::new(card.x + 10.0, card.y + 10.0, 28.0, 28.0), 1.0, Color::hex(0xC5CBD9), bounds);
        let hex = util::hex_of(&color);
        let [r8, g8, b8, _] = util::color_rgba(&color);
        frame.text(Font::mono(16.0), (card.x + 48.0, card.y + 28.0), &hex, Color::hex(0x1C2233), bounds);
        frame.text(
            Font::ui(11.0),
            (card.x + 48.0, card.y + 44.0),
            &format!("RGB({r8}, {g8}, {b8})"),
            Color::hex(0x6B7280),
            bounds,
        );
        frame.text(
            Font::ui(10.5),
            (card.x + 10.0, card.y + 72.0),
            t(self.lang, "color.hint"),
            Color::hex(0x6B7280),
            bounds,
        );
    }

    fn paint_ruler(&mut self, frame: &mut Frame<'_>, bounds: Rect, scale: f32) {
        frame.rect(bounds, Color::hex(0x000000).alpha(0.28));
        let accent = Color::hex(ACCENT);
        if let (Some(a), Some(b)) = (self.ruler.start, self.ruler.end) {
            let ap = (a.x / scale, a.y / scale);
            let bp = (b.x / scale, b.y / scale);
            draw_thick_line(frame, ap, bp, 2.0, accent, bounds);
            let (dx, dy) = (bp.0 - ap.0, bp.1 - ap.1);
            let len = (dx * dx + dy * dy).sqrt();
            if len > 1.0 {
                let (nx, ny) = (-dy / len, dx / len);
                for (px, py) in [ap, bp] {
                    draw_thick_line(
                        frame,
                        (px - nx * 7.0, py - ny * 7.0),
                        (px + nx * 7.0, py + ny * 7.0),
                        2.0,
                        accent,
                        bounds,
                    );
                    frame.rect(Rect::new(px - 5.0, py - 5.0, 10.0, 10.0), accent);
                    frame.rect(Rect::new(px - 3.0, py - 3.0, 6.0, 6.0), Color::hex(0xFFFFFF));
                }
            }
            let dxp = (b.x - a.x).abs();
            let dyp = (b.y - a.y).abs();
            let len_px = a.dist(b);
            let dpi = 96.0 * scale;
            let mm = |px: f32| px * 25.4 / dpi;
            let text = format!(
                "Δx {:.0} px · Δy {:.0} px · {:.1} px ≈ {:.1} × {:.1} mm",
                dxp,
                dyp,
                len_px,
                mm(dxp),
                mm(dyp)
            );
            let tw = frame.measure(Font::ui(12.0), &text) + 20.0;
            let mid_x = (ap.0 + bp.0) * 0.5 - tw * 0.5;
            let mid_y = ((ap.1 + bp.1) * 0.5 - 40.0).max(bounds.y + 4.0);
            draw_badge(
                frame,
                (mid_x, mid_y),
                &text,
                Color::hex(0x000000).alpha(0.78),
                Color::hex(0xFFFFFF),
                bounds,
            );
        }
        let hint = t(self.lang, "ruler.hint");
        let w = frame.measure(Font::ui(12.0), hint) + 20.0;
        let badge = Rect::new((bounds.x + (bounds.w - w) * 0.5).max(bounds.x + 4.0), bounds.y + 12.0, w, 26.0);
        frame.rounded(badge, 6.0, Color::hex(0x000000).alpha(0.72));
        frame.text(Font::ui(12.0), (badge.x + 10.0, badge.y + 17.5), hint, Color::hex(0xFFFFFF), bounds);
    }
}

fn adjust_selection(rect:RectPx,handle:(i8,i8),delta:Pt,bounds:(i32,i32))->RectPx {
    let (dx,dy)=(delta.x.round() as i32,delta.y.round() as i32);
    if handle==(0,0) {
        return RectPx::new((rect.x+dx).clamp(0,bounds.0-rect.w),(rect.y+dy).clamp(0,bounds.1-rect.h),rect.w,rect.h);
    }
    let min_w=8.min(rect.w); let min_h=8.min(rect.h);
    let left=if handle.0<0 {(rect.x+dx).clamp(0,rect.right()-min_w)} else {rect.x};
    let right=if handle.0>0 {(rect.right()+dx).clamp(rect.x+min_w,bounds.0)} else {rect.right()};
    let top=if handle.1<0 {(rect.y+dy).clamp(0,rect.bottom()-min_h)} else {rect.y};
    let bottom=if handle.1>0 {(rect.bottom()+dy).clamp(rect.y+min_h,bounds.1)} else {rect.bottom()};
    RectPx::new(left,top,right-left,bottom-top)
}

// ---------------------------------------------------------------------------
// Frame helpers
// ---------------------------------------------------------------------------

fn logical(r: RectPx, scale: f32) -> Rect {
    Rect::new(r.x as f32 / scale, r.y as f32 / scale, r.w as f32 / scale, r.h as f32 / scale)
}

pub fn paint_dim(frame: &mut Frame<'_>, bounds: Rect, hole: Option<Rect>, dim: Color) {
    match hole {
        Some(h) => {
            let h = h.intersect(bounds);
            if h.w <= 0.0 || h.h <= 0.0 {
                frame.rect(bounds, dim);
                return;
            }
            frame.rect(Rect::new(bounds.x, bounds.y, bounds.w, (h.y - bounds.y).max(0.0)), dim);
            frame.rect(
                Rect::new(bounds.x, h.y + h.h, bounds.w, (bounds.y + bounds.h - h.y - h.h).max(0.0)),
                dim,
            );
            frame.rect(Rect::new(bounds.x, h.y, (h.x - bounds.x).max(0.0), h.h), dim);
            frame.rect(
                Rect::new(h.x + h.w, h.y, (bounds.x + bounds.w - h.x - h.w).max(0.0), h.h),
                dim,
            );
        }
        None => frame.rect(bounds, dim),
    }
}

/// 1-pixel-ish stroke drawn as four filled rectangles (inside the rect).
pub fn stroke_rect_frame(frame: &mut Frame<'_>, r: Rect, width: f32, color: Color, clip: Rect) {
    frame.within(clip, |f| {
        f.rect(Rect::new(r.x, r.y, r.w, width), color);
        f.rect(Rect::new(r.x, r.y + r.h - width, r.w, width), color);
        f.rect(Rect::new(r.x, r.y, width, r.h), color);
        f.rect(Rect::new(r.x + r.w - width, r.y, width, r.h), color);
    });
}

pub fn draw_badge(frame: &mut Frame<'_>, at: (f32, f32), text: &str, bg: Color, fg: Color, clip: Rect) {
    let font = Font::ui(12.0);
    let tw = frame.measure(font, text) + 18.0;
    let r = Rect::new(at.0, at.1, tw, 26.0);
    frame.within(clip, |f| {
        f.rounded(r, 6.0, bg);
        f.text(font, (r.x + 9.0, r.y + 17.5), text, fg, clip);
    });
}

pub fn draw_thick_line(frame: &mut Frame<'_>, a: (f32, f32), b: (f32, f32), width: f32, color: Color, clip: Rect) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    if len < 0.001 {
        return;
    }
    let (nx, ny) = (-dy / len * width * 0.5, dx / len * width * 0.5);
    let pts = [
        (a.0 + nx, a.1 + ny),
        (b.0 + nx, b.1 + ny),
        (b.0 - nx, b.1 - ny),
        (a.0 - nx, a.1 - ny),
    ];
    frame.polygon(&pts, color, clip);
}

/// Convenience: an overlay mode's localized label.
pub fn mode_label(lang: Lang, mode: OverlayMode) -> &'static str {
    match mode {
        OverlayMode::Screenshot => t(lang, "act.screenshot"),
        OverlayMode::LongShot => t(lang, "act.longshot"),
        OverlayMode::Record => t(lang, "act.record"),
        OverlayMode::Ocr => t(lang, "act.ocr"),
        OverlayMode::ColorPicker => t(lang, "act.color_picker"),
        OverlayMode::Ruler => t(lang, "act.ruler"),
    }
}

/// Used by overlay widgets (toolbar panel) to draw the layered edit UI.
pub fn overlay_stack(ui: &mut Ui<'_>, w: f32, h: f32) {
    let _ = (ui, w, h);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_region_moves_and_resizes_without_drawing() {
        for scale in [1.,1.25,1.5,2.] {
            let image=RgbaImage::from_fn(800,600,|x,y|image::Rgba([x as u8,y as u8,(x+y) as u8,255]));
            let mut ov=CaptureOverlay::new(OverlayMode::Screenshot,image.clone(),(-800,0),800,600,scale);
            ov.enter_edit(RectPx::new(100,80,400,300));
            assert_eq!(ov.editor.as_ref().unwrap().tool,Tool::Select);
            let event=|x:f32,y:f32,pressed,down,released|UiInput {pointer:Some((x/scale,y/scale)),pressed,down,released,..Default::default()};
            ov.handle_input(&event(200.,180.,true,true,false));
            ov.handle_input(&event(240.,210.,false,true,false));
            ov.handle_input(&event(240.,210.,false,false,true));
            assert_eq!(ov.selection(),Some(RectPx::new(140,110,400,300)));
            assert!(ov.editor.as_ref().unwrap().shapes.is_empty());
            assert_eq!(ov.editor.as_ref().unwrap().bake(),image::imageops::crop_imm(&image,140,110,400,300).to_image());
            ov.handle_input(&event(540.,410.,true,true,false));
            ov.handle_input(&event(580.,450.,false,false,true));
            assert_eq!(ov.selection(),Some(RectPx::new(140,110,440,340)));
            assert_eq!(ov.editor.as_ref().unwrap().bake().dimensions(),(440,340));
        }
    }

    #[test]
    fn all_resize_handles_keep_opposite_edges_and_clamp_to_screen() {
        let r=RectPx::new(100,80,400,300);
        for hx in -1..=1 {for hy in -1..=1 {
            if hx==0 && hy==0 {continue;}
            let next=adjust_selection(r,(hx,hy),Pt::new(20.,30.),(800,600));
            assert_eq!(next.x,if hx<0 {120} else {100});
            assert_eq!(next.right(),if hx>0 {520} else {500});
            assert_eq!(next.y,if hy<0 {110} else {80});
            assert_eq!(next.bottom(),if hy>0 {410} else {380});
        }}
        assert_eq!(adjust_selection(r,(0,0),Pt::new(-1000.,1000.),(800,600)),RectPx::new(0,300,400,300));
        assert_eq!(adjust_selection(r,(-1,-1),Pt::new(1000.,1000.),(800,600)),RectPx::new(492,372,8,8));
    }

    #[test]
    fn resize_can_shrink_then_expand_without_losing_annotations_or_pixels() {
        let mut ov=CaptureOverlay::new(OverlayMode::Screenshot,RgbaImage::from_pixel(800,600,image::Rgba([80,90,100,255])),(0,0),800,600,1.);
        ov.enter_edit(RectPx::new(100,80,400,300));
        ov.editor.as_mut().unwrap().shapes.push(crate::shape::Shape::new(crate::shape::ShapeKind::Number {center:Pt::new(350.,220.),n:1,radius:15.},Color::hex(0xff0000),3.));
        let before=ov.editor.as_ref().unwrap().bake();
        let e=|p,pressed,down,released|UiInput {pointer:Some(p),pressed,down,released,..Default::default()};
        ov.handle_input(&e((500.,380.),true,true,false));
        ov.handle_input(&e((300.,200.),false,true,false));
        ov.handle_input(&e((500.,380.),false,false,true));
        assert_eq!(ov.selection(),Some(RectPx::new(100,80,400,300)));
        assert_eq!(ov.editor.as_ref().unwrap().bake(),before);
    }

    #[test]
    fn actual_window_scale_maps_selection_one_to_one_with_physical_pixels() {
        for scale in [1.,1.25,1.5,2.] {
            let mut overlay=CaptureOverlay::new(OverlayMode::Screenshot,RgbaImage::new(800,600),(-1920,-300),800,600,1.);
            overlay.sync_scale(scale);
            overlay.handle_input(&UiInput { pointer:Some((100./scale,80./scale)),pressed:true,down:true,..Default::default() });
            overlay.handle_input(&UiInput { pointer:Some((500./scale,380./scale)),released:true,..Default::default() });
            assert_eq!(overlay.selection(),Some(RectPx::new(100,80,400,300)));
            assert_eq!(overlay.editor.as_ref().unwrap().bake().dimensions(),(400,300));
        }
    }

    #[test]
    fn double_click_copies_completed_image_without_new_number_or_text() {
        use crate::editor::Tool;
        for tool in [Tool::Rect,Tool::Pen,Tool::Number,Tool::Text,Tool::Eraser] {
          for point in [Pt::new(180.,160.),Pt::new(720.,520.)] {
            let mut overlay=CaptureOverlay::new(OverlayMode::Screenshot,RgbaImage::from_pixel(800,600,image::Rgba([80,120,160,255])),(0,0),800,600,1.);
            overlay.enter_edit(RectPx::new(100,80,400,300));
            overlay.editor.as_mut().unwrap().tool=tool;
            overlay.editor.as_mut().unwrap().shapes.push(crate::shape::Shape::new(
                crate::shape::ShapeKind::Rect{rect:RectPx::new(70,70,60,40),filled:true},Color::hex(0xff0000),3.));
            let before=overlay.editor.as_ref().unwrap().bake();
            let now=Instant::now();
            let p=Some(point);
            assert!(overlay.handle_edit_at(&UiInput{pressed:true,down:true,..Default::default()},p,now).is_none());
            overlay.handle_edit_at(&UiInput{released:true,..Default::default()},p,now+Duration::from_millis(20));
            assert!(matches!(overlay.handle_edit_at(&UiInput{pressed:true,down:true,..Default::default()},p,now+Duration::from_millis(60)),Some(OverlayOutcome::Editor(EditorCmd::Copy))));
            assert_eq!(overlay.editor.as_ref().unwrap().bake(),before);
          }
        }
    }

    #[test]
    fn selection_release_drag_and_toolbar_do_not_trigger_copy() {
        let mut overlay=CaptureOverlay::new(OverlayMode::Screenshot,RgbaImage::new(800,600),(0,0),800,600,1.);
        overlay.enter_edit(RectPx::new(100,80,400,300));
        let now=Instant::now();
        let p=Some(Pt::new(180.,160.));
        // The selection's release is not the first click of a double click.
        overlay.handle_edit_at(&UiInput{released:true,..Default::default()},p,now);
        assert!(overlay.handle_edit_at(&UiInput{pressed:true,down:true,..Default::default()},p,now+Duration::from_millis(10)).is_none());
        overlay.handle_edit_at(&UiInput{released:true,..Default::default()},Some(Pt::new(300.,230.)),now+Duration::from_millis(20));
        assert!(overlay.handle_edit_at(&UiInput{pressed:true,..Default::default()},Some(Pt::new(300.,230.)),now+Duration::from_millis(30)).is_none());
        overlay.pointer_over_controls=true;
        overlay.handle_edit_at(&UiInput{released:true,..Default::default()},p,now+Duration::from_millis(40));
        assert!(overlay.handle_edit_at(&UiInput{pressed:true,..Default::default()},p,now+Duration::from_millis(50)).is_none());
    }

    #[test]
    fn escape_exits_selected_text_and_scanning_capture() {
        for scanning in [false,true] {
            let mut overlay=CaptureOverlay::new(OverlayMode::Screenshot,RgbaImage::new(400,300),(0,0),400,300,1.0);
            overlay.enter_edit(RectPx::new(10,10,200,100));
            if scanning {overlay.editor.as_mut().unwrap().scanning=Some(std::time::Instant::now());}
            assert!(matches!(overlay.handle_input(&UiInput{keys:vec![Key::Escape],..Default::default()}),Some(OverlayOutcome::Cancel)));
        }
    }

    #[test]
    fn selected_capture_can_be_pinned_with_shift_enter() {
        let image = RgbaImage::from_pixel(400, 300, image::Rgba([32, 80, 160, 255]));
        let mut overlay = CaptureOverlay::new(OverlayMode::Screenshot, image, (-400, 0), 400, 300, 1.25);
        overlay.enter_edit(RectPx::new(20, 30, 160, 90));
        let result = overlay.handle_input(&UiInput { keys: vec![Key::Enter], shift: true, ..Default::default() });
        assert!(matches!(result, Some(OverlayOutcome::Editor(EditorCmd::Pin))));
        assert_eq!(overlay.editor.as_ref().unwrap().bake().dimensions(), (160, 90));
        assert_eq!(overlay.origin.0 + overlay.selection().unwrap().x, -380);
    }

    #[test]
    fn selection_uses_the_release_position_without_an_intermediate_move_frame() {
        let image = RgbaImage::from_pixel(400, 300, image::Rgba([32, 80, 160, 255]));
        let mut overlay = CaptureOverlay::new(OverlayMode::Screenshot, image, (0, 0), 400, 300, 1.0);
        overlay.handle_input(&UiInput { pointer: Some((20.0, 30.0)), pressed: true, down: true, ..Default::default() });
        overlay.handle_input(&UiInput { pointer: Some((180.0, 120.0)), released: true, ..Default::default() });
        assert_eq!(overlay.editor.as_ref().unwrap().bake().dimensions(), (160, 90));
    }
}
