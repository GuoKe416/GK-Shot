//! Version-pinned, shared FFmpeg cache. Downloads and extraction run off the UI thread.
mod download;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    time::Duration,
};

#[derive(Clone, Debug, Deserialize)]
pub struct RuntimeFile {
    pub name: String,
    pub entry: String,
    pub bytes: u64,
    pub sha256: String,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    pub id: String,
    pub url: String,
    #[serde(default)]
    pub fallback_urls: Vec<String>,
    #[serde(default)]
    pub archive_format: String,
    pub archive_bytes: u64,
    pub archive_sha256: String,
    pub files: Vec<RuntimeFile>,
}
pub fn manifest() -> &'static Manifest {
    static VALUE: OnceLock<Manifest> = OnceLock::new();
    VALUE.get_or_init(|| {
        serde_json::from_str(include_str!("../ffmpeg-runtime.json")).expect("FFmpeg manifest")
    })
}

pub fn confirm_download(zh: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let spec = manifest();
    let download = spec.archive_bytes as f64 / 1048576.;
    let installed = spec.files.iter().map(|f| f.bytes).sum::<u64>() as f64 / 1048576.;
    let message = if zh {
        format!("首次使用录屏或视频编辑，需要下载 {download:.1} MiB 的视频组件，安装后占用约 {installed:.1} MiB。\n\n下载来源：npmmirror 国内镜像，GitHub 备用。速度受网络影响，支持断点续传与失败重试。\n取消后仍可正常截图和识字。\n\n是否现在下载？")
    } else {
        format!("Recording and video editing need an additional {download:.1} MiB download ({installed:.1} MiB installed).\n\nSource: npmmirror, with GitHub as fallback. Speed depends on your connection. Downloads can resume and retry.\nCapture and OCR remain available if you cancel.\n\nDownload now?")
    };
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(&message).as_ptr(),
            wide("GK-Shot").as_ptr(),
            MB_YESNO | MB_ICONINFORMATION | MB_DEFBUTTON2 | MB_SETFOREGROUND,
        ) == IDYES
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Checking,
    Downloading { received: u64, total: u64 },
    Verifying,
    Extracting,
    Ready(PathBuf),
    Failed(String),
}
impl Status {
    pub fn ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }
}

#[derive(Clone)]
pub struct Manager {
    bundled: PathBuf,
    cache: PathBuf,
    status: Arc<Mutex<Status>>,
    running: Arc<AtomicBool>,
}
impl Manager {
    pub fn new(studio: &Path) -> Self {
        let base = std::env::var_os("GK_SHOT_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(
                    std::env::var_os("LOCALAPPDATA")
                        .unwrap_or_else(|| std::env::temp_dir().into_os_string()),
                )
                .join("GK-Shot")
                .join("runtimes")
            });
        Self::with_cache(studio.join("resources/electron/native/bin/win32-x64"), base)
    }
    pub fn with_cache(bundled: PathBuf, cache: PathBuf) -> Self {
        Self {
            bundled,
            cache,
            status: Arc::new(Mutex::new(Status::Checking)),
            running: Arc::new(AtomicBool::new(false)),
        }
    }
    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
    pub fn busy(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }
    pub fn local_directory(&self) -> Option<PathBuf> {
        let spec = manifest();
        [self.bundled.clone(), self.cache.join(&spec.id)]
            .into_iter()
            .find(|directory| valid_directory(directory, spec))
    }
    /// Called only for an explicit video action. Declining starts no worker or download.
    pub fn start_on_request(&self, confirm: impl FnOnce() -> bool) -> bool {
        if self.busy() || self.status().ready() {
            return true;
        }
        if self.local_directory().is_none() && !confirm() {
            return false;
        }
        self.start();
        true
    }
    fn set(&self, value: Status) {
        *self.status.lock().unwrap() = value;
    }
    /// One background worker per manager; a named OS mutex also serializes app/Studio processes.
    pub fn start(&self) {
        if self.status().ready() || self.running.swap(true, Ordering::AcqRel) {
            return;
        }
        self.set(Status::Checking);
        let job = self.clone();
        std::thread::spawn(move || {
            for attempt in 0..3 {
                match job.prepare() {
                    Ok(_) => break,
                    Err(error) => {
                        job.set(Status::Failed(error));
                        if attempt < 2 {
                            std::thread::sleep(Duration::from_secs(2 + attempt * 3));
                        }
                    }
                }
            }
            job.running.store(false, Ordering::Release);
        });
    }
    pub fn prepare(&self) -> Result<PathBuf, String> {
        self.prepare_with(manifest())
    }
    fn prepare_with(&self, spec: &Manifest) -> Result<PathBuf, String> {
        let notify = |status| self.set(status);
        let result: Result<PathBuf, String> = (|| {
            if valid_directory(&self.bundled, spec) {
                return Ok(self.bundled.clone());
            }
            let destination = self.cache.join(&spec.id);
            if valid_directory(&destination, spec) {
                return Ok(destination);
            }
            fs::create_dir_all(&self.cache).map_err(error)?;
            let extension = if spec.archive_format == "tar.xz" {
                "tar.xz"
            } else {
                "zip"
            };
            let partial = self.cache.join(format!("{}.{extension}.part", spec.id));
            let _guard = download::lock(&self.cache, || {
                notify(Status::Downloading {
                    received: fs::metadata(&partial)
                        .map_or(0, |v| v.len())
                        .min(spec.archive_bytes),
                    total: spec.archive_bytes,
                });
            })?;
            // Another app instance may have completed the same version while this worker waited.
            if valid_directory(&destination, spec) {
                return Ok(destination);
            }
            let mut last_error = None;
            for url in std::iter::once(&spec.url).chain(spec.fallback_urls.iter()) {
                let attempt = (|| {
                    download::file(url, &partial, spec.archive_bytes, |received| {
                        notify(Status::Downloading {
                            received,
                            total: spec.archive_bytes,
                        });
                    })?;
                    notify(Status::Verifying);
                    if fs::metadata(&partial).map_err(error)?.len() != spec.archive_bytes
                        || sha256(&partial).map_err(error)? != spec.archive_sha256
                    {
                        let _ = fs::remove_file(&partial);
                        return Err("视频组件校验失败，请重试。".into());
                    }
                    Ok(())
                })();
                match attempt {
                    Ok(()) => {
                        last_error = None;
                        break;
                    }
                    Err(error) => last_error = Some(error),
                }
            }
            if let Some(error) = last_error {
                return Err(error);
            }
            notify(Status::Extracting);
            install_archive(&partial, &self.cache, spec)?;
            let _ = fs::remove_file(&partial);
            Ok(destination)
        })();
        match &result {
            Ok(path) => notify(Status::Ready(path.clone())),
            Err(message) => notify(Status::Failed(message.clone())),
        }
        result
    }
}
pub fn cached_directory() -> PathBuf {
    Manager::new(Path::new("")).cache.join(&manifest().id)
}
pub fn sha256(path: &Path) -> io::Result<String> {
    let mut source = File::open(path)?;
    let mut digest = Sha256::new();
    let mut bytes = [0u8; 64 * 1024];
    loop {
        let n = source.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        digest.update(&bytes[..n]);
    }
    Ok(format!("{:x}", digest.finalize()))
}
fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn valid_directory(directory: &Path, spec: &Manifest) -> bool {
    spec.files.iter().all(|file| {
        let path = directory.join(&file.name);
        fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == file.bytes)
            && sha256(&path).is_ok_and(|hash| hash == file.sha256)
    })
}
fn install_archive(archive: &Path, cache: &Path, spec: &Manifest) -> Result<(), String> {
    let staging = cache.join(format!("{}.staging", spec.id));
    let result = (|| {
        if staging.exists() {
            fs::remove_dir_all(&staging).map_err(error)?;
        }
        fs::create_dir_all(&staging).map_err(error)?;
        if spec.archive_format == "tar.xz" {
            let reader = lzma_rust2::XzReader::new(File::open(archive).map_err(error)?, false);
            let mut tar = tar::Archive::new(reader);
            let mut extracted = std::collections::HashSet::new();
            for entry in tar.entries().map_err(error)? {
                let mut entry = entry.map_err(error)?;
                let name = entry.path().map_err(error)?.to_string_lossy().into_owned();
                let Some(expected) = spec.files.iter().find(|f| f.entry == name) else {
                    continue;
                };
                if !entry.header().entry_type().is_file()
                    || !extracted.insert(&expected.name)
                    || entry.size() != expected.bytes
                {
                    return Err(format!("Invalid component entry: {}", expected.name));
                }
                write_component(&mut entry, &staging, expected)?;
            }
        } else {
            let mut zip =
                zip::ZipArchive::new(File::open(archive).map_err(error)?).map_err(error)?;
            for expected in &spec.files {
                let mut entry = zip.by_name(&expected.entry).map_err(error)?;
                if entry.size() != expected.bytes {
                    return Err(format!("Invalid component size: {}", expected.name));
                }
                write_component(&mut entry, &staging, expected)?;
            }
        }
        if !valid_directory(&staging, spec) {
            return Err("视频组件文件校验失败，请重试。".into());
        }
        let destination = cache.join(&spec.id);
        // A version becomes visible only after every expected file has passed verification.
        if destination.exists() {
            fs::remove_dir_all(&destination).map_err(error)?;
        }
        fs::rename(&staging, &destination).map_err(error)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

fn write_component(
    reader: &mut impl Read,
    staging: &Path,
    expected: &RuntimeFile,
) -> Result<(), String> {
    // Archive paths are never unpacked directly: only validated manifest leaf names are written.
    if expected.name.contains(['/', '\\', ':']) || expected.name == ".." {
        return Err("Invalid runtime filename".into());
    }
    let mut output = File::create(staging.join(&expected.name)).map_err(error)?;
    if io::copy(&mut reader.take(expected.bytes + 1), &mut output).map_err(error)? != expected.bytes
    {
        return Err("Incomplete runtime archive".into());
    }
    output.flush().map_err(error)?;
    output.sync_all().map_err(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    fn fixture() -> (PathBuf, Manifest) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "gk-runtime-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        let archive = root.join("source.zip");
        let mut zip = zip::ZipWriter::new(File::create(&archive).unwrap());
        zip.start_file(
            "version/bin/avcodec.dll",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(b"test runtime").unwrap();
        zip.start_file(
            "../../outside.txt",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(b"must not extract").unwrap();
        zip.finish().unwrap();
        let spec = Manifest {
            id: "test-runtime".into(),
            url: "https://invalid.example/no-download".into(),
            fallback_urls: Vec::new(),
            archive_format: String::new(),
            archive_bytes: fs::metadata(&archive).unwrap().len(),
            archive_sha256: sha256(&archive).unwrap(),
            files: vec![RuntimeFile {
                name: "avcodec.dll".into(),
                entry: "version/bin/avcodec.dll".into(),
                bytes: 12,
                sha256: format!("{:x}", Sha256::digest(b"test runtime")),
            }],
        };
        (root, spec)
    }
    #[test]
    fn exact_entries_atomic_cache_and_offline_reuse() {
        let (root, spec) = fixture();
        install_archive(&root.join("source.zip"), &root, &spec).unwrap();
        let directory = root.join(&spec.id);
        assert!(valid_directory(&directory, &spec));
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        assert!(!root.join("outside.txt").exists());
        let manager = Manager::with_cache(root.join("absent"), root.clone());
        assert_eq!(manager.prepare_with(&spec).unwrap(), directory);
        assert!(manager.status().ready());
        fs::write(directory.join("avcodec.dll"), b"bad content!").unwrap();
        assert!(!valid_directory(&directory, &spec));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn tar_xz_extracts_only_verified_manifest_entries() {
        let (root, mut spec) = fixture();
        spec.archive_format = "tar.xz".into();
        let archive = root.join("source.tar.xz");
        fs::write(&archive, include_bytes!("../tests/fixtures/runtime.tar.xz")).unwrap();
        install_archive(&archive, &root, &spec).unwrap();
        assert!(valid_directory(&root.join(&spec.id), &spec));
        assert_eq!(fs::read_dir(root.join(&spec.id)).unwrap().count(), 1);
        assert!(!root.join("outside.txt").exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn corrupt_archive_never_activates_a_partial_version() {
        let (root, mut spec) = fixture();
        spec.files[0].sha256 = "0".repeat(64);
        assert!(install_archive(&root.join("source.zip"), &root, &spec).is_err());
        assert!(!root.join(&spec.id).exists());
        assert!(!root.join(format!("{}.staging", spec.id)).exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn resumes_a_partial_download_and_reports_actual_bytes() {
        use std::{io::Read, net::TcpListener};
        let (root, mut spec) = fixture();
        let bytes = fs::read(root.join("source.zip")).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        spec.url = format!(
            "http://127.0.0.1:{}/component.zip",
            listener.local_addr().unwrap().port()
        );
        let offset = bytes.len() / 3;
        fs::write(root.join(format!("{}.zip.part", spec.id)), &bytes[..offset]).unwrap();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                assert_eq!(stream.read(&mut byte).unwrap(), 1);
                request.push(byte[0]);
            }
            assert!(String::from_utf8_lossy(&request)
                .to_lowercase()
                .contains(&format!("range: bytes={offset}-")));
            write!(stream,"HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",bytes.len()-offset,offset,bytes.len()-1,bytes.len()).unwrap();
            stream.write_all(&bytes[offset..]).unwrap();
        });
        let manager = Manager::with_cache(root.join("absent"), root.clone());
        assert!(manager.prepare_with(&spec).is_ok());
        server.join().unwrap();
        assert!(valid_directory(&root.join(&spec.id), &spec));
        assert!(!root.join(format!("{}.zip.part", spec.id)).exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn failed_primary_source_resumes_the_same_archive_from_fallback() {
        use std::net::TcpListener;
        let (root, mut spec) = fixture();
        let bytes = fs::read(root.join("source.zip")).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/component.zip",
            listener.local_addr().unwrap().port()
        );
        spec.url = url.clone();
        spec.fallback_urls = vec![url];
        let offset = bytes.len() / 3;
        fs::write(root.join(format!("{}.zip.part", spec.id)), &bytes[..offset]).unwrap();
        let server = std::thread::spawn(move || {
            for fail in [true, false] {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    let mut byte = [0];
                    assert_eq!(stream.read(&mut byte).unwrap(), 1);
                    request.push(byte[0]);
                }
                if fail {
                    write!(stream,"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    assert!(String::from_utf8_lossy(&request)
                        .to_lowercase()
                        .contains(&format!("range: bytes={offset}-")));
                    write!(stream,"HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{}\r\nConnection: close\r\n\r\n",bytes.len()-offset,offset,bytes.len()-1,bytes.len()).unwrap();
                    stream.write_all(&bytes[offset..]).unwrap();
                }
            }
        });
        let manager = Manager::with_cache(root.join("absent"), root.clone());
        manager.prepare_with(&spec).unwrap();
        server.join().unwrap();
        assert!(valid_directory(&root.join(&spec.id), &spec));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn declining_video_download_keeps_runtime_idle_and_creates_no_files() {
        let (root, _) = fixture();
        let cache = root.join("uncreated-cache");
        let manager = Manager::with_cache(root.join("absent"), cache.clone());
        assert!(!manager.busy());
        assert_eq!(manager.status(), Status::Checking);
        let mut prompted = false;
        assert!(!manager.start_on_request(|| {
            prompted = true;
            false
        }));
        assert!(prompted);
        assert!(!manager.busy());
        assert_eq!(manager.status(), Status::Checking);
        assert!(!cache.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn production_manifest_is_complete_and_versioned() {
        let spec = manifest();
        assert_eq!(spec.files.len(), 8);
        assert!(spec.url.starts_with("https://"));
        assert!(!spec.url.contains("/latest/"));
        assert!(spec.files.iter().any(|f| f.name == "ffmpeg-shared.exe"));
        assert_eq!(spec.files.iter().map(|f| f.bytes).sum::<u64>(), 143193088);
        assert_eq!(spec.archive_format, "tar.xz");
        assert!(spec.url.starts_with("https://registry.npmmirror.com/"));
        assert!(spec
            .fallback_urls
            .iter()
            .any(|url| url.starts_with("https://github.com/")));
    }
}
