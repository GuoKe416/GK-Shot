#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

#[path="../shared-ui/video_prompt.rs"]
mod video_prompt;
mod app;
mod capture;
mod clipboard;
mod config;
mod editor;
mod history;
mod history_view;
mod thumbnails;
mod shell;
mod http;
mod update;
mod translate;
mod i18n;
mod icon;
mod input;
mod longshot;
mod viewport;
mod main_window;
mod ocr;
mod overlay;
mod pin;
mod qr;
mod recorder;
mod shortcut;
mod studio;
mod shape;
mod theme;
mod util;

use cpui::Color;
use cpui_desktop::{Acquired, SingleInstance};
use image::RgbaImage;

use crate::app::{GkShotApp, APP_ID};
use crate::config::AppConfig;
use crate::editor::Editor;
use crate::shape::{Shape, ShapeKind};
use crate::util::{app_data_dir, Pt, RectPx};

fn main() -> Result<(), cpui::Error> {
    capture::set_dpi_awareness();

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a|a=="--gk-confirm-video-download") {
        std::process::exit(if video_prompt::run(args.iter().any(|a|a=="--zh")) {0} else {2});
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("GK-Shot {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args.iter().any(|a| a == "--selftest") {
        run_selftest();
        return Ok(());
    }
    if args.iter().any(|a| a == "--prepare-video-components") {
        if let Some(runtime) = studio::runtime() {
            runtime.start();
            while runtime.busy() { std::thread::sleep(std::time::Duration::from_millis(200)); }
            if !runtime.status().ready() { std::process::exit(1); }
        } else { std::process::exit(1); }
        return Ok(());
    }

    let instance = match SingleInstance::acquire(APP_ID) {
        Ok(Acquired::Held(instance)) => instance,
        Ok(Acquired::Forwarded) => return Ok(()),
        Err(e) => {
            eprintln!("GK-Shot: single-instance check failed: {e}");
            return Ok(());
        }
    };

    let app = GkShotApp::new(instance);
    let options = app.initial_options();
    cpui::run(options, app)
}

/// Headless smoke test: capture screen, annotate + bake, run offline OCR, verify config round-trip.
/// Usage: `cargo run -- --selftest`
fn run_selftest() {
    let out_dir = app_data_dir().join("selftest");
    let _ = std::fs::create_dir_all(&out_dir);
    let mut report = String::new();
    let mut log = |s: String| {
        println!("{s}");
        report.push_str(&s);
        report.push('\n');
    };

    let info = capture::screen_info();
    log(format!(
        "[capture] screen={}x{} origin=({},{}) scale={} monitors={}",
        info.w,
        info.h,
        info.x,
        info.y,
        info.scale,
        info.monitors.len()
    ));
    let _img: RgbaImage = match capture::capture_rect(info.x, info.y, info.w, info.h, false) {
        Ok(i) => {
            log(format!("[capture] ok {}x{}", i.width(), i.height()));
            i
        }
        Err(e) => {
            log(format!("[capture] FAILED: {e}"));
            return;
        }
    };

    let mut canvas = RgbaImage::from_pixel(900, 260, image::Rgba([255, 255, 255, 255]));
    let mut ed = Editor::new(canvas.clone());
    ed.shapes.push(Shape::new(
        ShapeKind::Rect {
            rect: RectPx::new(20, 20, 860, 220),
            filled: false,
        },
        Color::hex(0xFF3B30),
        4.0,
    ));
    ed.shapes.push(Shape::new(
        ShapeKind::Text {
            pos: Pt::new(60.0, 80.0),
            text: "GK-Shot OCR Test 2026".into(),
            size: 44.0,
        },
        Color::hex(0x000000),
        2.0,
    ));
    ed.shapes.push(Shape::new(
        ShapeKind::Mosaic {
            rect: RectPx::new(60, 170, 200, 40),
            block: 10,
        },
        Color::hex(0xFFFFFF),
        2.0,
    ));
    let baked = ed.bake();
    let annotated = out_dir.join("selftest_annotated.png");
    match baked.save(&annotated) {
        Ok(()) => log(format!("[bake] ok -> {}", annotated.display())),
        Err(e) => log(format!("[bake] save failed: {e}")),
    }
    canvas = baked;

    match qr::decode(&canvas) {
        Ok(_) => log("[qr] unexpected decode".into()),
        Err(e) => log(format!("[qr] no-code path ok: {e}")),
    }

    match ocr::recognize_blocking(&canvas, "") {
        Ok(text) => log(format!("[ocr] ok: {}", text.replace('\n', " | "))),
        Err(e) => log(format!("[ocr] FAILED: {e}")),
    }

    let mut cfg = AppConfig::default();
    cfg.record_fps = 12;
    let json = serde_json::to_string(&cfg).unwrap_or_default();
    match serde_json::from_str::<AppConfig>(&json) {
        Ok(c) if c.record_fps == 12 => log("[config] round-trip ok".into()),
        _ => log("[config] round-trip FAILED".into()),
    }

    let mut st = longshot::Stitcher::new(
        longshot::Direction::Vertical,
        image::imageops::crop_imm(&canvas, 0, 0, 900, 160).to_image(),
    );
    let frame2 = image::imageops::crop_imm(&canvas, 0, 60, 900, 160).to_image();
    match st.feed(&frame2) {
        longshot::StitchResult::Appended(n) => log(format!("[longshot] appended {n} px, total {} px", st.stitched_len())),
        other => log(format!("[longshot] unexpected: {other:?}")),
    }

    let report_path = out_dir.join("selftest_report.txt");
    let _ = std::fs::write(&report_path, report);
    println!("[selftest] report -> {}", report_path.display());
}
