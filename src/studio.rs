//! Launch the bundled recording/editor companion without depending on the working directory.

use std::path::PathBuf;
use std::process::Command;

use crate::config::Lang;

fn executable() -> Result<PathBuf, String> {
    let base = std::env::current_exe().map_err(|e| e.to_string())?;
    let folder = base.parent().ok_or("Cannot locate application folder")?;
    let packaged = folder.join("studio").join("GK-Shot Studio.exe");
    if packaged.is_file() {
        return Ok(packaged);
    }
    // Development launches can use the package built in the source checkout.
    if let Ok(current) = std::env::current_dir() {
        let development = current.join("target/windows-x64/studio/GK-Shot Studio.exe");
        if development.is_file() {
            return Ok(development);
        }
    }
    Err("未找到录屏工作室，请保留 GK-Shot.exe 旁的 studio 文件夹。".into())
}

pub fn runtime() -> Option<gk_media_runtime::Manager> {
    static RUNTIME: std::sync::OnceLock<Option<gk_media_runtime::Manager>> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| Some(gk_media_runtime::Manager::new(executable().ok()?.parent()?))).clone()
}

pub fn launch(edit: bool, lang: Lang) -> Result<(), String> {
    command(if edit { "--gk-edit" } else { "--gk-record" }, None, lang)
}

pub fn note(lang: Lang) -> Result<(), String> {
    command("--gk-note", None, lang)
}

pub fn recording_action(pause: bool, lang: Lang) -> Result<(), String> {
    command(if pause { "--gk-pause-recording" } else { "--gk-toggle-recording" }, None, lang)
}

pub fn open_recording(path: &std::path::Path, lang: Lang) -> Result<(), String> {
    command("--gk-open-recording", Some(path), lang)
}

fn command(argument: &str, path: Option<&std::path::Path>, lang: Lang) -> Result<(), String> {
    let exe = executable()?;
    let mut child = Command::new(&exe);
    if !matches!(argument, "--gk-note" | "--gk-pause-recording") {
        if let Some(runtime) = runtime() {
            if !runtime.start_on_request(|| gk_media_runtime::confirm_download(lang == Lang::Zh)) {
                return Ok(());
            }
        }
        child.env("GK_SHOT_VIDEO_DOWNLOAD_APPROVED", "1");
    }
    child.arg(argument);
    if let Some(path) = path { child.arg(path); }
    child
        .env("GK_SHOT_LOCALE", if lang == Lang::Zh { "zh-CN" } else { "en" })
        .current_dir(exe.parent().unwrap())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开录屏工作室：{e}"))
}
