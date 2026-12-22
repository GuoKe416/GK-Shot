//! QR code decoding via `rqrr` (pure Rust, no network).

use image::RgbaImage;

/// Decode the first QR code found in the image. Returns its text content.
pub fn decode(img: &RgbaImage) -> Result<String, String> {
    let gray = image::imageops::grayscale(img);
    let (w, h) = (gray.width() as usize, gray.height() as usize);
    let mut prepared = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| gray.get_pixel(x as u32, y as u32)[0]);
    let grids = prepared.detect_grids();
    if grids.is_empty() {
        return Err("未检测到二维码".into());
    }
    for grid in grids {
        match grid.decode() {
            Ok((_meta, content)) => {
                if !content.is_empty() {
                    return Ok(content);
                }
            }
            Err(_) => continue,
        }
    }
    Err("未检测到二维码".into())
}
