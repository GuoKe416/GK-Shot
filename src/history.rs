//! Capture history persisted as JSON (newest first).

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::util::{app_data_dir, now_human};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HistoryItem {
    pub path: String,
    pub ts: String,
    pub w: u32,
    pub h: u32,
    pub bytes: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    pub items: Vec<HistoryItem>,
}

impl History {
    fn index_path() -> std::path::PathBuf {
        app_data_dir().join("history.json")
    }

    pub fn load() -> Self {
        let p = Self::index_path();
        match fs::read_to_string(&p) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) {
        let p = Self::index_path();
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

    /// Record a new image file at the front of the list.
    pub fn add(&mut self, path: &Path, w: u32, h: u32) {
        let bytes = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        let p = path.to_string_lossy().to_string();
        self.items.retain(|i| i.path != p);
        self.items.insert(
            0,
            HistoryItem {
                path: p,
                ts: now_human(),
                w,
                h,
                bytes,
            },
        );
        if self.items.len() > 500 {
            self.items.truncate(500);
        }
        self.save();
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
            self.save();
        }
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.save();
    }
}
