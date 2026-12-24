//! Scrolling screenshot support: overlap detection + stitching (vertical and horizontal).

use image::RgbaImage;
use std::time::{Duration, Instant};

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
/// Time and real wheel attempts both matter: a quiet loading page is not the bottom.
pub struct EndDetector {
    previous: Vec<[u8;3]>,
    stable_since: Instant,
    last_change: Instant,
    attempts: u32,
    wait: Duration,
}
impl EndDetector {
    pub fn new(frame: &RgbaImage, now: Instant, wait: Duration) -> Self {
        Self {previous:Self::sample(frame),stable_since:now,last_change:now,attempts:0,wait}
    }
    pub fn reset(&mut self, now: Instant) { self.last_change=now; self.stable_since=now; self.attempts=0; }
    pub fn wheel_attempt(&mut self) { self.attempts=self.attempts.saturating_add(1); }
    pub fn progress(&mut self, now: Instant) { self.last_change=now;self.attempts=0; }
    fn sample(frame: &RgbaImage) -> Vec<[u8;3]> {
        let mut samples=Vec::with_capacity(64*48);
        if frame.width()==0 || frame.height()==0 {return samples;}
        for y in 0..48 {for x in 0..64 {
            let p=frame.get_pixel(((x*2+1)*frame.width()/128).min(frame.width()-1),((y*2+1)*frame.height()/96).min(frame.height()-1));
            samples.push([p[0],p[1],p[2]]);
        }}
        samples
    }
    pub fn observe(&mut self, frame: &RgbaImage, now: Instant) -> bool {
        let next=Self::sample(frame);
        let changed=self.previous.iter().zip(&next).filter(|(a,b)| a.iter().zip(b.iter()).any(|(a,b)|a.abs_diff(*b)>12)).count();
        let stable=next.len()==self.previous.len() && !next.is_empty() && changed*100<=next.len();
        if !stable { self.reset(now); }
        self.previous=next;
        stable && now.duration_since(self.stable_since)>=Duration::from_millis(450)
    }
    pub fn reached_end(&self, now: Instant) -> bool {
        self.attempts>=3 && now.duration_since(self.last_change)>=self.wait
            && now.duration_since(self.stable_since)>=Duration::from_millis(450)
    }
}

pub struct Stitcher {
    pub direction: Direction,
    pub acc: RgbaImage,
    previous: RgbaImage,
    area: Option<ScrollArea>,
}

#[derive(Clone, Copy, Debug)]
struct ScrollArea {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Stitcher {
    pub fn new(direction: Direction, first: RgbaImage) -> Self {
        let acc = match direction {
            Direction::Vertical => first,
            Direction::Horizontal => transpose_rgba(&first),
        };
        Self {
            direction,
            previous: acc.clone(),
            acc,
            area: None,
        }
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
        if frame.dimensions() != self.previous.dimensions() {
            return StitchResult::NoMatch;
        }
        if frames_equal(&self.previous, frame) {
            return StitchResult::NoChange;
        }
        let Some((delta, mut area)) = detect_scroll(&self.previous, frame) else {
            return StitchResult::NoMatch;
        };
        if self.acc.height() + delta > MAX_DIM {
            return StitchResult::Limit;
        }
        if let Some(old) = self.area {
            area.left = area.left.min(old.left);
            area.right = area.right.max(old.right);
            area.top = area.top.min(old.top);
            area.bottom = area.bottom.max(old.bottom);
        }
        // Refresh the overlapping viewport as well as its new rows. Keep the fixed header
        // from the first frame and the footer from the latest frame, each exactly once.
        let offset = self.acc.height() - frame.height() + delta;
        let seam = offset + area.top;
        if seam > self.acc.height() {
            return StitchResult::NoMatch;
        }
        let mut out = RgbaImage::new(frame.width(), self.acc.height() + delta);
        image::imageops::replace(&mut out, &self.acc, 0, 0);
        let suffix =
            image::imageops::crop_imm(frame, 0, area.top, frame.width(), frame.height() - area.top);
        image::imageops::replace(&mut out, &suffix.to_image(), 0, seam as i64);
        self.acc = out;
        self.area = Some(area);
        self.previous = frame.clone();
        StitchResult::Appended(delta)
    }

    pub fn image(&self) -> RgbaImage {
        let area = self.output_area();
        let image = image::imageops::crop_imm(
            &self.acc,
            area.left,
            0,
            area.right - area.left,
            self.acc.height(),
        )
        .to_image();
        match self.direction {
            Direction::Vertical => image,
            Direction::Horizontal => transpose_rgba(&image),
        }
    }

    fn output_area(&self) -> ScrollArea {
        self.area.unwrap_or(ScrollArea {
            left: 0,
            top: 0,
            right: self.acc.width(),
            bottom: self.previous.height(),
        })
    }

    /// Local to the original selection; used to aim the wheel at an embedded scroll panel.
    pub fn scroll_point(&self) -> Option<(u32, u32)> {
        self.area.map(|a| {
            let point = ((a.left + a.right) / 2, (a.top + a.bottom) / 2);
            if self.direction == Direction::Vertical {
                point
            } else {
                (point.1, point.0)
            }
        })
    }

    pub fn stitched_len(&self) -> u32 {
        self.acc.height()
    }

    /// Resize the accumulator directly instead of cloning the full long image for every preview.
    pub fn preview(&self, max_w: u32, max_h: u32) -> RgbaImage {
        let (mw, mh) = if self.direction == Direction::Vertical {
            (max_w, max_h)
        } else {
            (max_h, max_w)
        };
        let area = self.output_area();
        let view = image::imageops::crop_imm(
            &self.acc,
            area.left,
            0,
            area.right - area.left,
            self.acc.height(),
        );
        let k = (mw as f32 / (area.right - area.left) as f32)
            .min(mh as f32 / self.acc.height() as f32)
            .min(1.);
        let small = image::imageops::resize(
            &*view,
            ((area.right - area.left) as f32 * k).max(1.) as u32,
            (self.acc.height() as f32 * k).max(1.) as u32,
            image::imageops::FilterType::Triangle,
        );
        if self.direction == Direction::Vertical {
            small
        } else {
            transpose_rgba(&small)
        }
    }
}

fn color_diff(a: &image::Rgba<u8>, b: &image::Rgba<u8>) -> u32 {
    (0..3)
        .map(|i| a[i].abs_diff(b[i]) as u32)
        .max()
        .unwrap_or(0)
}

fn patch_error(previous: &RgbaImage, frame: &RgbaImage, x: u32, y: u32, delta: u32) -> u32 {
    let mut error = color_diff(frame.get_pixel(x, y), previous.get_pixel(x, y + delta));
    if error > 12 {
        return u32::MAX;
    }
    for (xx, yy) in [
        (x.saturating_sub(1), y),
        ((x + 1).min(frame.width() - 1), y),
        (x, y.saturating_sub(1)),
        (x, (y + 1).min(frame.height() - delta - 1)),
    ] {
        error += color_diff(frame.get_pixel(xx, yy), previous.get_pixel(xx, yy + delta));
    }
    error
}

fn frames_equal(a: &RgbaImage, b: &RgbaImage) -> bool {
    // Count changed pixels rather than averaging over the entire selection: a small
    // scrolling panel must not disappear in a large static desktop or white background.
    let allowance = (a.width() as u64 * a.height() as u64 / 20_000).max(2);
    a.pixels()
        .zip(b.pixels())
        .filter(|(a, b)| color_diff(a, b) > 12)
        .take(allowance as usize + 1)
        .count()
        <= allowance as usize
}

/// Vote for one vertical translation using changed, textured patches. Static chrome
/// contributes no votes; flat white text backgrounds cannot manufacture an overlap.
fn detect_scroll(previous: &RgbaImage, frame: &RgbaImage) -> Option<(u32, ScrollArea)> {
    let (w, h) = frame.dimensions();
    if w < 8 || h < 16 {
        return None;
    }
    let mut changes = ScrollArea {
        left: w,
        top: h,
        right: 0,
        bottom: 0,
    };
    for y in 0..h {
        for x in 0..w {
            if color_diff(frame.get_pixel(x, y), previous.get_pixel(x, y)) > 12 {
                changes.left = changes.left.min(x);
                changes.right = changes.right.max(x + 1);
                changes.top = changes.top.min(y);
                changes.bottom = changes.bottom.max(y + 1);
            }
        }
    }
    if changes.right <= changes.left || changes.bottom <= changes.top {
        return None;
    }
    let mut anchors = Vec::new();
    let cell_w = (changes.right - changes.left).div_ceil(20).max(4);
    let cell_h = (changes.bottom - changes.top).div_ceil(20).max(4);
    for cy in (changes.top.max(1)..changes.bottom.min(h - 1)).step_by(cell_h as usize) {
        for cx in (changes.left.max(1)..changes.right.min(w - 1)).step_by(cell_w as usize) {
            let mut best = None;
            for y in cy..(cy + cell_h).min(h - 1) {
                for x in cx..(cx + cell_w).min(w - 1) {
                    let p = frame.get_pixel(x, y);
                    if color_diff(p, previous.get_pixel(x, y)) <= 12 {
                        continue;
                    }
                    let contrast = color_diff(p, frame.get_pixel(x + 1, y))
                        + color_diff(p, frame.get_pixel(x, y + 1));
                    if contrast >= 24 && best.is_none_or(|(_, _, score)| contrast > score) {
                        best = Some((x, y, contrast));
                    }
                }
            }
            if let Some((x, y, _)) = best {
                anchors.push((x, y));
            }
        }
    }
    if anchors.len() < 4 {
        return None;
    }
    let voting_bottom = anchors.iter().map(|&(_, y)| y + 2).max()?.min(h);
    let mut best = None;
    for delta in 1..h - 8 {
        let mut eligible = 0;
        let mut matches = 0;
        let mut error = 0u64;
        for &(x, y) in &anchors {
            if y + delta + 1 >= voting_bottom {
                continue;
            }
            eligible += 1;
            let diff = patch_error(previous, frame, x, y, delta);
            if diff <= 40 {
                matches += 1;
                error += diff as u64;
            }
        }
        // Require several independent features and a majority of overlapping patches.
        if matches < 4 || matches * 5 < eligible * 3 {
            continue;
        }
        if best.is_none_or(|(count, err, _)| matches > count || (matches == count && error < err)) {
            best = Some((matches, error, delta));
        }
    }
    let (_, _, delta) = best?;
    let mut area = ScrollArea {
        left: w,
        top: h,
        right: 0,
        bottom: 0,
    };
    // Locate the translated content at native pixel resolution (not the coarse votes).
    for y in 0..h - delta {
        for x in 0..w {
            let p = frame.get_pixel(x, y);
            if color_diff(p, previous.get_pixel(x, y)) > 12
                && patch_error(previous, frame, x, y, delta) <= 40
                // A disappearing caret leaves flat background which matches almost
                // anywhere. Only translated edges may enlarge the scrolling region.
                && color_diff(p, frame.get_pixel((x + 1).min(w - 1), y))
                    + color_diff(p, frame.get_pixel(x, (y + 1).min(h - 1))) >= 24
            {
                area.left = area.left.min(x);
                area.right = area.right.max(x + 1);
                area.top = area.top.min(y);
                area.bottom = area.bottom.max(y + delta + 1);
            }
        }
    }
    if area.right <= area.left || area.bottom <= area.top + delta {
        return None;
    }
    // Preserve changed incoming rows too. Only inspect the moving columns, so a
    // blinking icon in the surrounding toolbar cannot turn it into scrolling content.
    for y in area.top..h {
        if (area.left..area.right)
            .any(|x| color_diff(frame.get_pixel(x, y), previous.get_pixel(x, y)) > 12)
        {
            area.bottom = area.bottom.max(y + 1);
        }
    }
    // Add a little plain padding without crossing a fixed border, heading or sidebar.
    // It is deliberately conservative: unrelated stationary content is never repeated.
    let fixed = |x: u32, y: u32| {
        y + delta < h
            && color_diff(frame.get_pixel(x, y), previous.get_pixel(x, y)) <= 12
            && color_diff(frame.get_pixel(x, y), previous.get_pixel(x, y + delta)) > 12
    };
    for _ in 0..12 {
        if area.left > 0
            && !(area.top..area.bottom.saturating_sub(delta)).any(|y| fixed(area.left - 1, y))
        {
            area.left -= 1;
        } else {
            break;
        }
    }
    for _ in 0..12 {
        if area.right < w
            && !(area.top..area.bottom.saturating_sub(delta)).any(|y| fixed(area.right, y))
        {
            area.right += 1;
        } else {
            break;
        }
    }
    for _ in 0..12 {
        if area.top > 0 && !(area.left..area.right).any(|x| fixed(x, area.top - 1)) {
            area.top -= 1;
        } else {
            break;
        }
    }
    Some((delta, area))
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
    fn slow_loading_does_not_finish_before_the_wait_budget() {
        let page=tall_image(128,500);
        let first=image::imageops::crop_imm(&page,0,0,128,150).to_image();
        let next=image::imageops::crop_imm(&page,0,40,128,150).to_image();
        let start=Instant::now();
        let mut detector=EndDetector::new(&first,start,Duration::from_secs(10));
        for second in 1..9 {
            detector.wheel_attempt();detector.observe(&first,start+Duration::from_secs(second));
            assert!(!detector.reached_end(start+Duration::from_secs(second)));
        }
        assert!(!detector.observe(&next,start+Duration::from_secs(9)));
        assert!(!detector.reached_end(start+Duration::from_secs(11)));
        for second in 10..=19 {
            let mut frame=next.clone();
            for y in 12..18 {for x in 10..16 {frame.put_pixel(x,y,Rgba([second as u8*10,0,255,255]));}}
            detector.wheel_attempt();detector.observe(&frame,start+Duration::from_secs(second));
        }
        assert!(detector.reached_end(start+Duration::from_secs(19)));
        detector.reset(start+Duration::from_secs(20));
        assert!(!detector.reached_end(start+Duration::from_secs(50)));
    }

    #[test]
    fn time_without_real_scroll_attempts_never_finishes() {
        let first=tall_image(128,150);let start=Instant::now();
        let mut detector=EndDetector::new(&first,start,Duration::from_secs(3));
        assert!(detector.observe(&first,start+Duration::from_secs(60)));
        assert!(!detector.reached_end(start+Duration::from_secs(60)));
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

    fn panel_frame(page:&RgbaImage, offset:u32, rect:(u32,u32,u32,u32), size:(u32,u32))->RgbaImage {
        let mut frame=tall_image(size.0,size.1);
        let (x,y,w,h)=rect;
        image::imageops::replace(&mut frame,&image::imageops::crop_imm(page,0,offset,w,h).to_image(),x as i64,y as i64);
        frame
    }

    #[test]
    fn embedded_panel_stitches_pixels_and_keeps_header_footer_once() {
        let page=tall_image(96,500);
        let rect=(170,29,96,160);let size=(340,230);
        let first=panel_frame(&page,0,rect,size);
        let mut st=Stitcher::new(Direction::Vertical,first.clone());
        for offset in [37,74,111,148] {
            assert_eq!(st.feed(&panel_frame(&page,offset,rect,size)),StitchResult::Appended(37));
        }
        let out=st.image();
        assert_eq!(out.dimensions(),(96,230+148));
        let mut expected=RgbaImage::new(96,230+148);
        image::imageops::replace(&mut expected,&image::imageops::crop_imm(&first,170,0,96,29).to_image(),0,0);
        image::imageops::replace(&mut expected,&image::imageops::crop_imm(&page,0,0,96,160+148).to_image(),0,29);
        image::imageops::replace(&mut expected,&image::imageops::crop_imm(&first,170,189,96,41).to_image(),0,189+148);
        assert_eq!(out,expected);
        assert_eq!(st.scroll_point(),Some((218,109)));
        assert_eq!(st.feed(&panel_frame(&page,148,rect,size)),StitchResult::NoChange);
        assert_eq!(st.preview(96,1000),out);
    }

    #[test]
    fn small_scroll_panel_is_not_averaged_into_static_surroundings() {
        let page=tall_image(40,180);let rect=(400,190,40,55);let size=(700,500);
        let mut st=Stitcher::new(Direction::Vertical,panel_frame(&page,0,rect,size));
        assert_eq!(st.feed(&panel_frame(&page,17,rect,size)),StitchResult::Appended(17));
        assert_eq!(st.scroll_point(),Some((420,217)));
        assert_eq!(st.image().width(),40);
    }

    #[test]
    fn large_scroll_in_a_short_panel_uses_the_panel_overlap() {
        let page=tall_image(80,380);let rect=(210,240,80,120);let size=(600,650);
        let mut st=Stitcher::new(Direction::Vertical,panel_frame(&page,0,rect,size));
        assert_eq!(st.feed(&panel_frame(&page,75,rect,size)),StitchResult::Appended(75));
        let out=st.image();
        for y in 0..195 {for x in 0..80 {
            assert_eq!(out.get_pixel(x,240+y),page.get_pixel(x,y));
        }}
    }

    #[test]
    fn sparse_text_and_blank_rows_do_not_create_false_one_pixel_scrolls() {
        let mut page=RgbaImage::from_pixel(130,600,Rgba([248,248,248,255]));
        for line in 0..26u32 {
            for y in line*22+6..line*22+12 {
                for x in 16..110 {if (x*17+line*23)%31<9 {
                    page.put_pixel(x,y,Rgba([20+(line*7) as u8,32,44,255]));
                }}
            }
        }
        let rect=(80,24,130,180);let size=(260,240);
        let mut st=Stitcher::new(Direction::Vertical,panel_frame(&page,0,rect,size));
        for offset in [31,62,93,124] {
            assert_eq!(st.feed(&panel_frame(&page,offset,rect,size)),StitchResult::Appended(31));
        }
        // Compare the inner scrolling pixels, including all the blank rows at the seams.
        let out=&st.acc;
        for y in 24..24+180+124 {for x in 96..190 {
            assert_eq!(out.get_pixel(x,y),page.get_pixel(x-80,y-24),"{x},{y}");
        }}
    }

    #[test]
    fn unrelated_animation_never_appends_or_replaces_the_reference() {
        let first=tall_image(240,200);let mut st=Stitcher::new(Direction::Vertical,first.clone());
        let mut animated=first.clone();
        for y in 3..10 {for x in 220..229 {animated.put_pixel(x,y,Rgba([255,0,0,255]));}}
        assert_eq!(st.feed(&animated),StitchResult::NoMatch);
        assert_eq!(st.image(),first);
        assert_eq!(st.feed(&RgbaImage::new(240,201)),StitchResult::NoMatch);
    }

    #[test]
    fn a_disappearing_caret_outside_the_panel_does_not_expand_the_scroll_area() {
        let page=tall_image(140,350);let rect=(80,60,140,150);let size=(300,260);
        let make=|offset| {
            let mut frame=panel_frame(&page,offset,rect,size);
            for y in 0..60 {for x in 0..300 {frame.put_pixel(x,y,Rgba([255,255,255,255]));}}
            frame
        };
        let mut first=make(0);
        for y in 15..29 {first.put_pixel(20,y,Rgba([0,0,0,255]));}
        let mut st=Stitcher::new(Direction::Vertical,first);
        assert_eq!(st.feed(&make(30)),StitchResult::Appended(30));
        assert_eq!(st.image().width(),140);
        assert_eq!(st.scroll_point(),Some((150,135)));
        let out=st.image();
        for y in 0..180 {for x in 0..140 {
            assert_eq!(out.get_pixel(x,60+y),page.get_pixel(x,y));
        }}
    }
}
