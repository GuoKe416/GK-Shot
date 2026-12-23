//! Scrolling screenshot support: overlap detection + stitching (vertical and horizontal).

use image::RgbaImage;

pub const MAX_DIM: u32 = 20_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StitchResult {
    /// New rows/columns were appended (pixel count).
    Appended(u32),
    /// The frame is identical to what we already have (no scrolling happened).
    NoChange,
    /// The frame does not overlap the accumulated image (fast scroll or page change).
    NoMatch,
    /// Reached the maximum stitched length.
    Limit,
}

/// Compares settled viewports, tolerating a small blinking caret or animated icon.
/// Only automatic wheel attempts call `observe`; manual pauses never finish a capture.
pub struct EndDetector {
    previous: Vec<[u8;3]>,
    unchanged: u8,
}
impl EndDetector {
    pub fn new(frame: &RgbaImage) -> Self { Self {previous: Self::sample(frame), unchanged: 0} }
    pub fn reset(&mut self) { self.unchanged=0; }
    fn sample(frame: &RgbaImage) -> Vec<[u8;3]> {
        let mut samples=Vec::with_capacity(64*48);
        if frame.width()==0 || frame.height()==0 {return samples;}
        for y in 0..48 {for x in 0..64 {
            let p=frame.get_pixel(((x*2+1)*frame.width()/128).min(frame.width()-1),((y*2+1)*frame.height()/96).min(frame.height()-1));
            samples.push([p[0],p[1],p[2]]);
        }}
        samples
    }
    pub fn observe(&mut self, frame: &RgbaImage) -> bool {
        let next=Self::sample(frame);
        let changed=self.previous.iter().zip(&next).filter(|(a,b)| a.iter().zip(b.iter()).any(|(a,b)|a.abs_diff(*b)>12)).count();
        let stable=next.len()==self.previous.len() && !next.is_empty() && changed*100<=next.len();
        self.unchanged=if stable {self.unchanged.saturating_add(1)} else {0};
        self.previous=next;
        stable
    }
    pub fn reached_end(&self) -> bool {self.unchanged>=3}
}

pub struct Stitcher {
    pub direction: Direction,
    pub acc: RgbaImage,
}

impl Stitcher {
    pub fn new(direction: Direction, first: RgbaImage) -> Self {
        let acc = match direction {
            Direction::Vertical => first,
            Direction::Horizontal => transpose_rgba(&first),
        };
        Self { direction, acc }
    }

    pub fn feed(&mut self, frame: &RgbaImage) -> StitchResult {
        let frame_owned;
        let frame = match self.direction {
            Direction::Vertical => frame,
            Direction::Horizontal => {
                frame_owned = transpose_rgba(frame);
                &frame_owned
            }
        };
        if frame.width() != self.acc.width() {
            return StitchResult::NoMatch;
        }
        let res = feed_vertical(&mut self.acc, frame);
        res
    }

    pub fn image(&self) -> RgbaImage {
        match self.direction {
            Direction::Vertical => self.acc.clone(),
            Direction::Horizontal => transpose_rgba(&self.acc),
        }
    }

    pub fn stitched_len(&self) -> u32 {
        self.acc.height()
    }
}

fn luma(img: &RgbaImage) -> Vec<u8> {
    img.pixels()
        .map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8)
        .collect()
}

/// Mean absolute luma difference between the bottom `k` rows of `acc` and the top `k` rows of `frame`.
fn mean_diff_frame_vs_tail(acc: &RgbaImage, frame: &RgbaImage, k: usize) -> Option<f32> {
    let w = frame.width() as usize;
    let h = frame.height() as usize;
    let ah = acc.height() as usize;
    if k == 0 || k > h || k > ah || w == 0 {
        return None;
    }
    let acc_g = luma(acc);
    let f_g = luma(frame);
    let x_start = (w / 20).min(w / 4);
    let x_end = w.saturating_sub(x_start).max(1);
    let col_step = ((w as f32) / 64.0).ceil().max(1.0) as usize;
    let row_step = ((k as f32) / 120.0).ceil().max(1.0) as usize;
    let mut sum: u64 = 0;
    let mut cnt: u64 = 0;
    let mut i = 0;
    while i < k {
        let fa = i * w;
        let aa = (ah - k + i) * w;
        let mut x = x_start;
        while x < x_end {
            sum += (f_g[fa + x] as i32 - acc_g[aa + x] as i32).unsigned_abs() as u64;
            cnt += 1;
            x += col_step;
        }
        i += row_step;
    }
    if cnt == 0 {
        None
    } else {
        Some(sum as f32 / cnt as f32)
    }
}

fn feed_vertical(acc: &mut RgbaImage, frame: &RgbaImage) -> StitchResult {
    let (w, h) = (frame.width(), frame.height());
    let ah = acc.height();
    if w == 0 || h == 0 {
        return StitchResult::NoMatch;
    }
    // 1. Unchanged frame? (tolerate tiny animation / caret differences)
    if ah >= h {
        if let Some(s) = mean_diff_frame_vs_tail(acc, frame, h as usize) {
            if s <= 2.0 {
                return StitchResult::NoChange;
            }
        }
    }
    // 2. Search for the largest overlap that matches.
    let max_k = (h as usize - 1).min(ah as usize);
    let min_k = 8.min(max_k);
    if max_k < min_k || max_k == 0 {
        return StitchResult::NoMatch;
    }
    let w_usize = w as usize;
    let acc_g = luma(acc);
    let f_g = luma(frame);
    let x_start = (w_usize / 20).min(w_usize / 4);
    let x_end = w_usize.saturating_sub(x_start).max(1);
    let col_step = ((w_usize as f32) / 64.0).ceil().max(1.0) as usize;

    let mut best: Option<(f32, usize)> = None;
    for k in (min_k..=max_k).rev() {
        let row_step = ((k as f32) / 120.0).ceil().max(1.0) as usize;
        let mut sum: u64 = 0;
        let mut cnt: u64 = 0;
        let mut i = 0;
        while i < k {
            let fa = i * w_usize;
            let aa = (ah as usize - k + i) * w_usize;
            let mut x = x_start;
            while x < x_end {
                sum += (f_g[fa + x] as i32 - acc_g[aa + x] as i32).unsigned_abs() as u64;
                cnt += 1;
                x += col_step;
            }
            i += row_step;
        }
        let score = if cnt == 0 { f32::MAX } else { sum as f32 / cnt as f32 };
        match &mut best {
            None => best = Some((score, k)),
            Some((bs, bk)) => {
                if score < *bs - 0.001 {
                    *bs = score;
                    *bk = k;
                }
            }
        }
        if score <= 0.0 {
            break; // descending k: first perfect match is the largest overlap
        }
    }
    let Some((score, k)) = best else {
        return StitchResult::NoMatch;
    };
    if score > 7.0 {
        return StitchResult::NoMatch;
    }
    let d = h as usize - k;
    if d == 0 {
        return StitchResult::NoChange;
    }
    if ah + d as u32 > MAX_DIM {
        return StitchResult::Limit;
    }
    let mut out = RgbaImage::new(w, ah + d as u32);
    image::imageops::replace(&mut out, acc, 0, 0);
    // Copy only the new bottom rows of `frame`.
    for row in 0..d {
        let src_y = (k + row) as u32;
        for x in 0..w {
            let p = *frame.get_pixel(x, src_y);
            out.put_pixel(x, ah + row as u32, p);
        }
    }
    *acc = out;
    StitchResult::Appended(d as u32)
}

pub fn transpose_rgba(img: &RgbaImage) -> RgbaImage {
    let (w, h) = (img.width(), img.height());
    let mut out = RgbaImage::new(h, w);
    for y in 0..h {
        for x in 0..w {
            out.put_pixel(y, x, *img.get_pixel(x, y));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn tall_image(w: u32, h: u32) -> RgbaImage {
        let mut img = RgbaImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                // Deterministic, non-repeating pattern so only the true overlap matches.
                let v = (x * 37 + y * 91 + (x * y) % 17) as u8;
                img.put_pixel(x, y, Rgba([v, v.wrapping_mul(3), v.wrapping_add(y as u8), 255]));
            }
        }
        img
    }

    #[test]
    fn three_settled_scroll_attempts_finish_at_bottom_despite_tiny_animation() {
        let page=tall_image(128,300);
        let mut detector=EndDetector::new(&page);
        for i in 0..3 {
            let mut frame=page.clone();
            for y in 12..18 {for x in 10..16 {frame.put_pixel(x,y,Rgba([i*60,0,255,255]));}}
            assert!(detector.observe(&frame));
            assert_eq!(detector.reached_end(),i==2);
        }
    }
    #[test]
    fn new_content_and_restart_reset_end_detection() {
        let page=tall_image(128,500);
        let first=image::imageops::crop_imm(&page,0,0,128,150).to_image();
        let next=image::imageops::crop_imm(&page,0,40,128,150).to_image();
        let mut detector=EndDetector::new(&first);
        detector.observe(&first);detector.observe(&first);
        assert!(!detector.reached_end());
        assert!(!detector.observe(&next));assert!(!detector.reached_end());
        detector.observe(&next);detector.observe(&next);detector.observe(&next);
        assert!(detector.reached_end());
        detector.reset();assert!(!detector.reached_end());
    }

    #[test]
    fn vertical_stitch_appends_scroll_delta() {
        let page = tall_image(120, 400);
        let view_h = 150;
        let mut st = Stitcher::new(Direction::Vertical, image::imageops::crop_imm(&page, 0, 0, 120, view_h).to_image());
        let mut offset = 0u32;
        for _ in 0..4 {
            offset += 50;
            let frame = image::imageops::crop_imm(&page, 0, offset, 120, view_h).to_image();
            let res = st.feed(&frame);
            assert_eq!(res, StitchResult::Appended(50), "offset {offset}");
        }
        assert_eq!(st.stitched_len(), 150 + 4 * 50);
        // Unchanged frame reports NoChange.
        let frame = image::imageops::crop_imm(&page, 0, offset, 120, view_h).to_image();
        assert_eq!(st.feed(&frame), StitchResult::NoChange);
        let out = st.image();
        for y in 0..out.height() {
            for x in 0..out.width() {
                assert_eq!(out.get_pixel(x, y), page.get_pixel(x, y), "pixel {x},{y}");
            }
        }
    }

    #[test]
    fn horizontal_stitch_transposes() {
        let page = tall_image(400, 120); // wide horizontally-scrollable image
        let view_w = 150;
        let mut st = Stitcher::new(Direction::Horizontal, image::imageops::crop_imm(&page, 0, 0, view_w, 120).to_image());
        for i in 1..=3u32 {
            let frame = image::imageops::crop_imm(&page, i * 40, 0, view_w, 120).to_image();
            assert_eq!(st.feed(&frame), StitchResult::Appended(40));
        }
        let out = st.image();
        assert_eq!(out.width(), 150 + 120);
        assert_eq!(out.get_pixel(0, 0), page.get_pixel(0, 0));
    }

    #[test]
    fn no_match_on_unrelated_frame() {
        let page = tall_image(120, 300);
        let mut st = Stitcher::new(Direction::Vertical, image::imageops::crop_imm(&page, 0, 0, 120, 150).to_image());
        let other = RgbaImage::from_pixel(120, 150, Rgba([250, 250, 250, 255]));
        assert_eq!(st.feed(&other), StitchResult::NoMatch);
    }
}
