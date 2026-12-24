#![windows_subsystem = "windows"]
mod bridge;
mod desktop;
mod native;
mod notes;
mod keys;
mod media;
#[path = "../../src/shell.rs"]
mod shell;
use bridge::Bridge;
use cpui_desktop::{
    Acquired, Event as ShortcutEvent, GlobalShortcuts, SingleInstance, Tray, TrayEvent, TrayItem,
    TrayMenu,
};
use serde_json::{json, Value};
use std::{
    collections::{hash_map::DefaultHasher, HashMap},
    env,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalSize, PhysicalPosition},
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopWindowTarget},
    platform::windows::{WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, Window, WindowBuilder},
};
use windows_sys::Win32::{Foundation::POINT, System::Power::*, UI::WindowsAndMessaging::*};
use windows_core::Interface;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Settings9;
use wry::{NewWindowResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows};
const STUDIO: &str = "GK-Shot Studio";
const ORIGIN: &str = "https://gk.localhost/";
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
struct Surface {
    view: WebView,
    window: Window,
    overlay: bool,
}
fn icon() -> image::RgbaImage {
    image::load_from_memory(include_bytes!("../../assets/gk-shot.png"))
        .unwrap()
        .thumbnail(64, 64)
        .into_rgba8()
}
fn position(r: &Value) -> PhysicalPosition<i32> {
    let x = r["x"].as_f64().unwrap_or(0.);
    let y = r["y"].as_f64().unwrap_or(0.);
    let screens = desktop::displays();
    for m in screens.as_array().unwrap() {
        let p = &m["bounds"];
        let (xx, yy) = (p["x"].as_f64().unwrap(), p["y"].as_f64().unwrap());
        let s = m["scaleFactor"].as_f64().unwrap();
        if x >= xx
            && y >= yy
            && x < xx + p["width"].as_f64().unwrap()
            && y < yy + p["height"].as_f64().unwrap()
        {
            return PhysicalPosition::new(
                (xx + (x - xx) * s).round() as _,
                (yy + (y - yy) * s).round() as _,
            );
        }
    }
    PhysicalPosition::new(x as _, y as _)
}
fn size(o: &Value) -> LogicalSize<f64> {
    LogicalSize::new(
        o["width"].as_f64().unwrap_or(960.).max(1.),
        o["height"].as_f64().unwrap_or(640.).max(1.),
    )
}
fn create(
    target: &EventLoopWindowTarget<Value>,
    m: &Value,
    bridge: &Bridge,
    context: &mut WebContext,
    root: &Path,
) -> Result<Surface> {
    let id = m["id"].as_u64().unwrap();
    let o = &m["opts"];
    let overlay = o["transparent"] == true;
    let icon = Icon::from_rgba(icon().into_raw(), 64, 64)?;
    let mut builder = WindowBuilder::new()
        .with_title(o["title"].as_str().unwrap_or(STUDIO))
        .with_visible(false)
        .with_focused(false)
        .with_inner_size(size(o))
        .with_window_icon(Some(icon))
        .with_resizable(o["resizable"] != false)
        .with_transparent(overlay)
        .with_decorations(o["frame"] != false)
        .with_skip_taskbar(o["skipTaskbar"] == true)
        .with_always_on_top(o["alwaysOnTop"] == true)
        .with_undecorated_shadow(!overlay);
    if o["x"].is_number() {
        builder = builder.with_position(position(o))
    }
    if o["minWidth"].is_number() || o["minHeight"].is_number() {
        builder = builder.with_min_inner_size(LogicalSize::new(
            o["minWidth"].as_f64().unwrap_or(1.),
            o["minHeight"].as_f64().unwrap_or(1.),
        ))
    }
    let w = builder.build(target)?;
    let route = m["route"].as_str().unwrap();
    let url = format!("{ORIGIN}{route}");
    let b = bridge.clone();
    let b2 = bridge.clone();
    let b3 = bridge.clone();
    let b4 = bridge.clone();
    let config = json!({"locale":env::var("GK_SHOT_LOCALE").unwrap_or_else(|_|"zh-CN".into()),"os":m["system"],"id":id});
    let init = format!("if(location.origin==='https://gk.localhost' && window===top){{window.GK_ENV={config};\n{}\n}}",std::fs::read_to_string(root.join("service/init.js"))?);
    let view = WebViewBuilder::new_with_web_context(context)
        .with_transparent(overlay)
        .with_https_scheme(true)
        .with_additional_browser_args("--autoplay-policy=no-user-gesture-required --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --enable-blink-features=AudioVideoTracks")
        .with_initialization_script(init).with_url(url.clone())
        .with_navigation_handler(move|s|s==url||s.starts_with(&format!("{url}#")))
        .with_new_window_req_handler(|_,_|NewWindowResponse::Deny)
        .with_asynchronous_custom_protocol("gk".into(),move|_,req,res|b.resource(id,req,res))
        .with_drag_drop_handler(move|event|{if let wry::DragDropEvent::Drop{paths,..}=event{b4.send(json!({"op":"drop","id":id,"paths":paths}));}false})
        .with_ipc_handler(move|req|{
            if req.body() == "gk-open-note" {
                if let Ok(exe) = env::current_exe() { let _ = std::process::Command::new(exe).arg("--gk-note").spawn(); }
                return;
            }
            if let Ok(v)=serde_json::from_str::<Value>(req.body()){b2.send(json!({"op":"web","id":id,"data":v}));}})
        .with_on_page_load_handler(move|stage,_|if matches!(stage,wry::PageLoadEvent::Finished){b3.send(json!({"op":"loaded","id":id}));}).build(&w)?;
    // web.js already routes titlebar drags to Tao. WebView2's CSS drag regions
    // create native child windows for animated SVG/text fragments and repeatedly
    // show/reposition them during startup, starving IPC and the first video frame.
    unsafe {
        if let Ok(settings) = view.webview().Settings()?.cast::<ICoreWebView2Settings9>() {
            settings.SetIsNonClientRegionSupportEnabled(false)?;
        }
    }
    bridge.send(json!({"op":"handle","id":id,"hwnd":w.hwnd()}));
    Ok(Surface {
        view,
        window: w,
        overlay,
    })
}
#[path="../../shared-ui/video_prompt.rs"]
mod video_prompt;
fn main() {
    if env::args().any(|a|a=="--gk-confirm-video-download") {
        std::process::exit(if video_prompt::run(env::args().any(|a|a=="--zh")) {0} else {2});
    }
    if let Err(e) = run() {
        eprintln!("{e}");
        if env::args().any(|a| a == "--gk-keys") { return; }
        let _ = rfd::MessageDialog::new()
            .set_title(STUDIO)
            .set_description(format!(
                "无法启动工作室。请检查 WebView2 运行时和程序文件。\n{e}"
            ))
            .show();
        std::process::exit(1)
    }
}
fn run() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if let Some(arg @ ("--protect" | "--unprotect")) = args.first().map(String::as_str) {
        if native::protect(arg == "--unprotect").is_err() {
            std::process::exit(1);
        }
        return Ok(());
    }
    let root = env::current_exe()?.parent().unwrap().to_path_buf();
    if args.first().is_some_and(|a| a == "--gk-video-setup") {
        return media::setup_window(&root);
    }
    let profile = env::var_os("GK_SHOT_STUDIO_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("APPDATA").unwrap()).join(STUDIO));
    std::fs::create_dir_all(&profile)?;
    let gui = args.is_empty() || args[0].starts_with("--gk-");
    let mut h = DefaultHasher::new();
    profile.hash(&mut h);
    let app_id = format!("com.gk-shot.studio.{:x}", h.finish());
    if args.first().is_some_and(|a| a == "--gk-note") {
        return notes::run(&root, &profile, &app_id);
    }
    if args.first().is_some_and(|a| a == "--gk-keys") {
        return keys::run();
    }
    let instance = if gui {
        match SingleInstance::acquire(&app_id)? {
            Acquired::Forwarded => return Ok(()),
            Acquired::Held(s) => Some(s),
        }
    } else {
        None
    };
    if args.first().is_some_and(|v| v == "--gk-pause-recording") {
        return Ok(());
    }
    if !media::prepare(&root, gui)? { return Ok(()); }
    let ev = EventLoopBuilder::<Value>::with_user_event().build();
    let proxy = ev.create_proxy();
    let web_profile = if gui {
        profile.join("WebView2")
    } else {
        profile.join("WebView2-runners")
    };
    let mut context = WebContext::new(Some(web_profile));
    let mut surfaces = HashMap::<u64, Surface>::new();
    let (b, mut worker) = Bridge::start(&root, proxy.clone(), desktop::displays())?;
    let mut tray: Option<Tray> = None;
    let mut last_cursor = (i32::MIN, i32::MIN);
    let mut tick = Instant::now();
    let mut monitor_check = Instant::now();
    let mut screens = desktop::displays();
    let shortcuts = if gui {
        GlobalShortcuts::new(&app_id).ok()
    } else {
        None
    };
    let mut key = None;
    let handler = move |event: Event<'_, Value>,
                        target: &EventLoopWindowTarget<Value>,
                        cf: &mut ControlFlow| {
        *cf = ControlFlow::WaitUntil(tick + Duration::from_millis(30));
        match event {
            Event::MainEventsCleared if tick.elapsed() >= Duration::from_millis(30) => {
                tick = Instant::now();
                *cf = ControlFlow::WaitUntil(tick + Duration::from_millis(30));
                if let Some(inst) = &instance {
                    for activation in inst.activations() {
                        let args: Vec<_> = activation
                            .args()
                            .iter()
                            .map(|s| s.to_string_lossy())
                            .collect();
                        b.send(json!({"op":"activation","args":args}));
                    }
                }
                if let Some(tray) = &tray {
                    for ev in tray.events() {
                        let item = match ev {
                            TrayEvent::Clicked => "click".to_owned(),
                            TrayEvent::Menu(id) => id,
                            _ => continue,
                        };
                        b.send(json!({"op":"tray","item":item}));
                    }
                }
                if monitor_check.elapsed() > Duration::from_secs(2) {
                    monitor_check = Instant::now();
                    let now = desktop::displays();
                    if screens != now {
                        screens = now;
                        b.send(json!({"op":"displays","data":screens}));
                    }
                }
                if surfaces.values().any(|s| s.overlay) {
                    let mut p = POINT::default();
                    unsafe {
                        GetCursorPos(&mut p);
                    }
                    if (p.x, p.y) != last_cursor {
                        last_cursor = (p.x, p.y);
                        b.send(json!({"op":"cursor","x":p.x,"y":p.y}));
                    }
                }
                if let Some(reg) = &shortcuts {
                    for event in reg.events() {
                        if matches!(event,ShortcutEvent::Pressed(sc) if Some(sc)==key) {
                            b.send(json!({"op":"hotkey"}));
                        }
                    }
                }
                if let Ok(Some(code)) = worker.try_wait() {
                    *cf = ControlFlow::ExitWithCode(code.code().unwrap_or(1));
                }
            }
            Event::WindowEvent {
                window_id, event, ..
            } => {
                if let Some((&id, s)) = surfaces.iter().find(|(_, s)| s.window.id() == window_id) {
                    let w = &s.window;
                    match event {
                        WindowEvent::CloseRequested => b.send(json!({"op":"close","id":id})),
                        WindowEvent::Focused(yes) => {
                            b.send(json!({"op":"focus","id":id,"value":yes}))
                        }
                        WindowEvent::Resized(_) | WindowEvent::Moved(_) => {
                            if !w.is_minimized() {
                                let scale = w.scale_factor();
                                let p = w.outer_position().unwrap_or_default();
                                let sz = w.inner_size().to_logical::<f64>(scale);
                                b.send(json!({"op":"bounds","id":id,"x":p.x,"y":p.y,"width":sz.width.round(),"height":sz.height.round(),"maximized":w.is_maximized()}));
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::UserEvent(m) => {
                let id = m["id"].as_u64().unwrap_or(0);
                let op = m["op"].as_str().unwrap_or("");
                match op {
                    "create" => match create(target, &m, &b, &mut context, &root) {
                        Ok(s) => {
                            surfaces.insert(id, s);
                        }
                        Err(e) => {
                            eprintln!("Studio window: {e}");
                            b.send(json!({"op":"fatal","error":e.to_string()}));
                        }
                    },
                    "destroy" => {
                        surfaces.remove(&id);
                    }
                    "disconnect" => {
                        if let Ok(Some(status)) = worker.try_wait() {
                            *cf = ControlFlow::ExitWithCode(status.code().unwrap_or(1));
                        }
                    }
                    "tray" => {
                        if tray.is_none() {
                            tray = Tray::new(
                                &app_id,
                                &cpui::Bitmap::from_rgba(64, 64, icon().into_raw()).unwrap(),
                            )
                            .ok();
                        }
                        let Some(t) = tray.as_ref() else { return };
                        let mut menu = TrayMenu::new();
                        if let Some(items) = m["items"].as_array() {
                            for (i, item) in items.iter().enumerate() {
                                menu = if let Some(label) = item.as_str() {
                                    menu.item(TrayItem::new(i.to_string(), label))
                                } else {
                                    menu.separator()
                                }
                            }
                        }
                        t.set_tooltip(m["tip"].as_str().unwrap_or(STUDIO));
                        t.set_menu(&menu);
                    }
                    "inhibit" => unsafe {
                        SetThreadExecutionState(if m["value"] == true {
                            ES_CONTINUOUS | ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED
                        } else {
                            ES_CONTINUOUS
                        });
                    },
                    "clipboard" => {
                        if let Ok(mut cb) = arboard::Clipboard::new() {
                            let _ = cb.set_text(m["text"].as_str().unwrap_or(""));
                        }
                    }
                    "hotkey" => {
                        let candidate = m["key"].as_str().and_then(native::shortcut);
                        let mut accepted = false;
                        if let (Some(reg), Some(sc)) = (&shortcuts, candidate) {
                            if Some(sc) == key {
                                accepted = true;
                            } else if reg.register(sc, "Open GK-Shot Studio").is_ok() {
                                if let Some(old) = key.replace(sc) {
                                    reg.unregister(old);
                                }
                                accepted = true;
                            }
                        }
                        b.send(json!({"op":"answer","id":id,"result":accepted}));
                    }
                    "reveal" => {
                        let tx = b.clone();
                        thread::spawn(move || {
                            let error = shell::reveal_file(Path::new(m["file"].as_str().unwrap_or(""))).err();
                            tx.send(json!({"op":"answer","id":id,"error":error}));
                        });
                    }
                    "trash" => {
                        let tx = b.clone();
                        thread::spawn(move || {
                            let e = native::recycle(m["file"].as_str().unwrap_or("")).err();
                            tx.send(json!({"op":"answer","id":id,"error":e}));
                        });
                    }
                    "sources" | "dialog" => {
                        let tx = b.clone();
                        let sources = op == "sources";
                        thread::spawn(move || {
                            let result = if sources {
                                desktop::sources(&m["options"])
                            } else {
                                native::dialog(&m)
                            };
                            tx.send(json!({"op":"answer","id":id,"result":result}));
                        });
                    }
                    "drag" => {
                        if let Some(s) = surfaces.get(&id) {
                            let _ = s.window.drag_window();
                        }
                    }
                    _ => {
                        if let Some(s) = surfaces.get(&id) {
                            let w = &s.window;
                            let v = m["value"] == true;
                            match op {
                                "script" => {
                                    let _ = s.view.evaluate_script(m["js"].as_str().unwrap_or(""));
                                }
                                "visible" => {
                                    w.set_visible(v);
                                    if v && m["focus"] == true {
                                        w.set_focus();
                                        let _ = s.view.focus();
                                    }
                                }
                                "focus" => {
                                    w.set_minimized(false);
                                    w.set_focus();
                                    let _ = s.view.focus();
                                }
                                "maximize" => w.set_maximized(v),
                                "minimize" => w.set_minimized(v),
                                "top" => w.set_always_on_top(v),
                                "resizable" => w.set_resizable(v),
                                "bounds" => {
                                    let r = &m["bounds"];
                                    w.set_outer_position(position(r));
                                    w.set_inner_size(size(r));
                                }
                                "protect" => unsafe {
                                    SetWindowDisplayAffinity(
                                        w.hwnd() as _,
                                        if v { 0x11 } else { 0 },
                                    );
                                },
                                "ignore" => {
                                    let _ = w.set_ignore_cursor_events(v);
                                }
                                _ => {}
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    };
    ev.run(handler)
}
