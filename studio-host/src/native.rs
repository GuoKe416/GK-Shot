use serde_json::{json, Value};
use std::{
    io::{Read, Write},
    path::PathBuf,
    ptr::null_mut,
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};

// Only the bundled service invokes these modes. Sensitive bytes never appear in argv or logging.
pub fn protect(decrypt: bool) -> std::io::Result<()> {
    let mut data = Vec::new();
    std::io::stdin().read_to_end(&mut data)?;
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as _,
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
            return Err(std::io::Error::last_os_error());
        }
        let r = std::io::stdout().write_all(std::slice::from_raw_parts(
            output.pbData,
            output.cbData as usize,
        ));
        LocalFree(output.pbData.cast());
        r
    }
}
pub fn dialog(m: &Value) -> Value {
    let opt = &m["options"];
    let title = opt["title"].as_str().unwrap_or("GK-Shot Studio");
    if m["type"] == "message" {
        let text = format!(
            "{}\n\n{}",
            opt["message"].as_str().unwrap_or(""),
            opt["detail"].as_str().unwrap_or("")
        );
        let captions = opt["buttons"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        let name = |i: usize| {
            captions
                .get(i)
                .and_then(Value::as_str)
                .unwrap_or("OK")
                .to_string()
        };
        let buttons = match captions.len() {
            0 | 1 => rfd::MessageButtons::OkCustom(name(0)),
            2 => rfd::MessageButtons::OkCancelCustom(name(0), name(1)),
            _ => rfd::MessageButtons::YesNoCancelCustom(name(0), name(1), name(2)),
        };
        let result = rfd::MessageDialog::new()
            .set_title(title)
            .set_description(text)
            .set_buttons(buttons)
            .show();
        let i = match result {
            rfd::MessageDialogResult::Custom(s) => {
                captions.iter().position(|v| v == &s).unwrap_or(0)
            }
            rfd::MessageDialogResult::Ok | rfd::MessageDialogResult::Yes => 0,
            rfd::MessageDialogResult::No => 1,
            _ => opt["cancelId"].as_u64().unwrap_or(0) as usize,
        };
        return json!({"response":i,"checkboxChecked":false});
    }
    let mut dlg = rfd::FileDialog::new().set_title(title);
    if let Some(default) = opt["defaultPath"].as_str() {
        let path = PathBuf::from(default);
        if path.is_dir() {
            dlg = dlg.set_directory(path)
        } else {
            if let Some(d) = path.parent() {
                dlg = dlg.set_directory(d)
            }
            if let Some(n) = path.file_name() {
                dlg = dlg.set_file_name(n.to_string_lossy())
            }
        }
    }
    if let Some(filters) = opt["filters"].as_array() {
        for f in filters {
            if let Some(ext) = f["extensions"].as_array() {
                let ext: Vec<_> = ext.iter().filter_map(Value::as_str).collect();
                dlg = dlg.add_filter(f["name"].as_str().unwrap_or("Files"), &ext);
            }
        }
    }
    if m["type"] == "save" {
        let p = dlg.save_file();
        return json!({"canceled":p.is_none(),"filePath":p});
    }
    let has = |s: &str| {
        opt["properties"]
            .as_array()
            .is_some_and(|v| v.iter().any(|p| p == s))
    };
    let ps = if has("openDirectory") {
        dlg.pick_folder().map(|v| vec![v])
    } else if has("multiSelections") {
        dlg.pick_files()
    } else {
        dlg.pick_file().map(|v| vec![v])
    };
    json!({"canceled":ps.is_none(),"filePaths":ps.unwrap_or_default()})
}

use cpui::{Key, KeyCode, Shortcut};
fn parse_key(tok: &str) -> Result<KeyCode, String> {
    let low = tok.to_ascii_lowercase();
    let t = low.trim();
    if t.len() == 1 {
        let c = t.chars().next().unwrap();
        if c.is_ascii_alphanumeric() {
            return Ok(KeyCode::Char(c));
        }
    }
    let named = match t {
        "f1" => Key::F1,
        "f2" => Key::F2,
        "f3" => Key::F3,
        "f4" => Key::F4,
        "f5" => Key::F5,
        "f6" => Key::F6,
        "f7" => Key::F7,
        "f8" => Key::F8,
        "f9" => Key::F9,
        "f10" => Key::F10,
        "f11" => Key::F11,
        "f12" => Key::F12,
        "insert" | "ins" => Key::Insert,
        "delete" | "del" => Key::Delete,
        "home" => Key::Home,
        "end" => Key::End,
        "pageup" | "pgup" => Key::PageUp,
        "pagedown" | "pgdn" => Key::PageDown,
        "space" => Key::Space,
        "tab" => Key::Tab,
        "enter" | "return" => Key::Enter,
        "backspace" => Key::Backspace,
        "escape" | "esc" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        _ => return Err(format!("无法识别的按键: {tok}")),
    };
    Ok(KeyCode::Named(named))
}

pub fn shortcut(name: &str) -> Option<Shortcut> {
    let mut parts = name.rsplit('+');
    let key = parts.next()?;
    let mut sc = Shortcut::new(parse_key(key).ok()?);
    for p in parts {
        match p {
            "CommandOrControl" | "Ctrl" => sc.mods.ctrl = true,
            "Alt" => sc.mods.alt = true,
            "Shift" => sc.mods.shift = true,
            _ => return None,
        }
    }
    Some(sc)
}

pub fn recycle(name: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::*;
    if !std::path::Path::new(name).is_absolute() || name.contains(['*', '?', char::from(0)]) {
        return Err("Expected a local file".into());
    }
    let from: Vec<u16> = name.encode_utf16().chain([0, 0]).collect();
    let mut job = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        fFlags: (FOF_ALLOWUNDO | FOF_SILENT | FOF_NOCONFIRMMKDIR) as _,
        ..Default::default()
    };
    let result = unsafe { SHFileOperationW(&mut job) };
    if result != 0 || job.fAnyOperationsAborted != 0 {
        return Err(format!("Recycle operation failed ({result})"));
    }
    Ok(())
}
