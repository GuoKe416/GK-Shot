//! Standalone prompter: no recorder service or editor bridge is exposed to this view.
use super::*;
use std::borrow::Cow;
use windows_sys::Win32::Foundation::HWND;

fn opacity(hwnd: HWND, percent: u8) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style | WS_EX_LAYERED as isize);
        SetLayeredWindowAttributes(hwnd, 0, (percent.clamp(20, 100) as f32 * 2.55).round() as u8, LWA_ALPHA);
    }
}

fn exclude(hwnd: HWND) -> bool {
    let mut actual = 0;
    unsafe {
        SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) != 0
            && GetWindowDisplayAffinity(hwnd, &mut actual) != 0
            && actual == WDA_EXCLUDEFROMCAPTURE
    }
}

pub fn run(root: &Path, profile: &Path, id: &str) -> Result<()> {
    let instance = match SingleInstance::acquire(&format!("{id}.note"))? {
        Acquired::Held(lock) => lock,
        Acquired::Forwarded => return Ok(()),
    };
    let zh = env::var("GK_SHOT_LOCALE").as_deref() != Ok("en");
    let ev = EventLoopBuilder::<String>::with_user_event().build();
    let proxy = ev.create_proxy();
    let window = WindowBuilder::new()
        .with_title(if zh {
            "GK-Shot · 录屏便签"
        } else {
            "GK-Shot · Recording notes"
        })
        .with_visible(false)
        .with_transparent(true)
        .with_decorations(false)
        .with_undecorated_shadow(true)
        .with_always_on_top(true)
        .with_window_icon(Some(Icon::from_rgba(icon().into_raw(), 64, 64)?))
        .with_inner_size(LogicalSize::new(520., 510.))
        .with_min_inner_size(LogicalSize::new(360., 185.))
        .build(&ev)?;
    // Prior to Windows 10 2004 the same flag draws a black rectangle instead.
    let build = windows_build();
    if build < 19041 || !exclude(window.hwnd() as _) {
        rfd::MessageDialog::new().set_title(STUDIO).set_description(if zh {
            "当前系统无法排除录屏便签，已停止显示。需要 Windows 10 2004 或更高版本并开启桌面合成。"
        } else { "Capture exclusion unavailable. Notes require Windows 10 2004 or later with desktop composition." }).show();
        return Ok(());
    }
    let mut context = WebContext::new(Some(profile.join("NotesWebView")));
    let dist = root.join("dist").canonicalize()?;
    const URL: &str = "https://notes.localhost/?showNotes=true";
    let view = WebViewBuilder::new_with_web_context(&mut context)
        .with_transparent(true)
        .with_https_scheme(true).with_url(URL)
        .with_navigation_handler(|s|s==URL)
        .with_new_window_req_handler(|_,_|NewWindowResponse::Deny)
        .with_initialization_script(format!("window.electronAPI={{gkLocale:'{}'}};addEventListener('DOMContentLoaded',()=>{{window.ipc.postMessage('opacity:'+(localStorage.getItem('gk-note-opacity')||100));}});", if zh {"zh-CN"}else{"en"}))
        .with_custom_protocol("notes".into(), move |_,req| {
            let relative = req.uri().path().trim_start_matches('/');
            let path = dist.join(if relative.is_empty() {"index.html"} else {relative});
            let body=path.canonicalize().ok().filter(|p|p.starts_with(&dist) && p.is_file()).and_then(|p|std::fs::read(p).ok());
            let mime=match path.extension().and_then(|s|s.to_str()).unwrap_or("") {
                "js"=>"application/javascript", "css"=>"text/css", "svg"=>"image/svg+xml",
                "png"=>"image/png", "jpg"|"jpeg"=>"image/jpeg", "woff2"=>"font/woff2", "woff"=>"font/woff",
                "ttf"=>"font/ttf", "otf"=>"font/otf", "json"=>"application/json", _=>"text/html; charset=utf-8",
            };
            wry::http::Response::builder().status(if body.is_some(){200}else{404}).header("Content-Type",mime)
                .header("Content-Security-Policy","default-src 'none'; img-src 'self' data: blob:; script-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self' data:; base-uri 'none'")
                .body(Cow::Owned(body.unwrap_or_default())).unwrap()
        })
        .with_ipc_handler(move |req| {let _=proxy.send_event(req.body().clone());})
        .build(&window)?;
    window.set_visible(true);
    let mut tick = Instant::now();
    ev.run(move |event, _, cf| {
        *cf = ControlFlow::WaitUntil(tick + Duration::from_millis(200));
        match event {
            Event::MainEventsCleared if tick.elapsed() >= Duration::from_millis(200) => {
                tick = Instant::now();
                if instance.activations().next().is_some() {
                    window.set_minimized(false);
                    window.set_focus();
                }
            }
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *cf = ControlFlow::Exit,
            Event::UserEvent(action) => match action.as_str() {
                "drag" => {
                    let _ = window.drag_window();
                }
                "close" => *cf = ControlFlow::Exit,
                "minimize" => window.set_minimized(true),
                "pin" | "unpin" => {
                    window.set_always_on_top(action == "pin");
                }
                "ready" => {
                    let _ = view.focus();
                }
                _ => { if let Some(percent)=action.strip_prefix("opacity:").and_then(|s|s.parse::<u8>().ok()) { opacity(window.hwnd() as _,percent); } }
            },
            _ => {}
        }
    })
}

fn windows_build() -> u32 {
    use windows_sys::Win32::System::Registry::*;
    let mut value = [0u16; 32];
    let mut len = std::mem::size_of_val(&value) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            windows_sys::w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            windows_sys::w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if rc != 0 {
        return 0;
    }
    String::from_utf16_lossy(&value)
        .trim_end_matches('\0')
        .parse()
        .unwrap_or_default()
}
