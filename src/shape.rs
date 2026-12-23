//! Annotation shape model + software rasterizer used for clipboard / save / pin export.

use std::sync::OnceLock;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont};
use cpui::Color;
use image::RgbaImage;

use crate::util::{blend_px, color_rgba, Pt, RectPx};

#[derive(Clone, Debug)]
pub enum ShapeKind {
    Rect { rect: RectPx, filled: bool },
    Ellipse { rect: RectPx, filled: bool },
    Arrow { from: Pt, to: Pt },
    Line { from: Pt, to: Pt },
    Pen { points: Vec<Pt>, width: f32 },
    Highlight { points: Vec<Pt>, width: f32 },
    Text { pos: Pt, text: String, size: f32 },
    Number { center: Pt, n: u32, radius: f32 },
    Mosaic { rect: RectPx, block: u32 },
    Blur { rect: RectPx, radius: u32 },
}

#[derive(Clone, Debug)]
pub struct Shape {
    pub kind: ShapeKind,
    pub color: Color,
    pub width: f32,
}

impl Shape {
    pub fn new(kind: ShapeKind, color: Color, width: f32) -> Self {
        Self { kind, color, width }
    }

    pub fn bbox(&self) -> RectPx {
        match &self.kind {
            ShapeKind::Rect { rect, .. } | ShapeKind::Ellipse { rect, .. } | ShapeKind::Mosaic { rect, .. } | ShapeKind::Blur { rect, .. } => rect.inflate(2),
            ShapeKind::Arrow { from, to } | ShapeKind::Line { from, to } => {
                let pad = self.width * 0.5 + 4.0;
                RectPx::from_pts(
                    Pt::new(from.x.min(to.x) - pad, from.y.min(to.y) - pad),
                    Pt::new(from.x.max(to.x) + pad, from.y.max(to.y) + pad),
                )
            }
            ShapeKind::Pen { points, width } | ShapeKind::Highlight { points, width } => {
                let mut min = Pt::new(f32::MAX, f32::MAX);
                let mut max = Pt::new(f32::MIN, f32::MIN);
                for p in points {
                    min.x = min.x.min(p.x);
                    min.y = min.y.min(p.y);
                    max.x = max.x.max(p.x);
                    max.y = max.y.max(p.y);
                }
                if points.is_empty() {
                    return RectPx::default();
                }
                RectPx::from_pts(min - Pt::new(*width, *width), max + Pt::new(*width, *width))
            }
            ShapeKind::Text { pos, text, size } => {
                let w = estimate_text_width(text, *size);
                let lines = text.lines().count().max(1) as f32;
                RectPx::from_pts(*pos, Pt::new(pos.x + w + 4.0, pos.y + size * 1.35 * lines))
            }
            ShapeKind::Number { center, radius, .. } => {
                RectPx::from_pts(*center - Pt::new(*radius, *radius), *center + Pt::new(*radius, *radius))
            }
        }
    }

    pub fn hits(&self, p: Pt, tolerance: f32) -> bool {
        let bb = self.bbox().inflate(tolerance as i32);
        bb.contains(p)
    }
}

fn estimate_text_width(text: &str, size: f32) -> f32 {
    let mut max_w: f32 = 0.0;
    for line in text.lines() {
        let mut w = 0.0;
        for ch in line.chars() {
            w += if ch.is_ascii() { size * 0.56 } else { size };
        }
        max_w = max_w.max(w);
    }
    max_w
}

// ---------------------------------------------------------------------------
// Fonts
// ---------------------------------------------------------------------------

static FONT: OnceLock<Option<FontVec>> = OnceLock::new();

fn font() -> Option<&'static FontVec> {
    FONT.get_or_init(|| {
        let candidates = [
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\msyh.ttf",
            r"C:\Windows\Fonts\Deng.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
            r"C:\Windows\Fonts\simsun.ttc",
            r"C:\Windows\Fonts\arial.ttf",
        ];
        for p in candidates {
            if let Ok(data) = std::fs::read(p) {
                if let Ok(f) = FontVec::try_from_vec_and_index(data, 0) {
                    return Some(f);
                }
            }
        }
        None
    })
    .as_ref()
}

fn font_for(text: &str) -> Option<&'static FontVec> {
    static KOREAN: OnceLock<Option<FontVec>> = OnceLock::new();
    if text.chars().any(|c| matches!(c, '\u{ac00}'..='\u{d7af}')) {
        if let Some(font) = KOREAN.get_or_init(|| {
            FontVec::try_from_vec(std::fs::read(r"C:\Windows\Fonts\malgun.ttf").ok()?).ok()
        }) { return Some(font); }
    }
    font()
}

pub fn measure_text(text: &str, size: f32) -> (f32, f32) {
    let Some(f) = font_for(text) else {
        return (estimate_text_width(text, size), size * 1.35 * text.lines().count().max(1) as f32);
    };
    let scale = PxScale::from(size);
    let scaled = f.as_scaled(scale);
    let mut max_w: f32 = 0.0;
    for line in text.split('\n') {
        let mut w = 0.0;
        for ch in line.chars() {
            w += scaled.h_advance(f.glyph_id(ch));
        }
        max_w = max_w.max(w);
    }
    let lines = text.split('\n').count().max(1);
    (max_w, scaled.height() * lines as f32 + scaled.line_gap() * (lines - 1) as f32)
}

pub fn draw_text(img: &mut RgbaImage, text: &str, origin: Pt, size: f32, color: Color) {
    let Some(f) = font_for(text) else { return };
    let scale = PxScale::from(size);
    let scaled = f.as_scaled(scale);
    let src = color_rgba(&color);
    let line_height = scaled.height() + scaled.line_gap();
    let ascent = scaled.ascent();
    let mut baseline_y = origin.y + ascent;
    for line in text.split('\n') {
        let mut caret_x = origin.x;
        for ch in line.chars() {
            let gid = f.glyph_id(ch);
            let glyph = gid.with_scale_and_position(scale, ab_glyph::point(caret_x, baseline_y));
            if let Some(outlined) = f.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    let px = bounds.min.x as i32 + gx as i32;
                    let py = bounds.min.y as i32 + gy as i32;
                    blend_px(img, px, py, src, cov);
                });
            }
            caret_x += scaled.h_advance(gid);
        }
        baseline_y += line_height;
    }
}

/// Bounds of visible glyph pixels relative to draw_text's origin, including bearings.
/// Font line height includes ascent/leading and is not a text box in the screenshot.
pub fn text_ink_bounds(text: &str, size: f32) -> Option<(f32, f32, f32, f32)> {
    let f = font_for(text)?;
    let scale = PxScale::from(size);
    let scaled = f.as_scaled(scale);
    let mut bounds: Option<ab_glyph::Rect> = None;
    let mut baseline = scaled.ascent();
    for line in text.split('\n') {
        let mut x = 0.0;
        for ch in line.chars() {
            let id = f.glyph_id(ch);
            if let Some(outline) = f.outline_glyph(id.with_scale_and_position(scale, ab_glyph::point(x, baseline))) {
                let r = outline.px_bounds();
                bounds = Some(if let Some(b) = bounds { ab_glyph::Rect {
                    min: ab_glyph::point(b.min.x.min(r.min.x), b.min.y.min(r.min.y)),
                    max: ab_glyph::point(b.max.x.max(r.max.x), b.max.y.max(r.max.y)),
                } } else { r });
            }
            x += scaled.h_advance(id);
        }
        baseline += scaled.height() + scaled.line_gap();
    }
    bounds.map(|r| (r.min.x, r.min.y, r.max.x-r.min.x, r.max.y-r.min.y))
}

// ---------------------------------------------------------------------------
// Rasterizer
// ---------------------------------------------------------------------------

pub fn render_shapes(base: &RgbaImage, shapes: &[Shape]) -> RgbaImage {
    let mut img = base.clone();
    for s in shapes {
        apply_shape(&mut img, s);
    }
    img
}

pub fn apply_shape(img: &mut RgbaImage, s: &Shape) {
    let src = color_rgba(&s.color);
    match &s.kind {
        ShapeKind::Rect { rect, filled } => {
            if *filled {
                fill_rect(img, *rect, src, 1.0);
            }
            stroke_rect(img, *rect, s.width, src);
        }
        ShapeKind::Ellipse { rect, filled } => {
            draw_ellipse(img, *rect, s.width.max(1.0), src, *filled);
        }
        ShapeKind::Line { from, to } => {
            draw_line(img, *from, *to, s.width.max(1.0), src, 1.0);
        }
        ShapeKind::Arrow { from, to } => {
            draw_arrow(img, *from, *to, s.width.max(1.0), src);
        }
        ShapeKind::Pen { points, width } => {
            draw_polyline(img, points, *width, src, 1.0);
        }
        ShapeKind::Highlight { points, width } => {
            draw_polyline(img, points, *width, src, 0.38);
        }
        ShapeKind::Text { pos, text, size } => {
            draw_text(img, text, *pos, *size, s.color);
        }
        ShapeKind::Number { center, n, radius } => {
            draw_number(img, *center, *n, *radius, s.color);
        }
        ShapeKind::Mosaic { rect, block } => {
            mosaic(img, *rect, *block);
        }
        ShapeKind::Blur { rect, radius } => {
            blur(img, *rect, *radius);
        }
    }
}

fn fill_rect(img: &mut RgbaImage, r: RectPx, src: [u8; 4], alpha: f32) {
    let x0 = r.x.max(0);
    let y0 = r.y.max(0);
    let x1 = r.right().min(img.width() as i32);
    let y1 = r.bottom().min(img.height() as i32);
    for y in y0..y1 {
        for x in x0..x1 {
            blend_px(img, x, y, src, alpha);
        }
    }
}

fn fill_span(img: &mut RgbaImage, x0: f32, y0: f32, x1: f32, y1: f32, src: [u8; 4]) {
    let ix0 = x0.round() as i32;
    let iy0 = y0.round() as i32;
    let ix1 = x1.round() as i32;
    let iy1 = y1.round() as i32;
    if ix1 <= ix0 || iy1 <= iy0 {
        return;
    }
    fill_rect(img, RectPx::new(ix0, iy0, ix1 - ix0, iy1 - iy0), src, 1.0);
}

fn stroke_rect(img: &mut RgbaImage, r: RectPx, width: f32, src: [u8; 4]) {
    let hw = (width / 2.0).max(0.5);
    let x0 = r.x as f32;
    let y0 = r.y as f32;
    let x1 = r.right() as f32;
    let y1 = r.bottom() as f32;
    fill_span(img, x0 - hw, y0 - hw, x1 + hw, y0 + hw, src);
    fill_span(img, x0 - hw, y1 - hw, x1 + hw, y1 + hw, src);
    fill_span(img, x0 - hw, y0 + hw, x0 + hw, y1 - hw, src);
    fill_span(img, x1 - hw, y0 + hw, x1 + hw, y1 - hw, src);
}

fn draw_ellipse(img: &mut RgbaImage, rect: RectPx, width: f32, src: [u8; 4], filled: bool) {
    let cx = rect.x as f32 + rect.w as f32 * 0.5;
    let cy = rect.y as f32 + rect.h as f32 * 0.5;
    let rx = (rect.w as f32 * 0.5).max(0.5);
    let ry = (rect.h as f32 * 0.5).max(0.5);
    let pad = width * 0.5 + 2.0;
    let x0 = (cx - rx - pad).floor() as i32;
    let y0 = (cy - ry - pad).floor() as i32;
    let x1 = (cx + rx + pad).ceil() as i32;
    let y1 = (cy + ry + pad).ceil() as i32;
    let min_r = rx.min(ry);
    for y in y0..y1 {
        for x in x0..x1 {
            let dx = (x as f32 + 0.5 - cx) / rx;
            let dy = (y as f32 + 0.5 - cy) / ry;
            let g = (dx * dx + dy * dy).sqrt();
            if g > 1.3 {
                continue;
            }
            let dist = (g - 1.0) * min_r; // approx signed distance (px): negative inside
            let outer = (0.5 - dist).clamp(0.0, 1.0);
            let cov = if filled {
                outer
            } else {
                let inner = (dist + width + 0.5).clamp(0.0, 1.0);
                outer * inner
            };
            if cov > 0.0 {
                blend_px(img, x, y, src, cov);
            }
        }
    }
}

fn dist_to_segment(p: Pt, a: Pt, b: Pt) -> f32 {
    let ab = b - a;
    let ap = p - a;
    let len2 = ab.x * ab.x + ab.y * ab.y;
    let t = if len2 <= f32::EPSILON { 0.0 } else { ((ap.x * ab.x + ap.y * ab.y) / len2).clamp(0.0, 1.0) };
    let proj = Pt::new(a.x + ab.x * t, a.y + ab.y * t);
    ((p.x - proj.x).powi(2) + (p.y - proj.y).powi(2)).sqrt()
}

fn draw_line(img: &mut RgbaImage, a: Pt, b: Pt, width: f32, src: [u8; 4], alpha: f32) {
    let half = width * 0.5;
    let pad = half + 1.5;
    let x0 = (a.x.min(b.x) - pad).floor() as i32;
    let y0 = (a.y.min(b.y) - pad).floor() as i32;
    let x1 = (a.x.max(b.x) + pad).ceil() as i32;
    let y1 = (a.y.max(b.y) + pad).ceil() as i32;
    for y in y0..y1 {
        for x in x0..x1 {
            let d = dist_to_segment(Pt::new(x as f32 + 0.5, y as f32 + 0.5), a, b);
            let cov = (half + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_px(img, x, y, src, cov * alpha);
            }
        }
    }
}

fn draw_polyline(img: &mut RgbaImage, points: &[Pt], width: f32, src: [u8; 4], alpha: f32) {
    if points.is_empty() {
        return;
    }
    let radius = width * 0.5;
    for w in points.windows(2) {
        draw_line(img, w[0], w[1], width, src, alpha);
    }
    // Round joints / caps.
    for p in points {
        let x0 = (p.x - radius - 1.5).floor() as i32;
        let y0 = (p.y - radius - 1.5).floor() as i32;
        let x1 = (p.x + radius + 1.5).ceil() as i32;
        let y1 = (p.y + radius + 1.5).ceil() as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                let d = ((x as f32 + 0.5 - p.x).powi(2) + (y as f32 + 0.5 - p.y).powi(2)).sqrt();
                let cov = (radius + 0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    blend_px(img, x, y, src, cov * alpha);
                }
            }
        }
    }
}

fn draw_arrow(img: &mut RgbaImage, from: Pt, to: Pt, width: f32, src: [u8; 4]) {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1.0 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let head_len = (width * 3.2 + 6.0).min(len * 0.6).max(8.0);
    let head_half = head_len * 0.42;
    // Shorten shaft so it ends inside the head.
    let shaft_end = Pt::new(to.x - ux * head_len * 0.85, to.y - uy * head_len * 0.85);
    draw_line(img, from, shaft_end, width, src, 1.0);
    // Triangle head.
    let base = Pt::new(to.x - ux * head_len, to.y - uy * head_len);
    let left = Pt::new(base.x - uy * head_half, base.y + ux * head_half);
    let right = Pt::new(base.x + uy * head_half, base.y - ux * head_half);
    let pad = 2.0;
    let x0 = (to.x.min(left.x).min(right.x) - pad).floor() as i32;
    let y0 = (to.y.min(left.y).min(right.y) - pad).floor() as i32;
    let x1 = (to.x.max(left.x).max(right.x) + pad).ceil() as i32;
    let y1 = (to.y.max(left.y).max(right.y) + pad).ceil() as i32;
    for y in y0..y1 {
        for x in x0..x1 {
            let p = Pt::new(x as f32 + 0.5, y as f32 + 0.5);
            if point_in_triangle(p, to, left, right) {
                blend_px(img, x, y, src, 1.0);
            }
        }
    }
}

fn sign(p1: Pt, p2: Pt, p3: Pt) -> f32 {
    (p1.x - p3.x) * (p2.y - p3.y) - (p2.x - p3.x) * (p1.y - p3.y)
}

fn point_in_triangle(p: Pt, a: Pt, b: Pt, c: Pt) -> bool {
    let d1 = sign(p, a, b);
    let d2 = sign(p, b, c);
    let d3 = sign(p, c, a);
    let neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
    let pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
    !(neg && pos)
}

fn draw_number(img: &mut RgbaImage, center: Pt, n: u32, radius: f32, color: Color) {
    let src = color_rgba(&color);
    let r = radius.max(6.0);
    let x0 = (center.x - r - 1.0).floor() as i32;
    let y0 = (center.y - r - 1.0).floor() as i32;
    let x1 = (center.x + r + 1.0).ceil() as i32;
    let y1 = (center.y + r + 1.0).ceil() as i32;
    for y in y0..y1 {
        for x in x0..x1 {
            let d = ((x as f32 + 0.5 - center.x).powi(2) + (y as f32 + 0.5 - center.y).powi(2)).sqrt();
            let cov = (r + 0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                blend_px(img, x, y, src, cov);
            }
        }
    }
    let label = n.to_string();
    let size = (r * 1.25).max(10.0);
    let (tw, th) = measure_text(&label, size);
    let pos = Pt::new(center.x - tw * 0.5, center.y - th * 0.55);
    draw_text(img, &label, pos, size, Color::hex(0xFFFFFF));
}

fn mosaic(img: &mut RgbaImage, rect: RectPx, block: u32) {
    let b = block.max(2) as i32;
    let (w, h) = (img.width() as i32, img.height() as i32);
    let x0 = rect.x.max(0);
    let y0 = rect.y.max(0);
    let x1 = rect.right().min(w);
    let y1 = rect.bottom().min(h);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let mut by = y0;
    while by < y1 {
        let mut bx = x0;
        while bx < x1 {
            let ex = (bx + b).min(x1);
            let ey = (by + b).min(y1);
            let mut sum = [0u64; 4];
            let mut cnt = 0u64;
            for y in by..ey {
                for x in bx..ex {
                    let p = img.get_pixel(x as u32, y as u32);
                    for c in 0..4 {
                        sum[c] += p[c] as u64;
                    }
                    cnt += 1;
                }
            }
            if cnt > 0 {
                let avg = [
                    (sum[0] / cnt) as u8,
                    (sum[1] / cnt) as u8,
                    (sum[2] / cnt) as u8,
                    255u8,
                ];
                for y in by..ey {
                    for x in bx..ex {
                        let p = img.get_pixel_mut(x as u32, y as u32);
                        p[0] = avg[0];
                        p[1] = avg[1];
                        p[2] = avg[2];
                        p[3] = avg[3];
                    }
                }
            }
            bx += b;
        }
        by += b;
    }
}

fn blur(img: &mut RgbaImage, rect: RectPx, radius: u32) {
    let r = radius.max(1) as i32;
    let (w, h) = (img.width() as i32, img.height() as i32);
    let x0 = rect.x.max(0);
    let y0 = rect.y.max(0);
    let x1 = rect.right().min(w);
    let y1 = rect.bottom().min(h);
    let rw = x1 - x0;
    let rh = y1 - y0;
    if rw <= 1 || rh <= 1 {
        return;
    }
    // Copy region RGB into planar buffers and run separable box blur twice.
    let mut buf: Vec<[u8; 3]> = Vec::with_capacity((rw * rh) as usize);
    for y in y0..y1 {
        for x in x0..x1 {
            let p = img.get_pixel(x as u32, y as u32);
            buf.push([p[0], p[1], p[2]]);
        }
    }
    let blurred = box_blur_rgb(&buf, rw as usize, rh as usize, r);
    let blurred = box_blur_rgb(&blurred, rw as usize, rh as usize, r);
    for (i, px) in blurred.iter().enumerate() {
        let x = x0 + (i as i32 % rw);
        let y = y0 + (i as i32 / rw);
        let p = img.get_pixel_mut(x as u32, y as u32);
        p[0] = px[0];
        p[1] = px[1];
        p[2] = px[2];
        p[3] = 255;
    }
}

fn box_blur_rgb(src: &[[u8; 3]], w: usize, h: usize, r: i32) -> Vec<[u8; 3]> {
    let r = r.max(0) as usize;
    let mut tmp = vec![[0u8; 3]; w * h];
    // Horizontal.
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 3];
            let mut cnt = 0u32;
            let xs = x.saturating_sub(r);
            let xe = (x + r).min(w - 1);
            for xi in xs..=xe {
                let p = src[y * w + xi];
                for c in 0..3 {
                    sum[c] += p[c] as u32;
                }
                cnt += 1;
            }
            tmp[y * w + x] = [(sum[0] / cnt) as u8, (sum[1] / cnt) as u8, (sum[2] / cnt) as u8];
        }
    }
    // Vertical.
    let mut out = vec![[0u8; 3]; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 3];
            let mut cnt = 0u32;
            let ys = y.saturating_sub(r);
            let ye = (y + r).min(h - 1);
            for yi in ys..=ye {
                let p = tmp[yi * w + x];
                for c in 0..3 {
                    sum[c] += p[c] as u32;
                }
                cnt += 1;
            }
            out[y * w + x] = [(sum[0] / cnt) as u8, (sum[1] / cnt) as u8, (sum[2] / cnt) as u8];
        }
    }
    out
}

#[cfg(test)] mod ellipse_tests {
    use super::*;
    #[test] fn outline_keeps_center_and_outside_unchanged() {
        for (w,h) in [(80,60),(110,24)] {
            let original=image::Rgba([240,248,255,255]);
            let mut image=RgbaImage::from_pixel(150,100,original);
            draw_ellipse(&mut image,RectPx::new(10,10,w,h),3.0,[255,0,0,255],false);
            assert_eq!(*image.get_pixel((10+w/2) as u32,(10+h/2) as u32),original);
            assert_eq!(*image.get_pixel(1,1),original);
            assert!(image.pixels().any(|p|p[0]>245 && p[1]<100));
        }
    }
}
