//! Unified light theme built on CPUI's theme tokens, plus a few shared colours for overlay painting.

use cpui::{Color, Painter, Rect, Theme};

/// Toast / notice tone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Ok,
    Err,
}

/// Accent used across the app (buttons, selection, highlight).
pub const ACCENT: u32 = 0x2F6BFF;
/// Primary text colour.
pub const TEXT: Color = Color::hex(0x1C2233);
/// Secondary / muted text colour.
pub const MUTED: Color = Color::hex(0x6B7280);
/// Hairline border colour.
pub const BORDER: Color = Color::hex(0xE2E6F0);
/// Window background colour.
pub const BG: Color = Color::hex(0xF6F7FB);
/// Card / surface colour.
pub const SURFACE: Color = Color::hex(0xFFFFFF);
/// Selection / accent colour for custom painting.
pub const SELECT: Color = Color::hex(ACCENT);

/// A real task owns its lifetime. The moving band deliberately makes no percentage claim.
pub fn paint_scan(frame: &mut cpui::Frame<'_>, image: Rect, seconds: f32, label: &str, clip: Rect) {
    frame.within(clip, |f| f.within(image, |f| {
        let y = image.y + (seconds * 0.65).fract() * image.h;
        for row in 0..30 {
            let distance = row as f32 - 15.0;
            let alpha = (1.0 - distance.abs() / 16.0) * 0.22;
            f.rect(Rect::new(image.x, y + distance, image.w, 1.0), Color::hex(0x53D9FF).alpha(alpha));
        }
        f.rect(Rect::new(image.x, y, image.w, 1.5), Color::hex(0xA5F3FF).alpha(0.95));
        let font = cpui::Font::ui(12.0);
        let width = f.measure(font, label) + 24.0;
        let badge = Rect::new(image.x + (image.w - width).max(0.0) * 0.5, image.y + 12.0, width, 26.0);
        f.rounded(badge, 13.0, Color::hex(0x16243A).alpha(0.85));
        f.text(font, (badge.x + 12.0, badge.y + 18.0), label, Color::hex(0xFFFFFF), image);
    }));
}

/// The single app theme: CPUI light theme with our unified light palette and blue accent.
pub fn app_theme() -> Theme {
    let mut t = Theme::light();
    t.background = Color::hex(0xF6F7FB);
    t.surface = Color::hex(0xFFFFFF);
    t.foreground = Color::hex(0x1C2233);
    t.muted = Color::hex(0xF0F2F8);
    t.muted_foreground = Color::hex(0x6B7280);
    t.border = Color::hex(0xE2E6F0);
    t.border_strong = Color::hex(0xC5CBD9);
    t.accent = Color::hex(ACCENT);
    t.accent_hover = Color::hex(0x1F5BEF);
    t.accent_active = Color::hex(0x1848C9);
    t.accent_foreground = Color::hex(0xFFFFFF);
    t.ring = Color::hex(ACCENT).alpha(0.28);
    t.selection = Color::hex(ACCENT).alpha(0.22);
    t.radius = 10.0;
    t.radius_sm = 8.0;
    t.radius_lg = 14.0;
    t.motion = 0.16;
    t
}

/// A page with folded edges and a scroll track, shared by all long-capture entries.
pub fn longshot_icon() -> &'static cpui::Bitmap {
    static ICON: std::sync::OnceLock<cpui::Bitmap> = std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        let mut image = image::RgbaImage::new(48,48);
        let color=Color::hex(0x374151);
        for (a,b) in [((12.,5.),(32.,5.)),((12.,5.),(12.,43.)),((12.,43.),(32.,43.)),
            ((32.,5.),(32.,16.)),((32.,32.),(32.,43.)),((18.,13.),(26.,13.)),
            ((18.,21.),(26.,21.)),((18.,29.),(26.,29.)),((18.,37.),(26.,37.)),
            ((39.,14.),(39.,34.)),((35.,18.),(39.,14.)),((39.,14.),(43.,18.)),
            ((35.,30.),(39.,34.)),((39.,34.),(43.,30.))] {
            crate::shape::apply_shape(&mut image, &crate::shape::Shape::new(
                crate::shape::ShapeKind::Line { from: crate::util::Pt::new(a.0,a.1), to: crate::util::Pt::new(b.0,b.1) },color,2.4));
        }
        cpui::Bitmap::from_rgba(48,48,image.into_raw()).expect("long capture icon")
    })
}

/// Draw the GK-Shot logo (rounded accent tile with a white capture frame) with the CPUI painter.
pub fn paint_logo(p: &mut Painter, size: f32) {
    let (w, h) = p.size();
    let _ = size;
    let s = w.min(h);
    let x0 = (w - s) * 0.5;
    let y0 = (h - s) * 0.5;
    let accent = p.theme().accent;
    p.rounded(Rect::new(x0, y0, s, s), s * 0.23, accent);
    let m = s * 0.25;
    let th = (s * 0.075).max(1.5);
    let arm = s * 0.15;
    let white = Color::hex(0xFFFFFF);
    let l = x0 + m;
    let r = x0 + s - m;
    let t = y0 + m;
    let b = y0 + s - m;
    // Four corner brackets.
    for (cx, cy, hx, vy) in [(l, t, 1.0, 1.0), (r, t, -1.0, 1.0), (l, b, 1.0, -1.0), (r, b, -1.0, -1.0)] {
        p.line((cx, cy), (cx + arm * hx, cy), th, white);
        p.line((cx, cy), (cx, cy + arm * vy), th, white);
    }
    // Center dot.
    p.rounded(Rect::new(x0 + s * 0.5 - s * 0.09, y0 + s * 0.5 - s * 0.09, s * 0.18, s * 0.18), s * 0.09, white);
}

/// Three finder squares distinguish the QR action from the mosaic tool.
pub fn qr_icon() -> cpui::Bitmap {
    let mut image = image::RgbaImage::new(24,24);
    for (ox,oy) in [(2,2),(14,2),(2,14)] {
        for y in 0..8 { for x in 0..8 {
            if x<2 || y<2 || x>=6 || y>=6 || ((3..5).contains(&x) && (3..5).contains(&y)) {
                image.put_pixel(ox+x,oy+y,image::Rgba([55,65,81,255]));
            }
        }}
    }
    for (x,y) in [(14,14),(16,14),(20,14),(14,18),(18,18),(20,20),(16,22)] {
        for dy in 0..2 {for dx in 0..2 {image.put_pixel(x+dx,y+dy,image::Rgba([55,65,81,255]));}}
    }
    cpui::Bitmap::from_rgba(24,24,image.into_raw()).expect("valid icon")
}
