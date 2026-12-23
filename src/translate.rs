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
    for (index, (block, text)) in doc.blocks.iter().zip(translated).enumerate() {
        if block.text.trim() == text.trim() || text.trim().is_empty() { continue; }
        if ![block.x,block.y,block.w,block.h].iter().all(|n| n.is_finite()) || block.w <= 0. || block.h <= 0. { continue; }
        let x = (block.x.floor().max(0.) as u32).min(original.width());
        let y = (block.y.floor().max(0.) as u32).min(original.height());
        let right = ((block.x + block.w).ceil().max(0.) as u32).min(original.width());
        let bottom = ((block.y + block.h).ceil().max(0.) as u32).min(original.height());
        if right <= x + 1 || bottom <= y + 1 { continue; }
        // Sample outside the OCR box: its own edges often contain glyph strokes.
        let mut edge = Vec::new();
        for i in x..right {
            edge.push(original[(i, y.saturating_sub(2))]);
            edge.push(original[(i, (bottom+1).min(original.height()-1))]);
        }
        for j in y..bottom {
            edge.push(original[(x.saturating_sub(2), j)]);
            edge.push(original[((right+1).min(original.width()-1), j)]);
        }
        let bg = median_color(&mut edge);
        let contrast = (y..bottom).flat_map(|j| (x..right).map(move |i| (i,j)))
            .map(|(i,j)| color_distance(original[(i,j)],bg)).max().unwrap_or(0);
        let threshold = (contrast/4).clamp(8,36);
        // Refine the text anchor to the actual source ink, rather than detector padding.
        let mut ink = Vec::new();
        let mut anchor = (right, bottom, x, y);
        for j in y..bottom { for i in x..right {
            let p = original[(i,j)];
            if color_distance(p,bg) > threshold {
                ink.push(p);
                anchor = (anchor.0.min(i),anchor.1.min(j),anchor.2.max(i+1),anchor.3.max(j+1));
            }
        } }
        if ink.is_empty() { continue; }
        ink.sort_unstable_by_key(|p| std::cmp::Reverse(color_distance(*p,bg)));
        // Ignore antialiasing when recovering the original text colour.
        let strong = (ink.len()/3).max(1);
        let fg = median_color(&mut ink[..strong]);
        let fg = crate::util::rgba_color(fg.0);
        let (left, top, _, ink_bottom) = anchor;
        let h = ink_bottom-top;
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let Some((_,_,tw,th)) = shape::text_ink_bounds(&text,32.) else { continue };
        let wanted_right = (left as f32 + tw*h as f32/th.max(1.)).ceil() as u32;
        // Reserve every neighbouring OCR block, even one translated later in the loop.
        let limit = doc.blocks.iter().enumerate().filter(|(n,b)| *n != index && b.x >= right as f32 && b.y < bottom as f32+2. && b.y+b.h > y as f32-2.)
            .map(|(_,b)| (b.x.floor().max(0.) as u32).saturating_sub(3)).min().unwrap_or(original.width()).min(original.width());
        let mut end = right;
        while end < wanted_right && end < limit {
            if (y..bottom).any(|j| color_distance(original[(end,j)],bg) > threshold.min(24)) { break; }
            end += 1;
        }
        // Keep a small gap to the next occupied pixel and never move the left anchor.
        let end = right.max(end.saturating_sub(2));
        let available = end-left;
        let mut size = 32.*(available as f32/tw.max(1.)).min(h as f32/th.max(1.));
        let mut bounds = shape::text_ink_bounds(&text,size).unwrap();
        for _ in 0..4 {
            if bounds.2 <= available as f32 && bounds.3 <= h as f32 { break; }
            size *= (available as f32/bounds.2).min(h as f32/bounds.3)*0.98;
            bounds = shape::text_ink_bounds(&text,size).unwrap();
        }
        let mut patch = RgbaImage::from_pixel(end-x,bottom-y,bg);
        // Interpolate clean side samples to preserve soft background gradients.
        for j in y..bottom {
            let mut a = original[(x.saturating_sub(1),j)];
            let mut b = original[(end.min(original.width()-1),j)];
            if color_distance(a,bg)>40 { a=bg; }
            if color_distance(b,bg)>40 { b=bg; }
            for i in 0..patch.width() {
                let k = (i+1) as f32/(patch.width()+1) as f32;
                patch[(i,j-y)] = Rgba(std::array::from_fn(|c| (a[c] as f32*(1.-k)+b[c] as f32*k).round() as u8));
            }
        }
        shape::draw_text(&mut patch,&text,Pt::new((left-x) as f32-bounds.0,(top-y) as f32+(h as f32-bounds.3)*0.5-bounds.1),size,fg);
        imageops::replace(&mut result,&patch,x as i64,y as i64);
    }
    result
}

fn color_distance(a: Rgba<u8>, b: Rgba<u8>) -> u8 {
    (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0)
}
fn median_color(pixels: &mut [Rgba<u8>]) -> Rgba<u8> {
    let mid = pixels.len()/2;
    Rgba(std::array::from_fn(|c| pixels.select_nth_unstable_by_key(mid,|p| p[c]).1[c]))
}
#[cfg(test)]
mod tests {
    use super::*;

    fn ink_rect(image: &RgbaImage, bg: Rgba<u8>) -> (u32,u32,u32,u32) {
        let mut r=(image.width(),image.height(),0,0);
        for (x,y,p) in image.enumerate_pixels() {
            if color_distance(*p,bg)>60 { r=(r.0.min(x),r.1.min(y),r.2.max(x+1),r.3.max(y+1)); }
        }
        r
    }

    #[test]
    fn replacement_matches_source_ink_and_does_not_touch_neighbours() {
        let out=std::path::Path::new("target/translation-validation");
        std::fs::create_dir_all(out).unwrap();
        for (name,bg,fg) in [("light",0xf7f8fa,0x253951),("dark",0x192633,0xf2d593)] {
            let bg=crate::util::color_rgba(&cpui::Color::hex(bg));
            let mut before=RgbaImage::from_pixel(600,130,Rgba(bg));
            shape::draw_text(&mut before,"Hello world",Pt::new(25.,28.),32.,cpui::Color::hex(fg));
            let r=ink_rect(&before,Rgba(bg));
            let mut doc=Document::default();
            doc.blocks.push(crate::ocr::Word{text:"Hello world".into(),x:r.0 as f32-3.,y:r.1 as f32-3.,w:(r.2-r.0+6) as f32,h:(r.3-r.1+6) as f32});
            // The next block must remain byte-for-byte intact, including when its text is unchanged.
            shape::draw_text(&mut before,"Keep 2026",Pt::new(300.,28.),32.,cpui::Color::hex(fg));
            doc.blocks.push(crate::ocr::Word{text:"Keep 2026".into(),x:300.,y:28.,w:230.,h:40.});
            for text in ["你好世界","这是一段很长的中文翻译，需要完整显示"] {
                let after=render(&before,&doc,&[text.into(),"Keep 2026".into()]);
                assert_eq!(imageops::crop_imm(&before,300,0,300,130).to_image(),imageops::crop_imm(&after,300,0,300,130).to_image());
                let area=imageops::crop_imm(&after,0,0,297,130).to_image();
                let tr=ink_rect(&area,Rgba(bg));
                assert!((tr.0 as i32-r.0 as i32).abs()<=1,"left: {tr:?} vs {r:?}");
                assert!(tr.1>=r.1.saturating_sub(1) && tr.3<=r.3+1,"vertical: {tr:?} vs {r:?}");
                assert!((tr.1+tr.3).abs_diff(r.1+r.3)<=2,"centre: {tr:?} vs {r:?}");
                if text=="你好世界" {
                    let mut compare=RgbaImage::new(600,260);
                    imageops::replace(&mut compare,&before,0,0);
                    imageops::replace(&mut compare,&after,0,130);
                    compare.save(out.join(format!("{name}-before-after.png"))).unwrap();
                }
            }
        }
    }

    #[test]
    fn invalid_and_edge_boxes_are_clamped_without_moving_image() {
        let before=RgbaImage::from_pixel(160,80,Rgba([255,255,255,255]));
        let mut doc=Document::default();
        for (x,y,w,h) in [(-20.,-8.,50.,20.),(150.,70.,50.,20.),(f32::NAN,0.,2.,2.),(1000.,1000.,20.,20.)] {
            doc.blocks.push(crate::ocr::Word{text:"A".into(),x,y,w,h});
        }
        assert_eq!(render(&before,&doc,&vec!["中文".into();4]),before);
    }

    #[test]
    fn real_ocr_boxes_keep_translated_rows_in_the_same_position() {
        let before=image::open("tools/fixtures/ocr/mixed-dark.png").unwrap().into_rgba8();
        let doc=crate::ocr::recognize_document(&before,"").unwrap();
        println!("OCR layout: {:?}",doc.blocks);
        let texts=doc.blocks.iter().map(|b| format!("译文{}",b.text.chars().count())).collect::<Vec<_>>();
        let after=render(&before,&doc,&texts);
        let mut changed=0;
        for (x,y,p) in before.enumerate_pixels() {
            if *p!=after[(x,y)] {
                changed+=1;
                assert!(doc.blocks.iter().any(|b| x as f32>=b.x.floor() && y as f32>=b.y.floor() && (y as f32)<(b.y+b.h).ceil()),"change outside source row: {x},{y}");
            }
        }
        assert!(changed>100);
        std::fs::create_dir_all("target/translation-validation").unwrap();
        after.save("target/translation-validation/real-ocr-after.png").unwrap();
    }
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
        let samples=["截图识别测试","螢幕截圖測試","Hello world","こんにちは世界","안녕하세요 세계",
            "Bonjour le monde","Guten Tag Welt","Hola mundo","Olá mundo","Ciao mondo","Привет мир"];
        let results=cfg.translate(&samples).unwrap();
        assert_eq!(results.len(),samples.len());
        for (source,result) in samples.iter().zip(results) {
            println!("{source} => {result}");
            assert!(result.chars().any(|c|matches!(c,'\u{3400}'..='\u{9fff}')),"{source}: {result}");
        }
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
