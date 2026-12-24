//! Use Shell item IDs instead of Explorer command-line parsing (spaces, commas, Unicode).
use std::path::Path;

/// Prefer the Recycle Bin; Windows asks before a permanent deletion if recycling is unavailable.
pub fn recycle_file(path:&Path)->Result<(),String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::*;
    let absolute=path.canonicalize().map_err(|e|e.to_string())?;
    let name=absolute.to_string_lossy();
    let name=if let Some(unc)=name.strip_prefix(r"\\?\UNC\") {format!(r"\\{unc}")} else {name.strip_prefix(r"\\?\").unwrap_or(&name).to_string()};
    let wide:Vec<u16>=std::ffi::OsStr::new(&name).encode_wide().chain([0,0]).collect();
    let mut operation=SHFILEOPSTRUCTW::default();
    operation.wFunc=FO_DELETE;operation.pFrom=wide.as_ptr();
    operation.fFlags=(FOF_ALLOWUNDO|FOF_SILENT|FOF_WANTNUKEWARNING) as u16;
    let result=unsafe {SHFileOperationW(&mut operation)};
    if result==0 && operation.fAnyOperationsAborted==0 {Ok(())} else {Err(format!("File removal cancelled or failed ({result})"))}
}

pub fn reveal_file(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::{System::Com::*, UI::Shell::*};
    let absolute = path.canonicalize().map_err(|e| e.to_string())?;
    // Shell display names use normal Win32 paths, not the extended-length prefix.
    let name = absolute.to_string_lossy();
    let name = if let Some(unc) = name.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else { name.strip_prefix(r"\\?\").unwrap_or(&name).to_string() };
    let wide: Vec<u16> = std::ffi::OsStr::new(&name).encode_wide().chain(Some(0)).collect();
    unsafe {
        let com = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        // RPC_E_CHANGED_MODE means this thread already has a valid COM apartment.
        if com < 0 && com != 0x80010106u32 as i32 { return Err(format!("Shell COM: 0x{:08X}", com as u32)); }
        let mut item = std::ptr::null_mut();
        let mut hr = SHParseDisplayName(wide.as_ptr(), std::ptr::null_mut(), &mut item, 0, std::ptr::null_mut());
        if hr >= 0 {
            // cidl=0: open the item's parent folder and select the item itself.
            hr = SHOpenFolderAndSelectItems(item, 0, std::ptr::null(), 0);
        }
        if !item.is_null() { CoTaskMemFree(item.cast()); }
        if com >= 0 { CoUninitialize(); }
        if hr < 0 { Err(format!("无法定位文件：0x{:08X}", hr as u32)) } else { Ok(()) }
    }
}
