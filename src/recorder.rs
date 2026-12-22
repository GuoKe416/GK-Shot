//! Region recording to animated GIF. Frames are captured with GDI, downscaled, then encoded off-thread.

use std::fs::File;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use image::RgbaImage;

use crate::capture;
use crate::util::{resize_rgba, RectPx};

#[derive(Debug)]
pub enum RecMsg {
    Done(Result<RecDone, String>),
}

#[derive(Debug, Clone)]
pub struct RecDone {
    pub path: PathBuf,
    pub frames: usize,
    pub seconds: f32,
    pub bytes: u64,
    pub w: u32,
    pub h: u32,
}

pub struct Recording {
    pub rect: RectPx,
    pub fps: u32,
    pub max_seconds: u32,
    pub max_width: u32,
    pub cursor: bool,
    pub frames: Vec<RgbaImage>,
    pub start: Instant,
    pub last_frame: Instant,
    pub paused: bool,
    frame_interval: Duration,
    max_frames: usize,
}

impl Recording {
    pub fn new(rect: RectPx, fps: u32, max_seconds: u32, max_width: u32, cursor: bool) -> Self {
        let fps = fps.clamp(2, 20);
        let max_frames = ((max_seconds.max(1) * fps) as usize).min(300);
        Self {
            rect,
            fps,
            max_seconds,
            max_width: max_width.max(64),
            cursor,
            frames: Vec::new(),
            start: Instant::now(),
            last_frame: Instant::now() - Duration::from_secs(1),
            paused: false,
            frame_interval: Duration::from_millis((1000 / fps.max(1)) as u64),
            max_frames,
        }
    }

    pub fn elapsed_secs(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }

    pub fn is_full(&self) -> bool {
        self.frames.len() >= self.max_frames
    }

    /// Grab a frame if the frame interval elapsed. Returns true when a frame was captured.
    pub fn tick(&mut self) -> Result<bool, String> {
        if self.paused || self.is_full() {
            return Ok(false);
        }
        let now = Instant::now();
        if now.duration_since(self.last_frame) < self.frame_interval {
            return Ok(false);
        }
        self.last_frame = now;
        let img = capture::capture_rect(self.rect.x, self.rect.y, self.rect.w, self.rect.h, self.cursor)?;
        let img = resize_rgba(&img, self.max_width);
        self.frames.push(img);
        Ok(true)
    }

    pub fn finish(self) -> (Vec<RgbaImage>, u32) {
        (self.frames, self.fps)
    }
}

/// Encode frames into a GIF on a background thread.
pub fn encode_gif_async(frames: Vec<RgbaImage>, fps: u32, path: PathBuf, tx: Sender<RecMsg>) {
    std::thread::spawn(move || {
        let res = encode_gif(&frames, fps, &path);
        let _ = tx.send(RecMsg::Done(res));
    });
}

pub fn encode_gif(frames: &[RgbaImage], fps: u32, path: &std::path::Path) -> Result<RecDone, String> {
    if frames.is_empty() {
        return Err("没有录制到任何帧".into());
    }
    let w = frames[0].width();
    let h = frames[0].height();
    if w == 0 || h == 0 || w > u16::MAX as u32 || h > u16::MAX as u32 {
        return Err("帧尺寸无效".into());
    }
    let file = File::create(path).map_err(|e| e.to_string())?;
    let mut writer = std::io::BufWriter::new(file);
    let mut encoder = gif::Encoder::new(&mut writer, w as u16, h as u16, &[]).map_err(|e| e.to_string())?;
    encoder.set_repeat(gif::Repeat::Infinite).map_err(|e| e.to_string())?;
    let delay = ((100.0 / fps.max(1) as f32).round() as u16).max(2);
    for (i, frame) in frames.iter().enumerate() {
        if frame.width() != w || frame.height() != h {
            continue;
        }
        let mut rgba = frame.as_raw().clone();
        let mut gf = gif::Frame::from_rgba_speed(w as u16, h as u16, &mut rgba, 10);
        gf.delay = delay;
        gf.dispose = gif::DisposalMethod::Background;
        encoder.write_frame(&gf).map_err(|e| format!("第 {i} 帧编码失败: {e}"))?;
    }
    drop(encoder);
    let bytes = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    Ok(RecDone {
        path: path.to_path_buf(),
        frames: frames.len(),
        seconds: frames.len() as f32 / fps.max(1) as f32,
        bytes,
        w,
        h,
    })
}
