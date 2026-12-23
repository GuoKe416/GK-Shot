use sha2::{Digest, Sha256};
use std::{
    ffi::c_void,
    fs::{self, OpenOptions},
    io::{Seek, SeekFrom, Write},
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT},
    Networking::WinHttp::*,
    System::Threading::*,
};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn check(value: i32) -> Result<(), String> {
    if value == 0 {
        Err(std::io::Error::last_os_error().to_string())
    } else {
        Ok(())
    }
}
struct Http(*mut c_void);
impl Drop for Http {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn http(p: *mut c_void) -> Result<Http, String> {
    check((!p.is_null()) as i32)?;
    Ok(Http(p))
}
pub struct Guard(*mut c_void);
impl Drop for Guard {
    fn drop(&mut self) {
        unsafe {
            ReleaseMutex(self.0);
            CloseHandle(self.0);
        }
    }
}
pub fn lock(cache: &Path, mut waiting: impl FnMut()) -> Result<Guard, String> {
    // Windows releases ownership if a process exits, so a crash never leaves a stale download lock.
    let absolute = fs::canonicalize(cache).map_err(|e| e.to_string())?;
    let hash = format!(
        "{:x}",
        Sha256::digest(absolute.to_string_lossy().to_lowercase().as_bytes())
    );
    let name = wide(&format!("Local\\GK-Shot-Video-{}", &hash[..32]));
    unsafe {
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        check((!handle.is_null()) as i32)?;
        loop {
            match WaitForSingleObject(handle, 250) {
                WAIT_OBJECT_0 | WAIT_ABANDONED => return Ok(Guard(handle)),
                WAIT_TIMEOUT => waiting(),
                _ => {
                    CloseHandle(handle);
                    return Err(std::io::Error::last_os_error().to_string());
                }
            }
        }
    }
}
pub fn file(
    url: &str,
    destination: &Path,
    total: u64,
    mut progress: impl FnMut(u64),
) -> Result<(), String> {
    if url.chars().any(char::is_control) {
        return Err("Invalid download URL".into());
    }
    let mut received = fs::metadata(destination).map_or(0, |m| m.len());
    if received == total {
        progress(total);
        return Ok(());
    }
    if received > total {
        fs::remove_file(destination).map_err(|e| e.to_string())?;
        received = 0;
    }
    let encoded = wide(url);
    let mut parts = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        ..Default::default()
    };
    unsafe {
        check(WinHttpCrackUrl(
            encoded.as_ptr(),
            0,
            ICU_REJECT_USERPWD,
            &mut parts,
        ))?;
        let host = String::from_utf16_lossy(std::slice::from_raw_parts(
            parts.lpszHostName,
            parts.dwHostNameLength as usize,
        ));
        let path = String::from_utf16_lossy(std::slice::from_raw_parts(
            parts.lpszUrlPath,
            parts.dwUrlPathLength as usize,
        ));
        let secure = parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS;
        if !secure && !(parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTP && host == "127.0.0.1") {
            return Err("HTTPS required".into());
        }
        let session = http(WinHttpOpen(
            wide("GK-Shot/VideoRuntime").as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 10000, 15000, 15000, 30000))?;
        let connection = http(WinHttpConnect(
            session.0,
            wide(&host).as_ptr(),
            parts.nPort,
            0,
        ))?;
        let request = http(WinHttpOpenRequest(
            connection.0,
            wide("GET").as_ptr(),
            wide(if path.is_empty() { "/" } else { &path }).as_ptr(),
            null(),
            null(),
            null(),
            if secure { WINHTTP_FLAG_SECURE } else { 0 },
        ))?;
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
        check(WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&policy as *const u32).cast(),
            4,
        ))?;
        let headers = wide(&format!(
            "Accept: application/octet-stream\r\n{}",
            if received > 0 {
                format!("Range: bytes={received}-\r\n")
            } else {
                String::new()
            }
        ));
        check(WinHttpSendRequest(
            request.0,
            headers.as_ptr(),
            u32::MAX,
            null(),
            0,
            0,
            0,
        ))?;
        check(WinHttpReceiveResponse(request.0, null_mut()))?;
        let mut status = 0u32;
        check(WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            null_mut(),
        ))?;
        if status != 200 && status != 206 {
            return Err(format!("视频组件下载失败：HTTP {status}"));
        }
        if status == 200 {
            received = 0;
        }
        if status == 206 {
            let mut value = [0u16; 128];
            let mut bytes = (value.len() * 2) as u32;
            check(WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_CONTENT_RANGE,
                null(),
                value.as_mut_ptr().cast(),
                &mut bytes,
                null_mut(),
            ))?;
            let range = String::from_utf16_lossy(&value[..(bytes as usize / 2).min(value.len())])
                .trim_matches('\0')
                .to_owned();
            if !range.starts_with(&format!("bytes {received}-"))
                || !range.ends_with(&format!("/{total}"))
            {
                return Err("Invalid component download range".into());
            }
        }
        let mut output = OpenOptions::new()
            .create(true)
            .truncate(received == 0)
            .write(true)
            .open(destination)
            .map_err(|e| e.to_string())?;
        output
            .seek(SeekFrom::Start(received))
            .map_err(|e| e.to_string())?;
        progress(received);
        let mut buffer = [0u8; 65536];
        loop {
            let mut count = 0;
            check(WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
                &mut count,
            ))?;
            if count == 0 {
                break;
            }
            if received + count as u64 > total {
                return Err("Component download exceeds expected size".into());
            }
            output
                .write_all(&buffer[..count as usize])
                .map_err(|e| e.to_string())?;
            received += count as u64;
            progress(received);
        }
        output.sync_all().map_err(|e| e.to_string())?;
        if received != total {
            return Err("视频组件下载中断，可继续下载。".into());
        }
    }
    Ok(())
}
