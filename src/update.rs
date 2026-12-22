use crate::{config::Lang, i18n::t};
use semver::Version;
use serde_json::Value;
use std::{
    sync::mpsc::{self, Receiver, TryRecvError},
    time::{Duration, Instant},
};
pub const PROJECT: &str = "https://github.com/GuoKe416/GK-Shot";
pub const LATEST: &str = "https://github.com/GuoKe416/GK-Shot/releases/latest";
const API: &str = "https://api.github.com/repos/GuoKe416/GK-Shot/releases/latest";
const DAY: Duration = Duration::from_secs(86400);
fn newer(data: &Value) -> Result<Option<Version>, String> {
    let tag = data["tag_name"].as_str().ok_or("Invalid release")?;
    let version =
        Version::parse(tag.strip_prefix('v').unwrap_or(tag)).map_err(|e| e.to_string())?;
    let stable = data["draft"] != true && data["prerelease"] != true && version.pre.is_empty();
    Ok((stable && version > Version::parse(env!("CARGO_PKG_VERSION")).unwrap()).then_some(version))
}
pub struct Updates {
    next: Instant,
    pending: Option<Receiver<Result<Option<Version>, String>>>,
    pub available: Option<Version>,
    checked: String,
    error: Option<String>,
}
impl Updates {
    pub fn new(now: Instant) -> Self {
        Self {
            next: now + Duration::from_secs(60),
            pending: None,
            available: None,
            checked: String::new(),
            error: None,
        }
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn check(&mut self) {
        if self.busy() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(crate::http::json(API, None, "").and_then(|v| newer(&v)));
        });
    }
    fn due(&mut self, now: Instant) -> bool {
        if now < self.next {
            return false;
        }
        self.next = now + DAY;
        true
    }
    pub fn poll(&mut self) -> bool {
        if self.due(Instant::now()) {
            self.check();
        }
        let Some(rx) = &self.pending else {
            return false;
        };
        let result = match rx.try_recv() {
            Ok(v) => v,
            Err(TryRecvError::Empty) => return false,
            Err(_) => Err("Disconnected".into()),
        };
        self.pending = None;
        self.checked = chrono::Local::now().format("%m-%d %H:%M").to_string();
        match result {
            Ok(version) => {
                self.error = None;
                self.available = version;
                self.available.is_some()
            }
            Err(e) => {
                self.error = Some(e);
                false
            }
        }
    }
    pub fn status(&self, lang: Lang) -> String {
        if self.busy() {
            return t(lang, "update.busy").into();
        }
        if let Some(e) = &self.error {
            return format!("{} · {e}", t(lang, "update.failed"));
        }
        if let Some(v) = &self.available {
            return format!("{} v{v}", t(lang, "update.new"));
        }
        if self.checked.is_empty() {
            return t(lang, "update.schedule").into();
        }
        format!("{} · {}", t(lang, "update.current"), self.checked)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn cadence() {
        let now = Instant::now();
        let mut u = Updates::new(now);
        let first = now + Duration::from_secs(60);
        assert!(!u.due(first - Duration::from_millis(1)));
        assert!(u.due(first));
        assert!(!u.due(first + DAY - Duration::from_secs(1)));
        assert!(u.due(first + DAY));
    }
    #[test]
    fn releases() {
        for tag in ["v0.0.1-build.3", env!("CARGO_PKG_VERSION"), "v99.1.0-beta"] {
            assert!(newer(&json!({"tag_name":tag})).unwrap().is_none())
        }
        assert!(newer(&json!({"tag_name":"v99.0.0","draft":true}))
            .unwrap()
            .is_none());
        assert!(newer(&json!({"tag_name":"v99.0.0"})).unwrap().is_some());
    }
    #[test]
    #[ignore = "requires GitHub network access"]
    fn live_release() {
        newer(&crate::http::json(API, None, "").unwrap()).unwrap();
    }
}
