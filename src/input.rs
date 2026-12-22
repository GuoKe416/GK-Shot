//! Snapshot of CPUI's per-frame input, plus tiny helpers for overlay / editor shortcuts.

use cpui::{Input, Key, KeyCode, Shortcut};

#[derive(Clone, Debug, Default)]
pub struct UiInput {
    pub pointer: Option<(f32, f32)>,
    pub pressed: bool,
    pub released: bool,
    pub down: bool,
    pub secondary: bool,
    pub scroll: f32,
    pub keys: Vec<Key>,
    pub shortcuts: Vec<Shortcut>,
    pub shift: bool,
}

impl UiInput {
    pub fn from_cpui(i: &Input) -> Self {
        Self {
            pointer: i.pointer,
            pressed: i.pressed,
            released: i.released,
            down: i.down,
            secondary: i.secondary,
            scroll: i.scroll,
            keys: i.keys.clone(),
            shortcuts: i.shortcuts.clone(),
            shift: i.shift,
        }
    }

    pub fn key(&self, k: Key) -> bool {
        self.keys.contains(&k) || self.shortcuts.iter().any(|s| s.key == KeyCode::Named(k))
    }

    fn match_char(&self, c: char, ctrl: bool, alt: bool, shift: bool) -> bool {
        let c = c.to_ascii_lowercase();
        self.shortcuts.iter().any(|s| {
            s.key == KeyCode::Char(c) && s.mods.ctrl == ctrl && s.mods.alt == alt && s.mods.shift == shift && !s.mods.cmd
        })
    }

    pub fn ctrl_char(&self, c: char) -> bool {
        self.match_char(c, true, false, false)
    }

    pub fn ctrl_shift_char(&self, c: char) -> bool {
        self.match_char(c, true, false, true)
    }

    pub fn plain_char(&self, c: char) -> bool {
        self.match_char(c, false, false, false)
    }
}
