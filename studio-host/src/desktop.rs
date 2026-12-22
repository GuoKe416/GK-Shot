//! Win32 window/screen picker, physical bounds and thumbnails. Coordinates passed to
//! the capture helper are pixels; WebView window layout uses device-independent units.
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

pub fn displays() -> Value {
    unsafe extern "system" fn enumerate(m: HMONITOR, _: HDC, _: *mut RECT, ctx: LPARAM) -> i32 {
        let out = &mut *(ctx as *mut Vec<Value>);
        let mut info: MONITORINFO = zeroed();
        info.cbSize = size_of::<MONITORINFO>() as _;
        if GetMonitorInfoW(m, &mut info) != 0 {
            let (mut x, mut y) = (96, 96);
            let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
            let r = info.rcMonitor;
            let scale = x as f64 / 96.;
            let bounds = |b: RECT| json!({"x":r.left+((b.left-r.left) as f64/scale).round() as i32,"y":r.top+((b.top-r.top) as f64/scale).round() as i32,"width":((b.right-b.left) as f64/scale).round(),"height":((b.bottom-b.top) as f64/scale).round()});
            let work = bounds(info.rcWork);
            let size = bounds(r);
            out.push(json!({"id":m as usize,"bounds":size,"workArea":work,"workAreaSize":{"width":work["width"],"height":work["height"]},"size":{"width":size["width"],"height":size["height"]},"physical":{"x":r.left,"y":r.top,"width":r.right-r.left,"height":r.bottom-r.top},"scaleFactor":scale,"primary":info.dwFlags&MONITORINFOF_PRIMARY!=0,"displayFrequency":60}));
        }
        1
    }
    let mut data: Vec<Value> = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null_mut(),
            Some(enumerate),
            &mut data as *mut _ as _,
        );
    }
    data.sort_by_key(|v| v["primary"] != true);
    Value::Array(data)
}

pub fn sources(opts: &Value) -> Value {
    unsafe extern "system" fn cb(hwnd: HWND, ctx: LPARAM) -> i32 {
        let out = &mut *(ctx as *mut Vec<Value>);
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == std::process::id()
            || IsWindowVisible(hwnd) == 0
            || IsIconic(hwnd) != 0
            || GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
        {
            return 1;
        }
        let mut affinity = 0;
        if GetWindowDisplayAffinity(hwnd, &mut affinity) != 0 && affinity == WDA_EXCLUDEFROMCAPTURE {
            return 1;
        }
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED as _, &mut cloaked as *mut _ as _, 4);
        let mut rect = RECT::default();
        let mut title = [0u16; 512];
        let len = GetWindowTextW(hwnd, title.as_mut_ptr(), 512);
        if cloaked != 0
            || len <= 0
            || GetWindowRect(hwnd, &mut rect) == 0
            || rect.right - rect.left < 32
            || rect.bottom - rect.top < 32
        {
            return 1;
        }
        let name = String::from_utf16_lossy(&title[..len as usize]);
        if name == "Program Manager" {
            return 1;
        }
        out.push(json!({"id":format!("window:{}:0",hwnd as usize),"name":name,"display_id":(MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST) as usize).to_string(),"rect":[rect.left,rect.top,rect.right-rect.left,rect.bottom-rect.top],"handle":hwnd as usize}));
        1
    }
    let mut out: Vec<Value> = vec![];
    let has = |kind: &str| {
        opts["types"]
            .as_array()
            .is_some_and(|v| v.iter().any(|s| s == kind))
    };
    if has("screen") {
        for (i, m) in displays().as_array().unwrap().iter().enumerate() {
            let r = &m["physical"];
            out.push(json!({"id":format!("screen:{}:0",i),"name":format!("Screen {}",i+1),"display_id":m["id"].to_string(),"rect":[r["x"],r["y"],r["width"],r["height"]]}));
        }
    }
    if has("window") {
        unsafe {
            EnumWindows(Some(cb), &mut out as *mut _ as _);
        }
    }
    let width = opts["thumbnailSize"]["width"]
        .as_i64()
        .unwrap_or(160)
        .clamp(0, 480) as i32;
    for row in &mut out {
        if width > 0 {
            let hwnd = row["handle"].as_u64().unwrap_or(0) as HWND;
            let r = |i: usize| row["rect"][i].as_i64().unwrap_or(0) as i32;
            if let Some(data) = unsafe { thumbnail(hwnd, r(0), r(1), r(2), r(3), width) } {
                row["thumbnail"] = Value::String(data);
            }
        }
        row.as_object_mut().unwrap().remove("handle");
        row.as_object_mut().unwrap().remove("rect");
    }
    Value::Array(out)
}
unsafe fn thumbnail(hwnd: HWND, x: i32, y: i32, w: i32, h: i32, width: i32) -> Option<String> {
    if w < 1 || h < 1 {
        return None;
    }
    let height = ((width as i64 * h as i64 / w as i64).clamp(1, 540)) as i32;
    let dc = GetWindowDC(hwnd);
    if dc.is_null() {
        return None;
    }
    let mem = CreateCompatibleDC(dc);
    let bitmap = CreateCompatibleBitmap(dc, width, height);
    let old = SelectObject(mem, bitmap);
    SetStretchBltMode(mem, HALFTONE);
    let (x, y) = if hwnd.is_null() { (x, y) } else { (0, 0) };
    let ok = StretchBlt(mem, 0, 0, width, height, dc, x, y, w, h, SRCCOPY);
    SelectObject(mem, old);
    let mut bi: BITMAPINFO = zeroed();
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = width;
    bi.bmiHeader.biHeight = -height;
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let read = GetDIBits(
        mem,
        bitmap,
        0,
        height as u32,
        pixels.as_mut_ptr().cast(),
        &mut bi,
        DIB_RGB_COLORS,
    );
    DeleteObject(bitmap);
    DeleteDC(mem);
    ReleaseDC(hwnd, dc);
    if ok == 0 || read == 0 {
        return None;
    }
    let mut rgb = Vec::with_capacity(pixels.len() * 3 / 4);
    for p in pixels.chunks_exact(4) {
        rgb.extend([p[2], p[1], p[0]]);
    }
    let mut buf = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 72)
        .encode(
            &rgb,
            width as _,
            height as _,
            image::ExtendedColorType::Rgb8,
        )
        .ok()?;
    Some(format!("data:image/jpeg;base64,{}", STANDARD.encode(buf)))
}
