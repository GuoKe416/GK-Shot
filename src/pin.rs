//! Pinned windows for images, text and colors (CPUI), always on top and draggable.

use cpui::{Color, Font, Frame, Key, Options, Rect, Ui, Window};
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
    pub toolbar_at: (f32, f32),
}

impl PinWindow {
    pub fn new_image(id: u64, img: RgbaImage, screen_pos: (i32, i32), scale: f32, cfg: &AppConfig) -> Self {
        let scale = scale.max(0.5);
        let size = (img.width() as f32 / scale, img.height() as f32 / scale);
        Self {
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
            toolbar_at: (6.0, 0.0),
        }
    }

    pub fn new_text(id: u64, text: String, screen_pos: (i32, i32), scale: f32, cfg: &AppConfig) -> Self {
        let scale = scale.max(0.5);
        let font_size = 18.0;
        let (tw, th) = crate::shape::measure_text(&text, font_size);
        let size = ((tw + 24.0).max(64.0), (th + 16.0).max(36.0));
        Self {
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
            toolbar_at: (6.0, 0.0),
        }
    }

    pub fn new_color(id: u64, color: Color, screen_pos: (i32, i32), scale: f32, cfg: &AppConfig) -> Self {
        let scale = scale.max(0.5);
        Self {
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
            toolbar_at: (6.0, 0.0),
        }
    }

    pub fn is_image(&self) -> bool {
        matches!(self.kind, PinKind::Image)
    }

    pub fn options(&self) -> Options {
        let mut o = Options::new(format!("GK-Shot Pin {}", self.id))
            .app_id(format!("com.gk-shot.pin{}", self.id))
            .theme(theme::app_theme())
            .size(self.size.0, self.size.1)
            .decorations(false)
            .resizable(false)
            .transparent(true)
            .always_on_top(self.always_on_top)
            .skip_taskbar(true)
            .focused(false);
        if let Some((x, y)) = self.initial_pos {
            o = o.position(x, y);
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

        // Keep the toolbar anchored at the bottom-left of the window.
        self.toolbar_at = (6.0, (wh - 42.0).max(2.0));
        let over_toolbar = input
            .pointer
            .map(|(x, y)| x >= self.toolbar_at.0 - 4.0 && y >= self.toolbar_at.1 - 6.0)
            .unwrap_or(false);

        let hovered = input.pointer.is_some() && !self.click_through;
        if hovered && !over_toolbar {
            if input.pressed {
                ui.drag_window();
            }
            if input.scroll.abs() > 0.01 {
                let factor = (1.0 + input.scroll * 0.002).clamp(0.8, 1.25);
                new_zoom = Some(self.zoom * factor);
            }
            if input.key(Key::Delete) || input.key(Key::Escape) {
                cmd = Some(PinCmd::Close);
            }
            if input.plain_char('r') {
                self.rotate();
            }
            if input.plain_char('h') {
                self.flip_h();
            }
            if input.plain_char('v') {
                self.flip_v();
            }
            if input.ctrl_char('c') {
                cmd = Some(self.copy_cmd());
            }
            if input.ctrl_char('s') && self.is_image() {
                cmd = Some(PinCmd::SaveImage);
            }
        }

        ui.stack().size(ww, wh).children(|ui| {
            ui.custom_area(pin_tag(self.id), ww, wh);
            if hovered {
                let mut at = self.toolbar_at;
                let pw = (ww - 12.0).clamp(160.0, 430.0);
                ui.floating_panel(&mut at).w(pw).children(|ui| {
                    ui.row().w_fill().gap(4).items_center().children(|ui| {
                        if ui.button(t(lang, "pin.copy")).small().outline().clicked() {
                            cmd = Some(self.copy_cmd());
                        }
                        if self.is_image() {
                            if ui.button(t(lang, "common.save")).small().outline().clicked() {
                                cmd = Some(PinCmd::SaveImage);
                            }
                            if ui.button(t(lang, "pin.rotate")).small().outline().clicked() {
                                self.rotate();
                            }
                            ui.slider(&mut self.opacity, 0.2..=1.0).w(64.0);
                            if ui.button(t(lang, "pin.flip_h")).small().ghost().clicked() {
                                self.flip_h();
                            }
                        }
                        if ui.button(t(lang, "pin.through")).small().ghost()
                            .tooltip(t(lang, "pin.through_hint")).clicked() {
                            self.click_through = true;
                            ui.set_click_through(true);
                        }
                        if ui.button(t(lang, "common.close")).small().ghost().clicked() {
                            cmd = Some(PinCmd::Close);
                        }
                    });
                });
                self.toolbar_at = at;
            }
        });

        if let Some(z) = new_zoom {
            self.set_zoom(z, scale);
            ui.set_window_size(self.size.0, self.size.1);
        }
        ui.request_repaint();
        cmd
    }

    /// Paint the pin into the window's custom area.
    pub fn paint(&mut self, frame: &mut Frame<'_>, rect: Rect) {
        match &self.kind {
            PinKind::Image => {
                let opacity = self.opacity.clamp(0.05, 1.0);
                let (w, h) = (self.image.width(), self.image.height());
                let raw = self.image.as_raw();
                frame.with_opacity(opacity, |f| {
                    f.pixels_scaled(rect, w, h, raw, f.bounds());
                });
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
                let line_h = font_size * 1.4;
                let mut baseline = rect.y + 8.0 + font_size * 0.95;
                for line in text.split('\n') {
                    frame.text(font, (rect.x + 12.0, baseline), line, *color, rect);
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
