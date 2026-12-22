//! Parse our human-readable hotkey strings ("Ctrl+Alt+A") into CPUI shortcuts.

use cpui::{Key, KeyCode, Shortcut};
use crate::config::{Action, HotkeyConfig};

/// Validate the complete set before changing any registered shortcuts.
pub fn bindings(config: &HotkeyConfig) -> Result<Vec<(Shortcut, Action)>, String> {
    let mut bindings: Vec<(Shortcut, Action)> = Vec::new();
    for action in Action::ALL {
        let sc = parse(config.get(action))?;
        if bindings.iter().any(|(key, _)| *key == sc) {
            return Err(format!("{}: duplicate shortcut", display(&sc)));
        }
        bindings.push((sc, action));
    }
    Ok(bindings)
}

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

/// Parse "Ctrl+Alt+A" style text. Requires at least one modifier.
pub fn parse(s: &str) -> Result<Shortcut, String> {
    let parts: Vec<&str> = s.split('+').map(|p| p.trim()).filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err("空快捷键".into());
    }
    let (mut ctrl, mut alt, mut shift, mut cmd) = (false, false, false, false);
    let mut key: Option<KeyCode> = None;
    for part in parts {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            "win" | "super" | "meta" | "cmd" | "command" => cmd = true,
            _ => {
                if key.is_some() {
                    return Err(format!("格式错误: {s}"));
                }
                key = Some(parse_key(part)?);
            }
        }
    }
    let key = key.ok_or_else(|| format!("缺少主键: {s}"))?;
    if !(ctrl || alt || shift || cmd) {
        return Err(format!("需要至少一个修饰键: {s}"));
    }
    let mut sc = Shortcut::new(key);
    sc.mods.ctrl = ctrl;
    sc.mods.alt = alt;
    sc.mods.shift = shift;
    sc.mods.cmd = cmd;
    Ok(sc)
}

/// Text for display / config storage, matching `parse`'s accepted syntax.
pub fn display(sc: &Shortcut) -> String {
    let mut parts: Vec<String> = Vec::new();
    if sc.mods.ctrl {
        parts.push("Ctrl".into());
    }
    if sc.mods.alt {
        parts.push("Alt".into());
    }
    if sc.mods.shift {
        parts.push("Shift".into());
    }
    if sc.mods.cmd {
        parts.push("Win".into());
    }
    let key = match sc.key {
        KeyCode::Char(c) => c.to_ascii_uppercase().to_string(),
        KeyCode::Named(k) => match k {
            Key::F1 => "F1".into(),
            Key::F2 => "F2".into(),
            Key::F3 => "F3".into(),
            Key::F4 => "F4".into(),
            Key::F5 => "F5".into(),
            Key::F6 => "F6".into(),
            Key::F7 => "F7".into(),
            Key::F8 => "F8".into(),
            Key::F9 => "F9".into(),
            Key::F10 => "F10".into(),
            Key::F11 => "F11".into(),
            Key::F12 => "F12".into(),
            Key::Insert => "Insert".into(),
            Key::Delete => "Delete".into(),
            Key::Home => "Home".into(),
            Key::End => "End".into(),
            Key::PageUp => "PageUp".into(),
            Key::PageDown => "PageDown".into(),
            Key::Space => "Space".into(),
            Key::Tab => "Tab".into(),
            Key::Enter => "Enter".into(),
            Key::Backspace => "Backspace".into(),
            Key::Escape => "Esc".into(),
            Key::Up => "Up".into(),
            Key::Down => "Down".into(),
            Key::Left => "Left".into(),
            Key::Right => "Right".into(),
            other => format!("{other:?}"),
        },
    };
    parts.push(key);
    parts.join("+")
}

/// Whether this shortcut has any modifier held (global hotkeys require one).
pub fn has_modifier(sc: &Shortcut) -> bool {
    sc.mods.ctrl || sc.mods.alt || sc.mods.shift || sc.mods.cmd
}

/// Read physical combinations while recording, including when an IME consumes key events.
#[cfg(windows)]
pub fn recording_input() -> (bool, Option<Shortcut>) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        if pid != std::process::id() { return (false, None); }
        let down = |vk| GetAsyncKeyState(vk) < 0;
        let ctrl = down(0x11);
        let alt = down(0x12);
        let shift = down(0x10);
        let win = down(0x5B) || down(0x5C);
        if down(0x1B) && !(ctrl || alt || shift || win) { return (true, None); }
        if !(ctrl || alt || shift || win) { return (false, None); }
        for vk in (0x30..=0x39).chain(0x41..=0x5A).chain(0x70..=0x7B).chain([0x2D, 0x2E, 0x24, 0x23, 0x21, 0x22, 0x20, 0x09, 0x0D, 0x08, 0x25, 0x26, 0x27, 0x28]) {
            if !down(vk) { continue; }
            let key = match vk {
                0x30..=0x39 | 0x41..=0x5A => KeyCode::Char((vk as u8 as char).to_ascii_lowercase()),
                _ => {
                    let name = match vk {
                        0x70..=0x7B => format!("F{}", vk - 0x6F),
                        0x2D => "Insert".into(), 0x2E => "Delete".into(),
                        0x24 => "Home".into(), 0x23 => "End".into(),
                        0x21 => "PageUp".into(), 0x22 => "PageDown".into(),
                        0x20 => "Space".into(), 0x09 => "Tab".into(),
                        0x0D => "Enter".into(), 0x08 => "Backspace".into(),
                        0x25 => "Left".into(), 0x26 => "Up".into(),
                        0x27 => "Right".into(), _ => "Down".into(),
                    };
                    parse_key(&name).expect("supported physical key")
                }
            };
            let mut sc = Shortcut::new(key);
            sc.mods.ctrl = ctrl; sc.mods.alt = alt; sc.mods.shift = shift; sc.mods.cmd = win;
            return (false, Some(sc));
        }
        (false, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_round_trip_and_validation() {
        for text in ["Ctrl+Alt+A", "Win+Shift+F12", "Ctrl+Insert", "Alt+PageDown"] {
            let sc = parse(text).unwrap();
            assert_eq!(parse(&display(&sc)).unwrap(), sc);
        }
        for text in ["A", "Ctrl", "Ctrl+A+B", "Ctrl+unknown", ""] {
            assert!(parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn duplicate_bindings_are_rejected_after_normalization() {
        let mut config = HotkeyConfig::default();
        assert_eq!(bindings(&config).unwrap().len(), Action::ALL.len());
        config.pin_clipboard = "alt+control+a".into();
        assert!(bindings(&config).is_err());
    }

    #[test]
    fn recording_controls_migrate_and_can_be_rebound() {
        let mut config: HotkeyConfig = serde_json::from_str(r#"{"record":"Ctrl+Alt+R"}"#).unwrap();
        assert_eq!(config.get(Action::RecordToggle), "Ctrl+Alt+F9");
        assert_eq!(config.get(Action::RecordPause), "Ctrl+Alt+F10");
        config.set(Action::RecordToggle, "Ctrl+Shift+F8");
        assert!(bindings(&config).is_ok());
        config.set(Action::RecordPause, "Ctrl+Shift+F8");
        assert!(bindings(&config).is_err());
    }
}
