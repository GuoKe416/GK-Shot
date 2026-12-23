//! Recording-only key telemetry helper. Its lifetime is owned by the recorder's stdin pipe.
use std::{io::{self, BufRead, Write}, sync::{OnceLock, mpsc}, thread, time::{SystemTime, UNIX_EPOCH}};
use windows_sys::Win32::{Foundation::*, System::Threading::GetCurrentThreadId, UI::WindowsAndMessaging::*};

static EVENTS: OnceLock<mpsc::SyncSender<(u32, u32, u64)>> = OnceLock::new();

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = &*(lp as *const KBDLLHOOKSTRUCT);
        let msg = wp as u32;
        if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP) {
            let time = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
            if let Some(tx) = EVENTS.get() { let _ = tx.try_send((k.vkCode, msg, time)); }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wp, lp)
}

fn modifier(vk: u32) -> Option<&'static str> {
    match vk { 0x10 | 0xa0 | 0xa1 => Some("Shift"), 0x11 | 0xa2 | 0xa3 => Some("Ctrl"),
        0x12 | 0xa4 | 0xa5 => Some("Alt"), 0x5b | 0x5c => Some("Win"), _ => None }
}
fn key_name(vk: u32) -> String {
    match vk {
        0x41..=0x5a | 0x30..=0x39 => char::from_u32(vk).unwrap().to_string(),
        0x70..=0x87 => format!("F{}", vk-0x70+1),
        0x60..=0x69 => format!("Num {}", vk-0x60),
        8=>"Backspace".into(), 9=>"Tab".into(), 13=>"Enter".into(), 27=>"Esc".into(),
        32=>"Space".into(), 33=>"PgUp".into(), 34=>"PgDn".into(), 35=>"End".into(),
        36=>"Home".into(), 37=>"←".into(), 38=>"↑".into(), 39=>"→".into(), 40=>"↓".into(),
        45=>"Insert".into(), 46=>"Delete".into(), 20=>"CapsLock".into(), 44=>"PrtSc".into(),
        186=>";".into(),187=>"=".into(),188=>",".into(),189=>"-".into(),190=>".".into(),
        191=>"/".into(),192=>"`".into(),219=>"[".into(),220=>"\\".into(),221=>"]".into(),222=>"'".into(),
        _ => format!("Key {vk}"),
    }
}
fn chord(down: &mut [bool;256], vk: u32, pressed: bool) -> Option<Vec<String>> {
    let index = usize::try_from(vk).ok().filter(|i| *i < down.len())?;
    let repeated = down[index]; down[index] = pressed;
    if !pressed || repeated || modifier(vk).is_some() { return None; }
    let mut keys = Vec::new();
    for (label, codes) in [("Ctrl", &[0x11,0xa2,0xa3][..]), ("Alt", &[0x12,0xa4,0xa5][..]),
        ("Shift", &[0x10,0xa0,0xa1][..]), ("Win", &[0x5b,0x5c][..])] {
        if codes.iter().any(|i| down[*i]) { keys.push(label.into()); }
    }
    keys.push(key_name(vk)); Some(keys)
}
pub fn run() -> super::Result<()> {
    let (tx, rx) = mpsc::sync_channel(4096);
    EVENTS.set(tx).map_err(|_| "Key helper already initialized")?;
    let thread_id = unsafe { GetCurrentThreadId() };
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_NOREMOVE); }
    let handle = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), std::ptr::null_mut(), 0) };
    if handle.is_null() { return Err(io::Error::last_os_error().into()); }
    thread::spawn(move || {
        let mut down = [false;256]; let mut out = io::stdout().lock();
        let _ = writeln!(out, "{{\"ready\":true}}"); let _ = out.flush();
        for (vk, message, time) in rx {
            if let Some(keys) = chord(&mut down, vk, matches!(message, WM_KEYDOWN | WM_SYSKEYDOWN)) {
                if writeln!(out, "{}", serde_json::json!({"atMs":time,"keys":keys})).and_then(|_| out.flush()).is_err() { break; }
            }
        }
        unsafe { PostThreadMessageW(thread_id, WM_QUIT, 0, 0); }
    });
    thread::spawn(move || {
        // EOF also releases the hook when the service exits unexpectedly.
        let _ = io::stdin().lock().lines().next();
        unsafe { PostThreadMessageW(thread_id, WM_QUIT, 0, 0); }
    });
    unsafe {
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 { TranslateMessage(&msg); DispatchMessageW(&msg); }
        UnhookWindowsHookEx(handle);
    }
    Ok(())
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn combinations_release_and_repeat() {
        let mut d=[false;256];
        assert!(chord(&mut d,0xa4,true).is_none());
        assert_eq!(chord(&mut d,9,true),Some(vec!["Alt".into(),"Tab".into()]));
        assert!(chord(&mut d,9,true).is_none());
        chord(&mut d,9,false); chord(&mut d,0xa4,false);
        assert_eq!(chord(&mut d,0x70,true),Some(vec!["F1".into()]));
    }
}
