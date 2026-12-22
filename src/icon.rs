//! A single icon shared by the tray, windows, executable and recording studio.

pub fn render_icon(size: u32, _accent: [u8; 3]) -> Vec<u8> {
    static ICONS: std::sync::OnceLock<[Vec<u8>; 2]> = std::sync::OnceLock::new();
    let icons = ICONS.get_or_init(|| [render(32), render(64)]);
    match size {
        32 => icons[0].clone(),
        64 => icons[1].clone(),
        _ => render(size),
    }
}

fn render(size: u32) -> Vec<u8> {
    let source = image::load_from_memory(include_bytes!("../assets/gk-shot.png"))
        .expect("bundled application icon");
    source.resize_exact(size, size, image::imageops::FilterType::Lanczos3).to_rgba8().into_raw()
}
