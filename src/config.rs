//! Persistent configuration and Windows auto-start helpers.

use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::util::{app_data_dir, default_save_dir, ExportFormat};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Lang {
    Zh,
    En,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Screenshot,
    PinClipboard,
    LongShot,
    Record,
    RecordToggle,
    RecordPause,
    Ocr,
    ColorPicker,
    Ruler,
    MainWindow,
}

impl Action {
    pub const ALL: [Action; 10] = [
        Action::Screenshot,
        Action::PinClipboard,
        Action::LongShot,
        Action::Record,
        Action::RecordToggle,
        Action::RecordPause,
        Action::Ocr,
        Action::ColorPicker,
        Action::Ruler,
        Action::MainWindow,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Action::Screenshot => "screenshot",
            Action::PinClipboard => "pin_clipboard",
            Action::LongShot => "longshot",
            Action::Record => "record",
            Action::RecordToggle => "record_toggle",
            Action::RecordPause => "record_pause",
            Action::Ocr => "ocr",
            Action::ColorPicker => "color_picker",
            Action::Ruler => "ruler",
            Action::MainWindow => "main_window",
        }
    }

    pub fn i18n_key(self) -> &'static str {
        match self {
            Action::Screenshot => "act.screenshot",
            Action::PinClipboard => "act.pin_clipboard",
            Action::LongShot => "act.longshot",
            Action::Record => "act.record",
            Action::RecordToggle => "act.record_toggle",
            Action::RecordPause => "act.record_pause",
            Action::Ocr => "act.ocr",
            Action::ColorPicker => "act.color_picker",
            Action::Ruler => "act.ruler",
            Action::MainWindow => "act.main_window",
        }
    }

    pub fn desc_key(self) -> &'static str {
        match self {
            Action::Screenshot => "act.screenshot.desc",
            Action::PinClipboard => "act.pin_clipboard.desc",
            Action::LongShot => "act.longshot.desc",
            Action::Record => "act.record.desc",
            Action::RecordToggle => "act.record_toggle.desc",
            Action::RecordPause => "act.record_pause.desc",
            Action::Ocr => "act.ocr.desc",
            Action::ColorPicker => "act.color_picker.desc",
            Action::Ruler => "act.ruler.desc",
            Action::MainWindow => "act.main_window.desc",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub screenshot: String,
    pub pin_clipboard: String,
    pub longshot: String,
    pub record: String,
    pub record_toggle: String,
    pub record_pause: String,
    pub ocr: String,
    pub color_picker: String,
    pub ruler: String,
    pub main_window: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            screenshot: "Ctrl+Alt+A".into(),
            pin_clipboard: "Ctrl+Alt+V".into(),
            longshot: "Ctrl+Alt+S".into(),
            record: "Ctrl+Alt+R".into(),
            record_toggle: "Ctrl+Alt+F9".into(),
            record_pause: "Ctrl+Alt+F10".into(),
            ocr: "Ctrl+Alt+O".into(),
            color_picker: "Ctrl+Alt+C".into(),
            ruler: "Ctrl+Alt+M".into(),
            main_window: "Ctrl+Alt+F".into(),
        }
    }
}

impl HotkeyConfig {
    pub fn get(&self, action: Action) -> &str {
        match action {
            Action::Screenshot => &self.screenshot,
            Action::PinClipboard => &self.pin_clipboard,
            Action::LongShot => &self.longshot,
            Action::Record => &self.record,
            Action::RecordToggle => &self.record_toggle,
            Action::RecordPause => &self.record_pause,
            Action::Ocr => &self.ocr,
            Action::ColorPicker => &self.color_picker,
            Action::Ruler => &self.ruler,
            Action::MainWindow => &self.main_window,
        }
    }

    pub fn set(&mut self, action: Action, value: &str) {
        let v = value.to_string();
        match action {
            Action::Screenshot => self.screenshot = v,
            Action::PinClipboard => self.pin_clipboard = v,
            Action::LongShot => self.longshot = v,
            Action::Record => self.record = v,
            Action::RecordToggle => self.record_toggle = v,
            Action::RecordPause => self.record_pause = v,
            Action::Ocr => self.ocr = v,
            Action::ColorPicker => self.color_picker = v,
            Action::Ruler => self.ruler = v,
            Action::MainWindow => self.main_window = v,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub hotkeys: HotkeyConfig,
    pub lang: Lang,
    /// Empty means "use default (Pictures/GK-Shot)".
    pub save_dir: String,
    pub auto_copy: bool,
    pub auto_save: bool,
    pub close_to_tray: bool,
    pub start_in_tray: bool,
    pub auto_start: bool,
    pub record_fps: u32,
    pub record_cursor: bool,
    pub record_max_seconds: u32,
    pub gif_max_width: u32,
    pub longshot_interval_ms: u64,
    /// Grace period for lazy-loaded pages before automatic capture finishes.
    pub longshot_wait_seconds: u64,
    pub autoscroll_step: i32,
    pub pin_opacity: f32,
    pub pin_always_on_top: bool,
    pub export_format: ExportFormat,
    pub jpeg_quality: u8,
    /// BCP-47 tag such as "zh-Hans-CN"; empty means the Windows user profile languages.
    pub ocr_language: String,
    pub translation: crate::translate::Settings,
    pub first_run: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            hotkeys: HotkeyConfig::default(),
            lang: Lang::Zh,
            save_dir: String::new(),
            auto_copy: true,
            auto_save: false,
            close_to_tray: true,
            start_in_tray: false,
            auto_start: false,
            record_fps: 10,
            record_cursor: true,
            record_max_seconds: 30,
            gif_max_width: 960,
            longshot_interval_ms: 260,
            longshot_wait_seconds: 10,
            autoscroll_step: 360,
            pin_opacity: 1.0,
            pin_always_on_top: true,
            export_format: ExportFormat::Png,
            jpeg_quality: 90,
            ocr_language: String::new(),
            translation: Default::default(),
            first_run: true,
        }
    }
}

impl AppConfig {
    pub fn path() -> PathBuf {
        app_data_dir().join("config.json")
    }

    pub fn load() -> Self {
        let p = Self::path();
        match fs::read_to_string(&p) {
            Ok(s) => match serde_json::from_str::<AppConfig>(&s) {
                Ok(mut c) => {
                    c.sanitize();
                    c
                }
                Err(e) => {
                    eprintln!("[config] parse error: {e}; using defaults");
                    let mut c = AppConfig::default();
                    c.sanitize();
                    c
                }
            },
            Err(_) => {
                let mut c = AppConfig::default();
                c.sanitize();
                c
            }
        }
    }

    pub fn save(&self) {
        let p = Self::path();
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = p.with_extension("json.tmp");
            if fs::write(&tmp, s).is_ok() {
                let _ = fs::rename(&tmp, &p);
            }
        }
    }

    fn sanitize(&mut self) {
        self.record_fps = self.record_fps.clamp(2, 20);
        self.record_max_seconds = self.record_max_seconds.clamp(3, 120);
        self.gif_max_width = self.gif_max_width.clamp(320, 2560);
        self.longshot_interval_ms = self.longshot_interval_ms.clamp(80, 2000);
        self.longshot_wait_seconds = self.longshot_wait_seconds.clamp(3, 30);
        self.autoscroll_step = self.autoscroll_step.clamp(40, 2000);
        self.pin_opacity = self.pin_opacity.clamp(0.2, 1.0);
        self.jpeg_quality = self.jpeg_quality.clamp(20, 100);
    }

    pub fn save_dir_path(&self) -> PathBuf {
        if self.save_dir.trim().is_empty() {
            default_save_dir()
        } else {
            PathBuf::from(self.save_dir.trim())
        }
    }
}

// ---------------------------------------------------------------------------
// Auto start (HKCU Run key)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn screenshot_files_are_opt_in_and_existing_choices_are_preserved() {
        let empty:AppConfig=serde_json::from_str("{}").unwrap();
        assert!(!empty.auto_save);
        assert_eq!(empty.longshot_wait_seconds,10);
        let old:AppConfig=serde_json::from_str(r#"{"auto_save":true}"#).unwrap();
        assert!(old.auto_save);
        let mut bad:AppConfig=serde_json::from_str(r#"{"longshot_wait_seconds":0}"#).unwrap();
        bad.sanitize();assert_eq!(bad.longshot_wait_seconds,3);
        bad.longshot_wait_seconds=100;bad.sanitize();assert_eq!(bad.longshot_wait_seconds,30);
    }
}

#[cfg(windows)]
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::WIN32_ERROR;
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ,
    };

    fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
    }

    let subkey = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let value_name = wide("GK-Shot");
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        let rc: WIN32_ERROR = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut hkey);
        if rc != 0 {
            return Err(format!("RegOpenKeyExW failed: {rc}"));
        }
        let res = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let data = wide(&format!("\"{}\"", exe.display()));
            let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
            let rc = RegSetValueExW(hkey, value_name.as_ptr(), 0, REG_SZ, bytes.as_ptr(), bytes.len() as u32);
            if rc == 0 {
                Ok(())
            } else {
                Err(format!("RegSetValueExW failed: {rc}"))
            }
        } else {
            let rc: WIN32_ERROR = RegDeleteValueW(hkey, value_name.as_ptr());
            if rc == 0 || rc == 2 {
                Ok(())
            } else {
                Err(format!("RegDeleteValueW failed: {rc}"))
            }
        };
        RegCloseKey(hkey);
        res
    }
}

#[cfg(not(windows))]
pub fn set_autostart(_enabled: bool) -> Result<(), String> {
    Err("仅支持 Windows".into())
}
