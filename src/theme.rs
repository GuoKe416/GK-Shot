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
    t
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
