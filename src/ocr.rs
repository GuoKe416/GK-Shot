//! Local Windows OCR with text-friendly preprocessing and overlapping tiles.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::time::{Duration, Instant};

use image::{imageops, GrayImage, Luma, RgbaImage};
use serde::Deserialize;

use crate::util::{app_data_dir, now_stamp};

const OCR_SCRIPT: &str = include_str!("../assets/ocr.ps1");
const TILE: u32 = 1200;
const TILE_WIDTH: u32 = 4096;
const CONTEXT: u32 = 96;
const PAD: u32 = 24;
static JOB_SEQ: AtomicU64 = AtomicU64::new(1);

/// The same eleven languages offered by translation, plus general Chinese/English/Japanese recognition.
pub const LANGUAGES: &[(&str,&str)] = &[
    ("", "自动（中英日）"), ("zh-Hans","简体中文"), ("zh-Hant","繁體中文"),
    ("en","English"), ("ja","日本語"), ("ko","한국어"), ("fr","Français"),
    ("de","Deutsch"), ("es","Español"), ("pt","Português"), ("it","Italiano"), ("ru","Русский"),
];
pub fn language_options(lang: crate::config::Lang) -> Vec<(String,&'static str)> {
    LANGUAGES.iter().map(|&(code,label)| (code.to_string(), if code.is_empty() && lang==crate::config::Lang::En {"Auto (Chinese / English / Japanese)"} else {label})).collect()
}

#[derive(Debug)]
pub enum OcrMsg {
    Done(Result<(Document, RgbaImage), String>),
}

struct JobDir(PathBuf);
impl Drop for JobDir {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[derive(Clone)]
struct Tile {
    path: PathBuf,
    original: PathBuf,
    origin: (u32, u32),
    core: (u32, u32, u32, u32),
    prepared_size: (u32, u32),
    scale: f32,
}

#[derive(Deserialize)]
struct TileResult {
    width: f32,
    height: f32,
    lines: Vec<LineResult>,
}
#[derive(Deserialize)]
struct LineResult { words: Vec<Word> }
#[derive(Debug, Clone, Deserialize)]
pub struct Word { pub text: String, pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

#[derive(Debug, Default)]
pub struct Document {
    pub text: String,
    pub blocks: Vec<Word>,
    pub row_ends: Vec<usize>,
}

pub fn recognize_async(img: RgbaImage, language: String, tx: Sender<OcrMsg>) {
    std::thread::spawn(move || {
        let _ = tx.send(OcrMsg::Done(recognize_document(&img, &language).map(|doc| (doc, img))));
    });
}

/// Flatten transparency, normalize polarity/contrast and enlarge antialiased text.
fn prepare(img: &RgbaImage) -> (GrayImage, f32) {
    let mut gray = GrayImage::new(img.width(), img.height());
    let mut histogram = [0u32; 256];
    let mut border = Vec::new();
    for (x, y, pixel) in img.enumerate_pixels() {
        let alpha = pixel[3] as f32 / 255.0;
        let luminance = 0.2126 * pixel[0] as f32 + 0.7152 * pixel[1] as f32 + 0.0722 * pixel[2] as f32;
        let value = (luminance * alpha + 255.0 * (1.0 - alpha)).round() as u8;
        gray.put_pixel(x, y, Luma([value]));
        histogram[value as usize] += 1;
        if x == 0 || y == 0 || x + 1 == img.width() || y + 1 == img.height() { border.push(value); }
    }
    border.sort_unstable();
    let dark = border.get(border.len() / 2).copied().unwrap_or(255) < 128;
    let percentile = |count: u32| -> u8 {
        let mut total = 0;
        for (value, &n) in histogram.iter().enumerate() {
            total += n;
            if total > count { return value as u8; }
        }
        255
    };
    let count = img.width() * img.height();
    let mut low = percentile(count / 200);
    let mut high = percentile(count * 199 / 200);
    if high.saturating_sub(low) < 32 { low = 0; high = 255; }
    for pixel in gray.pixels_mut() {
        let value = ((pixel[0] as f32 - low as f32) * 255.0 / (high - low) as f32).clamp(0.0, 255.0) as u8;
        pixel[0] = if dark { 255 - value } else { value };
    }
    let scale = if img.height() < 180 { 3.0 } else { 2.0 };
    let enlarged = imageops::resize(&gray, (img.width() as f32 * scale) as u32, (img.height() as f32 * scale) as u32, imageops::FilterType::Lanczos3);
    let mut padded = GrayImage::from_pixel(enlarged.width() + PAD * 2, enlarged.height() + PAD * 2, Luma([255]));
    imageops::replace(&mut padded, &enlarged, PAD as i64, PAD as i64);
    (padded, scale)
}

fn prepare_tiles(img: &RgbaImage, dir: &Path) -> Result<Vec<Tile>, String> {
    let mut tiles = Vec::new();
    for y in (0..img.height()).step_by(TILE as usize) {
        for x in (0..img.width()).step_by(TILE_WIDTH as usize) {
            let x0 = x.saturating_sub(CONTEXT);
            let y0 = y.saturating_sub(CONTEXT);
            let x1 = (x + TILE_WIDTH + CONTEXT).min(img.width());
            let y1 = (y + TILE + CONTEXT).min(img.height());
            let crop = imageops::crop_imm(img, x0, y0, x1 - x0, y1 - y0).to_image();
            let original = dir.join(format!("source_{}.png", tiles.len()));
            crop.save(&original).map_err(|e| e.to_string())?;
            let scale=if crop.height()<180 {3.} else {2.};
            let prepared_size=((crop.width() as f32*scale) as u32+PAD*2,(crop.height() as f32*scale) as u32+PAD*2);
            let path = dir.join(format!("tile_{}.png", tiles.len()));
            tiles.push(Tile {
                path, original, origin: (x0, y0), core: (x, y, (x + TILE_WIDTH).min(img.width()), (y + TILE).min(img.height())),
                prepared_size, scale,
            });
        }
    }
    Ok(tiles)
}

pub fn recognize_blocking(img: &RgbaImage, language: &str) -> Result<String, String> {
    recognize_document(img, language).map(|doc| doc.text)
}

pub fn recognize_document(img: &RgbaImage, language: &str) -> Result<Document, String> {
    if img.width() == 0 || img.height() == 0 { return Err("OCR image is empty".into()); }
    let seq = JOB_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = JobDir(app_data_dir().join("ocr").join(format!("job_{}_{seq}", now_stamp())));
    fs::create_dir_all(&dir.0).map_err(|e| e.to_string())?;
    let tiles = prepare_tiles(img, &dir.0)?;
    let language = language.trim();
    let results = if let Some(engine) = rapid_engine_dir() {
        recognize_rapid(&tiles, &dir.0, &engine, language)?
    } else {
        recognize_windows(&tiles, language, &dir.0)?
    };
    Ok(assemble(&tiles, results))
}

fn rapid_engine_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let bundled = exe_dir.join("ocr");
    if bundled.join("RapidOCR-json.exe").is_file() { return Some(bundled); }
    #[cfg(debug_assertions)]
    {
        let development = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/ocr");
        if development.join("RapidOCR-json.exe").is_file() { return Some(development); }
    }
    None
}

fn recognition_model(language: &str) -> Result<(&'static str,&'static str),String> {
    let code=language.trim().to_lowercase();
    Ok(match code.as_str() {
        "" | "zh" | "zh-hans" | "zh-cn" | "zh-hans-cn" | "zh-hant" | "zh-tw" | "zh-hk" | "zh-hant-tw" => ("ch_PP-OCRv5_rec_mobile.onnx","ppocrv5_dict.txt"),
        _ => match code.split('-').next().unwrap_or("") {
            "en" | "ja" => ("ch_PP-OCRv5_rec_mobile.onnx","ppocrv5_dict.txt"),
            "ko" => ("korean_PP-OCRv5_rec_mobile.onnx","ppocrv5_korean_dict.txt"),
            "ru" => ("cyrillic_PP-OCRv5_rec_mobile.onnx","ppocrv5_cyrillic_dict.txt"),
            "fr" | "de" | "es" | "pt" | "it" => ("latin_PP-OCRv5_rec_mobile.onnx","ppocrv5_latin_dict.txt"),
            _=>return Err(format!("Unsupported OCR language: {language}")),
        }
    })
}

/// One model stays warm between requests. Language changes replace it; idle engines are reaped.
struct RapidRequest {
    tiles: Vec<Tile>, engine: PathBuf, language: String,
    reply: Sender<Result<Vec<TileResult>,String>>,
}
struct Worker(std::process::Child);
impl Drop for Worker {
    fn drop(&mut self) {let _=self.0.kill();let _=self.0.wait();}
}
struct RapidProcess {
    _child: Worker,
    stdin: std::process::ChildStdin,
    rx: std::sync::mpsc::Receiver<String>,
    key: (PathBuf,&'static str),
    _job: std::os::windows::io::OwnedHandle,
}
fn recognize_rapid(tiles: &[Tile], _dir: &Path, engine: &Path, language: &str) -> Result<Vec<TileResult>, String> {
    static SERVICE: std::sync::OnceLock<Sender<RapidRequest>>=std::sync::OnceLock::new();
    let service=SERVICE.get_or_init(|| {
        let (tx,requests)=channel::<RapidRequest>();
        std::thread::spawn(move || {
            let mut process:Option<RapidProcess>=None;
            loop {
                let request=match requests.recv_timeout(Duration::from_secs(120)) {
                    Ok(r)=>r,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout)=>{process=None;continue;},
                    Err(_)=>break,
                };
                let result=(|| {
                    let (model,keys)=recognition_model(&request.language)?;
                    if !process.as_ref().is_some_and(|p|p.key==(request.engine.clone(),model)) {
                        process=None;
                        process=Some(RapidProcess::start(&request.engine,model,keys)?);
                    }
                    process.as_mut().unwrap().recognize(&request.tiles)
                })();
                if result.is_err() {process=None;}
                let _=request.reply.send(result);
            }
        });
        tx
    });
    let (reply,rx)=channel();
    service.send(RapidRequest {tiles:tiles.to_vec(),engine:engine.into(),language:language.into(),reply}).map_err(|e|e.to_string())?;
    rx.recv().map_err(|e|e.to_string())?
}
impl RapidProcess {
fn start(engine:&Path,model:&'static str,keys:&str)->Result<Self,String> {
    for file in [model,keys] {
        if !engine.join("models").join(file).is_file() {return Err(format!("Missing offline OCR model: {file}. Please install the complete GK-Shot package."));}
    }
    let mut cmd=Command::new(engine.join("RapidOCR-json.exe"));
    cmd.current_dir(engine).args([
        "--ensureAscii=1","--det=ch_PP-OCRv4_det_infer.onnx",&format!("--rec={model}"),
        &format!("--keys={keys}"),"--maxSideLen=4096","--numThread=4",
    ]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    use std::os::windows::{process::CommandExt,io::{AsRawHandle,FromRawHandle,OwnedHandle}};
    cmd.creation_flags(0x0800_0000);
    let mut child=Worker(cmd.spawn().map_err(|e|format!("Cannot start OCR engine: {e}"))?);
    // Closing the app also closes this job handle, so a warm engine cannot become an orphan.
    let job=unsafe {
        use windows_sys::Win32::System::JobObjects::*;
        let raw=CreateJobObjectW(std::ptr::null(),std::ptr::null());
        if raw.is_null() {return Err(std::io::Error::last_os_error().to_string());}
        let job=OwnedHandle::from_raw_handle(raw);
        let mut info:JOBOBJECT_EXTENDED_LIMIT_INFORMATION=std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(raw,JobObjectExtendedLimitInformation,&info as *const _ as _,std::mem::size_of_val(&info) as u32)==0
            || AssignProcessToJobObject(raw,child.0.as_raw_handle())==0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        job
    };
    let stdin=child.0.stdin.take().ok_or("OCR input unavailable")?;
    let stdout=child.0.stdout.take().ok_or("OCR output unavailable")?;
    let (tx,rx)=channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            match line {Ok(line) if line.starts_with('{')=>{if tx.send(line).is_err(){break;}},Err(_)=>break,_=>{}}
        }
    });
    Ok(Self {_child:child,stdin,rx,key:(engine.into(),model),_job:job})
}
fn recognize(&mut self, tiles:&[Tile])->Result<Vec<TileResult>,String> {
    let stdin=&mut self.stdin;
    let rx=&self.rx;
    let started = Instant::now();
    let mut results = Vec::new();
    for tile in tiles {
        let mut recognize = |path: &Path, enhanced: bool| -> Result<(TileResult, f64), String> {
            let request = serde_json::json!({"image_path": path});
            writeln!(stdin, "{request}").and_then(|_| stdin.flush()).map_err(|e| e.to_string())?;
            let remaining = Duration::from_secs(75).saturating_sub(started.elapsed());
            let output = rx.recv_timeout(remaining).map_err(|e| format!("OCR engine stopped or timed out: {e}"))?;
            let result: serde_json::Value = serde_json::from_str(&output).map_err(|e| e.to_string())?;
            match result["code"].as_i64() {
                Some(101) => return Ok((TileResult { width: tile.prepared_size.0 as f32, height: tile.prepared_size.1 as f32, lines: Vec::new() }, 0.0)),
                Some(100) => {}
                _ => return Err(format!("OCR engine: {}", result["data"])),
            }
            let mut lines = Vec::new();
            let mut confidence = 0.0;
            let blocks = result["data"].as_array().ok_or("Invalid OCR blocks")?;
            for block in blocks {
                let corners: Vec<[f32; 2]> = serde_json::from_value(block["box"].clone()).map_err(|e| e.to_string())?;
                let x = corners.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
                let y = corners.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
                let w = corners.iter().map(|p| p[0]).fold(f32::MIN, f32::max) - x;
                let h = corners.iter().map(|p| p[1]).fold(f32::MIN, f32::max) - y;
                let (scale, pad) = if enhanced { (1.0, 0.0) } else { (tile.scale, PAD as f32) };
                lines.push(LineResult { words: vec![Word {
                    text: block["text"].as_str().unwrap_or_default().to_string(),
                    x: x * scale + pad, y: y * scale + pad, w: w * scale, h: h * scale,
                }] });
                confidence += block["score"].as_f64().unwrap_or(0.0);
            }
            Ok((TileResult { width: tile.prepared_size.0 as f32, height: tile.prepared_size.1 as f32, lines }, confidence / blocks.len().max(1) as f64))
        };
        let (mut result, score) = recognize(&tile.original, false)?;
        if score < 0.85 {
            ensure_enhanced(tile)?;
            let (enhanced, enhanced_score) = recognize(&tile.path, true)?;
            if enhanced_score > score { result = enhanced; }
        }
        results.push(result);
    }
    Ok(results)
}
}

fn ensure_enhanced(tile:&Tile)->Result<(),String> {
    if !tile.path.is_file() {
        let crop=image::open(&tile.original).map_err(|e|e.to_string())?.into_rgba8();
        prepare(&crop).0.save(&tile.path).map_err(|e|format!("OCR image: {e}"))?;
    }
    Ok(())
}

fn recognize_windows(tiles: &[Tile], language: &str, dir: &Path) -> Result<Vec<TileResult>, String> {
    for tile in tiles {ensure_enhanced(tile)?;}
    let script = dir.join("recognize.ps1");
    fs::write(&script, OCR_SCRIPT).map_err(|e| e.to_string())?;
    let manifest = dir.join("images.json");
    let paths: Vec<&PathBuf> = tiles.iter().map(|t| &t.path).collect();
    fs::write(&manifest, serde_json::to_vec(&paths).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let output_path = dir.join("result.json");
    let error_path = dir.join("error.txt");
    let output_file = fs::File::create(&output_path).map_err(|e| e.to_string())?;
    let error_file = fs::File::create(&error_path).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NoLogo", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script).arg("-Manifest").arg(&manifest).arg("-Language").arg(language.trim())
        .stdout(Stdio::from(output_file)).stderr(Stdio::from(error_file));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().map_err(|e| format!("Cannot start Windows OCR: {e}"))?;
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() < Duration::from_secs(75) => std::thread::sleep(Duration::from_millis(25)),
            state => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match state { Err(e) => e.to_string(), _ => "OCR timed out after 75 seconds".into() });
            }
        }
    };
    if !status.success() {
        return Err(fs::read_to_string(error_path).unwrap_or_else(|_| "Windows OCR failed".into()).trim().to_string());
    }
    let output = fs::read_to_string(output_path).map_err(|e| e.to_string())?;
    let results: Vec<TileResult> = serde_json::from_str(output.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Invalid OCR result: {e}"))?;
    if results.len() != tiles.len() { return Err("Incomplete OCR result".into()); }
    Ok(results)
}

fn assemble(tiles: &[Tile], results: Vec<TileResult>) -> Document {
    let mut lines: Vec<Vec<Word>> = Vec::new();
    for (tile, result) in tiles.iter().zip(results) {
        for line in result.lines {
            let words: Vec<Word> = line.words.into_iter().filter_map(|mut word| {
                word.x = tile.origin.0 as f32 + (word.x * tile.prepared_size.0 as f32 / result.width - PAD as f32) / tile.scale;
                word.y = tile.origin.1 as f32 + (word.y * tile.prepared_size.1 as f32 / result.height - PAD as f32) / tile.scale;
                word.w *= tile.prepared_size.0 as f32 / result.width / tile.scale;
                word.h *= tile.prepared_size.1 as f32 / result.height / tile.scale;
                let (cx, cy) = (word.x + word.w * 0.5, word.y + word.h * 0.5);
                (cx >= tile.core.0 as f32 && cy >= tile.core.1 as f32 && cx < tile.core.2 as f32 && cy < tile.core.3 as f32).then_some(word)
            }).collect();
            if !words.is_empty() { lines.push(words); }
        }
    }
    let center = |line: &[Word]| line.iter().map(|w| w.y + w.h * 0.5).sum::<f32>() / line.len() as f32;
    lines.sort_by(|a, b| center(a).total_cmp(&center(b)));
    let mut rows: Vec<Vec<Word>> = Vec::new();
    for words in lines {
        if let Some(row) = rows.last_mut() {
            let height = row.iter().chain(&words).map(|w| w.h).fold(f32::MAX, f32::min);
            if (center(row) - center(&words)).abs() < height * 0.4 {
                row.extend(words);
                continue;
            }
        }
        rows.push(words);
    }
    let mut doc = Document::default();
    for mut words in rows {
        words.sort_by(|a,b| a.x.total_cmp(&b.x));
        let mut merged: Vec<Word> = Vec::new();
        for word in words {
            if let Some(previous) = merged.last_mut() {
                let overlap = previous.x + previous.w - word.x;
                if overlap > 0.0 {
                    let left: Vec<char> = previous.text.chars().collect();
                    let right: Vec<char> = word.text.chars().collect();
                    let limit = ((left.len() as f32 * overlap / previous.w.max(1.0)).ceil() as usize + 4)
                        .min(left.len()).min(right.len());
                    if let Some(shared) = (1..=limit).rev().find(|&n| left[left.len()-n..] == right[..n]) {
                        previous.text.extend(right.into_iter().skip(shared));
                        previous.w = (word.x + word.w).max(previous.x + previous.w) - previous.x;
                        continue;
                    }
                }
            }
            merged.push(word);
        }
        let row_start = doc.blocks.len();
        let mut line = String::new();
        let mut previous: Option<&Word> = None;
        for word in &merged {
            if word.text.trim().is_empty() || word.w <= 0.0 || word.h <= 0.0 { continue; }
            let mut join = None;
            if let Some(prev) = previous {
                let gap = word.x - prev.x - prev.w;
                let cjk = |c: char| matches!(c as u32, 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF);
                let latin_words = prev.text.chars().last().is_some_and(|c| c.is_alphanumeric())
                    && word.text.chars().next().is_some_and(|c| c.is_alphanumeric());
                let both_cjk = prev.text.chars().last().is_some_and(cjk) && word.text.chars().next().is_some_and(cjk);
                if gap > prev.h.max(word.h) * 0.9 { line.push_str("  "); }
                else {
                    let sep = if !both_cjk && latin_words && gap > prev.h.min(word.h) * 0.22 { " " } else { "" };
                    line.push_str(sep);
                    join = Some(sep);
                }
            }
            if let Some(sep) = join {
                let block = doc.blocks.last_mut().unwrap();
                block.text.push_str(sep);
                block.text.push_str(&word.text);
                block.w = block.w.max(word.x + word.w - block.x);
                let bottom = (block.y + block.h).max(word.y + word.h);
                block.y = block.y.min(word.y);
                block.h = bottom - block.y;
            } else {
                doc.blocks.push(word.clone());
            }
            line.push_str(&word.text);
            previous = Some(word);
        }
        if doc.blocks.len() != row_start {
            if !doc.text.is_empty() { doc.text.push('\n'); }
            doc.text.push_str(&line);
            doc.row_ends.push(doc.blocks.len());
        }
    }
    doc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "manual OCR timing, uses bundled models"]
    fn recognition_timing() {
        for name in ["mixed-small", "mixed-low-contrast"] {
            let img=image::open(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/fixtures/ocr/{name}.png"))).unwrap().to_rgba8();
            for run in 1..=3 {
                let started=Instant::now();
                let doc=recognize_document(&img, "").unwrap();
                println!("OCR {name} run {run}: {} ms | {}",started.elapsed().as_millis(),doc.text.replace('\n'," "));
                assert!(!doc.text.is_empty());
            }
        }
    }

    #[test]
    fn all_eleven_languages_use_a_bundled_model_and_dictionary() {
        let engine=rapid_engine_dir().expect("Bundled OCR engine");
        for &(code,_) in LANGUAGES {
            let (model,keys)=recognition_model(code).unwrap();
            assert!(engine.join("models").join(model).is_file(),"{code}: {model}");
            assert!(engine.join("models").join(keys).is_file(),"{code}: {keys}");
        }
        assert_eq!(recognition_model("en-US").unwrap(),recognition_model("en").unwrap());
        assert_eq!(recognition_model("zh-Hant-TW").unwrap(),recognition_model("zh-Hant").unwrap());
        assert!(recognition_model("invalid").is_err());
    }

    #[test]
    #[cfg(windows)]
    fn bundled_models_recognize_all_eleven_languages() {
        let out=Path::new("target/multilingual-validation");fs::create_dir_all(out).unwrap();
        let cases=[
            ("zh-Hans","截图识别与翻译功能测试"),("zh-Hant","螢幕截圖與翻譯功能測試"),
            ("en","Hello world screen capture"),("ja","こんにちは世界の文字認識"),("ko","안녕하세요 화면 캡처 테스트"),
            ("fr","Bonjour le monde français"),("de","Grüße aus Deutschland"),("es","España traducción de texto"),
            ("pt","Olá mundo tradução de texto"),("it","Ciao mondo città italiana"),("ru","Привет мир проверка текста"),
        ];
        let mut failures=Vec::new();
        for (code,expected) in cases {
            let mut img=RgbaImage::from_pixel(980,110,image::Rgba([255,255,255,255]));
            crate::shape::draw_text(&mut img,expected,crate::util::Pt::new(22.,24.),42.,cpui::Color::hex(0x161D2B));
            img.save(out.join(format!("{code}.png"))).unwrap();
            let doc=recognize_document(&img,code).unwrap();
            println!("{code}: {}",doc.text);
            fs::write(out.join(format!("{code}.txt")),&doc.text).unwrap();
            let norm=|s:&str|s.chars().filter(|c|c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
            if norm(&doc.text)!=norm(expected) {failures.push(format!("{code}: {}",doc.text));}
            assert!(!doc.blocks.is_empty());
        }
        assert!(failures.is_empty(),"{}",failures.join("\n"));
    }

    #[test]
    fn tile_padding_resize_and_negative_detector_edges_map_back_to_source() {
        // Windows may downsample the prepared image; source tiles also overlap.
        let tile=Tile { path:PathBuf::new(),original:PathBuf::new(),origin:(4000,1104),core:(4096,1200,6000,2400),prepared_size:(2048,2048),scale:2. };
        let word=Word {text:"坐标测试".into(),x:(120.*2.+PAD as f32)/2.,y:(140.*2.+PAD as f32)/2.,w:240./2.,h:40./2.};
        let doc=assemble(&[tile],vec![TileResult{width:1024.,height:1024.,lines:vec![LineResult{words:vec![word]}]}]);
        let b=&doc.blocks[0];
        assert_eq!((b.x,b.y,b.w,b.h),(4120.,1244.,120.,20.));
    }

    #[test]
    fn preprocessing_flattens_alpha_and_normalizes_dark_background() {
        let img = RgbaImage::from_pixel(40, 20, image::Rgba([0, 0, 0, 0]));
        let (prepared, _) = prepare(&img);
        assert!(prepared.pixels().all(|p| p[0] == 255));
        let img = RgbaImage::from_pixel(40, 20, image::Rgba([24, 24, 24, 255]));
        let (prepared, _) = prepare(&img);
        assert!(prepared.get_pixel(PAD, PAD)[0] > 220);
    }

    #[test]
    #[cfg(windows)]
    fn winocr_blank_is_empty() {
        let img = RgbaImage::from_pixel(64, 64, image::Rgba([255, 255, 255, 255]));
        assert_eq!(recognize_blocking(&img, "").unwrap(), "");
    }

    #[test]
    #[cfg(windows)]
    fn winocr_small_mixed_text_regression() {
        let expected = "截图后可直接钉在屏幕上快捷键设置与文字识别GK-Shot2026OCRtest";
        for name in ["mixed-small", "mixed-dark", "mixed-low-contrast"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tools/fixtures/ocr/{name}.png"));
            let img = image::open(path).unwrap().to_rgba8();
            let text = recognize_blocking(&img, "").unwrap();
            println!("{name}: {text}");
            let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
            // Twelve-pixel glyphs have little detail: allow at most one substitution/deletion.
            let mut distance: Vec<usize> = (0..=expected.chars().count()).collect();
            for (i, a) in compact.chars().enumerate() {
                let mut diagonal = distance[0];
                distance[0] = i + 1;
                for (j, b) in expected.chars().enumerate() {
                    let above = distance[j + 1];
                    distance[j + 1] = (diagonal + usize::from(a != b)).min(above + 1).min(distance[j] + 1);
                    diagonal = above;
                }
            }
            assert!(*distance.last().unwrap() <= 1, "{name}: {text}");
        }
    }

    #[test]
    #[cfg(windows)]
    fn long_image_overlap_keeps_each_line_once() {
        let sample = image::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("tools/fixtures/ocr/mixed-low-contrast.png")).unwrap().to_rgba8();
        let mut image = RgbaImage::from_pixel(360, 1600, image::Rgba([236, 238, 242, 255]));
        for y in [20, 1180, 1430] { imageops::replace(&mut image, &sample, 0, y); }
        let text = recognize_blocking(&image, "").unwrap();
        assert_eq!(text.lines().count(), 9, "{text}");
        assert_eq!(text.matches("GK-Shot").count(), 3, "{text}");
        assert_eq!(text.matches("快捷键设置与文字识别").count(), 3, "{text}");
    }

    #[test]
    #[cfg(windows)]
    fn windows_fallback_preserves_english_text() {
        let mut image = RgbaImage::from_pixel(480, 90, image::Rgba([255, 255, 255, 255]));
        crate::shape::draw_text(&mut image, "Hello world 2026", crate::util::Pt::new(15.0, 10.0), 36.0, cpui::Color::hex(0x101010));
        let dir = JobDir(std::env::temp_dir().join(format!("gk-shot-ocr-test-{}", JOB_SEQ.fetch_add(1, Ordering::Relaxed))));
        fs::create_dir_all(&dir.0).unwrap();
        let tiles = prepare_tiles(&image, &dir.0).unwrap();
        let results = recognize_windows(&tiles, "", &dir.0).unwrap();
        assert_eq!(assemble(&tiles, results).text, "Hello world 2026");
    }

    #[test]
    #[cfg(windows)]
    fn wide_image_overlap_does_not_repeat_text() {
        let expected = "截图文字识别".repeat(40);
        let width = crate::shape::measure_text(&expected, 32.0).0.ceil() as u32 + 40;
        let mut image = RgbaImage::from_pixel(width, 90, image::Rgba([255, 255, 255, 255]));
        crate::shape::draw_text(&mut image, &expected, crate::util::Pt::new(20.0, 15.0), 32.0, cpui::Color::hex(0x101010));
        let text = recognize_blocking(&image, "").unwrap();
        assert_eq!(text.matches("截图").count(), 40, "{text}");
        assert_eq!(text.chars().filter(|c| !c.is_whitespace()).count(), expected.chars().count(), "{text}");
    }
}
