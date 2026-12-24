//! Capture history persisted as JSON (newest first).

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::util::{app_data_dir, now_human};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub path: String,
    pub ts: String,
    pub w: u32,
    pub h: u32,
    pub bytes: u64,
    #[serde(default)]
    pub recording: bool,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub duration_ms: Option<f64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    pub items: Vec<HistoryItem>,
    /// Removed recordings stay hidden when Studio is scanned again. Media files are kept.
    #[serde(default)]
    removed_recordings: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordedSession {
    screen_video_path: String,
    created_at: i64,
    #[serde(default)]
    screen_duration_ms: Option<f64>,
}

fn path_key(path: &str) -> String {
    path.replace('/', "\\").to_lowercase()
}

fn item_time(item: &HistoryItem) -> i64 {
    if item.created_at != 0 { return item.created_at; }
    use chrono::TimeZone;
    chrono::NaiveDateTime::parse_from_str(&item.ts, "%Y-%m-%d %H:%M:%S")
        .ok().and_then(|ts| chrono::Local.from_local_datetime(&ts).earliest())
        .map(|ts| ts.timestamp_millis()).unwrap_or(0)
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
                recording: false,
                created_at: chrono::Local::now().timestamp_millis(),
                duration_ms: None,
            },
        );
        if self.items.len() > 500 {
            self.items.truncate(500);
        }
        self.save();
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.items.len() {
            let removed = self.items.remove(index);
            if removed.recording { self.removed_recordings.push(path_key(&removed.path)); }
            self.save();
        }
    }

    pub fn remove_paths(&mut self,paths:&std::collections::HashSet<String>) {
        self.removed_recordings.extend(self.items.iter().filter(|i|i.recording && paths.contains(&i.path)).map(|i|path_key(&i.path)));
        self.items.retain(|i|!paths.contains(&i.path));
        self.save();
    }

    pub fn clear(&mut self) {
        self.removed_recordings.extend(self.items.iter().filter(|i| i.recording).map(|i| path_key(&i.path)));
        self.items.clear();
        self.save();
    }

    /// Studio writes its own receipts; only the main application owns history.json.
    pub fn sync_recordings(&mut self) {
        let profile = std::env::var_os("GK_SHOT_STUDIO_DATA_DIR").map(PathBuf::from)
            .unwrap_or_else(|| dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("GK-Shot Studio"));
        if self.sync_recordings_from(&profile) { self.save(); }
    }

    fn sync_recordings_from(&mut self, profile: &Path) -> bool {
        // Session manifests backfill recordings made before history support, including
        // the user's selected directory. Receipts retain paths after future directory changes.
        let mut folders = vec![profile.join("recordings"), profile.join("gk-history")];
        if let Ok(text) = fs::read_to_string(profile.join("recordings-location.json")) {
            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
                if let Some(dir) = value["recordingsDir"].as_str().filter(|p| Path::new(p).is_absolute()) {
                    folders.push(PathBuf::from(dir));
                }
            }
        }
        folders.sort();
        folders.dedup();
        let before = self.items.clone();
        for folder in folders {
            let receipts = folder == profile.join("gk-history");
            let Ok(entries) = fs::read_dir(folder) else { continue; };
            for entry in entries.flatten() {
                let file = entry.path();
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                if !(name.ends_with(".session.json") || (receipts && name.ends_with(".json"))) { continue; }
                let Ok(text) = fs::read_to_string(&file) else { continue; };
                let Ok(session) = serde_json::from_str::<RecordedSession>(&text) else { continue; };
                let video = Path::new(&session.screen_video_path);
                if !video.is_absolute() { continue; }
                let key = path_key(&session.screen_video_path);
                if self.removed_recordings.contains(&key) { continue; }
                let Ok(meta) = fs::metadata(video) else { continue; };
                if !meta.is_file() || meta.len() == 0 { continue; }
                let Some(created) = chrono::DateTime::from_timestamp_millis(session.created_at) else { continue; };
                let duration = session.screen_duration_ms.filter(|n| n.is_finite() && *n > 0.0);
                if let Some(item) = self.items.iter_mut().find(|i| path_key(&i.path) == key) {
                    item.bytes = meta.len();
                    item.recording = true;
                    if duration.is_some() { item.duration_ms = duration; }
                    continue;
                }
                self.items.push(HistoryItem {
                    path: session.screen_video_path,
                    ts: created.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M:%S").to_string(),
                    w: 0, h: 0, bytes: meta.len(), recording: true,
                    created_at: session.created_at, duration_ms: duration,
                });
            }
        }
        self.items.sort_by_key(|i| std::cmp::Reverse(item_time(i)));
        self.items.truncate(500);
        self.items != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_image_index_is_compatible() {
        let history: History = serde_json::from_str(r#"{"items":[{"path":"shot.png","ts":"2026-12-22 12:00:00","w":100,"h":80,"bytes":10}]}"#).unwrap();
        assert!(!history.items[0].recording);
        assert!(history.removed_recordings.is_empty());
        assert!(item_time(&history.items[0]) > 0);
    }

    #[test]
    fn imports_custom_folder_deduplicates_and_honors_removals() {
        let root = std::env::temp_dir().join(format!("gk-history-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let custom = root.join("custom-recordings");
        let receipts = root.join("gk-history");
        fs::create_dir_all(&custom).unwrap();
        fs::create_dir_all(&receipts).unwrap();
        let video = custom.join("test.mp4");
        fs::write(&video, b"fixture").unwrap();
        fs::write(root.join("recordings-location.json"), serde_json::json!({"recordingsDir": custom}).to_string()).unwrap();
        let session = serde_json::json!({"screenVideoPath":video,"createdAt":1797912000000i64,"screenDurationMs":5123.5});
        fs::write(custom.join("test.session.json"), session.to_string()).unwrap();
        fs::write(receipts.join("same.json"), session.to_string()).unwrap();
        fs::write(receipts.join("unfinished.json"), "{").unwrap();
        let mut history = History::default();
        assert!(history.sync_recordings_from(&root));
        assert_eq!(history.items.len(), 1);
        assert_eq!(history.items[0].duration_ms, Some(5123.5));
        assert!(!history.sync_recordings_from(&root));
        // Switching folders still leaves the receipt discoverable.
        fs::write(root.join("recordings-location.json"), "{}").unwrap();
        history.items.clear();
        assert!(history.sync_recordings_from(&root));
        history.removed_recordings.push(path_key(&video.to_string_lossy()));
        history.items.clear();
        assert!(!history.sync_recordings_from(&root));
        assert!(video.is_file());
        fs::remove_dir_all(root).unwrap();
    }
}
