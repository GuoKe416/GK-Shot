//! Small pure helpers shared by every module: pixel rects, points, colours, image I/O, time stamps.

use std::fs;
use std::path::{Path, PathBuf};

use cpui::Color;
use image::imageops::FilterType;
use image::{DynamicImage, RgbaImage};
use serde::{Deserialize, Serialize};

/// Simple 2-D point (pixel or logical coordinates, depending on the caller).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

impl Pt {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
    pub fn dist(self, other: Pt) -> f32 {
        ((self.x - other.x).powi(2) + (self.y - other.y).powi(2)).sqrt()
    }
}

impl std::ops::Add for Pt {
    type Output = Pt;
    fn add(self, o: Pt) -> Pt {
        Pt::new(self.x + o.x, self.y + o.y)
    }
}
impl std::ops::Sub for Pt {
    type Output = Pt;
    fn sub(self, o: Pt) -> Pt {
        Pt::new(self.x - o.x, self.y - o.y)
    }
}
impl std::ops::Mul<f32> for Pt {
    type Output = Pt;
    fn mul(self, s: f32) -> Pt {
        Pt::new(self.x * s, self.y * s)
    }
}

/// Integer pixel rectangle, top-left origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct RectPx {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl RectPx {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }

    pub fn from_pts(a: Pt, b: Pt) -> Self {
        let x0 = a.x.min(b.x);
        let y0 = a.y.min(b.y);
        let x1 = a.x.max(b.x);
        let y1 = a.y.max(b.y);
        Self {
            x: x0.floor() as i32,
            y: y0.floor() as i32,
            w: (x1 - x0).round().max(0.0) as i32,
            h: (y1 - y0).round().max(0.0) as i32,
        }
    }

    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn center(&self) -> Pt {
        Pt::new(self.x as f32 + self.w as f32 * 0.5, self.y as f32 + self.h as f32 * 0.5)
    }
    pub fn min_pt(&self) -> Pt {
        Pt::new(self.x as f32, self.y as f32)
    }
    pub fn max_pt(&self) -> Pt {
        Pt::new(self.right() as f32, self.bottom() as f32)
    }
    pub fn is_valid(&self) -> bool {
        self.w > 0 && self.h > 0
    }
    pub fn contains(&self, p: Pt) -> bool {
        p.x >= self.x as f32 && p.y >= self.y as f32 && p.x < self.right() as f32 && p.y < self.bottom() as f32
    }
    pub fn contains_xy(&self, x: i32, y: i32) -> bool {
        x >= self.x && y >= self.y && x < self.right() && y < self.bottom()
    }
    pub fn intersects(&self, o: &RectPx) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    pub fn union(&self, o: &RectPx) -> RectPx {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        let r = self.right().max(o.right());
        let b = self.bottom().max(o.bottom());
        RectPx::new(x, y, r - x, b - y)
    }
    pub fn clamp_to(&self, max_w: i32, max_h: i32) -> RectPx {
        let x0 = self.x.clamp(0, max_w);
        let y0 = self.y.clamp(0, max_h);
        let x1 = self.right().clamp(0, max_w);
        let y1 = self.bottom().clamp(0, max_h);
        RectPx::new(x0, y0, (x1 - x0).max(0), (y1 - y0).max(0))
    }
    pub fn inflate(&self, d: i32) -> RectPx {
        RectPx::new(self.x - d, self.y - d, self.w + d * 2, self.h + d * 2)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExportFormat {
    Png,
    Jpeg,
    Webp,
}

impl ExportFormat {
    pub fn ext(&self) -> &'static str {
        match self {
            ExportFormat::Png => "png",
            ExportFormat::Jpeg => "jpg",
            ExportFormat::Webp => "webp",
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            ExportFormat::Png => "PNG",
            ExportFormat::Jpeg => "JPEG",
            ExportFormat::Webp => "WebP",
        }
    }
}

pub fn color_rgba(c: &Color) -> [u8; 4] {
    [
        (c.r.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.g.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.b.clamp(0.0, 1.0) * 255.0).round() as u8,
        (c.a.clamp(0.0, 1.0) * 255.0).round() as u8,
    ]
}

pub fn rgba_color(rgba: [u8; 4]) -> Color {
    Color {
        r: rgba[0] as f32 / 255.0,
        g: rgba[1] as f32 / 255.0,
        b: rgba[2] as f32 / 255.0,
        a: rgba[3] as f32 / 255.0,
    }
}

pub fn hex_of(c: &Color) -> String {
    let [r, g, b, _] = color_rgba(c);
    format!("#{r:02X}{g:02X}{b:02X}")
}

/// Alpha-composite `src` (straight alpha) over dst pixel of an RGBA image.
#[inline]
pub fn blend_px(img: &mut RgbaImage, x: i32, y: i32, src: [u8; 4], coverage: f32) {
    if x < 0 || y < 0 {
        return;
    }
    let (ux, uy) = (x as u32, y as u32);
    if ux >= img.width() || uy >= img.height() {
        return;
    }
    let sa = (src[3] as f32 / 255.0) * coverage.clamp(0.0, 1.0);
    if sa <= 0.0 {
        return;
    }
    let dst = img.get_pixel_mut(ux, uy);
    for i in 0..3 {
        let d = dst[i] as f32;
        let s = src[i] as f32;
        dst[i] = (s * sa + d * (1.0 - sa)).round().clamp(0.0, 255.0) as u8;
    }
    let da = dst[3] as f32 / 255.0;
    let out_a = sa + da * (1.0 - sa);
    dst[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
}

pub fn app_data_dir() -> PathBuf {
    let dir = dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("GK-Shot");
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn default_save_dir() -> PathBuf {
    let base = dirs::picture_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(std::env::temp_dir);
    base.join("GK-Shot")
}

pub fn now_stamp() -> String {
    chrono::Local::now().format("%Y%m%d_%H%M%S").to_string()
}

pub fn now_human() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// Debug log that only writes when the `GK_SHOT_DEBUG` environment variable is set.
pub fn debug_log(msg: &str) {
    use std::io::Write;
    if std::env::var_os("GK_SHOT_DEBUG").is_none() {
        return;
    }
    let path = std::env::temp_dir().join("gk_shot_debug.log");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{}] {}", now_human(), msg);
    }
}

pub fn unique_path(dir: &Path, prefix: &str, ext: &str) -> PathBuf {
    let _ = fs::create_dir_all(dir);
    let mut name = format!("{prefix}_{}.{ext}", now_stamp());
    let mut p = dir.join(&name);
    let mut i = 1;
    while p.exists() {
        name = format!("{prefix}_{}_{}.{ext}", now_stamp(), i);
        p = dir.join(&name);
        i += 1;
    }
    p
}

pub fn save_image(img: &RgbaImage, path: &Path, fmt: ExportFormat, jpeg_quality: u8) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    match fmt {
        ExportFormat::Png => img.save(path).map_err(|e| e.to_string()),
        ExportFormat::Jpeg => {
            let rgb = DynamicImage::ImageRgba8(img.clone()).to_rgb8();
            let file = fs::File::create(path).map_err(|e| e.to_string())?;
            let mut w = std::io::BufWriter::new(file);
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut w, jpeg_quality.clamp(1, 100));
            enc.encode(rgb.as_raw(), rgb.width(), rgb.height(), image::ExtendedColorType::Rgb8)
                .map_err(|e| e.to_string())
        }
        ExportFormat::Webp => {
            let file = fs::File::create(path).map_err(|e| e.to_string())?;
            let mut w = std::io::BufWriter::new(file);
            let enc = image::codecs::webp::WebPEncoder::new_lossless(&mut w);
            enc.encode(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8)
                .map_err(|e| e.to_string())?;
            w.flush().map_err(|e| e.to_string())
        }
    }
}

use std::io::Write;

pub fn load_rgba(path: &Path) -> Result<RgbaImage, String> {
    let img = image::open(path).map_err(|e| e.to_string())?;
    Ok(img.to_rgba8())
}

pub fn resize_rgba(img: &RgbaImage, max_w: u32) -> RgbaImage {
    if img.width() <= max_w || max_w == 0 {
        return img.clone();
    }
    let ratio = max_w as f32 / img.width() as f32;
    let h = ((img.height() as f32 * ratio).round() as u32).max(1);
    image::imageops::resize(img, max_w, h, FilterType::Triangle)
}

pub fn thumbnail(img: &RgbaImage, max_w: u32, max_h: u32) -> RgbaImage {
    let rw = max_w as f32 / img.width() as f32;
    let rh = max_h as f32 / img.height() as f32;
    let r = rw.min(rh).min(1.0);
    let w = ((img.width() as f32 * r).round() as u32).max(1);
    let h = ((img.height() as f32 * r).round() as u32).max(1);
    image::imageops::resize(img, w, h, FilterType::Triangle)
}

/// Join Windows OCR spaces between CJK glyphs, keeping Latin word spacing.
pub fn cjk_fix(text: &str) -> String {
    fn wide(c: char) -> bool {
        matches!(c as u32, 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
    }
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == ' ' {
            let prev = out.chars().last();
            let next = chars.get(i + 1).copied();
            if let (Some(p), Some(n)) = (prev, next) {
                if wide(p) && wide(n) {
                    i += 1;
                    continue;
                }
            }
            out.push(' ');
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

pub fn open_folder(path: &Path) -> Result<(), String> {
    if !path.exists() {
        fs::create_dir_all(path).map_err(|e| e.to_string())?;
    }
    std::process::Command::new("explorer.exe")
        .arg(path)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn reveal_file(path: &Path) -> Result<(), String> {
    let arg = format!("/select,{}", path.display());
    std::process::Command::new("explorer.exe")
        .arg(arg)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Open a URL in the user's default browser.
pub fn open_url(url: &str) {
    let _ = std::process::Command::new("cmd")
        .args(["/C", "start", "", url])
        .spawn();
}

pub fn pixel_at(img: &RgbaImage, x: i32, y: i32) -> Option<Color> {
    if x < 0 || y < 0 || x as u32 >= img.width() || y as u32 >= img.height() {
        return None;
    }
    let p = img.get_pixel(x as u32, y as u32);
    Some(rgba_color([p[0], p[1], p[2], p[3]]))
}

pub fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / 1_048_576.0)
    }
}
