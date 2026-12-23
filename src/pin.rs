//! Pinned windows for images, text and colors (CPUI), always on top and draggable.

use cpui::{Color, Font, Frame, IconName, Key, Options, Rect, Ui, Window};
use std::time::{Duration, Instant};
use image::RgbaImage;

use crate::config::{AppConfig, Lang};
use crate::editor::{flip, rotate90_cw};
use crate::i18n::t;
use crate::input::UiInput;
use crate::theme;
use crate::util::{color_rgba, hex_of};

#[derive(Clone, Debug)]
pub enum PinKind {
    Image,
    Text {
        text: String,
        font_size: f32,
        color: Color,
        bg: Color,
    },
    Color {
        color: Color,
    },
}

#[derive(Clone, Debug)]
pub enum PinCmd {
    CopyImage,
    CopyText(String),
    CopyHex(String),
    SaveImage,
    Ocr,
    Qr,
    Close,
}

pub fn pin_tag(id: u64) -> u32 {
    0x1000_0000 | (id as u32 & 0x0FFF_FFFF)
}

pub struct PinWindow {
    pub scanning: Option<Instant>,
    pub scan_label: String,
    menu_open: bool,
    hovered_at: Option<Instant>,
    pub id: u64,
    pub window: Window,
    pub kind: PinKind,
    /// Displayed bitmap for image pins (already rotated/flipped).
    pub image: RgbaImage,
    pub initial_pos: Option<(f32, f32)>,
    pub size: (f32, f32),
    pub zoom: f32,
    pub opacity: f32,
    pub always_on_top: bool,
    pub click_through: bool,
    pub font_size: f32,
}

impl PinWindow {
    pub fn new_image(id: u64, img: RgbaImage, screen_pos: (i32, i32), scale: f32, cfg: &AppConfig) -> Self {
        let scale = scale.max(0.5);
        let size = (img.width() as f32 / scale, img.height() as f32 / scale);
        Self {
            scanning: None,
            scan_label: String::new(),
            menu_open: false,
            hovered_at: None,
            id,
            window: Window::named(("gk-shot-pin", id)),
            kind: PinKind::Image,
            image: img,
            initial_pos: Some((screen_pos.0 as f32 / scale, screen_pos.1 as f32 / scale)),
            size,
            zoom: 1.0,
            opacity: cfg.pin_opacity,
            always_on_top: cfg.pin_always_on_top,
            click_through: false,
            font_size: 18.0,
        }
    }

    pub fn new_text(id: u64, text: String, screen_pos: (i32, i32), scale: f32, cfg: &AppConfig) -> Self {
        let scale = scale.max(0.5);
        let font_size = 18.0;
        let (tw, th) = crate::shape::measure_text(&text, font_size);
        let size = ((tw + 24.0).max(64.0), (th + 16.0).max(36.0));
        Self {
            scanning: None,
            scan_label: String::new(),
            menu_open: false,
            hovered_at: None,
            id,
            window: Window::named(("gk-shot-pin", id)),
            kind: PinKind::Text {
                text,
                font_size,
                color: Color::hex(0x1C2233),
                bg: Color::hex(0xFFF6CC),
            },
            image: RgbaImage::new(1, 1),
            initial_pos: Some((screen_pos.0 as f32 / scale, screen_pos.1 as f32 / scale)),
            size,
            zoom: 1.0,
            opacity: cfg.pin_opacity,
            always_on_top: cfg.pin_always_on_top,
            click_through: false,
            font_size,
        }
    }

    pub fn new_color(id: u64, color: Color, screen_pos: (i32, i32), scale: f32, cfg: &AppConfig) -> Self {
        let scale = scale.max(0.5);
        Self {
            scanning: None,
            scan_label: String::new(),
            menu_open: false,
            hovered_at: None,
            id,
            window: Window::named(("gk-shot-pin", id)),
            kind: PinKind::Color { color },
            image: RgbaImage::new(1, 1),
            initial_pos: Some((screen_pos.0 as f32 / scale, screen_pos.1 as f32 / scale)),
            size: (88.0, 88.0),
            zoom: 1.0,
            opacity: cfg.pin_opacity,
            always_on_top: cfg.pin_always_on_top,
            click_through: false,
            font_size: 13.0,
        }
    }

    pub fn is_image(&self) -> bool {
        matches!(self.kind, PinKind::Image)
    }

    pub fn options(&self) -> Options {
        let mut o = Options::new(format!("GK-Shot Pin {}", self.id))
            .app_id(format!("com.gk-shot.pin{}", self.id))
            .theme(theme::app_theme())
            .size(self.size.0.max(80.0) + 28.0, self.size.1 + 32.0)
            .decorations(false)
            .resizable(false)
            .transparent(true)
            .always_on_top(self.always_on_top)
            .skip_taskbar(true)
            .focused(false);
        if let Some((x, y)) = self.initial_pos {
            let info = crate::capture::screen_info();
            let top = info.monitors.iter().find(|m| x * info.scale >= m.x as f32 && x * info.scale < (m.x+m.w) as f32
                && y * info.scale >= m.y as f32 && y * info.scale < (m.y+m.h) as f32).map(|m|m.y as f32 / info.scale).unwrap_or(y-32.0);
            o = o.position(x, (y - 32.0).max(top));
        }
        if self.click_through {
            o = o.click_through(true);
        }
        o
    }

    pub fn rotate(&mut self) {
        if !self.is_image() {
            return;
        }
        self.image = rotate90_cw(&self.image);
        std::mem::swap(&mut self.size.0, &mut self.size.1);
    }

    pub fn flip_h(&mut self) {
        if self.is_image() {
            self.image = flip(&self.image, true);
        }
    }

    pub fn flip_v(&mut self) {
        if self.is_image() {
            self.image = flip(&self.image, false);
        }
    }

    fn set_zoom(&mut self, zoom: f32, scale: f32) {
        if !self.is_image() {
            return;
        }
        let z = zoom.clamp(0.1, 8.0);
        if (z - self.zoom).abs() < 0.001 {
            return;
        }
        self.zoom = z;
        let scale = scale.max(0.5);
        self.size = (
            (self.image.width() as f32 * z / scale).max(24.0),
            (self.image.height() as f32 * z / scale).max(24.0),
        );
    }

    fn copy_cmd(&self) -> PinCmd {
        match &self.kind {
            PinKind::Image => PinCmd::CopyImage,
            PinKind::Text { text, .. } => PinCmd::CopyText(text.clone()),
            PinKind::Color { color } => PinCmd::CopyHex(hex_of(color)),
        }
    }

    /// Window content + interactions. Returns a command when the user asks for an action.
    pub fn ui(&mut self, ui: &mut Ui<'_>, lang: Lang) -> Option<PinCmd> {
        // Tray/main recovery is reflected in place, preserving position and zoom.
        ui.set_click_through(self.click_through);
        let input = UiInput::from_cpui(ui.input());
        let (ww, wh) = ui.window_size();
        let scale = ui.scale_factor().max(0.5);
        let mut cmd: Option<PinCmd> = None;
        let mut new_zoom: Option<f32> = None;
        let was_menu_open = self.menu_open;

        if input.pointer.is_some() {
            self.hovered_at = Some(Instant::now());
        }
        // Keep the controls reachable while crossing the transparent space outside the pin.
        let hovered = !self.click_through && self.hovered_at.is_some_and(|at| at.elapsed() < Duration::from_millis(350));
        let over_toolbar = input.pointer.is_some_and(|(_, y)| y < 32.0);
        let mut menu_open = false;
        ui.stack().size(ww, wh).children(|ui| {
            let target = ui.custom_area(pin_tag(self.id), ww, wh).response();
            menu_open = ui.context_menu(&target).children(|ui| {
                if ui.menu_item(t(lang, "pin.copy")).clicked() { cmd = Some(self.copy_cmd()); }
                if self.is_image() {
                    if ui.menu_item(t(lang, "common.save")).clicked() { cmd = Some(PinCmd::SaveImage); }
                    if ui.menu_item(t(lang, "pin.rotate")).clicked() { self.rotate(); }
                    if ui.menu_item(t(lang, "pin.flip_h")).clicked() { self.flip_h(); }
                    if ui.menu_item(t(lang, "editor.ocr")).disabled(self.scanning.is_some()).clicked() { cmd = Some(PinCmd::Ocr); }
                    if ui.menu_item(t(lang, "editor.qr")).disabled(self.scanning.is_some()).clicked() { cmd = Some(PinCmd::Qr); }
                }
                ui.row().gap(6).children(|ui| {
                    ui.slider(&mut self.opacity, 0.2..=1.0).w(100.0);
                    ui.text(format!("{:.0}%", self.opacity * 100.0));
                });
                if ui.menu_item(t(lang, "pin.through")).clicked() {
                    self.click_through = true;
                    ui.set_click_through(true);
                }
                if ui.menu_item(t(lang, "common.close")).clicked() { cmd = Some(PinCmd::Close); }
            }).is_some();
            // A transparent strip outside the content, never a floating white panel over it.
            if hovered {
                ui.row().w(self.size.0.max(80.0)+28.0).h(32.0).gap(2).items_center().children(|ui| {
                    ui.spacer();
                    if ui.button(t(lang, "pin.copy")).icon(IconName::Copy).icon_only().small().outline()
                        .tooltip(t(lang, "pin.copy")).clicked() { cmd = Some(self.copy_cmd()); }
                    if ui.button(if lang == Lang::Zh { "移除钉住" } else { "Remove pin" }).icon(IconName::PinOff).icon_only().small().outline()
                        .tooltip(if lang == Lang::Zh { "移除钉住" } else { "Remove pin" }).clicked() { cmd = Some(PinCmd::Close); }
                });
            }
        });
        self.menu_open = menu_open;
        if hovered && !over_toolbar && !menu_open && !was_menu_open {
            if input.pressed { ui.drag_window(); }
            if input.scroll.abs() > 0.01 {
                new_zoom = Some(self.zoom * (1.0 + input.scroll * 0.002).clamp(0.8, 1.25));
            }
            if input.key(Key::Delete) || input.key(Key::Escape) { cmd = Some(PinCmd::Close); }
            if input.plain_char('r') { self.rotate(); }
            if input.plain_char('h') { self.flip_h(); }
            if input.plain_char('v') { self.flip_v(); }
            if input.ctrl_char('c') { cmd = Some(self.copy_cmd()); }
            if input.ctrl_char('s') && self.is_image() { cmd = Some(PinCmd::SaveImage); }
        }

        if let Some(z) = new_zoom {
            self.set_zoom(z, scale);
        }
        let (w,h)=(self.size.0.max(80.0)+28.0,self.size.1+32.0);
        let (w,h)=if menu_open {(w.max(280.0),h.max(440.0))}else{(w,h)};
        if (ww-w).abs()>0.5 || (wh-h).abs()>0.5 {
            ui.set_window_size(w,h);
        }
        ui.request_repaint();
        cmd
    }

    /// Paint the pin into the window's custom area.
    pub fn paint(&mut self, frame: &mut Frame<'_>, rect: Rect) {
        const TEXT_PADDING: f32 = 12.0;
        let mut first_baseline = 0.0;
        if let PinKind::Text { text, font_size, .. } = &self.kind {
            let font = Font::ui(*font_size);
            let metrics = frame.metrics(font);
            let line_h = (metrics.ascent + metrics.descent).ceil() + 4.0;
            let mut top = f32::INFINITY;
            let mut bottom = f32::NEG_INFINITY;
            // OCR often appends a newline. Size the visible text, keeping the original for copy.
            let visible = text.trim_matches(['\r', '\n']);
            for (index, line) in visible.split('\n').enumerate() {
                for ch in line.trim_end().chars() {
                    if let Some((above, below)) = frame.ink(font, ch) {
                        top = top.min(index as f32 * line_h - above);
                        bottom = bottom.max(index as f32 * line_h + below);
                    }
                }
            }
            if !top.is_finite() {
                top = -metrics.ascent;
                bottom = metrics.descent;
            }
            first_baseline = TEXT_PADDING - top;
            self.size = (
                visible.split('\n').map(|line| frame.measure(font, line.trim_end()))
                    .fold(0.0_f32, f32::max) + TEXT_PADDING * 2.0,
                bottom - top + TEXT_PADDING * 2.0,
            );
        }
        let rect = Rect::new(rect.x, rect.y + 32.0, self.size.0, self.size.1);
        match &self.kind {
            PinKind::Image => {
                let opacity = self.opacity.clamp(0.05, 1.0);
                let (w, h) = (self.image.width(), self.image.height());
                let raw = self.image.as_raw();
                frame.with_opacity(opacity, |f| {
                    f.pixels_scaled(rect, w, h, raw, f.bounds());
                });
                if let Some(started) = self.scanning {
                    crate::theme::paint_scan(frame, rect, started.elapsed().as_secs_f32(), &self.scan_label, frame.bounds());
                }
            }
            PinKind::Text {
                text,
                font_size,
                color,
                bg,
            } => {
                let opacity = self.opacity.clamp(0.05, 1.0);
                frame.with_opacity(opacity, |f| {
                    f.rounded(rect, 8.0, *bg);
                });
                let font = Font::ui(*font_size);
                let metrics = frame.metrics(font);
                let line_h = (metrics.ascent + metrics.descent).ceil() + 4.0;
                let mut baseline = rect.y + first_baseline;
                for line in text.trim_matches(['\r', '\n']).split('\n') {
                    frame.text(font, (rect.x + TEXT_PADDING, baseline), line.trim_end(), *color, rect);
                    baseline += line_h;
                }
            }
            PinKind::Color { color } => {
                frame.rounded(rect, 8.0, *color);
                let [r, g, b, _] = color_rgba(color);
                let fg = if r as u32 + g as u32 + b as u32 > 420 {
                    Color::hex(0x1C2233)
                } else {
                    Color::hex(0xFFFFFF)
                };
                let font = Font::mono(13.0);
                let label = hex_of(color);
                let tw = frame.measure(font, &label);
                frame.text(
                    font,
                    (rect.x + (rect.w - tw) * 0.5, rect.y + rect.h * 0.5 + 4.0),
                    &label,
                    fg,
                    rect,
                );
            }
        }
    }
}
