//! Win32 GDI screen capture, monitor enumeration, window hit-testing and cursor drawing.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};

use image::RgbaImage;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC,
    GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT,
    DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFO, SRCCOPY,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DrawIconEx, EnumWindows, GetAncestor, GetClassNameW, GetCursorInfo, GetIconInfo, GetWindowLongPtrW,
    GetWindowRect, GetWindowThreadProcessId, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible,
    WindowFromPoint, CURSORINFO, CURSOR_SHOWING, DI_NORMAL, GA_ROOT, GWL_EXSTYLE, ICONINFO,
    MONITORINFOF_PRIMARY, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;

use crate::util::RectPx;

#[derive(Clone, Debug, Default)]
pub struct MonitorInfo {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub primary: bool,
}

#[derive(Clone, Debug)]
pub struct ScreenInfo {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub monitors: Vec<MonitorInfo>,
    pub dpi: u32,
    pub scale: f32,
}

#[derive(Clone, Debug)]
pub struct WindowHit {
    pub rect: RectPx,
    pub title: String,
    pub class: String,
}

pub fn set_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// CPUI creates windows in logical monitor coordinates. A desktop-spanning capture
/// must instead match the exact physical rectangle, including negative origins.
pub fn place_overlay(origin: (i32, i32), size: (u32, u32)) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    struct Placement { origin: (i32, i32), size: (u32, u32), ready: bool }
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> i32 {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != GetCurrentProcessId() || window_title(hwnd) != "GK-Shot Overlay" { return 1; }
        let state = &mut *(data as *mut Placement);
        let mut rect: RECT = zeroed();
        if GetWindowRect(hwnd, &mut rect) != 0 &&
            (rect.left, rect.top, rect.right-rect.left, rect.bottom-rect.top) ==
            (state.origin.0, state.origin.1, state.size.0 as i32, state.size.1 as i32) {
            state.ready = true;
        } else {
            SetWindowPos(hwnd, std::ptr::null_mut(), state.origin.0, state.origin.1,
                state.size.0 as i32, state.size.1 as i32, SWP_NOACTIVATE | SWP_NOZORDER);
        }
        0
    }
    let mut state = Placement { origin, size, ready: false };
    unsafe { EnumWindows(Some(visit), &mut state as *mut _ as LPARAM); }
    state.ready
}

#[cfg(test)]
mod geometry_tests {
    use super::*;
    #[test]
    fn hidden_overlay_uses_exact_physical_virtual_desktop_bounds() {
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        use windows_sys::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext,DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        let class:Vec<u16>="STATIC\0".encode_utf16().collect();
        let title:Vec<u16>="GK-Shot Overlay\0".encode_utf16().collect();
        unsafe {
            let previous=SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW,class.as_ptr(),title.as_ptr(),WS_POPUP,20,30,500,300,std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null_mut(),std::ptr::null());
            assert!(!hwnd.is_null());
            assert!(!place_overlay((-1920,-240),(4480,1680)));
            let ready=place_overlay((-1920,-240),(4480,1680));
            let mut rect:RECT=zeroed();
            GetWindowRect(hwnd,&mut rect);
            DestroyWindow(hwnd);
            SetThreadDpiAwarenessContext(previous);
            assert!(ready);
            assert_eq!((rect.left,rect.top,rect.right,rect.bottom),(-1920,-240,2560,1440));
        }
    }
}

pub fn system_scale() -> f32 {
    unsafe {
        let dpi = GetDpiForSystem();
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }
}

/// Primary monitor work area, excluding the taskbar.
pub fn primary_work_area() -> RectPx {
    unsafe {
        use windows_sys::Win32::Graphics::Gdi::{MonitorFromPoint,MONITOR_DEFAULTTOPRIMARY};
        let monitor=MonitorFromPoint(POINT {x:0,y:0},MONITOR_DEFAULTTOPRIMARY);
        let mut info:MONITORINFO=zeroed(); info.cbSize=size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor,&mut info)!=0 {
            let r=info.rcWork; return RectPx::new(r.left,r.top,r.right-r.left,r.bottom-r.top);
        }
    }
    let info=screen_info(); RectPx::new(info.x,info.y,info.w,info.h)
}

pub fn screen_info() -> ScreenInfo {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };
    let (x, y, w, h) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    let mut monitors: Vec<MonitorInfo> = Vec::new();
    unsafe extern "system" fn cb(hmon: HMONITOR, _hdc: HDC, _rect: *mut RECT, lparam: LPARAM) -> i32 {
        let list = &mut *(lparam as *mut Vec<MonitorInfo>);
        let mut mi: MONITORINFO = zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            list.push(MonitorInfo {
                x: mi.rcMonitor.left,
                y: mi.rcMonitor.top,
                w: mi.rcMonitor.right - mi.rcMonitor.left,
                h: mi.rcMonitor.bottom - mi.rcMonitor.top,
                primary: (mi.dwFlags & MONITORINFOF_PRIMARY) != 0,
            });
        }
        1
    }
    unsafe {
        EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(cb), &mut monitors as *mut _ as LPARAM);
    }
    let dpi = unsafe { GetDpiForSystem() };
    ScreenInfo {
        x,
        y,
        w: w.max(1),
        h: h.max(1),
        monitors,
        dpi,
        scale: if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 },
    }
}

/// Capture a physical-pixel rectangle of the virtual desktop into an RGBA image.
pub fn capture_rect(x: i32, y: i32, w: i32, h: i32, draw_cursor: bool) -> Result<RgbaImage, String> {
    if w <= 0 || h <= 0 {
        return Err("捕获区域为空".into());
    }
    // Guard against absurd allocations (e.g. broken monitor topology).
    if w > 32768 || h > 32768 {
        return Err("捕获区域过大".into());
    }
    unsafe {
        let hdc_screen = GetDC(std::ptr::null_mut());
        if hdc_screen.is_null() {
            return Err("GetDC 失败".into());
        }
        let hdc_mem = CreateCompatibleDC(hdc_screen);
        if hdc_mem.is_null() {
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err("CreateCompatibleDC 失败".into());
        }
        let hbmp = CreateCompatibleBitmap(hdc_screen, w, h);
        if hbmp.is_null() {
            DeleteDC(hdc_mem);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err("CreateCompatibleBitmap 失败".into());
        }
        let old = SelectObject(hdc_mem, hbmp as *mut c_void);

        let ok = BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, x, y, SRCCOPY | CAPTUREBLT);
        if ok == 0 {
            SelectObject(hdc_mem, old);
            DeleteObject(hbmp as *mut c_void);
            DeleteDC(hdc_mem);
            ReleaseDC(std::ptr::null_mut(), hdc_screen);
            return Err("BitBlt 失败".into());
        }

        if draw_cursor {
            draw_cursor_into(hdc_mem, x, y);
        }

        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..zeroed()
        };
        let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
        let lines = GetDIBits(
            hdc_mem,
            hbmp,
            0,
            h as u32,
            buf.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );

        SelectObject(hdc_mem, old);
        DeleteObject(hbmp as *mut c_void);
        DeleteDC(hdc_mem);
        ReleaseDC(std::ptr::null_mut(), hdc_screen);

        if lines == 0 {
            return Err("GetDIBits 失败".into());
        }
        // BGRA -> RGBA, force alpha to 255 (GDI leaves it 0).
        for px in buf.chunks_exact_mut(4) {
            px.swap(0, 2);
            px[3] = 255;
        }
        RgbaImage::from_raw(w as u32, h as u32, buf).ok_or_else(|| "图像缓冲区创建失败".into())
    }
}

unsafe fn draw_cursor_into(hdc: HDC, origin_x: i32, origin_y: i32) {
    let mut ci: CURSORINFO = zeroed();
    ci.cbSize = size_of::<CURSORINFO>() as u32;
    if GetCursorInfo(&mut ci) == 0 || ci.flags != CURSOR_SHOWING || ci.hCursor.is_null() {
        return;
    }
    let mut ii: ICONINFO = zeroed();
    let (hx, hy) = if GetIconInfo(ci.hCursor, &mut ii) != 0 {
        (ii.xHotspot as i32, ii.yHotspot as i32)
    } else {
        (0, 0)
    };
    let x = ci.ptScreenPos.x - origin_x - hx;
    let y = ci.ptScreenPos.y - origin_y - hy;
    DrawIconEx(hdc, x, y, ci.hCursor, 0, 0, 0, std::ptr::null_mut(), DI_NORMAL);
}

fn wide_string(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

fn window_title(hwnd: HWND) -> String {
    unsafe {
        let len = GetWindowTextLengthW(hwnd);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
        wide_string(&buf[..n.max(0) as usize])
    }
}

fn window_class(hwnd: HWND) -> String {
    unsafe {
        let mut buf = [0u16; 256];
        let n = GetClassNameW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
        wide_string(&buf[..n.max(0) as usize])
    }
}

fn window_rect(hwnd: HWND) -> Option<RectPx> {
    unsafe {
        let mut rect: RECT = zeroed();
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            &mut rect as *mut RECT as *mut c_void,
            size_of::<RECT>() as u32,
        );
        if hr < 0 {
            if GetWindowRect(hwnd, &mut rect) == 0 {
                return None;
            }
        }
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 8 || h <= 8 {
            return None;
        }
        Some(RectPx::new(rect.left, rect.top, w, h))
    }
}

fn is_cloaked(hwnd: HWND) -> bool {
    unsafe {
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut c_void,
            size_of::<u32>() as u32,
        );
        hr >= 0 && cloaked != 0
    }
}

struct EnumCtx {
    px: i32,
    py: i32,
    pid: u32,
    result: Option<WindowHit>,
}

/// Find the top-most visible, non-tool window that contains the screen point.
pub fn window_hit_at(px: i32, py: i32) -> Option<WindowHit> {
    unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> i32 {
        let ctx = &mut *(lparam as *mut EnumCtx);
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return 1;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == ctx.pid {
            return 1;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if ex & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_LAYERED) != 0 {
            return 1;
        }
        let class = window_class(hwnd);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return 1;
        }
        if is_cloaked(hwnd) {
            return 1;
        }
        let Some(rect) = window_rect(hwnd) else {
            return 1;
        };
        if ctx.px < rect.x || ctx.py < rect.y || ctx.px >= rect.right() || ctx.py >= rect.bottom() {
            return 1;
        }
        let title = window_title(hwnd);
        if title.is_empty() && class != "ApplicationFrameWindow" {
            return 1;
        }
        ctx.result = Some(WindowHit { rect, title, class });
        0
    }
    let mut ctx = EnumCtx {
        px,
        py,
        pid: unsafe { GetCurrentProcessId() },
        result: None,
    };
    unsafe {
        EnumWindows(Some(cb), &mut ctx as *mut EnumCtx as LPARAM);
    }
    ctx.result
}

/// Root window containing the point, resolved via the raw WindowFromPoint API (used by tests/diagnostics).
pub fn raw_window_from_point(px: i32, py: i32) -> Option<RectPx> {
    unsafe {
        let hwnd = WindowFromPoint(POINT { x: px, y: py });
        if hwnd.is_null() {
            return None;
        }
        let root = GetAncestor(hwnd, GA_ROOT);
        window_rect(if root.is_null() { hwnd } else { root })
    }
}

/// Inject a mouse-wheel event. Positive delta scrolls up, negative scrolls down.
pub fn send_wheel(delta: i32) {
    unsafe {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
                mi: MOUSEINPUT {
                    dx: 0,
                    dy: 0,
                    mouseData: delta as u32,
                    dwFlags: MOUSEEVENTF_WHEEL,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };
        SendInput(1, &input, size_of::<INPUT>() as i32);
    }
}

/// Physical cursor position.
pub fn cursor_pos() -> (i32, i32) {
    unsafe {
        let mut p = POINT { x: 0, y: 0 };
        windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
        (p.x, p.y)
    }
}

/// Move the cursor (physical pixels).
pub fn set_cursor_pos(x: i32, y: i32) {
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos(x, y);
    }
}
