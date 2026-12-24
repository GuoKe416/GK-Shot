//! Bounded background decoding: drawing history never opens/decodes media on the UI thread.
use std::{collections::{HashMap, hash_map::DefaultHasher}, hash::{Hash, Hasher}, path::{Path, PathBuf},
    sync::mpsc::{sync_channel, channel, SyncSender, Receiver}, time::{Duration, SystemTime}};
use cpui::Bitmap;
use image::RgbaImage;

const WIDTH: u32 = 400;
const HEIGHT: u32 = 240;
#[derive(Clone)]
struct Request { path: String, stamp: u64, video: bool }
struct Entry { stamp: u64, bitmap: Option<Bitmap> }
pub struct Thumbnails {
    entries: HashMap<String, Entry>,
    tx: SyncSender<Request>,
    rx: Receiver<(Request, Option<RgbaImage>)>,
}
impl Thumbnails {
    pub fn new() -> Self {
        let (tx, requests) = sync_channel::<Request>(16);
        let (results, rx) = channel();
        std::thread::spawn(move || {
            while let Ok(request) = requests.recv() {
                let image = load(&request);
                if results.send((request, image)).is_err() { break; }
            }
        });
        Self { entries: HashMap::new(), tx, rx }
    }
    pub fn clear(&mut self) { self.entries.clear(); }
    pub fn poll(&mut self) {
        while let Ok((request, image)) = self.rx.try_recv() {
            if let Some(entry) = self.entries.get_mut(&request.path).filter(|e| e.stamp == request.stamp) {
                entry.bitmap = image.and_then(|im| Bitmap::from_rgba(im.width(), im.height(), im.into_raw()));
            }
        }
    }
    pub fn get(&mut self, path: &str, video: bool) -> Option<&Bitmap> {
        let metadata = std::fs::metadata(path).ok()?;
        let mut hash = DefaultHasher::new();
        // Version the disk cache when the preview format changes.
        (3, path, metadata.len(), metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH)).hash(&mut hash);
        let stamp = hash.finish();
        if !self.entries.get(path).is_some_and(|e| e.stamp == stamp) {
            let request = Request { path: path.into(), stamp, video };
            if self.tx.try_send(request).is_ok() {
                self.entries.insert(path.into(), Entry { stamp, bitmap: None });
            }
        }
        self.entries.get(path).filter(|e| e.stamp == stamp)?.bitmap.as_ref()
    }
}
fn load(request: &Request) -> Option<RgbaImage> {
    let cache = crate::util::app_data_dir().join("thumbnails");
    let output = cache.join(format!("{:016x}.png", request.stamp));
    if let Ok(image) = image::open(&output) { return Some(image.into_rgba8()); }
    std::fs::create_dir_all(&cache).ok()?;
    let image = if request.video { video_frame(Path::new(&request.path))? }
        else { image::open(&request.path).ok()?.into_rgba8() };
    let image = fit(&image);
    let _ = image.save(&output);
    Some(image)
}
fn fit(image: &RgbaImage) -> RgbaImage {
    let resized = crate::util::thumbnail(image, WIDTH, HEIGHT);
    let mut tile = RgbaImage::from_pixel(WIDTH, HEIGHT, image::Rgba([24, 28, 35, 255]));
    image::imageops::overlay(&mut tile, &resized, ((WIDTH-resized.width())/2) as i64, ((HEIGHT-resized.height())/2) as i64);
    tile
}
fn ffmpeg() -> Option<PathBuf> {
    let cached = gk_media_runtime::cached_directory().join("ffmpeg-shared.exe");
    if cached.is_file() { return Some(cached); }
    let suffix = "studio/resources/electron/native/bin/win32-x64/ffmpeg-shared.exe";
    let base = std::env::current_exe().ok()?;
    let packaged = base.parent()?.join(suffix);
    if packaged.is_file() { return Some(packaged); }
    #[cfg(debug_assertions)]
    {
        let dev = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/windows-x64").join(suffix);
        if dev.is_file() { return Some(dev); }
    }
    None
}
fn video_frame(path: &Path) -> Option<RgbaImage> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    // One scaled raw frame is small enough for the pipe buffer; drain concurrently.
    let mut child = Command::new(ffmpeg()?).args(["-v", "error", "-threads", "1", "-i"])
        .arg(path).args(["-frames:v", "1", "-an", "-vf", "scale=400:240:force_original_aspect_ratio=decrease,pad=400:240:(ow-iw)/2:(oh-ih)/2:color=0x181c23", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"])
        .creation_flags(0x08000000).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut pipe = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut bytes = Vec::new();
        pipe.by_ref().take((WIDTH * HEIGHT * 4 + 1) as u64).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    });
    let start = std::time::Instant::now();
    let success = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if start.elapsed() < Duration::from_secs(12) => std::thread::sleep(Duration::from_millis(20)),
            _ => { let _ = child.kill(); let _ = child.wait(); break false; }
        }
    };
    let bytes = reader.join().ok()??;
    success.then(|| RgbaImage::from_raw(WIDTH, HEIGHT, bytes)).flatten()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portrait_preview_preserves_aspect_and_centers() {
        let tile = fit(&RgbaImage::from_pixel(800, 1600, image::Rgba([255, 0, 0, 255])));
        assert_eq!(tile.dimensions(), (400, 240));
        assert_eq!(tile[(139, 120)][0], 24);
        assert_eq!(tile[(140, 120)][0], 255);
        assert_eq!(tile[(259, 120)][0], 255);
        assert_eq!(tile[(260, 120)][0], 24);
    }
    #[test]
    fn bundled_ffmpeg_produces_a_video_cover() {
        let Some(path) = std::env::var_os("GK_THUMBNAIL_TEST_VIDEO") else { return };
        let frame = video_frame(Path::new(&path)).expect("first video frame");
        assert_eq!(frame.dimensions(), (WIDTH, HEIGHT));
        assert!(frame.pixels().any(|p| p[0] != 24 || p[1] != 28));
        std::fs::create_dir_all("target/history-validation").unwrap();
        frame.save("target/history-validation/recording-cover.png").unwrap();
    }
}
