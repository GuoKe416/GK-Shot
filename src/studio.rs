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
        let development = current.join("dist/studio/GK-Shot Studio.exe");
        if development.is_file() {
            return Ok(development);
        }
    }
    Err("未找到录屏工作室，请保留 GK-Shot.exe 旁的 studio 文件夹。".into())
}

pub fn launch(edit: bool, lang: Lang) -> Result<(), String> {
    let exe = executable()?;
    Command::new(&exe)
        .arg(if edit { "--gk-edit" } else { "--gk-record" })
        .env("GK_SHOT_LOCALE", if lang == Lang::Zh { "zh-CN" } else { "en" })
        .current_dir(exe.parent().unwrap())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("无法打开录屏工作室：{e}"))
}
