//! Application state and CPUI wiring: windows, shortcuts, tray, channels and actions.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use cpui::{
    App, AppControl, Bitmap, Color, Frame, Key, Options, Rect, Shortcut, Ui, Waker, Window,
};
use cpui_desktop::{
    Event as GlobalEvent, GlobalShortcuts, SingleInstance, Tray, TrayEvent, TrayItem, TrayMenu,
};
use image::RgbaImage;

use crate::{capture, translate, update::Updates};
use std::sync::Arc;
use crate::clipboard;
use crate::config::{set_autostart, Action, AppConfig, Lang};
use crate::editor::{Editor, EditorCmd, KeyAction};
use crate::history::History;
use crate::i18n::{t, tf};
use crate::input::UiInput;
use crate::longshot::{Direction, EndDetector, StitchResult, Stitcher};
use crate::ocr;
use crate::overlay::{OverlayMode, OverlayOutcome};
use crate::pin::{PinCmd, PinWindow};
use crate::qr;
use crate::recorder::{self, RecMsg, Recording};
use crate::shortcut;
use crate::theme::{self, NoticeKind};
use crate::util::{self, Pt, RectPx};

pub const APP_ID: &str = "com.gk-shot.app";
pub const TAG_OVERLAY: u32 = 0x4F56_0001;
pub const TAG_EDITOR: u32 = 0x4544_0001;
const TAG_OCR_IMAGE: u32 = 0x4F43_0001;
const TAG_OCR_SOURCE: u32 = 0x4F43_0002;
const TAG_PIN_MASK: u32 = 0xF000_0000;
const TAG_PIN_BASE: u32 = 0x1000_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Capture,
    Studio,
    History,
    Hotkeys,
    Settings,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub kind: NoticeKind,
    pub until: Instant,
}

enum ScanResult {
    Text { source: Arc<translate::Source>, image_mode: bool },
    Qr { image: RgbaImage, text: String },
}
pub struct PendingOcr {
    rx: Receiver<Result<ScanResult, String>>,
    target: Option<Window>,
    pub started: Instant,
}

pub struct OcrDialogState {
    source: Arc<translate::Source>,
    text: String,
    translated: String,
    result: Option<RgbaImage>,
    job: Option<translate::Job>,
    reading: Option<Receiver<Result<ocr::Document,String>>>,
    scan_started: Instant,
    image_mode: bool,
    qr: bool,
    message: String,
}

impl OcrDialogState {
    fn run(&mut self, settings: &translate::Settings) {
        self.message.clear();
        self.translated.clear();
        self.result = None;
        self.scan_started = Instant::now();
        self.job = Some(translate::start(settings.clone(), self.source.clone(), self.text.clone(), self.image_mode));
    }

    fn image(&self) -> &RgbaImage {
        self.result.as_ref().unwrap_or(&self.source.image)
    }

    fn reread(&mut self, language: String) {
        let (tx,rx)=channel();
        let source=self.source.clone();
        std::thread::spawn(move || { let _=tx.send(ocr::recognize_document(&source.image,&language)); });
        self.reading=Some(rx); self.scan_started=Instant::now();
        self.result=None; self.translated.clear(); self.message.clear();
    }

    fn poll(&mut self, lang: Lang) {
        if let Some(rx)=&self.reading {
            match rx.try_recv() {
                Err(TryRecvError::Empty)=>return,
                Ok(Ok(doc))=>{
                    self.text=doc.text.clone();
                    self.source=Arc::new(translate::Source {doc,image:self.source.image.clone()});
                    if self.text.trim().is_empty() {self.message=t(lang,"ocr.empty").into();}
                },
                Ok(Err(e))=>self.message=e,
                Err(_)=>self.message=t(lang,"ocr.empty").into(),
            }
            self.reading=None;
        }
        let Some(job) = &self.job else { return };
        match job.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok(Ok(view)) => {
                self.translated = view.text;
                self.result = view.image;
            }
            Ok(Err(e)) => self.message = format!("{}: {e}", t(lang, "tr.failed")),
            Err(_) => self.message = t(lang, "tr.failed").into(),
        }
        self.job = None;
    }
}

pub struct EditorWindow {
    pub uid: u64,
    pub window: Window,
    pub title: String,
    pub editor: Editor,
    pub origin: (f32, f32),
    pub k: f32,
    pub viewport: crate::viewport::Viewport,
    pub clip: Rect,
    pub focus_pending: bool,
}

pub struct LongShotState {
    pub rect: RectPx,
    pub stitcher: Stitcher,
    pub last_sample: Instant,
    pub auto_scroll: bool,
    pub last_scroll: Instant,
    pending_scroll: Option<Instant>,
    end_detector: EndDetector,
    pub preview: cpui::Bitmap,
    pub wait: Duration,
    preview_excluded: bool,
    pub stalled: bool,
    pub interval_ms: u64,
    pub step: i32,
    pub done: bool,
    pub cancel: bool,
}

fn preview_bitmap(img: &RgbaImage) -> cpui::Bitmap {
    let image=util::thumbnail(img,208,20_000);
    cpui::Bitmap::from_rgba(image.width(),image.height(),image.into_raw()).expect("capture preview")
}
fn place_preview(r:RectPx, screen:(i32,i32,i32,i32), w:i32,h:i32)->(i32,i32) {
    let (x,y,sw,sh)=screen;
    let px=if r.right()+w+12<=x+sw {r.right()+12} else if r.x-w-12>=x {r.x-w-12} else {(x+sw-w-12).max(x)};
    (px,r.y.clamp(y,(y+sh-h).max(y)))
}

fn startup_tip_window() -> Window {Window::named("gk-shot-startup-tip")}

pub fn ocr_window() -> Window {
    Window::named("gk-shot-ocr")
}
pub fn longshot_window() -> Window {
    Window::named("gk-shot-longshot")
}
pub fn record_window() -> Window {
    Window::named("gk-shot-record")
}
pub fn editor_window(uid: u64) -> Window {
    Window::named(("gk-shot-editor", uid))
}

/// Window operations shared by `AppControl` (background events) and `Ui` (button clicks).
pub trait WinHost {
    fn open_window(&mut self, window: Window, options: Options);
    fn close_window(&mut self, window: Window);
    fn focus_window(&mut self, window: Window);
    fn quit(&mut self);
}

impl WinHost for AppControl<'_> {
    fn open_window(&mut self, window: Window, options: Options) {
        AppControl::open_window(self, window, options);
    }
    fn close_window(&mut self, window: Window) {
        AppControl::close_window(self, window);
    }
    fn focus_window(&mut self, window: Window) {
        AppControl::focus_window(self, window);
    }
    fn quit(&mut self) {
        AppControl::quit(self);
    }
}

impl WinHost for Ui<'_> {
    fn open_window(&mut self, window: Window, options: Options) {
        Ui::open_window(self, window, options);
    }
    fn close_window(&mut self, _window: Window) {
        Ui::close_window(self);
    }
    fn focus_window(&mut self, _window: Window) {
        Ui::focus_window(self);
    }
    fn quit(&mut self) {
        Ui::quit(self);
    }
}

pub struct GkShotApp {
    pub cfg: AppConfig,
    pub updates: Updates,
    pub media_runtime: Option<gk_media_runtime::Manager>,
    media_ready: bool,
    pub key_input: String,
    pub lang: Lang,
    pub tab: Tab,
    pub history: History,
    pub history_filter: Option<bool>,
    pub history_hovered: Option<String>,
    pub history_view: crate::history_view::HistoryView,
    history_checked: Instant,
    pub thumbs: crate::thumbnails::Thumbnails,
    pub toasts: Vec<Toast>,
    next_toast_id: u64,
    pub overlay: Option<crate::overlay::CaptureOverlay>,
    pub pins: Vec<PinWindow>,
    next_pin_id: u64,
    pub editor_win: Option<EditorWindow>,
    next_editor_id: u64,
    pub ocr_dialog: Option<OcrDialogState>,
    ocr_pending: Vec<PendingOcr>,
    pub longshot: Option<LongShotState>,
    pub recording: Option<Recording>,
    rec_tx: Sender<RecMsg>,
    rec_rx: Receiver<RecMsg>,
    rec_encoding: Option<PathBuf>,
    shortcuts: Option<GlobalShortcuts>,
    shortcut_map: HashMap<Shortcut, Action>,
    tray: Option<Tray>,
    instance: Option<SingleInstance>,
    bg_started: bool,
    pub pending_actions: Vec<Action>,
    pub hotkey_capture: Option<Action>,
    pub hotkey_draft: String,
    pub hotkey_listening: bool,
    pub hotkey_error: Option<String>,
    main_open: bool,
    quitting: bool,
    /// Whether the most recent tray menu language matches the current UI language.
    tray_lang: Lang,
    startup_tip: Option<Instant>,
    startup_tip_pending: bool,
    studio_job: Option<Receiver<Result<(),String>>>,
}

impl GkShotApp {
    pub fn new(instance: SingleInstance) -> Self {
        let cfg = AppConfig::load();
        let lang = cfg.lang;
        let history = History::load();
        let (rec_tx, rec_rx) = channel();
        let shortcuts = GlobalShortcuts::new(APP_ID).ok();
        let mut app = Self {
            cfg,
            updates: Updates::new(Instant::now()),
            media_runtime: crate::studio::runtime(),
            media_ready: false,
            key_input: String::new(),
            lang,
            tab: Tab::Capture,
            history,
            history_filter: None,
            history_hovered: None,
            history_view: Default::default(),
            history_checked: Instant::now() - Duration::from_secs(3),
            thumbs: crate::thumbnails::Thumbnails::new(),
            toasts: Vec::new(),
            next_toast_id: 1,
            overlay: None,
            pins: Vec::new(),
            next_pin_id: 0,
            editor_win: None,
            next_editor_id: 0,
            ocr_dialog: None,
            ocr_pending: Vec::new(),
            longshot: None,
            recording: None,
            rec_tx,
            rec_rx,
            rec_encoding: None,
            shortcuts,
            shortcut_map: HashMap::new(),
            tray: None,
            instance: Some(instance),
            bg_started: false,
            pending_actions: Vec::new(),
            hotkey_capture: None,
            hotkey_draft: String::new(),
            hotkey_listening: false,
            hotkey_error: None,
            main_open: true,
            quitting: false,
            tray_lang: Lang::Zh,
            startup_tip: None, startup_tip_pending: false, studio_job: None,
        };
        app.setup_shortcuts();
        app.setup_tray();
        app.startup_tip_pending=app.cfg.start_in_tray && app.tray.is_some();
        if app.cfg.auto_start {
            let _ = set_autostart(true);
        }
        if app.cfg.first_run {
            app.cfg.first_run = false;
            app.cfg.save();
        }
        app
    }

    // -----------------------------------------------------------------------
    // Toasts
    // -----------------------------------------------------------------------

    pub fn toast(&mut self, text: impl Into<String>, kind: NoticeKind) {
        self.next_toast_id += 1;
        self.toasts.push(Toast {
            id: self.next_toast_id,
            text: text.into(),
            kind,
            until: Instant::now() + Duration::from_secs(4),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    pub fn error_toast(&mut self, key: &str, err: &str) {
        let msg = tf(self.lang, key, &[("err", err)]);
        self.toast(msg, NoticeKind::Err);
    }

    fn system_scale() -> f32 {
        capture::system_scale().max(0.5)
    }

    // -----------------------------------------------------------------------
    // Global shortcuts + tray
    // -----------------------------------------------------------------------

    /// Register additions first, so a failed edit cannot disable working shortcuts.
    fn install_hotkeys(&mut self, config: &crate::config::HotkeyConfig) -> Result<(), String> {
        let bindings = shortcut::bindings(config)
            .map_err(|e| format!("{}: {e}", t(self.lang, "hotkeys.invalid")))?;
        #[cfg(windows)]
        if bindings.iter().any(|(sc, _)| sc.mods.cmd) {
            return Err(t(self.lang, "hotkeys.unsupported_win").to_string());
        }
        let gs = self.shortcuts.as_ref().ok_or_else(|| t(self.lang, "hotkeys.failed").to_string())?;
        let mut added = Vec::new();
        for &(sc, action) in &bindings {
            if !self.shortcut_map.contains_key(&sc) {
                if let Err(e) = gs.register(sc, action.key()) {
                    for sc in added { gs.unregister(sc); }
                    return Err(format!("{}: {} ({e})", t(self.lang, "hotkeys.failed"), shortcut::display(&sc)));
                }
                added.push(sc);
            }
        }
        for sc in self.shortcut_map.keys() {
            if !bindings.iter().any(|(new, _)| new == sc) {
                gs.unregister(*sc);
            }
        }
        self.shortcut_map = bindings.into_iter().collect();
        Ok(())
    }

    pub fn setup_shortcuts(&mut self) -> bool {
        let config = self.cfg.hotkeys.clone();
        match self.install_hotkeys(&config) {
            Ok(()) => { self.hotkey_error = None; true }
            Err(msg) => {
                // Startup or a cancelled recording can encounter one occupied combination.
                // Keep the other actions available while reporting the conflict.
                if self.shortcut_map.is_empty() {
                    if let Some(gs) = &self.shortcuts {
                        for action in Action::ALL {
                            if let Ok(sc) = shortcut::parse(config.get(action)) {
                                if gs.register(sc, action.key()).is_ok() {
                                    self.shortcut_map.insert(sc, action);
                                }
                            }
                        }
                    }
                }
                util::debug_log(&format!("hotkeys: {msg}"));
                self.hotkey_error = Some(msg.clone());
                self.toast(msg, NoticeKind::Err);
                false
            }
        }
    }

    pub fn begin_hotkey_capture(&mut self, action: Action) {
        self.hotkey_capture = Some(action);
        self.hotkey_draft.clear();
        self.hotkey_error = None;
        self.hotkey_listening = true;
        // Release registered combinations too, so they can be recorded without firing actions.
        if let Some(gs) = &self.shortcuts {
            for sc in self.shortcut_map.keys() { gs.unregister(*sc); }
            let _ = gs.events().count();
        }
        self.shortcut_map.clear();
    }

    pub fn cancel_hotkey_capture(&mut self) {
        self.hotkey_capture = None;
        self.hotkey_draft.clear();
        self.hotkey_listening = false;
        self.setup_shortcuts();
    }

    pub fn save_hotkey_capture(&mut self) {
        let Some(action) = self.hotkey_capture else { return };
        let mut candidate = self.cfg.hotkeys.clone();
        candidate.set(action, &self.hotkey_draft);
        match self.install_hotkeys(&candidate) {
            Ok(()) => {
                self.cfg.hotkeys = candidate;
                self.cfg.save();
                self.hotkey_capture = None;
                self.hotkey_listening = false;
                self.hotkey_error = None;
                self.toast(t(self.lang, "hotkeys.saved"), NoticeKind::Ok);
            }
            Err(msg) => self.hotkey_error = Some(msg),
        }
    }

    pub fn reset_hotkeys(&mut self) {
        if self.hotkey_capture.is_some() { self.cancel_hotkey_capture(); }
        let config = crate::config::HotkeyConfig::default();
        match self.install_hotkeys(&config) {
            Ok(()) => {
                self.cfg.hotkeys = config;
                self.cfg.save();
                self.hotkey_error = None;
                self.toast(t(self.lang, "hotkeys.reset"), NoticeKind::Ok);
            }
            Err(msg) => self.hotkey_error = Some(msg),
        }
    }

    fn tray_menu(&self) -> TrayMenu {
        let lang = self.lang;
        TrayMenu::new()
            .item(TrayItem::new("screenshot", t(lang, "tray.screenshot")))
            .item(TrayItem::new("pin", t(lang, "tray.pin")))
            .item(TrayItem::new("longshot", t(lang, "tray.longshot")))
            .item(TrayItem::new("record", t(lang, "tray.record")))
            .item(TrayItem::new("ocr", t(lang, "tray.ocr")))
            .separator()
            .item(TrayItem::new("main", t(lang, "tray.main")))
            .item(TrayItem::new("untrap", t(lang, "pin.restore")))
            .separator()
            .item(TrayItem::new("quit", t(lang, "tray.quit")))
    }

    fn setup_tray(&mut self) {
        let rgba = crate::icon::render_icon(64, [0x2F, 0x6B, 0xFF]);
        let Some(bmp) = Bitmap::from_rgba(64, 64, rgba) else { return };
        match Tray::new(APP_ID, &bmp) {
            Ok(tray) => {
                tray.set_tooltip("GK-Shot");
                tray.set_menu(&self.tray_menu());
                self.tray = Some(tray);
                self.tray_lang = self.lang;
            }
            Err(e) => eprintln!("[tray] {e}"),
        }
    }

    fn refresh_tray_menu(&mut self) {
        if let Some(tray) = &self.tray {
            tray.set_menu(&self.tray_menu());
            self.tray_lang = self.lang;
        }
    }

    fn icon_bitmap() -> Bitmap {
        let rgba = crate::icon::render_icon(64, [0x2F, 0x6B, 0xFF]);
        Bitmap::from_rgba(64, 64, rgba).expect("valid icon")
    }

    pub fn main_options() -> Options {
        Options::new("GK-Shot")
            .app_id(APP_ID)
            .size(1080.0, 760.0)
            .min_size(980.0, 660.0)
            .decorations(false)
            .theme(theme::app_theme())
            .icon(Self::icon_bitmap())
    }

    pub fn initial_options(&self) -> Options {
        Self::main_options().visible(!(self.cfg.start_in_tray && self.tray.is_some()))
    }

    fn startup_tip_ui(&mut self, ui: &mut Ui<'_>) {
        let mut open=false;
        let remaining=self.startup_tip.map(|until|until.saturating_duration_since(Instant::now()).as_secs_f32()).unwrap_or(5.7);
        let enter=((6.-remaining)/0.22).clamp(0.,1.);
        let alpha=enter*(remaining/0.25).clamp(0.,1.);
        ui.column().fill().p(8).children(|ui| {
            ui.column().fill().p(16).gap(10).bg_surface().bordered().rounded(14).shadow_sm()
                .opacity(alpha).translate(0.,(1.-enter)*8.).children(|ui| {
                ui.row().w_fill().items_center().gap(11).children(|ui| {
                    ui.canvas(38.,38.).paint(|p|theme::paint_logo(p,38.));
                    ui.column().gap(4).children(|ui| {
                        ui.text(if self.lang==Lang::Zh {"GK-Shot 已就绪"} else {"GK-Shot is ready"}).font_semibold().text_size(15.);
                        ui.text(if self.lang==Lang::Zh {"已在系统托盘中运行"} else {"Running in the system tray"}).muted().text_size(11.);
                    });
                    ui.spacer();
                    if ui.button("").icon(cpui::IconName::Close).icon_only().tooltip(t(self.lang,"common.close")).small().ghost().clicked() {
                        self.startup_tip=None;ui.close_window();
                    }
                });
                ui.row().w_fill().items_center().children(|ui| {
                    ui.text(format!("{}  {}",t(self.lang,"act.screenshot"),self.cfg.hotkeys.get(Action::Screenshot))).mono().muted().text_size(11.);
                    ui.spacer();
                    if ui.button(t(self.lang,"tray.main")).small().primary().clicked() {open=true;}
                });
                ui.canvas(cpui::Sizing::FILL,2.).paint(|p| {
                    let (w,_)=p.size();p.rounded(Rect::new(0.,0.,w,2.),1.,Color::hex(0xEDF1F8));
                    p.rounded(Rect::new(0.,0.,w*(remaining/6.).clamp(0.,1.),2.),1.,theme::SELECT.alpha(0.55));
                });
            });
        });
        ui.request_repaint_after(Duration::from_millis(16));
        if open {self.startup_tip=None;ui.close_window();self.pending_actions.push(Action::MainWindow);}
    }

    fn tick_startup_tip(&mut self, app: &mut AppControl<'_>) {
        if self.startup_tip_pending {
            self.startup_tip_pending=false;
            let area=capture::primary_work_area();
            let scale=Self::system_scale();
            let mut tip_theme=theme::app_theme();tip_theme.background=Color::hex(0).alpha(0.);
            app.open_window(startup_tip_window(),Options::new("GK-Shot · Tray")
                .app_id("com.gk-shot.startup").theme(tip_theme)
                .size(384.,136.).position((area.right() as f32/scale-400.).max(area.x as f32/scale),
                    (area.bottom() as f32/scale-152.).max(area.y as f32/scale))
                .transparent(true).decorations(false).resizable(false).always_on_top(true).skip_taskbar(true).focused(false));
            self.startup_tip=Some(Instant::now()+Duration::from_secs(6));
        }
        if self.startup_tip.is_some_and(|until|Instant::now()>=until) {
            app.close_window(startup_tip_window()); self.startup_tip=None;
        }
    }

    pub fn restore_pin_mouse(&mut self) {
        for pin in &mut self.pins {
            pin.click_through = false;
        }
        self.toast(t(self.lang, "pin.restored"), NoticeKind::Ok);
    }

    pub fn studio_async(&mut self, job:impl FnOnce(Lang)->Result<(),String>+Send+'static) {
        if self.studio_job.is_some() {return;}
        let (tx,rx)=channel();let lang=self.lang;
        self.studio_job=Some(rx);
        std::thread::spawn(move ||{let _=tx.send(job(lang));});
    }
    pub fn launch_studio(&mut self, edit: bool) {
        self.studio_async(move |lang|crate::studio::launch(edit,lang));
    }

    // -----------------------------------------------------------------------
    // Actions
    // -----------------------------------------------------------------------

    pub fn dispatch_action(&mut self, action: Action, host: &mut dyn WinHost) {
        match action {
            Action::Screenshot => self.open_overlay(host, OverlayMode::Screenshot),
            Action::PinClipboard => self.pin_clipboard(host),
            Action::LongShot => self.open_overlay(host, OverlayMode::LongShot),
            Action::Record => self.launch_studio(false),
            Action::RecordToggle | Action::RecordPause => {
                self.studio_async(move |lang|crate::studio::recording_action(action==Action::RecordPause,lang));
            }
            Action::Ocr => self.open_overlay(host, OverlayMode::Ocr),
            Action::ColorPicker => self.open_overlay(host, OverlayMode::ColorPicker),
            Action::Ruler => self.open_overlay(host, OverlayMode::Ruler),
            Action::MainWindow => self.show_main(host),
        }
    }

    pub fn show_main(&mut self, host: &mut dyn WinHost) {
        if self.main_open {
            host.focus_window(Window::MAIN);
        } else {
            host.open_window(Window::MAIN, Self::main_options());
            self.main_open = true;
        }
    }

    fn open_overlay(&mut self, host: &mut dyn WinHost, mode: OverlayMode) {
        if self.overlay.is_some() {
            return;
        }
        let info = capture::screen_info();
        let img = match capture::capture_rect(info.x, info.y, info.w, info.h, false) {
            Ok(i) => i,
            Err(e) => {
                self.error_toast("toast.failed", &e);
                return;
            }
        };
        let ov = crate::overlay::CaptureOverlay::new(
            mode,
            img,
            (info.x, info.y),
            info.w.max(1) as u32,
            info.h.max(1) as u32,
            info.scale,
        );
        let opts = ov.options();
        self.overlay = Some(ov);
        host.open_window(crate::overlay::overlay_window(), opts);
    }

    fn close_overlay(&mut self, host: &mut dyn WinHost) {
        self.overlay = None;
        host.close_window(crate::overlay::overlay_window());
    }

    fn pin_clipboard(&mut self, host: &mut dyn WinHost) {
        let (cx, cy) = capture::cursor_pos();
        if let Some(img) = clipboard::read_image() {
            let pos = (cx - img.width() as i32 / 2, cy - img.height() as i32 / 2);
            self.add_pin_image(host, img, pos);
        } else if let Some(text) = clipboard::read_text() {
            self.add_pin_text(host, text, (cx, cy));
        } else {
            self.toast(t(self.lang, "toast.no_clipboard"), NoticeKind::Err);
        }
    }

    pub fn add_pin_image(&mut self, host: &mut dyn WinHost, img: RgbaImage, screen_pos: (i32, i32)) {
        self.next_pin_id += 1;
        let id = self.next_pin_id;
        let scale = Self::system_scale();
        let pin = PinWindow::new_image(id, img, screen_pos, scale, &self.cfg);
        let opts = pin.options();
        let window = pin.window;
        self.pins.push(pin);
        host.open_window(window, opts);
    }

    pub fn add_pin_text(&mut self, host: &mut dyn WinHost, text: String, screen_pos: (i32, i32)) {
        self.next_pin_id += 1;
        let id = self.next_pin_id;
        let scale = Self::system_scale();
        let pin = PinWindow::new_text(id, text, screen_pos, scale, &self.cfg);
        let opts = pin.options();
        let window = pin.window;
        self.pins.push(pin);
        host.open_window(window, opts);
    }

    pub fn add_pin_color(&mut self, host: &mut dyn WinHost, color: Color, screen_pos: (i32, i32)) {
        self.next_pin_id += 1;
        let id = self.next_pin_id;
        let scale = Self::system_scale();
        let pin = PinWindow::new_color(id, color, screen_pos, scale, &self.cfg);
        let opts = pin.options();
        let window = pin.window;
        self.pins.push(pin);
        host.open_window(window, opts);
    }

    // -----------------------------------------------------------------------
    // Image actions
    // -----------------------------------------------------------------------

    pub fn copy_image_action(&mut self, img: RgbaImage) {
        match clipboard::copy_image(&img) {
            Ok(()) => self.toast(t(self.lang, "editor.copied"), NoticeKind::Ok),
            Err(e) => {
                let msg = format!("{}: {e}", t(self.lang, "editor.clipboard_fail"));
                self.toast(msg, NoticeKind::Err);
            }
        }
        if self.cfg.auto_save {
            self.save_image_action(img, false);
        }
    }

    pub fn save_image_action(&mut self, img: RgbaImage, announce: bool) {
        let dir = self.cfg.save_dir_path();
        let path = util::unique_path(&dir, "GK-Shot", self.cfg.export_format.ext());
        match util::save_image(&img, &path, self.cfg.export_format, self.cfg.jpeg_quality) {
            Ok(()) => {
                self.history.add(&path, img.width(), img.height());
                if announce {
                    let msg = tf(self.lang, "editor.saved", &[("path", &path.display().to_string())]);
                    self.toast(msg, NoticeKind::Ok);
                }
            }
            Err(e) => self.error_toast("editor.save_fail", &e),
        }
    }

    pub fn start_ocr_job(&mut self, img: RgbaImage) {
        self.start_recognition(img, false);
    }

    fn start_recognition(&mut self, img: RgbaImage, in_place: bool) {
        self.start_scan(img, in_place, false, None);
    }

    fn start_scan(&mut self, img: RgbaImage, in_place: bool, qr_code: bool, target: Option<Window>) -> Instant {
        let started = Instant::now();
        let (tx, rx) = channel();
        let language = self.cfg.ocr_language.clone();
        std::thread::spawn(move || {
            let result = (|| {
                if qr_code { return qr::decode(&img).map(|text| ScanResult::Qr { image: img, text }); }
                let doc = ocr::recognize_document(&img, &language)?;
                let source = Arc::new(translate::Source { doc, image: img });
                Ok(ScanResult::Text { source, image_mode: in_place })
            })();
            let _ = tx.send(result);
        });
        self.ocr_pending.push(PendingOcr { rx, target, started });
        started
    }

    pub fn qr_action(&mut self, img: &RgbaImage) {
        self.start_scan(img.clone(), false, true, None);
    }

    pub fn open_editor_window(&mut self, host: &mut dyn WinHost, img: RgbaImage, title: &str) {
        self.next_editor_id += 1;
        let uid = self.next_editor_id;
        let window = editor_window(uid);
        let opts = Options::new(format!("GK-Shot — {title}"))
            .app_id("com.gk-shot.editor")
            .theme(theme::app_theme())
            .size(1040.0, 740.0)
            .min_size(760.0, 520.0)
            .resizable(true);
        self.editor_win = Some(EditorWindow {
            uid,
            window,
            title: title.to_string(),
            editor: Editor::new(img),
            origin: (0.0, 0.0),
            k: 1.0,
            viewport: crate::viewport::Viewport::default(),
            clip: Rect::new(0.,0.,0.,0.),
            focus_pending: true,
        });
        host.open_window(window, opts);
    }

    // -----------------------------------------------------------------------
    // Overlay window UI (called from App::ui when the overlay window is active)
    // -----------------------------------------------------------------------

    fn overlay_ui(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        if self.overlay.is_none() {
            ui.close_window();
            return;
        }
        let (outcome, toolbar_cmd) = {
            let ov = self.overlay.as_mut().expect("checked above");
            ov.lang = lang;
            ov.sync_scale(ui.scale_factor());
            if !capture::place_overlay(ov.origin, (ov.screen_w, ov.screen_h)) {
                ui.request_repaint();
                return;
            }
            let input = UiInput::from_cpui(ui.input());
            let (ww, wh) = ui.window_size();
            if ((ww*ov.scale).round() as i32-ov.screen_w as i32).abs()>1 || ((wh*ov.scale).round() as i32-ov.screen_h as i32).abs()>1 {
                ui.request_repaint();
                return;
            }
            ov.pointer_over_controls = ov.phase_is_edit() && !ov.is_adjusting_selection() && input.pointer.is_some_and(|(x,y)| {
                let r = ov.toolbar_bounds.unwrap_or_else(|| ov.toolbar_rect());
                x >= r.x && x <= r.x+r.w && y >= r.y && y <= r.y+r.h
            });
            let mut outcome = ov.handle_input(&input);
            let mut toolbar_cmd: Option<EditorCmd> = None;
            ui.stack().size(ww, wh).children(|ui| {
                ui.custom_area(TAG_OVERLAY, ww, wh).opaque();
                if ov.phase_is_edit() && ov.editor.is_some() {
                    ov.place_toolbar();
                    let r = ov.toolbar_rect();
                    let mut cmds = Vec::new();
                    let (_, response) = ui.column().absolute().left(r.x).top(r.y).w(r.w)
                        .p(6).gap(4).rounded(8).bg_surface().bordered().shadow_md().children_with_response(|ui| {
                            cmds = ov.editor.as_mut().unwrap().toolbar_ui(ui, lang);
                        });
                    ov.toolbar_bounds = Some(response.rect());
                    toolbar_cmd = cmds.into_iter().next();
                    let view = ov.editor_rect();
                    let ed = ov.editor.as_mut().unwrap();
                    let k = view.w / ed.width() as f32;
                    ed.text_popup_ui(ui, lang, (view.x, view.y), k, view);
                    if let Some(cursor) = ov.selection_cursor() { ui.set_cursor(cursor); }
                }
            });
            if outcome.is_none() {
                if let Some(c) = toolbar_cmd {
                    outcome = Some(OverlayOutcome::Editor(c));
                }
            }
            (outcome, toolbar_cmd)
        };
        let _ = toolbar_cmd;
        if let Some(out) = outcome {
            self.handle_overlay_outcome(out, ui);
        } else {
            ui.request_repaint();
        }
    }

    fn handle_overlay_outcome(&mut self, outcome: OverlayOutcome, host: &mut dyn WinHost) {
        util::debug_log(&format!("app: overlay outcome {outcome:?}"));
        match outcome {
            OverlayOutcome::Cancel => {
                self.close_overlay(host);
            }
            OverlayOutcome::Copied(text) => {
                self.toast(text, NoticeKind::Ok);
            }
            OverlayOutcome::ColorPicked { color, screen, pin } => {
                self.close_overlay(host);
                if pin {
                    self.add_pin_color(host, color, screen);
                } else {
                    let hex = util::hex_of(&color);
                    match clipboard::copy_text(&hex) {
                        Ok(()) => {
                            let msg = tf(self.lang, "color.copied", &[("hex", &hex)]);
                            self.toast(msg, NoticeKind::Ok);
                        }
                        Err(e) => {
                            let msg = format!("{}: {e}", t(self.lang, "editor.clipboard_fail"));
                            self.toast(msg, NoticeKind::Err);
                        }
                    }
                }
            }
            OverlayOutcome::LongShot(sel) => {
                let Some(ov) = self.overlay.take() else { return };
                host.close_window(crate::overlay::overlay_window());
                self.start_longshot(ov, sel, host);
            }
            OverlayOutcome::Record(sel) => {
                let Some(ov) = self.overlay.take() else { return };
                host.close_window(crate::overlay::overlay_window());
                self.start_recording(ov, sel, host);
            }
            OverlayOutcome::Ocr(sel) => {
                let Some(ov) = self.overlay.as_ref() else { return };
                let img = image::imageops::crop_imm(&*ov.image, sel.x as u32, sel.y as u32, sel.w as u32, sel.h as u32).to_image();
                self.scan_overlay(img, false, false);
            }
            OverlayOutcome::Editor(cmd) => {
                let Some(ov) = self.overlay.as_ref() else { return };
                let Some(sel) = ov.selection() else { return };
                let Some(ed) = ov.editor.as_ref() else { return };
                let screen_pos = (ov.origin.0 + sel.x, ov.origin.1 + sel.y);
                let img = ed.bake();
                match cmd {
                    EditorCmd::Rotate => { self.overlay.as_mut().unwrap().rotate_clockwise(); }
                    EditorCmd::LongShot => { self.handle_overlay_outcome(OverlayOutcome::LongShot(sel), host); }
                    EditorCmd::Copy => {
                        self.close_overlay(host);
                        self.copy_image_action(img);
                    }
                    EditorCmd::Save => {
                        self.close_overlay(host);
                        self.save_image_action(img, true);
                    }
                    EditorCmd::Pin => {
                        self.close_overlay(host);
                        self.add_pin_image(host, img, screen_pos);
                    }
                    EditorCmd::Ocr | EditorCmd::Translate => {
                        self.scan_overlay(img, cmd == EditorCmd::Translate, false);
                    }
                    EditorCmd::Qr => {
                        self.scan_overlay(img, false, true);
                    }
                    EditorCmd::Close => {
                        self.close_overlay(host);
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Long screenshot
    // -----------------------------------------------------------------------

    fn scan_overlay(&mut self, img: RgbaImage, translate: bool, qr: bool) {
        let started = self.start_scan(img, translate, qr, Some(crate::overlay::overlay_window()));
        let label = t(self.lang, if translate { "tr.busy" } else if qr { "editor.qr" } else { "ocr.running" }).to_string();
        if let Some(ed) = self.overlay.as_mut().and_then(|ov| ov.editor.as_mut()) {
            ed.scanning = Some(started);
            ed.scan_label = label;
            ed.message.clear();
        }
    }

    fn bar_options(title: &str, app_id: &str, w: f32, h: f32, pos: (i32, i32), scale: f32) -> Options {
        let s = scale.max(0.5);
        Options::new(title)
            .app_id(app_id)
            .theme(theme::app_theme())
            .size(w, h)
            .position(pos.0 as f32 / s, pos.1 as f32 / s)
            .decorations(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
    }

    fn start_longshot(&mut self, ov: crate::overlay::CaptureOverlay, sel: RectPx, host: &mut dyn WinHost) {
        let rect = RectPx::new(ov.origin.0 + sel.x, ov.origin.1 + sel.y, sel.w, sel.h);
        let base = image::imageops::crop_imm(&*ov.image, sel.x as u32, sel.y as u32, sel.w as u32, sel.h as u32).to_image();
        self.longshot = Some(LongShotState {
            rect,
            end_detector: EndDetector::new(&base,Instant::now(),Duration::from_secs(self.cfg.longshot_wait_seconds)),
            preview: preview_bitmap(&base),
            wait: Duration::from_secs(self.cfg.longshot_wait_seconds), preview_excluded: false,
            pending_scroll: None,
            stitcher: Stitcher::new(Direction::Vertical, base),
            last_sample: Instant::now() - Duration::from_millis(self.cfg.longshot_interval_ms),
            auto_scroll: false,
            last_scroll: Instant::now(),
            stalled: false,
            interval_ms: self.cfg.longshot_interval_ms,
            step: self.cfg.autoscroll_step,
            done: false,
            cancel: false,
        });
        let scale = Self::system_scale();
        let screen = capture::screen_info();
        let (bw, bh) = ((240.0 * scale) as i32, (540.0 * scale) as i32);
        let (bx, by) = place_preview(rect, (screen.x, screen.y, screen.w, screen.h), bw, bh);
        host.open_window(
            longshot_window(),
            Self::bar_options("GK-Shot Long Shot", "com.gk-shot.longshot", 240.0, 540.0, (bx, by), scale),
        );
    }

    fn tick_longshot(&mut self, app: &mut AppControl<'_>) {
        let Some(ls) = self.longshot.as_mut() else { return };
        let now = Instant::now();
        // Keep observing after a wheel event: lazy-loaded content may arrive seconds later.
        let sample=now.duration_since(ls.last_sample)>=Duration::from_millis(180);
        if sample && !ls.done && !ls.cancel {
            ls.last_sample=now;
            match capture::capture_rect(ls.rect.x,ls.rect.y,ls.rect.w,ls.rect.h,false) {
                Ok(frame)=>{
                    if ls.end_detector.observe(&frame,now) {
                        match ls.stitcher.feed(&frame) {
                            StitchResult::Appended(_)=>{
                                ls.stalled=false;ls.pending_scroll=None;
                                ls.end_detector.progress(now);
                                ls.preview=preview_bitmap(&ls.stitcher.preview(208,20_000));
                            },
                            StitchResult::NoChange=>{
                                ls.stalled=false;
                                if ls.pending_scroll.is_some_and(|at|now.duration_since(at)>=Duration::from_millis(1000)) {ls.pending_scroll=None;}
                                if ls.auto_scroll && ls.end_detector.reached_end(now) {ls.done=true;}
                            },
                            StitchResult::NoMatch=>{
                                ls.stalled=true;
                                if ls.auto_scroll && ls.pending_scroll.is_some_and(|at|now.duration_since(at)>=ls.wait) {ls.auto_scroll=false;}
                            },
                            StitchResult::Limit=>ls.done=true,
                        }
                    }
                },
                Err(_)=>{ls.auto_scroll=false;ls.stalled=true;},
            }
        }
        if ls.auto_scroll && ls.pending_scroll.is_none() && !ls.done && !ls.cancel
            && now.duration_since(ls.last_scroll)>=Duration::from_millis(ls.interval_ms.max(600)) {
            let (ox,oy)=capture::cursor_pos();
            let (sx,sy)=ls.stitcher.scroll_point().map(|(x,y)|(x as i32,y as i32))
                .unwrap_or_else(|| if ox>=ls.rect.x && ox<ls.rect.right() && oy>=ls.rect.y && oy<ls.rect.bottom() {
                    (ox-ls.rect.x,oy-ls.rect.y)
                } else {(ls.rect.w/2,ls.rect.h/2)});
            capture::set_cursor_pos(ls.rect.x+sx,ls.rect.y+sy);
            std::thread::sleep(Duration::from_millis(8));
            capture::send_wheel(-ls.step);
            capture::set_cursor_pos(ox,oy);
            ls.last_scroll=Instant::now(); ls.pending_scroll=Some(ls.last_scroll);
            ls.end_detector.wheel_attempt();
        }
        if ls.done || ls.cancel {
            let ls = self.longshot.take().expect("longshot present");
            app.close_window(longshot_window());
            if !ls.cancel {
                let img = ls.stitcher.image();
                let title = t(self.lang, "longshot.bar").to_string();
                self.open_editor_window(app, img, &title);
            }
        }
    }

    fn longshot_ui(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        let Some(ls) = self.longshot.as_mut() else {
            ui.close_window();
            return;
        };
        let mut toggle_auto = false;
        let mut finish = false;
        let mut cancel = false;
        // Exclude the preview from capture when a full-screen selection leaves no free side.
        if !ls.preview_excluded {
            use cpui::raw_window_handle::{HasWindowHandle,RawWindowHandle};
            if let Ok(handle)=ui.window_handle() {
                if let RawWindowHandle::Win32(h)=handle.as_raw() {
                    ls.preview_excluded=unsafe {windows_sys::Win32::UI::WindowsAndMessaging::SetWindowDisplayAffinity(h.hwnd.get() as _,0x11)!=0};
                }
            }
        }
        ui.column().fill().p(12).gap(10).bg_surface().children(|ui| {
            ui.row().w_fill().items_center().gap(8).drag_window().children(|ui| {
                ui.image(theme::longshot_icon()).size(22.,22.);
                ui.text(t(lang,"longshot.bar")).font_semibold();
                ui.spacer();
                if ui.button(t(lang,"common.cancel")).icon(cpui::IconName::Close).icon_only().tooltip(t(lang,"common.cancel")).small().ghost().clicked() {cancel=true;}
            });
            ui.text(tf(lang,"longshot.progress",&[("h",&ls.stitcher.stitched_len().to_string())])).text_color(theme::SELECT).text_sm();
            ui.scroll().w_fill().h_fill().stick_to_end().rounded(8).bg(theme::BG).children(|ui| {
                ui.column().w_fill().items_center().children(|ui| {
                    ui.image(&ls.preview).size(ls.preview.size().0 as f32,ls.preview.size().1 as f32);
                });
            });
            let hint=if ls.stalled {t(lang,"longshot.stalled")}
                else if ls.auto_scroll {t(lang,"longshot.waiting")} else {t(lang,"longshot.hint")};
            ui.text(hint).muted().text_size(11.);
            ui.row().w_fill().gap(6).children(|ui| {
                if ui.button(t(lang,if ls.auto_scroll {"longshot.auto_stop"} else {"longshot.auto"})).small().outline().w_fill().clicked() {toggle_auto=true;}
                if ui.button(t(lang,"longshot.stop")).small().primary().w_fill().clicked() {finish=true;}
            });
        });
        if ui.key_pressed(Key::Escape) {
            finish = true;
        }
        if toggle_auto {
            ls.auto_scroll = !ls.auto_scroll;
            ls.end_detector.reset(Instant::now()); ls.pending_scroll=None; ls.stalled=false;
            ls.last_scroll = Instant::now() - Duration::from_millis(ls.interval_ms);
        }
        if finish {
            ls.done = true;
        }
        if cancel {
            ls.cancel = true;
        }
        ui.request_repaint_after(Duration::from_millis(80));
    }

    // -----------------------------------------------------------------------
    // GIF recording
    // -----------------------------------------------------------------------

    fn start_recording(&mut self, ov: crate::overlay::CaptureOverlay, sel: RectPx, host: &mut dyn WinHost) {
        let rect = RectPx::new(ov.origin.0 + sel.x, ov.origin.1 + sel.y, sel.w, sel.h);
        self.recording = Some(Recording::new(
            rect,
            self.cfg.record_fps,
            self.cfg.record_max_seconds,
            self.cfg.gif_max_width,
            self.cfg.record_cursor,
        ));
        let scale = Self::system_scale();
        let screen = capture::screen_info();
        let (bw, bh) = ((480.0 * scale) as i32, (60.0 * scale) as i32);
        let (bx, by) = place_bar(rect, (screen.x, screen.y, screen.w, screen.h), bw, bh);
        host.open_window(
            record_window(),
            Self::bar_options("GK-Shot Record", "com.gk-shot.record", 480.0, 60.0, (bx, by), scale),
        );
    }

    fn tick_recording(&mut self, app: &mut AppControl<'_>) {
        let Some(rec) = self.recording.as_mut() else { return };
        if let Err(e) = rec.tick() {
            self.recording = None;
            app.close_window(record_window());
            let msg = tf(self.lang, "rec.fail", &[("err", &e)]);
            self.toast(msg, NoticeKind::Err);
            return;
        }
        if rec.is_full() {
            self.finish_recording(app);
        }
    }

    fn finish_recording(&mut self, host: &mut dyn WinHost) {
        let Some(rec) = self.recording.take() else { return };
        util::debug_log(&format!("finish_recording: frames={} -> encoding", rec.frames.len()));
        host.close_window(record_window());
        let (frames, fps) = rec.finish();
        if frames.is_empty() {
            self.toast("没有录制到任何帧", NoticeKind::Err);
            return;
        }
        let dir = self.cfg.save_dir_path();
        let path = util::unique_path(&dir, "GK-Shot_rec", "gif");
        recorder::encode_gif_async(frames, fps, path.clone(), self.rec_tx.clone());
        self.rec_encoding = Some(path);
    }

    fn record_ui(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        if self.recording.is_none() {
            ui.close_window();
            return;
        }
        let mut stop = false;
        let mut cancel = false;
        let mut toggle_pause = false;
        {
            let rec = self.recording.as_mut().expect("checked above");
            ui.column().fill().p(8).gap(2).children(|ui| {
                ui.row().w_fill().gap(8).items_center().children(|ui| {
                    let dot = if rec.paused { "⏸" } else { "●" };
                    ui.text(dot).text_color(if rec.paused {
                        Color::hex(0xD97706)
                    } else {
                        Color::hex(0xDC2626)
                    });
                    let elapsed = format!("{:02}:{:02}", (rec.elapsed_secs() as u32) / 60, (rec.elapsed_secs() as u32) % 60);
                    ui.text(format!("{}  {}", t(lang, "rec.bar"), elapsed)).font_semibold();
                    ui.text(tf(
                        lang,
                        "rec.frames",
                        &[("n", &rec.frames.len().to_string()), ("sec", &format!("{:.1}", rec.elapsed_secs()))],
                    ))
                    .muted();
                    ui.spacer();
                    let pause_label = if rec.paused { t(lang, "rec.resume") } else { t(lang, "rec.pause") };
                    if ui.button(pause_label).small().outline().clicked() {
                        toggle_pause = true;
                    }
                    if ui.button(t(lang, "rec.stop")).small().primary().clicked() {
                        stop = true;
                    }
                    if ui.button(t(lang, "common.cancel")).small().ghost().clicked() {
                        cancel = true;
                    }
                });
            });
            if ui.key_pressed(Key::Escape) {
                stop = true;
            }
            if toggle_pause {
                rec.paused = !rec.paused;
            }
        }
        if cancel {
            self.recording = None;
            ui.close_window();
            return;
        }
        if stop {
            self.finish_recording(ui);
            return;
        }
        ui.request_repaint_after(Duration::from_millis(80));
    }

    // -----------------------------------------------------------------------
    // OCR result dialog
    // -----------------------------------------------------------------------

    fn ocr_ui(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        let Some(mut dlg) = self.ocr_dialog.take() else { ui.close_window(); return };
        dlg.poll(lang);
        let busy = dlg.job.is_some() || dlg.reading.is_some();
        let (ww, wh) = ui.window_size();
        let pane_w = (ww - 52.) / 2.;
        let content_h = (wh - 166.).max(180.);
        let mut close = ui.key_pressed(Key::Escape);
        ui.column().fill().p(18).gap(10).children(|ui| {
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                if !dlg.qr {
                    ui.text(t(lang,"ocr.language")).muted().text_sm();
                    let options=ocr::language_options(lang);
                    if ui.select(&mut self.cfg.ocr_language,&options).w(150.).disabled(busy).changed() { self.cfg.save(); }
                    if ui.button(t(lang,"ocr.reread")).outline().small().disabled(busy).clicked() { dlg.reread(self.cfg.ocr_language.clone()); }
                    ui.spacer();
                    ui.text(t(lang,"tr.target")).muted().text_sm();
                    if ui.select(&mut self.cfg.translation.target,translate::LANGUAGES).w(130.).disabled(busy).changed() {
                        self.cfg.save(); dlg.translated.clear(); dlg.result=None;
                    }
                    if ui.button(t(lang,if busy {"tr.busy"} else {"tr.action"})).primary()
                        .disabled(busy || dlg.text.trim().is_empty()).clicked() { dlg.run(&self.cfg.translation); }
                } else { ui.text(t(lang,"editor.qr")).font_semibold(); }
            });
            ui.row().w_fill().gap(16).children(|ui| {
                ui.column().w(pane_w).gap(8).children(|ui| {
                    ui.text(t(lang,"ocr.screenshot")).font_semibold();
                    ui.column().w_fill().h(content_h).rounded(8).bg_surface().bordered().children(|ui| {
                        ui.custom_area(TAG_OCR_SOURCE,pane_w-2.,content_h-2.);
                    });
                });
                ui.column().w(pane_w).gap(8).children(|ui| {
                    ui.row().w_fill().gap(6).items_center().h(22.).children(|ui| {
                        if dlg.qr { ui.text(t(lang,"editor.qr")).font_semibold(); }
                        else {
                            for (image,key) in [(false,"tr.compare"),(true,"tr.picture")] {
                                let b=ui.button(t(lang,key)).small().disabled(busy);
                                let b=if image==dlg.image_mode {b.primary()} else {b.ghost()};
                                if b.clicked() {dlg.image_mode=image;}
                            }
                        }
                    });
                    if dlg.image_mode {
                        ui.column().w_fill().h(content_h).rounded(8).bg_surface().bordered().children(|ui| {
                            ui.custom_area(TAG_OCR_IMAGE,pane_w-2.,content_h-2.);
                        });
                    } else {
                        let translated=!dlg.translated.is_empty() || dlg.job.is_some();
                        let field_h=if translated {(content_h-62.)/2.} else {content_h-26.};
                        ui.column().w_fill().gap(6).children(|ui| {
                            ui.text(t(lang,"tr.source")).muted().text_sm();
                            let field=ui.textarea(&mut dlg.text).w_fill().h(field_h);
                            let field=if busy {field.read_only()} else {field};
                            if field.changed() {dlg.message=t(lang,"tr.edited").into();}
                            if translated {
                                ui.text(t(lang,"tr.result")).muted().text_sm();
                                ui.textarea(&mut dlg.translated).w_fill().h(field_h).read_only();
                            }
                        });
                    }
                });
            });
            ui.row().w_fill().gap(8).items_center().children(|ui| {
                let note=if dlg.reading.is_some() {t(lang,"ocr.running")} else if dlg.job.is_some() {t(lang,"tr.busy")}
                    else if !dlg.message.is_empty() {&dlg.message} else {t(lang,"tr.privacy")};
                ui.text(note).muted().text_sm().w(pane_w);
                if dlg.image_mode {
                    if ui.button(t(lang,"editor.copy")).primary().disabled(busy || dlg.result.is_none()).clicked() {self.copy_image_action(dlg.image().clone());}
                    if ui.button(t(lang,"editor.save")).outline().disabled(busy || dlg.result.is_none()).clicked() {self.save_image_action(dlg.image().clone(),true);}
                    if ui.button(t(lang,"editor.pin")).ghost().disabled(busy || dlg.result.is_none()).clicked() {self.add_pin_image(ui,dlg.image().clone(),capture::cursor_pos());close=true;}
                } else {
                    for (idx,text) in [&dlg.text,&dlg.translated].into_iter().enumerate() {
                        if idx==1 && text.is_empty() {continue;}
                        let label=if idx==0 {"ocr.copy_source"} else {"ocr.copy_translated"};
                        if ui.button(t(lang,label)).small().outline().disabled(text.is_empty() || busy).clicked() {
                            dlg.message=clipboard::copy_text(text).map(|_|t(lang,"common.copied").to_string()).unwrap_or_else(|e|e);
                        }
                    }
                    let text=if dlg.translated.is_empty() {&dlg.text} else {&dlg.translated};
                    if ui.button(t(lang,"ocr.pin")).small().ghost().disabled(text.is_empty() || busy).clicked() {self.add_pin_text(ui,text.clone(),capture::cursor_pos());close=true;}
                }
            });
        });
        if close {ui.close_window();} else {self.ocr_dialog=Some(dlg);ui.request_repaint_after(Duration::from_millis(100));}
    }

    // -----------------------------------------------------------------------
    // Windowed editor (long screenshots, history edits)
    // -----------------------------------------------------------------------

    fn editor_ui(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        let Some(mut win) = self.editor_win.take() else {
            ui.close_window();
            return;
        };
        let mut cmd: Option<EditorCmd> = None;
        let mut close = ui.key_pressed(Key::Escape);
        {
            let (ww, wh) = ui.window_size();
            ui.stack().size(ww, wh).children(|ui| {
                let canvas=ui.custom_area(TAG_EDITOR, ww, wh).opaque().response();
                let pinch=ui.pinch_on(&canvas);
                let raw=ui.input();
                let mut input = UiInput::from_cpui(raw);
                let margin = 14.0_f32;
                let pw = (ww - 20.0).clamp(200.0, 720.0);
                let top = win.editor.toolbar_height(pw) + 24.;
                let area=Rect::new(margin,top,(ww-margin*2.).max(50.),(wh-top-62.).max(50.));
                let (iw,ih)=(win.editor.width() as f32,win.editor.height() as f32);
                let over=input.pointer.is_some_and(|(x,y)|x>=area.x && y>=area.y && x<area.x+area.w && y<area.y+area.h);
                if let Some(pinch)=pinch.filter(|_|!win.editor.is_editing_text()) {
                    win.viewport.zoom(area,(iw,ih),pinch.center,pinch.factor);
                }
                let pan_start=over && (raw.middle_pressed || (input.pressed && win.editor.tool==crate::editor::Tool::Select));
                if pan_start {win.viewport.drag=input.pointer;}
                let panning=raw.middle_down || (input.down && win.editor.tool==crate::editor::Tool::Select);
                if panning {
                    if let (Some(last),Some(now))=(win.viewport.drag,input.pointer) {
                        win.viewport.pan.0+=now.0-last.0;win.viewport.pan.1+=now.1-last.1;
                        win.viewport.drag=Some(now);
                    }
                } else {win.viewport.drag=None;}
                if over && pinch.is_none() && !raw.command {
                    if input.shift {win.viewport.pan.0-=input.scroll;} else {win.viewport.pan.1-=input.scroll;}
                    win.viewport.pan.0-=raw.scroll_x;
                }
                let (origin,k)=win.viewport.layout(area,(iw,ih));
                win.origin=origin;win.k=k;win.clip=area;
                // Toolbar and zoom controls never create annotations behind them.
                if !over || panning {input.pressed=false;input.down=false;input.secondary=false;}
                input.scroll=0.;
                let px = input.pointer.filter(|_|over && !panning).map(|(x,y)|Pt::new((x-origin.0)/k,(y-origin.1)/k));
                let text_active = win.editor.is_editing_text();
                if !text_active && win.editor.scanning.is_none() {
                    win.editor.handle_input(&input, px);
                    match win.editor.handle_keys(&input) {
                        KeyAction::Copy => cmd = Some(EditorCmd::Copy),
                        KeyAction::Save => cmd = Some(EditorCmd::Save),
                        KeyAction::Pin => cmd = Some(EditorCmd::Pin),
                        _ => {}
                    }
                    if input.key(Key::Escape) {
                        close = true;
                    }
                }
                if win.editor.is_editing_text() {
                    win.editor.text_popup_ui(ui, lang, origin, k, area);
                }
                let mut cmds: Vec<EditorCmd> = Vec::new();
                ui.column().absolute().left(10.).top(10.).w(pw).p(6).gap(4)
                    .rounded(8).bg_surface().bordered().shadow_sm().children(|ui| {
                    cmds = win.editor.toolbar_ui(ui, lang);
                });
                if let Some(c) = cmds.into_iter().next() {
                    cmd = Some(c);
                }
                ui.row().absolute().left(14.).bottom(10.).w(ww-28.).h(38.).px(10).gap(7).items_center()
                    .rounded(10).bg_surface().bordered().shadow_sm().children(|ui| {
                    ui.text(if lang==Lang::Zh {"滚轮移动 · Ctrl+滚轮缩放 · 拖动平移"} else {"Scroll to pan · Ctrl+wheel to zoom · Drag to move"}).muted().text_size(11.);
                    ui.spacer();
                    let center=(area.x+area.w/2.,area.y+area.h/2.);
                    if ui.button("−").small().ghost().w(28.).clicked() {win.viewport.zoom(area,(iw,ih),center,1./1.25);}
                    ui.text(format!("{:.0}%",k*100.)).mono().text_sm().w(52.);
                    if ui.button("+").small().ghost().w(28.).clicked() {win.viewport.zoom(area,(iw,ih),center,1.25);}
                    if ui.button("100%").small().outline().clicked() {win.viewport.zoom(area,(iw,ih),center,1./k);}
                    if ui.button(if lang==Lang::Zh {"适应窗口"} else {"Fit"}).small().outline().clicked() {win.viewport.fit();}
                });
                ui.request_repaint();
            });
        }
        if let Some(c) = cmd {
            match c {
                EditorCmd::Rotate => {win.editor.rotate_clockwise();win.viewport.fit();},
                EditorCmd::LongShot => {},
                EditorCmd::Copy => {
                    let img = win.editor.bake();
                    self.copy_image_action(img);
                }
                EditorCmd::Save => {
                    let img = win.editor.bake();
                    self.save_image_action(img, true);
                }
                EditorCmd::Pin => {
                    let img = win.editor.bake();
                    let (cx, cy) = capture::cursor_pos();
                    let pos = (cx - img.width() as i32 / 2, cy - img.height() as i32 / 2);
                    self.add_pin_image(ui, img, pos);
                }
                EditorCmd::Ocr | EditorCmd::Translate => {
                    let img = win.editor.bake();
                    if win.editor.scanning.is_none() {
                        let started = self.start_scan(img, c == EditorCmd::Translate, false, Some(win.window));
                        win.editor.scanning = Some(started);
                        win.editor.message.clear();
                        win.editor.scan_label = t(lang, if c == EditorCmd::Translate { "tr.busy" } else { "ocr.running" }).into();
                    }
                }
                EditorCmd::Qr => {
                    let img = win.editor.bake();
                    if win.editor.scanning.is_none() {
                        win.editor.scanning = Some(self.start_scan(img, false, true, Some(win.window)));
                        win.editor.message.clear();
                        win.editor.scan_label = t(lang, "editor.qr").into();
                    }
                }
                EditorCmd::Close => close = true,
            }
        }
        if close {
            ui.close_window();
        } else {
            self.editor_win = Some(win);
        }
    }

    // -----------------------------------------------------------------------
    // Pin windows
    // -----------------------------------------------------------------------

    fn pin_ui(&mut self, ui: &mut Ui<'_>, idx: usize) {
        let lang = self.lang;
        if idx >= self.pins.len() {
            ui.close_window();
            return;
        }
        let mut pin = self.pins.remove(idx);
        let cmd = pin.ui(ui, lang);
        let close = match cmd {
            Some(c) => self.apply_pin_cmd(&mut pin, c),
            None => false,
        };
        if close {
            ui.close_window();
        } else {
            self.pins.insert(idx, pin);
        }
    }

    fn apply_pin_cmd(&mut self, pin: &mut PinWindow, cmd: PinCmd) -> bool {
        match cmd {
            PinCmd::CopyImage => {
                self.copy_image_action(pin.image.clone());
                false
            }
            PinCmd::CopyText(text) => {
                match clipboard::copy_text(&text) {
                    Ok(()) => self.toast(t(self.lang, "common.copied"), NoticeKind::Ok),
                    Err(e) => {
                        let msg = format!("{}: {e}", t(self.lang, "editor.clipboard_fail"));
                        self.toast(msg, NoticeKind::Err);
                    }
                }
                false
            }
            PinCmd::CopyHex(hex) => {
                let _ = clipboard::copy_text(&hex);
                let msg = tf(self.lang, "color.copied", &[("hex", &hex)]);
                self.toast(msg, NoticeKind::Ok);
                false
            }
            PinCmd::SaveImage => {
                self.save_image_action(pin.image.clone(), true);
                false
            }
            PinCmd::Ocr => {
                if pin.scanning.is_none() {
                    pin.scanning = Some(self.start_scan(pin.image.clone(), false, false, Some(pin.window)));
                    pin.scan_label = t(self.lang, "ocr.running").into();
                }
                false
            }
            PinCmd::Qr => {
                if pin.scanning.is_none() {
                    pin.scanning = Some(self.start_scan(pin.image.clone(), false, true, Some(pin.window)));
                    pin.scan_label = t(self.lang, "editor.qr").into();
                }
                false
            }
            PinCmd::Close => true,
        }
    }

    // -----------------------------------------------------------------------
    // Background events
    // -----------------------------------------------------------------------

    fn poll_channels(&mut self, app: &mut AppControl<'_>) {
        let mut i = 0;
        while i < self.ocr_pending.len() {
            let ready = match self.ocr_pending[i].rx.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) if self.ocr_pending[i].started.elapsed() < Duration::from_secs(180) => None,
                Err(_) => Some(Err("Recognition timed out or stopped".into())),
            };
            let Some(result) = ready else { i += 1; continue };
            let pending = self.ocr_pending.remove(i);
            let mut active = pending.target.is_none();
            if let Some(target) = pending.target {
                let editor = if target == crate::overlay::overlay_window() {
                    self.overlay.as_mut().and_then(|ov| ov.editor.as_mut())
                } else { self.editor_win.as_mut().filter(|w| w.window == target).map(|w| &mut w.editor) };
                if let Some(ed) = editor.filter(|ed| ed.scanning == Some(pending.started)) {
                    ed.scanning = None;
                    ed.message = match &result {
                        Ok(ScanResult::Qr { text, .. }) => text.clone(),
                        Ok(ScanResult::Text { source, .. }) if source.doc.text.trim().is_empty() => t(self.lang,"ocr.empty").into(),
                        Err(e) => e.clone(), _ => String::new()
                    };
                    active = true;
                }
                if let Some(pin) = self.pins.iter_mut().find(|p| p.window == target && p.scanning == Some(pending.started)) {
                    pin.scanning = None;
                    active = true;
                }
            }
            // A canceled capture must never reopen itself when the worker finishes.
            if !active { continue; }
            match result {
                Ok(scan) => {
                    let mut dlg = match scan {
                        ScanResult::Qr { image, text } => {
                            let message=clipboard::copy_text(&text).map(|_|t(self.lang,"common.copied").to_string()).unwrap_or_else(|e|e);
                            OcrDialogState {
                                source: Arc::new(translate::Source { doc: ocr::Document::default(), image }),
                                text, translated: String::new(), result: None, job: None, reading: None,
                                scan_started: Instant::now(), image_mode: false, qr: true, message,
                            }
                        },
                        ScanResult::Text { source, image_mode } => {
                            let message=if source.doc.text.trim().is_empty() {t(self.lang,"ocr.empty").to_string()} else {String::new()};
                            OcrDialogState {
                                text: source.doc.text.clone(), source, translated: String::new(), result: None,
                                message, job: None, reading: None, scan_started: Instant::now(), image_mode, qr: false,
                            }
                        }
                    };
                    if dlg.image_mode && !dlg.text.trim().is_empty() {dlg.run(&self.cfg.translation);}
                    self.ocr_dialog = Some(dlg);
                    if pending.target == Some(crate::overlay::overlay_window()) { self.close_overlay(app); }
                    if !app.windows().contains(&ocr_window()) {
                        app.open_window(ocr_window(), Options::new(format!("GK-Shot — {}", t(self.lang, "ocr.window")))
                            .app_id("com.gk-shot.ocr").theme(theme::app_theme()).size(1040.0, 650.0)
                            .min_size(860.0, 480.0).resizable(true));
                    } else { app.focus_window(ocr_window()); }
                }
                Err(e) => self.error_toast("ocr.fail", &e),
            }
        }
        // GIF encoding results.
        loop {
            match self.rec_rx.try_recv() {
                Ok(RecMsg::Done(res)) => {
                    self.rec_encoding = None;
                    match res {
                        Ok(done) => {
                            self.history.add(&done.path, done.w, done.h);
                            let msg = tf(self.lang, "rec.done", &[("path", &done.path.display().to_string())]);
                            self.toast(msg, NoticeKind::Ok);
                        }
                        Err(e) => self.error_toast("rec.fail", &e),
                    }
                }
                Err(_) => break,
            }
        }
        let now = Instant::now();
        self.toasts.retain(|t| t.until > now);
    }

    fn poll_desktop_events(&mut self, app: &mut AppControl<'_>) {
        // Tray.
        let tray_events: Vec<TrayEvent> = self.tray.as_ref().map(|t| t.events().collect()).unwrap_or_default();
        for ev in tray_events {
            match ev {
                TrayEvent::Clicked => self.pending_actions.push(Action::MainWindow),
                TrayEvent::Menu(id) => match id.as_str() {
                    "screenshot" => self.pending_actions.push(Action::Screenshot),
                    "pin" => self.pending_actions.push(Action::PinClipboard),
                    "longshot" => self.pending_actions.push(Action::LongShot),
                    "record" => self.pending_actions.push(Action::Record),
                    "ocr" => self.pending_actions.push(Action::Ocr),
                    "main" => self.pending_actions.push(Action::MainWindow),
                    "untrap" => {
                        self.restore_pin_mouse();
                    }
                    "quit" => {
                        self.quitting = true;
                        app.quit();
                        return;
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        // Global shortcuts.
        let pressed: Vec<Shortcut> = self
            .shortcuts
            .as_ref()
            .map(|gs| {
                gs.events()
                    .filter_map(|ev| match ev {
                        GlobalEvent::Pressed(sc) => Some(sc),
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default();
        for sc in pressed {
            if self.hotkey_listening { continue; }
            if let Some(a) = self.shortcut_map.get(&sc).copied() {
                self.pending_actions.push(a);
            }
        }
        // Single-instance activations (a second launch asks us to show the window).
        let activations = self.instance.as_ref().map(|i| i.activations().count()).unwrap_or(0);
        if activations > 0 {
            self.pending_actions.push(Action::MainWindow);
        }
    }

    fn run_pending_actions(&mut self, app: &mut AppControl<'_>) {
        let actions: Vec<Action> = self.pending_actions.drain(..).collect();
        for a in actions {
            self.dispatch_action(a, app);
        }
    }

    /// Handle hotkey-capture input inside the main window (CPUI raw shortcuts).
    pub fn poll_hotkey_capture(&mut self, input: &cpui::Input) {
        if self.hotkey_capture.is_none() { return; }
        if input.keys.contains(&Key::Escape)
            || input.shortcuts.iter().any(|s| s.key == cpui::KeyCode::Named(Key::Escape) && !shortcut::has_modifier(s))
        {
            self.cancel_hotkey_capture();
            return;
        }
        if !self.hotkey_listening { return; }
        #[cfg(windows)]
        {
            let (cancel, captured) = shortcut::recording_input();
            if cancel { self.cancel_hotkey_capture(); return; }
            if let Some(sc) = captured {
                self.hotkey_draft = shortcut::display(&sc);
                self.hotkey_listening = false;
                self.setup_shortcuts();
                return;
            }
        }
        for sc in &input.shortcuts {
            let text = shortcut::display(sc);
            if shortcut::parse(&text).is_ok() {
                self.hotkey_draft = text;
                self.hotkey_listening = false;
                self.setup_shortcuts();
                return;
            }
            self.hotkey_error = Some(t(self.lang, "hotkeys.modifier_hint").to_string());
        }
    }

    /// Called from `main_ui` every frame: language-driven tray refresh + toast expiry.
    pub fn sync_language(&mut self) {
        if self.tray_lang != self.lang {
            self.refresh_tray_menu();
        }
    }
}

fn place_bar(rect: RectPx, screen: (i32, i32, i32, i32), bw: i32, bh: i32) -> (i32, i32) {
    let (sx, sy, sw, sh) = screen;
    let candidates = [
        (rect.x + (rect.w - bw) / 2, rect.y - bh - 12),
        (rect.x + (rect.w - bw) / 2, rect.bottom() + 12),
        (rect.right() + 12, rect.y),
        (rect.x - bw - 12, rect.y),
        (sx + (sw - bw) / 2, sy + 12),
        (sx + (sw - bw) / 2, sy + sh - bh - 12),
    ];
    for (x, y) in candidates {
        let x = x.clamp(sx + 4, (sx + sw - bw - 4).max(sx));
        let y = y.clamp(sy + 4, (sy + sh - bh - 4).max(sy));
        let bar = RectPx::new(x, y, bw, bh);
        if !bar.intersects(&rect) {
            return (x, y);
        }
    }
    let x = (sx + (sw - bw) / 2).clamp(sx + 4, (sx + sw - bw - 4).max(sx));
    (x, sy + 12)
}

impl App for GkShotApp {
    fn ui(&mut self, ui: &mut Ui<'_>) {
        let window = ui.window();
        if window == Window::MAIN {
            self.main_ui(ui);
        } else if window == crate::overlay::overlay_window() {
            self.overlay_ui(ui);
        } else if window == ocr_window() {
            self.ocr_ui(ui);
        } else if window == startup_tip_window() {
            self.startup_tip_ui(ui);
        } else if window == longshot_window() {
            self.longshot_ui(ui);
        } else if window == record_window() {
            self.record_ui(ui);
        } else if self.editor_win.as_ref().map(|e| e.window) == Some(window) {
            self.editor_ui(ui);
        } else if let Some(idx) = self.pins.iter().position(|p| p.window == window) {
            self.pin_ui(ui, idx);
        }
    }

    fn paint(&mut self, tag: u32, frame: &mut Frame<'_>, rect: Rect) {
        if tag == TAG_OVERLAY {
            if let Some(ov) = self.overlay.as_mut() {
                ov.paint(frame, rect);
            }
        } else if tag == TAG_EDITOR {
            if let Some(win) = self.editor_win.as_mut() {
                frame.rect(rect, Color::hex(0xEEF1F7));
                win.editor.paint(frame, win.origin, win.k, win.clip);
                let (w, h) = (win.editor.width() as f32 * win.k, win.editor.height() as f32 * win.k);
                crate::overlay::stroke_rect_frame(
                    frame,
                    Rect::new(win.origin.0, win.origin.1, w, h),
                    1.0,
                    Color::hex(0xC5CBD9),
                    frame.bounds(),
                );
            }
        } else if tag == TAG_OCR_IMAGE || tag == TAG_OCR_SOURCE {
            if let Some(dlg) = &self.ocr_dialog {
                let image = if tag == TAG_OCR_SOURCE { &dlg.source.image } else { dlg.image() };
                let k = (rect.w/image.width() as f32).min(rect.h/image.height() as f32).min(2.0);
                let r = Rect::new(rect.x+(rect.w-image.width() as f32*k)/2., rect.y+(rect.h-image.height() as f32*k)/2.,
                    image.width() as f32*k,image.height() as f32*k);
                frame.pixels_scaled(r, image.width(), image.height(), image.as_raw(), rect);
                if (tag == TAG_OCR_IMAGE && dlg.job.is_some()) || (tag==TAG_OCR_SOURCE && dlg.reading.is_some()) { theme::paint_scan(frame, r, dlg.scan_started.elapsed().as_secs_f32(), t(self.lang,"tr.busy"), rect); }
            }
        } else if tag & TAG_PIN_MASK == TAG_PIN_BASE {
            let id = (tag & !TAG_PIN_MASK) as u64;
            if let Some(pin) = self.pins.iter_mut().find(|p| p.id == id) {
                pin.paint(frame, rect);
            }
        }
    }

    fn update(&mut self, app: &mut AppControl<'_>) {
        // Wire the desktop integrations to wake this event loop.
        let waker: Waker = app.waker();
        if let Some(tray) = &self.tray {
            tray.wake_with(waker.clone());
        }
        if let Some(gs) = &self.shortcuts {
            gs.wake_with(waker.clone());
        }
        if let Some(inst) = &self.instance {
            inst.wake_with(waker.clone());
        }
        if !self.bg_started {
            self.bg_started = true;
            let w = waker.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(50));
                w.wake();
            });
        }

        if let Some(result)=self.studio_job.as_ref().and_then(|rx|match rx.try_recv() {
            Ok(result)=>Some(result),Err(TryRecvError::Disconnected)=>Some(Err("Video Studio did not respond".into())),Err(TryRecvError::Empty)=>None,
        }) {
            self.studio_job=None;
            if let Err(error)=result {self.error_toast("toast.failed",&error);}
        }
        if let Some(result)=self.history_view.job.as_ref().and_then(|rx|rx.try_recv().ok()) {
            self.history_view.job=None;
            let zh=self.lang==Lang::Zh;
            match result {
                crate::history_view::BatchResult::Removed {paths,failed}=>{
                    self.history.remove_paths(&paths);
                    self.history_view.selected.retain(|p|!paths.contains(p));
                    self.thumbs.clear();
                    self.toast(if zh {format!("已移除 {} 条记录，{} 项未完成",paths.len(),failed)} else {format!("Removed {} records, {failed} incomplete",paths.len())},if failed==0 {NoticeKind::Ok} else {NoticeKind::Err});
                },
                crate::history_view::BatchResult::Exported {copied,failed}=>{
                    self.toast(if zh {format!("已导出 {copied} 个文件，{failed} 项失败")} else {format!("Exported {copied} files, {failed} failed")},if failed==0 {NoticeKind::Ok} else {NoticeKind::Err});
                },
            }
        }
        self.tick_startup_tip(app);
        self.poll_desktop_events(app);
        self.poll_channels(app);
        if !self.media_ready && self.media_runtime.as_ref().is_some_and(|runtime|runtime.status().ready()) {
            self.media_ready=true;
            self.thumbs.clear();
        }
        self.thumbs.poll();
        if self.updates.poll() {
            let msg = self.updates.status(self.lang);
            if let Some(tray) = &self.tray { tray.set_tooltip(&format!("GK-Shot · {msg}")); }
            self.toast(msg, NoticeKind::Info);
        }
        if self.main_open && self.tab == Tab::History && self.history_checked.elapsed() >= Duration::from_secs(2) {
            self.history_checked = Instant::now();
            self.history.sync_recordings();
        }
        self.tick_longshot(app);
        self.tick_recording(app);

        // Without a tray window policy: if "close to tray" is off and nothing is open, quit.
        if !self.cfg.close_to_tray && !self.main_open && app.windows().is_empty() {
            app.quit();
            return;
        }

        self.run_pending_actions(app);
    }

    fn close_requested(&mut self, window: Window) -> bool {
        if window == ocr_window() { self.ocr_dialog = None; }
        if window == Window::MAIN {
            if self.hotkey_capture.is_some() { self.cancel_hotkey_capture(); }
            self.main_open = false;
        }
        true
    }
}

#[cfg(test)]
mod ui_tests {
    use super::*;
    fn fixture() -> GkShotApp {
        let (rec_tx,rec_rx)=channel();
        GkShotApp {
            cfg:AppConfig::default(),updates:Updates::new(Instant::now()),media_runtime:None,media_ready:false,key_input:String::new(),
            lang:Lang::Zh,tab:Tab::Capture,history:History::default(),history_filter:None,history_hovered:None,history_view:Default::default(),history_checked:Instant::now(),
            thumbs:crate::thumbnails::Thumbnails::new(),toasts:Vec::new(),next_toast_id:1,
            overlay:None,pins:Vec::new(),next_pin_id:0,editor_win:None,next_editor_id:0,ocr_dialog:None,
            ocr_pending:Vec::new(),longshot:None,recording:None,rec_tx,rec_rx,rec_encoding:None,
            shortcuts:None,shortcut_map:HashMap::new(),tray:None,instance:None,bg_started:false,
            pending_actions:Vec::new(),hotkey_capture:None,hotkey_draft:String::new(),hotkey_listening:false,
            hotkey_error:None,main_open:true,quitting:false,tray_lang:Lang::Zh,startup_tip:None,startup_tip_pending:false,studio_job:None,
        }
    }
    struct Preview {app:GkShotApp,source:Option<Rect>,result:Option<Rect>,tip:bool}
    impl App for Preview {
        fn ui(&mut self,ui:&mut Ui<'_>) {
            if self.tip {self.app.startup_tip_ui(ui);} else {self.app.ocr_ui(ui);}
        }
        fn paint(&mut self,tag:u32,frame:&mut Frame<'_>,rect:Rect) {
            if tag==TAG_OCR_SOURCE {self.source=Some(rect);}
            if tag==TAG_OCR_IMAGE {self.result=Some(rect);}
            self.app.paint(tag,frame,rect);
        }
    }
    fn save(target:&cpui::Offscreen,name:&str) {
        let s=target.snapshot();
        let image=RgbaImage::from_fn(s.width,s.height,|x,y| {
            let p=s.pixels[(y*s.width+x) as usize];image::Rgba([(p>>16) as u8,(p>>8) as u8,p as u8,(p>>24) as u8])
        });
        std::fs::create_dir_all("target/capture-ui-validation").unwrap();
        image.save(format!("target/capture-ui-validation/{name}.png")).unwrap();
    }
    #[test]
    fn recognition_results_always_show_the_original_on_the_left() {
        let mut image=RgbaImage::from_pixel(640,300,image::Rgba([236,242,251,255]));
        crate::shape::draw_text(&mut image,"Hello world\nScreen capture and translation",Pt::new(24.,42.),30.,Color::hex(0x253951));
        for (name,image_mode,qr) in [("ocr",false,false),("translation",true,false),("qrcode",false,true)] {
            let mut app=fixture();
            let source=Arc::new(translate::Source {doc:ocr::Document::default(),image:image.clone()});
            let mut result=image.clone();crate::shape::draw_text(&mut result,"你好，世界",Pt::new(24.,155.),30.,Color::hex(0x2f6bff));
            app.ocr_dialog=Some(OcrDialogState {source,text:if qr {"https://github.com/GuoKe416/GK-Shot".into()} else {"Hello world\nScreen capture and translation".into()},
                translated:if qr {String::new()} else {"你好，世界\n截图与翻译".into()},result:Some(result),job:None,reading:None,scan_started:Instant::now(),image_mode,qr,message:String::new()});
            let mut preview=Preview {app,source:None,result:None,tip:false};
            let mut ctx=cpui::Context::new(theme::app_theme());
            let mut target=cpui::Offscreen::new(1040.,650.,1.25).unwrap();
            for _ in 0..3 {ctx.frame(&mut target,&mut preview);}
            let left=preview.source.expect("Source screenshot must stay visible");
            assert!(left.x<520. && left.w>400. && left.x+left.w<530.);
            if image_mode {let right=preview.result.unwrap();assert!(right.x>left.x+left.w);assert!(right.x+right.w<=1040.);}
            save(&target,name);
        }
        let mut preview=Preview {app:fixture(),source:None,result:None,tip:true};
        let mut ctx=cpui::Context::new(theme::app_theme());let mut target=cpui::Offscreen::new(384.,136.,1.25).unwrap();
        for _ in 0..3 {ctx.frame(&mut target,&mut preview);}save(&target,"startup-tray");
    }
    #[test]
    fn video_component_progress_is_visible_at_the_bottom() {
        struct DownloadPreview(gk_media_runtime::Status);
        impl App for DownloadPreview {
            fn ui(&mut self,ui:&mut Ui<'_>) {
                ui.column().fill().children(|ui| {
                    ui.row().w_fill().p(20).children(|ui| {ui.text("GK-Shot").font_semibold();});
                    ui.spacer();
                    crate::main_window::media_download_panel(ui,Lang::Zh,&self.0);
                    ui.row().w_fill().px(20).py(9).children(|ui| {ui.spacer();ui.text(concat!("v",env!("CARGO_PKG_VERSION"),"  ·  开发者 GuoKe")).muted().text_size(11.);});
                });
            }
        }
        let total = gk_media_runtime::manifest().archive_bytes;
        for (name,status) in [("video-download",gk_media_runtime::Status::Downloading {received:total/2,total}),
            ("video-download-failed",gk_media_runtime::Status::Failed("Network unavailable".into()))] {
            let mut preview=DownloadPreview(status);
            let mut ctx=cpui::Context::new(theme::app_theme());let mut target=cpui::Offscreen::new(980.,660.,1.25).unwrap();
            for _ in 0..3 {ctx.frame(&mut target,&mut preview);}save(&target,name);
            let s=target.snapshot();
            assert_eq!((s.width,s.height),(1225,825));
        }
    }

    #[test]
    fn history_grid_and_longshot_editor_previews() {
        struct PreviewApp {app:GkShotApp,mode:u8}
        impl App for PreviewApp {
            fn ui(&mut self,ui:&mut Ui<'_>) {
                if self.mode==3 {ui.open_dialog("history-remove");}
                match self.mode {0|3=>self.app.main_ui(ui),1=>self.app.longshot_ui(ui),_=>self.app.editor_ui(ui)}
            }
            fn paint(&mut self,tag:u32,frame:&mut Frame<'_>,r:Rect) {self.app.paint(tag,frame,r);}
        }
        let out=PathBuf::from("target/capture-ui-validation");std::fs::create_dir_all(&out).unwrap();
        let mut long=RgbaImage::from_pixel(720,3600,image::Rgba([248,250,255,255]));
        for n in 0..18 {
            crate::shape::draw_text(&mut long,&format!("GK-Shot · 第 {} 段内容\n截图、识别与翻译",n+1),Pt::new(28.,30.+n as f32*200.),28.,Color::hex(0x293C5E));
        }
        let first=image::imageops::crop_imm(&long,0,0,720,480).to_image();
        first.save(out.join("history-source.png")).unwrap();
        let mut app=fixture();app.tab=Tab::History;
        for n in 0..6 {
            let path=out.join(format!("capture-{n}.png"));first.save(&path).unwrap();
            app.history.items.push(crate::history::HistoryItem {path:path.to_string_lossy().into(),ts:"2026-12-23 18:20:00".into(),w:720,h:480,bytes:24576,recording:false,created_at:n,duration_ms:None});
        }
        let video=PathBuf::from("target/keys-qa-5tv2a5fq/source.mp4");
        if video.is_file() {app.history.items.insert(1,crate::history::HistoryItem {path:video.to_string_lossy().into(),ts:"2026-12-23 18:21:00".into(),w:1280,h:720,bytes:1523456,recording:true,created_at:10,duration_ms:Some(12500.)});}
        app.history_hovered=Some(app.history.items[0].path.clone());
        let mut preview=PreviewApp {app,mode:0};
        let mut ctx=cpui::Context::new(theme::app_theme());ctx.input.pointer=Some((100.,190.));let mut target=cpui::Offscreen::new(980.,720.,1.25).unwrap();
        for _ in 0..15 {preview.app.thumbs.poll();ctx.frame(&mut target,&mut preview);std::thread::sleep(Duration::from_millis(20));}
        save(&target,"history-grid");
        preview.app.history_view.selecting=true;
        preview.app.history_view.selected.insert(preview.app.history.items[0].path.clone());
        for _ in 0..3 {ctx.frame(&mut target,&mut preview);}save(&target,"history-manage");
        ctx.input.pointer=Some((172.,212.));ctx.input.pressed=true;ctx.input.down=true;ctx.frame(&mut target,&mut preview);
        ctx.input.released=true;ctx.input.down=false;ctx.frame(&mut target,&mut preview);
        assert!(preview.app.history_view.selected.is_empty(),"A checkbox click must toggle selection once, without opening the file");
        preview.mode=3;preview.app.history_view.removal=vec![preview.app.history.items[0].path.clone()];
        for _ in 0..3 {ctx.frame(&mut target,&mut preview);std::thread::sleep(Duration::from_millis(80));}save(&target,"history-remove");
        let now=Instant::now();
        preview.app.longshot=Some(LongShotState {rect:RectPx::new(0,0,720,480),stitcher:Stitcher::new(Direction::Vertical,long.clone()),last_sample:now,auto_scroll:true,last_scroll:now,pending_scroll:None,
            end_detector:EndDetector::new(&first,now,Duration::from_secs(10)),preview:preview_bitmap(&long),wait:Duration::from_secs(10),preview_excluded:true,
            stalled:false,interval_ms:500,step:360,done:false,cancel:false});
        preview.mode=1;
        let mut ctx=cpui::Context::new(theme::app_theme());let mut target=cpui::Offscreen::new(240.,540.,1.25).unwrap();
        for _ in 0..3 {ctx.frame(&mut target,&mut preview);}save(&target,"longshot-preview");
        preview.mode=2;
        preview.app.editor_win=Some(EditorWindow {uid:1,window:editor_window(1),title:"Long capture".into(),editor:Editor::new(long),origin:(0.,0.),k:1.,viewport:crate::viewport::Viewport::default(),clip:Rect::new(0.,0.,0.,0.),focus_pending:false});
        let mut ctx=cpui::Context::new(theme::app_theme());let mut target=cpui::Offscreen::new(1040.,740.,1.25).unwrap();
        for _ in 0..3 {ctx.frame(&mut target,&mut preview);}save(&target,"longshot-fit");
        preview.app.editor_win.as_mut().unwrap().viewport.scale=Some(1.);
        for _ in 0..3 {ctx.frame(&mut target,&mut preview);}save(&target,"longshot-100");
        let win=preview.app.editor_win.as_ref().unwrap();
        assert_eq!(win.k,1.);assert_eq!(win.editor.height(),3600);
        let before=win.origin.1;
        ctx.input.pointer=Some((400.,300.));ctx.input.scroll=100.;ctx.frame(&mut target,&mut preview);
        assert!((preview.app.editor_win.as_ref().unwrap().origin.1-before+100.).abs()<0.1);
        preview.app.editor_win.as_mut().unwrap().editor.tool=crate::editor::Tool::Text;
        ctx.frame(&mut target,&mut preview);
        let win=preview.app.editor_win.as_ref().unwrap();let point=(win.origin.0+100.,win.clip.y+100.);
        let expected=Pt::new((point.0-win.origin.0)/win.k,(point.1-win.origin.1)/win.k);
        ctx.input.pointer=Some(point);ctx.input.pressed=true;ctx.input.down=true;ctx.frame(&mut target,&mut preview);
        assert!(preview.app.editor_win.as_ref().unwrap().editor.is_editing_text());
        ctx.input.released=true;ctx.input.down=false;ctx.frame(&mut target,&mut preview);
        ctx.frame(&mut target,&mut preview);ctx.input.text="Zoom annotation".into();ctx.frame(&mut target,&mut preview);
        assert_eq!(preview.app.editor_win.as_ref().unwrap().editor.text_edit.as_ref().map(|te|te.text.as_str()),Some("Zoom annotation"));
        ctx.input.keys.push(Key::Enter);ctx.frame(&mut target,&mut preview);
        let win=preview.app.editor_win.as_ref().unwrap();
        assert!(matches!(&win.editor.shapes.last().unwrap().kind,crate::shape::ShapeKind::Text {pos,text,..}
            if text=="Zoom annotation" && (pos.x-expected.x).abs()<0.1 && (pos.y-expected.y).abs()<0.1));
        // A press on the zoom controls cannot start another text annotation behind them.
        ctx.input.pointer=Some((700.,716.));ctx.input.pressed=true;ctx.frame(&mut target,&mut preview);
        assert!(!preview.app.editor_win.as_ref().unwrap().editor.is_editing_text());
    }
}
