use crate::{http, ocr::Document, shape, util::Pt};
use image::{imageops, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    ptr::null_mut,
    sync::{
        mpsc::{self, Receiver},
        Arc,
    },
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Target {
    #[default]
    Simplified,
    Traditional,
    English,
    Japanese,
    Korean,
    French,
    German,
    Spanish,
    Portuguese,
    Italian,
    Russian,
}
use Target::*;
pub const LANGUAGES: &[(Target, &str)] = &[
    (Simplified, "简体中文"),
    (Traditional, "繁體中文"),
    (English, "English"),
    (Japanese, "日本語"),
    (Korean, "한국어"),
    (French, "Français"),
    (German, "Deutsch"),
    (Spanish, "Español"),
    (Portuguese, "Português"),
    (Italian, "Italiano"),
    (Russian, "Русский"),
];
impl Target {
    fn code(self) -> &'static str {
        match self {
            Simplified => "zh-Hans",
            Traditional => "zh-Hant",
            English => "en",
            Japanese => "ja",
            Korean => "ko",
            French => "fr",
            German => "de",
            Spanish => "es",
            Portuguese => "pt",
            Italian => "it",
            Russian => "ru",
        }
    }
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub target: Target,
    pub custom: bool,
    pub endpoint: String,
    pub protected_key: Vec<u8>,
}

// The key is scoped to the current Windows user. Never serialize the input field.
fn protect(mut data: Vec<u8>, decrypt: bool) -> Result<Vec<u8>, String> {
    if data.is_empty() {
        return Ok(data);
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if decrypt {
            CryptUnprotectData(
                &input,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptProtectData(
                &input,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(result)
    }
}
impl Settings {
    pub fn set_key(&mut self, key: &str) -> Result<(), String> {
        self.protected_key = protect(key.trim().as_bytes().to_vec(), false)?;
        Ok(())
    }
    fn batch(&self, texts: &[&str]) -> Result<Vec<String>, String> {
        let target = self.target.code();
        let response = if self.custom {
            let key = String::from_utf8(protect(self.protected_key.clone(), true)?)
                .map_err(|_| "Invalid API key")?;
            http::json(
                self.endpoint.trim(),
                Some(&json!({"q":texts,"source":"auto","target":target,"format":"text"})),
                &key,
            )?
        } else {
            http::json(
                &format!("https://edge.microsoft.com/translate/translatetext?to={target}"),
                Some(&json!(texts)),
                "",
            )?
        };
        decode(&response, texts.len())
    }
    fn translate(&self, mut texts: &[&str]) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        while !texts.is_empty() {
            let mut len = 0;
            let mut n = 0;
            for text in texts.iter().take(50) {
                len += text.encode_utf16().count();
                if len > 4500 {
                    break;
                }
                n += 1;
            }
            if n == 0 {
                return Err("Line exceeds 4500 characters".into());
            }
            out.extend(self.batch(&texts[..n])?);
            texts = &texts[n..];
        }
        Ok(out)
    }
}
fn decode(value: &Value, expected: usize) -> Result<Vec<String>, String> {
    let data = value
        .pointer("/data/translations")
        .or_else(|| value.get("translatedText"))
        .or_else(|| value.get("translations"))
        .unwrap_or(value);
    let items = data
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| std::slice::from_ref(data));
    if items.len() != expected {
        return Err("Incomplete translation".into());
    }
    items
        .iter()
        .map(|v| {
            v.pointer("/translations/0/text")
                .or_else(|| v.get("translatedText"))
                .or_else(|| v.get("text"))
                .unwrap_or(v)
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .ok_or_else(|| "Invalid translation".into())
        })
        .collect()
}

pub struct Source {
    pub doc: Document,
    pub image: RgbaImage,
}
pub struct ResultView {
    pub text: String,
    pub image: Option<RgbaImage>,
}
pub type Job = Receiver<Result<ResultView, String>>;
pub fn start(cfg: Settings, source: Arc<Source>, input: String, in_place: bool) -> Job {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let work = || -> Result<ResultView, String> {
            if in_place {
                let doc = &source.doc;
                let translated = cfg.translate(
                    &doc.blocks
                        .iter()
                        .map(|w| w.text.as_str())
                        .collect::<Vec<_>>(),
                )?;
                let mut text = String::new();
                let mut begin = 0;
                for &end in &doc.row_ends {
                    if begin > 0 {
                        text.push('\n')
                    }
                    text.push_str(&translated[begin..end].join("  "));
                    begin = end;
                }
                Ok(ResultView {
                    text,
                    image: Some(render(&source.image, doc, &translated)),
                })
            } else {
                let lines: Vec<_> = input.split('\n').filter(|s| !s.trim().is_empty()).collect();
                let translated = cfg.translate(&lines)?;
                let mut it = translated.iter();
                let text = input
                    .split('\n')
                    .map(|s| {
                        if s.trim().is_empty() {
                            s
                        } else {
                            it.next().unwrap().as_str()
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                Ok(ResultView { text, image: None })
            }
        };
        let _ = tx.send(work());
    });
    rx
}
fn render(original: &RgbaImage, doc: &Document, translated: &[String]) -> RgbaImage {
    let mut result = original.clone();
    for (block, text) in doc.blocks.iter().zip(translated) {
        if block.text.trim() == text.trim() {
            continue;
        }
        let x = block.x.floor().max(0.) as u32;
        let y = block.y.floor().max(0.) as u32;
        let right = ((block.x + block.w).ceil() as u32).min(original.width());
        let bottom = ((block.y + block.h).ceil() as u32).min(original.height());
        if right <= x + 1 || bottom <= y + 1 {
            continue;
        }
        let (w, h) = (right - x, bottom - y);
        // Median edge colour resists stray glyphs and nearby borders.
        let mut edge = Vec::new();
        for i in x..right {
            edge.push(original[(i, y)]);
            edge.push(original[(i, bottom - 1)]);
        }
        for j in y..bottom {
            edge.push(original[(x, j)]);
            edge.push(original[(right - 1, j)]);
        }
        let light = |p: &Rgba<u8>| p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114;
        let mid = edge.len() / 2;
        let bg = *edge.select_nth_unstable_by_key(mid, light).1;
        let fg = cpui::Color::hex(if light(&bg) > 140000 {
            0x14171c
        } else {
            0xfafafa
        });
        let text = text.replace(['\n', '\r'], " ");
        let (tw, th) = shape::measure_text(&text, 32.);
        // Extend into uniform empty space, stopping short of any adjacent content.
        let wanted = (tw * h as f32 / th.max(1.)).ceil() as u32;
        let mut width = w;
        while width < wanted && x + width + 2 < original.width() {
            if (y..bottom).any(|j| original[(x + width, j)] != bg) {
                break;
            }
            width += 1;
        }
        let width = w.max(width.saturating_sub(2));
        let mut patch = RgbaImage::from_pixel(width, h, bg);
        let scale = ((width as f32 - 1.) / tw.max(1.)).min(h as f32 / th.max(1.));
        let size = 32. * scale;
        shape::draw_text(
            &mut patch,
            &text,
            Pt::new(0., (h as f32 - th * scale) * 0.5),
            size,
            fg,
        );
        imageops::replace(&mut result, &patch, x as i64, y as i64);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migration_and_private_key() {
        let mut cfg: crate::config::AppConfig = serde_json::from_str(r#"{"lang":"En"}"#).unwrap();
        assert_eq!(cfg.translation.target, Simplified);
        cfg.translation.target = Japanese;
        cfg.translation.set_key("example-key").unwrap();
        let stored = serde_json::to_string(&cfg).unwrap();
        assert!(!stored.contains("example-key"));
        let loaded: crate::config::AppConfig = serde_json::from_str(&stored).unwrap();
        assert_eq!(loaded.translation.target, Japanese);
        assert_eq!(
            protect(loaded.translation.protected_key, true).unwrap(),
            b"example-key"
        );
    }
    #[test]
    fn custom_api_round_trip() {
        use std::io::{BufRead, BufReader, Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut cfg = Settings {
            endpoint: format!("http://{}/translate?test=1", server.local_addr().unwrap()),
            custom: true,
            target: Japanese,
            ..Default::default()
        };
        cfg.set_key("sample-only").unwrap();
        let worker = std::thread::spawn(move || {
            let (mut conn, _) = server.accept().unwrap();
            let mut input = BufReader::new(&conn);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert_ne!(input.read_line(&mut headers).unwrap(), 0);
            }
            let headers = headers.to_ascii_lowercase();
            assert!(headers.contains("post /translate?test=1 "));
            assert!(headers.contains("authorization: bearer sample-only"));
            let len = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut payload = vec![0; len];
            input.read_exact(&mut payload).unwrap();
            let data: Value = serde_json::from_slice(&payload).unwrap();
            assert_eq!(data["target"], "ja");
            assert_eq!(data["q"], json!(["Test"]));
            let reply = json!({"translatedText":["テスト"]}).to_string();
            write!(
                conn,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                reply.len(),
                reply
            )
            .unwrap();
        });
        assert_eq!(cfg.translate(&["Test"]).unwrap(), ["テスト"]);
        worker.join().unwrap();
    }
    #[test]
    fn response_contract() {
        assert!(decode(&json!(["ok", ""]), 2).is_err());
        assert!(decode(&json!(["only one"]), 2).is_err());
        assert_eq!(
            decode(&json!({"translatedText":["你好","世界"]}), 2).unwrap(),
            ["你好", "世界"]
        );
    }
    #[test]
    #[ignore = "requires Microsoft network access"]
    fn live_translation() {
        let mut cfg = Settings::default();
        let out = cfg.translate(&["Hello world", "Capture an image"]).unwrap();
        assert!(out[0].contains("世界"));
        cfg.target = English;
        let img = image::open("tools/fixtures/ocr/mixed-dark.png")
            .unwrap()
            .to_rgba8();
        let doc = crate::ocr::recognize_document(&img, "").unwrap();
        assert!(!doc.blocks.is_empty());
        let tr = cfg
            .translate(
                &doc.blocks
                    .iter()
                    .map(|b| b.text.as_str())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
        println!("{tr:?}");
        let result = render(&img, &doc, &tr);
        assert_ne!(result, img);
        assert_eq!(result.dimensions(), img.dimensions());
        result.save("target/translated-test.png").unwrap();
    }
}
