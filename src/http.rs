//! Synchronous Windows HTTP client, called only on worker threads.
use serde_json::Value;
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
};
use windows_sys::Win32::Networking::WinHttp::*;
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn check(ok: i32) -> Result<(), String> {
    if ok == 0 {
        Err(std::io::Error::last_os_error().to_string())
    } else {
        Ok(())
    }
}
fn handle(p: *mut c_void) -> Result<Handle, String> {
    check((!p.is_null()) as i32)?;
    Ok(Handle(p))
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn json(url: &str, body: Option<&Value>, key: &str) -> Result<Value, String> {
    if url.chars().any(char::is_control) || url.contains('#') || key.chars().any(char::is_control) {
        return Err("Invalid URL or token".into());
    }
    let url = wide(url);
    let mut parts = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        ..Default::default()
    };
    let mut headers =
        "Accept: application/json\r\nContent-Type: application/json; charset=utf-8\r\n".to_owned();
    if !key.is_empty() {
        headers.push_str(&format!("Authorization: Bearer {key}\r\n"));
    }
    let verb = wide(if body.is_some() { "POST" } else { "GET" });
    let payload = body.map(Value::to_string).unwrap_or_default();
    let len = payload.len() as u32;
    // WinHttpCrackUrl points into `url`; copy the two components while it is live.
    unsafe {
        check(WinHttpCrackUrl(
            url.as_ptr(),
            0,
            ICU_REJECT_USERPWD,
            &mut parts,
        ))?;
        if parts.dwHostNameLength == 0 {
            return Err("Missing host".into());
        }
        let host = String::from_utf16_lossy(std::slice::from_raw_parts(
            parts.lpszHostName,
            parts.dwHostNameLength as usize,
        ));
        let path = if parts.dwUrlPathLength == 0 {
            "/".to_owned()
        } else {
            String::from_utf16_lossy(std::slice::from_raw_parts(
                parts.lpszUrlPath,
                parts.dwUrlPathLength as usize,
            ))
        };
        let flags = if parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTPS {
            WINHTTP_FLAG_SECURE
        } else if parts.nScheme == WINHTTP_INTERNET_SCHEME_HTTP
            && matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]" | "::1")
        {
            0
        } else {
            return Err("HTTPS required (except localhost)".into());
        };
        let session = handle(WinHttpOpen(
            wide(concat!("GK-Shot/", env!("CARGO_PKG_VERSION"))).as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        check(WinHttpSetTimeouts(session.0, 5000, 8000, 10000, 20000))?;
        let conn = handle(WinHttpConnect(
            session.0,
            wide(&host).as_ptr(),
            parts.nPort,
            0,
        ))?;
        let req = handle(WinHttpOpenRequest(
            conn.0,
            verb.as_ptr(),
            wide(&path).as_ptr(),
            null(),
            null(),
            null(),
            flags,
        ))?;
        let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        check(WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&policy as *const u32).cast(),
            4,
        ))?;
        check(WinHttpSendRequest(
            req.0,
            wide(&headers).as_ptr(),
            u32::MAX,
            if len == 0 {
                null()
            } else {
                payload.as_ptr().cast()
            },
            len,
            len,
            0,
        ))?;
        check(WinHttpReceiveResponse(req.0, null_mut()))?;
        let mut status = 0u32;
        check(WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&mut status as *mut u32).cast(),
            &mut 4,
            null_mut(),
        ))?;
        if !(200..300).contains(&status) {
            return Err(format!("HTTP {status}"));
        }
        let mut result = Vec::new();
        let mut buf = [0u8; 16384];
        loop {
            let mut n = 0;
            check(WinHttpReadData(
                req.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut n,
            ))?;
            if n == 0 {
                break;
            }
            if result.len() + n as usize > 4 * 1024 * 1024 {
                return Err("Response too large".into());
            }
            result.extend_from_slice(&buf[..n as usize]);
        }
        serde_json::from_slice(&result).map_err(|_| "Invalid JSON".into())
    }
}
