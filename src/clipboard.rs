//! Clipboard wrappers around `arboard` (text + RGBA image).

use std::borrow::Cow;

use arboard::{Clipboard, ImageData};
use image::RgbaImage;

pub fn copy_text(text: &str) -> Result<(), String> {
    let mut cb = Clipboard::new().map_err(|e| e.to_string())?;
    cb.set_text(text.to_string()).map_err(|e| e.to_string())
}

pub fn copy_image(img: &RgbaImage) -> Result<(), String> {
    let mut cb = Clipboard::new().map_err(|e| e.to_string())?;
    let data = ImageData {
        width: img.width() as usize,
        height: img.height() as usize,
        bytes: Cow::Owned(img.as_raw().clone()),
    };
    cb.set_image(data).map_err(|e| e.to_string())
}

pub fn read_text() -> Option<String> {
    let mut cb = Clipboard::new().ok()?;
    cb.get_text().ok().filter(|s| !s.is_empty())
}

pub fn read_image() -> Option<RgbaImage> {
    let mut cb = Clipboard::new().ok()?;
    let img = cb.get_image().ok()?;
    RgbaImage::from_raw(img.width as u32, img.height as u32, img.bytes.into_owned())
}
