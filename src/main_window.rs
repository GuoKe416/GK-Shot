//! Simplified, light-themed main window built with CPUI widgets.

use std::path::Path;

use cpui::{Bitmap, Color, IconName, Ui};

use crate::app::{GkShotApp, Tab};
use crate::config::{Action, Lang};
use crate::i18n::{t, tf};
use crate::theme::{self, NoticeKind};
use crate::util::{self, ExportFormat};

const LANGS: [(Lang, &str); 2] = [(Lang::Zh, "中文"), (Lang::En, "English")];
fn support_images() -> &'static Vec<(&'static str, Bitmap)> {
    static IMAGES: std::sync::OnceLock<Vec<(&str, Bitmap)>> = std::sync::OnceLock::new();
    IMAGES.get_or_init(|| {
        let images: [(&str, &[u8]); 3] = [
            ("support.wechat", include_bytes!("../assets/support-wechat.jpg")),
            ("support.alipay", include_bytes!("../assets/support-alipay.jpg")),
            ("support.account", include_bytes!(concat!(env!("OUT_DIR"), "/official.jpg"))),
        ];
        images.into_iter().filter_map(|(label, data)| {
            let image = image::load_from_memory(data).ok()?.resize(420, 420, image::imageops::FilterType::Lanczos3).to_rgba8();
            Some((label, Bitmap::from_rgba(image.width(), image.height(), image.into_raw())?))
        }).collect()
    })
}
const EXPORTS: [(ExportFormat, &str); 3] = [
    (ExportFormat::Png, "PNG"),
    (ExportFormat::Jpeg, "JPEG"),
    (ExportFormat::Webp, "WebP"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HistAct {
    Copy,
    Pin,
    Edit,
    Ocr,
    Delete,
    Reveal,
    ClearAll,
}

pub(crate) fn media_download_panel(ui: &mut Ui<'_>, lang: Lang, status: &gk_media_runtime::Status) -> bool {
    use gk_media_runtime::Status;
    if status.ready() { return false; }
    let mut retry = false;
    ui.column().w_fill().px(20).py(9).gap(7).bg_surface().children(|ui| {
        ui.row().w_fill().items_center().gap(8).children(|ui| {
            ui.icon(IconName::Download).text_color(Color::hex(theme::ACCENT));
            let label = match &status {
                Status::Checking => t(lang,"media.checking").to_owned(),
                Status::Downloading {received,total} => format!("{}  {:.1}%  ·  {:.1} / {:.1} MiB",t(lang,"media.downloading"),*received as f64 / (*total).max(1) as f64 * 100.,*received as f64/1048576.,*total as f64/1048576.),
                Status::Verifying => t(lang,"media.verifying").to_owned(),
                Status::Extracting => t(lang,"media.extracting").to_owned(),
                Status::Failed(_) => t(lang,"media.failed").to_owned(),
                Status::Ready(_) => String::new(),
            };
            ui.text(&label).text_sm();
            ui.spacer();
            if let Status::Failed(error) = &status {
                if ui.button(t(lang,"media.retry")).small().ghost().icon(IconName::Redo).tooltip(error).clicked() { retry = true; }
            } else { ui.text(t(lang,"media.background")).muted().text_size(11.); }
        });
        if !matches!(status,Status::Failed(_)) {
            let progress=match status { Status::Downloading{received,total}=>Some(*received as f64/(*total).max(1) as f64),Status::Verifying|Status::Extracting=>Some(1.),_=>None };
            ui.progress(progress);
            ui.request_repaint_after(std::time::Duration::from_millis(150));
        }
    });
    ui.separator();
    retry
}

impl GkShotApp {
    pub fn main_ui(&mut self, ui: &mut Ui<'_>) {
        self.poll_hotkey_capture(ui.input());
        if self.hotkey_listening {
            ui.request_repaint_after(std::time::Duration::from_millis(16));
        }
        self.sync_language();
        let lang = self.lang;
        ui.set_toast_insets(cpui::Edges { top: 16.0, right: 16.0, bottom: 48.0, left: 16.0 });

        ui.column().fill().gap(0).children(|ui| {
            self.titlebar(ui);
            ui.separator();
            ui.row().w_fill().px(24).py(12).gap(6).items_center().bg_surface().children(|ui| {
                let previous = self.tab;
                for (tab, label, icon) in [
                    (Tab::Capture, "nav.home", IconName::Camera),
                    (Tab::Studio, "studio.title", IconName::Video),
                    (Tab::History, "nav.history", IconName::History),
                    (Tab::Hotkeys, "nav.hotkeys", IconName::Keyboard),
                    (Tab::Settings, "nav.settings", IconName::Settings),
                ] {
                    let button = ui.button(t(lang, label)).icon(icon);
                    let button = if self.tab == tab { button.primary() } else { button.ghost() };
                    if button.clicked() { self.tab = tab; }
                }
                if previous != self.tab && self.hotkey_capture.is_some() { self.cancel_hotkey_capture(); }
                ui.spacer();
                if ui.button(t(lang, "pin.restore_short")).small().outline().icon(IconName::Pin)
                    .tooltip(t(lang, "pin.restore")).clicked() { self.restore_pin_mouse(); }
            });
            ui.separator();
            ui.column().w_fill().h_fill().gap(0).children(|ui| {
                ui.key(self.tab, |ui| {
                    match self.tab {
                        Tab::Capture => self.capture_tab(ui),
                        Tab::Studio => self.studio_tab(ui),
                        Tab::History => self.history_tab(ui),
                        Tab::Hotkeys => self.hotkeys_tab(ui),
                        Tab::Settings => self.settings_tab(ui),
                    }
                });
                ui.separator();
                self.media_download_ui(ui);
                ui.row().w_fill().px(20).py(9).bg_surface().children(|ui| {
                    ui.text(t(lang, "app.tagline")).muted().text_size(11.0);
                    ui.spacer();
                    if let Some(v) = &self.updates.available {
                        if ui.button(format!("{} v{v}", t(lang, "update.new"))).small().link().clicked() {
                            util::open_url(crate::update::LATEST);
                        }
                    }
                    ui.text(format!("v{}  ·  {} GuoKe", env!("CARGO_PKG_VERSION"), t(lang, "app.developer")))
                        .muted().text_size(11.0);
                });
            });
        });

        // Toasts (declared every frame while active so CPUI keeps them on screen).
        let now = std::time::Instant::now();
        let active: Vec<(u64, String, NoticeKind)> = self
            .toasts
            .iter()
            .filter(|x| x.until > now)
            .map(|x| (x.id, x.text.clone(), x.kind))
            .collect();
        for (id, text, kind) in active {
            match kind {
                NoticeKind::Ok => {
                    let _ = ui.toast(&text).key(id).success();
                }
                NoticeKind::Err => {
                    let _ = ui.toast(&text).key(id).danger();
                }
                NoticeKind::Info => {
                    let _ = ui.toast(&text).key(id);
                }
            }
        }
    }

    fn media_download_ui(&mut self, ui: &mut Ui<'_>) {
        let Some(runtime) = &self.media_runtime else { return };
        if !runtime.busy() && matches!(runtime.status(), gk_media_runtime::Status::Checking) { return; }
        if media_download_panel(ui, self.lang, &runtime.status()) { runtime.start(); }
    }

    fn titlebar(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        ui.row().w_fill().h(42).pl(16).gap(8).items_center().bg_surface().drag_window().children(|ui| {
            let logo = Bitmap::from_rgba(32, 32, crate::icon::render_icon(32, [0; 3])).unwrap();
            ui.image(&logo).size(21.0, 21.0);
            ui.text("GK-Shot").font_medium().text_sm();
            ui.text("/  Capture & Studio").muted().text_size(11.0);
            ui.spacer();
            ui.row().gap(2).pr(6).items_center().children(|ui| {
                if ui.button("").icon(IconName::Minus).icon_only().ghost().w(40)
                    .aria_label(t(lang, "window.minimize")).tooltip(t(lang, "window.minimize")).clicked() { ui.minimize_window(); }
                let maximized = ui.window_maximized();
                let icon = if maximized { IconName::WindowRestore } else { IconName::WindowMaximize };
                if ui.button("").icon(icon).icon_only().ghost().w(40).maximize_button()
                    .aria_label(t(lang, "window.maximize")).tooltip(t(lang, "window.maximize")).clicked() { ui.set_window_maximized(!maximized); }
                let mut close = ui.theme();
                close.muted = Color::hex(0xFFCFD3);
                ui.with_theme(close, |ui| {
                    if ui.button("").icon(IconName::Close).icon_only().ghost().w(40)
                        .aria_label(t(lang, "common.close")).tooltip(t(lang, "common.close")).clicked() { ui.request_close(); }
                });
            });
        });
    }

    fn studio_tab(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        ui.scroll().w_fill().h_fill().children(|ui| {
            ui.column().w_fill().p(24).gap(18).children(|ui| {
                ui.column().w_fill().p(28).gap(16).rounded(16).bg(Color::hex(0xEAF0FF)).children(|ui| {
                    ui.text("GK-Shot Studio").text_size(30.0).font_semibold();
                    ui.text(t(lang, "studio.hero")).muted();
                    ui.row().gap(10).children(|ui| {
                        if ui.button(t(lang, "studio.record")).large().primary().icon(IconName::Video).clicked() {
                            self.launch_studio(false);
                        }
                        if ui.button(t(lang, "studio.edit")).large().outline().icon(IconName::FolderOpen).clicked() {
                            self.launch_studio(true);
                        }
                        if ui.button(t(lang, "studio.note")).large().outline().icon(IconName::FileText).tooltip(t(lang, "studio.note_hint")).clicked() {
                            if let Err(e) = crate::studio::note(lang) { self.toast(e, NoticeKind::Err); }
                        }
                    });
                    ui.text(format!("{}  {}", t(lang, "act.record_toggle"), self.cfg.hotkeys.get(Action::RecordToggle))).mono().text_color(Color::hex(theme::ACCENT));
                    ui.text(format!("{}  {} · {}", t(lang, "act.record_pause"), self.cfg.hotkeys.get(Action::RecordPause), t(lang, "studio.hotkeys_hint"))).muted().text_sm();
                });
                ui.grid_cols(2).w_fill().gap(12).children(|ui| {
                    for (title, detail) in [("studio.zoom", "studio.zoom.desc"), ("studio.timeline", "studio.timeline.desc"),
                        ("studio.devices", "studio.devices.desc"), ("studio.style", "studio.style.desc")] {
                        ui.card().w_fill().children(|ui| {
                            ui.text(t(lang, title)).font_semibold();
                            ui.text(t(lang, detail)).muted().text_sm();
                        });
                    }
                });
                ui.text(t(lang, "studio.tip")).muted().text_sm();
            });
        });
    }

    // -----------------------------------------------------------------------
    // Capture tab
    // -----------------------------------------------------------------------

    fn capture_tab(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        ui.scroll().w_fill().h_fill().children(|ui| {
            ui.column().w_fill().p(24).gap(18).children(|ui| {
                ui.column().w_fill().p(24).gap(14).rounded(16).bg(Color::hex(0xEAF0FF)).children(|ui| {
                    ui.text(t(lang, "home.hero.title")).font_semibold().text_size(28.0);
                    ui.text(t(lang, "home.hero.sub")).muted();
                    ui.row().gap(10).items_center().children(|ui| {
                        if ui.button(t(lang, "home.start")).large().primary().icon(IconName::Camera).clicked() {
                            self.dispatch_action(Action::Screenshot, ui);
                        }
                        ui.text(self.cfg.hotkeys.get(Action::Screenshot)).mono().text_color(Color::hex(theme::ACCENT));
                    });
                    ui.text(t(lang, "home.pin_tip")).text_sm().muted();
                });
                ui.text(t(lang, "home.quick")).font_semibold().text_size(16.0);
                ui.grid_cols(2).w_fill().gap(12).children(|ui| {
                    for (action, icon) in [
                        (Action::PinClipboard, IconName::Pin),
                        (Action::Ocr, IconName::FileText),
                        (Action::LongShot, IconName::Layers),
                        (Action::Record, IconName::Video),
                        (Action::ColorPicker, IconName::Pipette),
                        (Action::Ruler, IconName::Move),
                    ] {
                        ui.key(action.key(), |ui| {
                            ui.column().w_fill().p(16).gap(8).rounded(12).bordered().bg_surface().children(|ui| {
                                ui.row().w_fill().items_center().gap(8).children(|ui| {
                                    let icon:cpui::IconSource=if action==Action::LongShot {theme::longshot_icon().into()} else {icon.into()};
                                    if ui.button(t(lang, action.i18n_key())).ghost().icon(icon).clicked() {
                                        self.dispatch_action(action, ui);
                                    }
                                    ui.spacer();
                                    ui.text(self.cfg.hotkeys.get(action)).mono().muted().text_size(11.0);
                                });
                                ui.text(t(lang, action.desc_key())).muted().text_size(12.0);
                            });
                        });
                    }
                });
                ui.row().w_fill().items_center().gap(8).children(|ui| {
                    ui.text(t(lang, "home.saved_dir")).muted().text_sm();
                    ui.spacer();
                    if ui.button(t(lang, "common.open_folder")).small().ghost().icon(IconName::Folder).clicked() {
                        let _ = util::open_folder(&self.cfg.save_dir_path());
                    }
                });
            });
        });
    }

    // -----------------------------------------------------------------------
    // History tab
    // -----------------------------------------------------------------------

    fn history_tab(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        let mut act: Option<(HistAct, usize)> = None;
        let zh=lang==Lang::Zh;
        if let Some(outcome)=ui.file_dialog_outcome("history-export") {
            let folder=match outcome {cpui::FileDialogOutcome::Chosen(paths)=>paths.first().cloned(),_=>None};
            if let Some(paths)=self.history_view.export.take() {
                if let Some(folder)=folder {
                    let (tx,rx)=std::sync::mpsc::channel();self.history_view.job=Some(rx);
                    std::thread::spawn(move ||{let _=tx.send(crate::history_view::export_files(paths,&folder));});
                }
            }
        }
        ui.column().fill().p(22).gap(10).children(|ui| {
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                for (label, filter) in [("history.all", None), ("history.images", Some(false)), ("history.recordings", Some(true))] {
                    let button = ui.button(t(lang, label)).small();
                    let button = if self.history_filter == filter { button.primary() } else { button.outline() };
                    if button.clicked() { self.history_filter = filter; self.history_view.reset_filter(); self.thumbs.clear(); }
                }
                let count = self.history.items.iter().filter(|i| self.history_filter.is_none_or(|video| video == i.recording)).count();
                let count = tf(lang, "history.count_label", &[("n", &count.to_string())]);
                ui.text(count).muted();
                ui.spacer();
                if ui.button(if self.history_view.selecting {if zh {"完成管理"} else {"Done"}} else {if zh {"批量管理"} else {"Manage"}}).icon(IconName::Check).small().outline().clicked() {
                    self.history_view.selecting=!self.history_view.selecting;self.history_view.selected.clear();
                }
                if ui
                    .button(t(lang, "history.clear_all"))
                    .small()
                    .danger()
                    .disabled(self.history.items.is_empty())
                    .clicked()
                {
                    act = Some((HistAct::ClearAll, 0));
                }
                if ui.button(t(lang, "common.open_folder")).small().outline().clicked() {
                    let _ = util::open_folder(&self.cfg.save_dir_path());
                }
            });

            if self.history.items.iter().all(|i| self.history_filter.is_some_and(|video| video != i.recording)) {
                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "history.empty")).muted();
                });
                return;
            }

            let items = self.history.items.clone();
            let width=ui.window_size().0-44.;
            let cols=5;
            let cover_w=(width-4.*10.)/5.-14.;
            let cover_h=cover_w*0.6;
            let mut hovered=None;
            let (page,pages,total)=self.history_view.page_items(&items,self.history_filter);
            if self.history_view.selecting {
                ui.row().w_fill().items_center().gap(6).children(|ui| {
                    if ui.button(if zh {"全选本页"} else {"Select page"}).small().ghost().clicked() {
                        self.history_view.selected.extend(page.iter().map(|&i|items[i].path.clone()));
                    }
                    if ui.button(if zh {"反选本页"} else {"Invert page"}).small().ghost().clicked() {
                        for &i in &page {self.history_view.toggle(&items[i].path);}
                    }
                    if ui.button(if zh {"清除选择"} else {"Clear selection"}).small().ghost().clicked() {self.history_view.selected.clear();}
                    let count=self.history_view.selected.len();
                    ui.text(if zh {format!("已选 {count} 项")} else {format!("{count} selected")}).muted().text_size(11.);ui.spacer();
                    if ui.button(if zh {"导出所选"} else {"Export selected"}).icon(IconName::Download).small().outline().disabled(count==0 || self.history_view.job.is_some()).clicked() {
                        self.history_view.export=Some(self.history_view.selected.iter().map(std::path::PathBuf::from).collect());
                        ui.show_file_dialog("history-export",cpui::FileDialog::open_folder().title(if zh {"选择导出文件夹"} else {"Choose export folder"}));
                    }
                    if ui.button(if zh {"移除所选"} else {"Remove selected"}).icon(IconName::Trash).small().danger().disabled(count==0 || self.history_view.job.is_some()).clicked() {
                        self.request_history_removal(self.history_view.selected.iter().cloned().collect(),ui);
                    }
                });
            }
            ui.key(("history-page",self.history_filter,self.history_view.page),|ui| {
              ui.scroll().w_fill().h_fill().children(|ui| {
                ui.grid_cols(cols).w_fill().gap(10).children(|ui| {
                    for &idx in &page {
                        let item=&items[idx];
                        let exists=Path::new(&item.path).is_file();
                        let bmp=self.thumbs.get(&item.path,item.recording).cloned();
                        ui.key(&item.path,|ui| {
                            let alpha=ui.animate("actions",if self.history_hovered.as_deref()==Some(&item.path) {1.} else {0.});
                            let selected=self.history_view.selected.contains(&item.path);
                            let mut selection_changed=false;
                            let (_,card)=ui.column().w_fill().p(6).gap(7).rounded(10).bordered().bg(if selected {Color::hex(0xEDF3FF)} else {theme::SURFACE})
                                .hover(|s|s.bg(Color::hex(0xFAFBFF))).children_with_response(|ui| {
                                ui.stack().w_fill().h(cover_h).rounded(8).overflow_hidden().bg(Color::hex(0x181C23)).children(|ui| {
                                    if let Some(bmp)=&bmp {ui.image(bmp).size(cover_w,cover_h);} else {
                                        ui.column().size(cover_w,cover_h).items_center().justify_center().children(|ui| {
                                            ui.icon(if item.recording {IconName::Video} else {IconName::Image}).text_color(Color::hex(0x8792A6)).size(32.);
                                        });
                                    }
                                    let color=if item.recording {Color::hex(0x7C3AED)} else {Color::hex(0x2563EB)};
                                    let ext=Path::new(&item.path).extension().unwrap_or_default().to_string_lossy().to_uppercase();
                                    ui.row().absolute().left(8.).top(8.).px(7).py(4).rounded(6).bg(color).children(|ui| {
                                        ui.text(format!("{} · {}",ext,if item.recording {t(lang,"history.recording")} else {t(lang,"history.image")})).text_color(Color::hex(0xFFFFFF)).text_size(10.);
                                    });
                                    if let Some(ms)=item.duration_ms.filter(|_|item.recording) {
                                        let sec=(ms/1000.).round() as u64;
                                        ui.row().absolute().right(6.).bottom(6.).px(5).py(3).rounded(5).bg(Color::hex(0x101827).alpha(0.8)).children(|ui| {
                                            ui.text(format!("{}:{:02}",sec/60,sec%60)).text_color(Color::hex(0xFFFFFF)).mono().text_size(10.);
                                        });
                                    }
                                    ui.row().absolute().left(5.).bottom(5.).gap(0).p(2).rounded(7).bg_surface().opacity(if self.history_view.selecting {0.} else {alpha}).translate(0.,(1.-alpha)*5.).children(|ui| {
                                        for (key,action,icon) in [
                                            ("common.copy",HistAct::Copy,IconName::Copy),("common.pin",HistAct::Pin,IconName::Pin),
                                            ("common.edit",HistAct::Edit,IconName::Edit),("editor.ocr",HistAct::Ocr,IconName::FileText),
                                            ("common.reveal",HistAct::Reveal,IconName::Folder),("history.remove",HistAct::Delete,IconName::Trash),
                                        ] {
                                            if item.recording && matches!(action,HistAct::Copy|HistAct::Pin|HistAct::Ocr) {continue;}
                                            let key=if item.recording && action==HistAct::Edit {"history.edit_recording"} else {key};
                                            if ui.button(t(lang,key)).icon(icon).icon_only().tooltip(t(lang,key)).small().ghost().w(22.)
                                                .disabled(self.history_view.selecting || alpha<0.05 || (!exists && action!=HistAct::Delete)).clicked() {act=Some((action,idx));}
                                        }
                                    });
                                    if self.history_view.selecting {
                                        ui.row().absolute().right(5.).top(5.).p(2).rounded(6).bg_surface().children(|ui| {
                                            let mut checked=selected;
                                            if ui.checkbox(&mut checked,"").aria_label(if zh {"选择此记录"} else {"Select record"}).changed() {selection_changed=true;self.history_view.toggle(&item.path);}
                                        });
                                    }
                                });
                                ui.column().w_fill().px(2).pb(3).gap(5).children(|ui| {
                                    let name=Path::new(&item.path).file_name().unwrap_or_default().to_string_lossy();
                                    ui.text(name).font_medium().text_size(12.).truncate();
                                    ui.row().w_fill().items_center().children(|ui| {
                                        ui.text(item.ts.get(5..16).unwrap_or(&item.ts)).muted().text_size(10.).truncate();ui.spacer();
                                        ui.text(util::format_size(item.bytes)).muted().text_size(10.);
                                    });
                                    if !exists {ui.text(t(lang,"history.missing")).text_color(Color::hex(0xD45A5A)).text_size(10.);}
                                });
                            });
                            if card.hovered() {hovered=Some(item.path.clone());}
                            if card.clicked() && act.is_none() && !selection_changed {
                                if self.history_view.selecting {self.history_view.toggle(&item.path);}
                                else if exists {act=Some((HistAct::Edit,idx));}
                            }
                        });
                    }
                });
            });
            });
            self.history_hovered=hovered;
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                ui.text(if self.history_view.job.is_some() {if zh {"正在后台处理所选文件…".into()} else {"Processing selected files…".into()}}
                    else if zh {format!("每行 5 个 · 每页 100 条 · 共 {total} 条")} else {format!("5 columns · 100 per page · {total} total")}).muted().text_size(11.);ui.spacer();
                if ui.button(if zh {"上一页"} else {"Previous"}).small().outline().disabled(self.history_view.page==0).clicked() {self.history_view.page-=1;self.thumbs.clear();}
                ui.text(format!("{} / {pages}",self.history_view.page+1)).mono().text_size(11.);
                if ui.button(if zh {"下一页"} else {"Next"}).small().outline().disabled(self.history_view.page+1>=pages).clicked() {self.history_view.page+=1;self.thumbs.clear();}
            });
        });

        if let Some((a, idx)) = act {
            self.apply_history_action(a, idx, ui);
        }
        self.history_removal_dialog(ui);
    }

    fn request_history_removal(&mut self,paths:Vec<String>,ui:&mut Ui<'_>) {
        if self.history_view.job.is_some() {return;}
        self.history_view.removal=paths;self.history_view.delete_original=false;
        ui.open_dialog("history-remove");
    }
    fn history_removal_dialog(&mut self,ui:&mut Ui<'_>) {
        let zh=self.lang==Lang::Zh;
        let mut remove=false;let mut cancel=false;
        ui.dialog("history-remove").title(if zh {"移除历史记录"} else {"Remove history"}).children(|ui| {
            ui.text(if zh {format!("即将移除 {} 条历史记录。",self.history_view.removal.len())} else {format!("Remove {} history records.",self.history_view.removal.len())});
            ui.checkbox(&mut self.history_view.delete_original,if zh {"同时删除原文件（移入回收站）"} else {"Also delete original files (Recycle Bin)"});
            ui.text(if self.history_view.delete_original {if zh {"文件将交给 Windows 回收站；无法回收时由系统进一步确认。"} else {"Windows may ask for confirmation when recycling is unavailable."}} else {if zh {"原截图、录屏和项目文件将保留。"} else {"Original captures, recordings and project files will be kept."}}).muted().text_size(11.);
            ui.row().w_fill().gap(8).children(|ui| {
                ui.spacer();
                if ui.button(t(self.lang,"common.cancel")).outline().clicked() {cancel=true;}
                if ui.button(if zh {"确认移除"} else {"Remove"}).danger().clicked() {remove=true;}
            });
        });
        if remove {
            let paths=std::mem::take(&mut self.history_view.removal);let delete=self.history_view.delete_original;
            let (tx,rx)=std::sync::mpsc::channel();self.history_view.job=Some(rx);
            std::thread::spawn(move ||{let _=tx.send(crate::history_view::remove_files(paths,delete,crate::shell::recycle_file));});
        }
        if remove || cancel || ui.dialog_dismissed("history-remove") {ui.close_dialog("history-remove");self.history_view.removal.clear();self.history_view.delete_original=false;}
    }

    fn apply_history_action(&mut self, a: HistAct, idx: usize, ui: &mut Ui<'_>) {
        match a {
            HistAct::ClearAll => {
                self.request_history_removal(self.history.items.iter().map(|i|i.path.clone()).collect(),ui);
            }
            HistAct::Copy => {
                if let Some(item) = self.history.items.get(idx) {
                    match util::load_rgba(Path::new(&item.path)) {
                        Ok(img) => self.copy_image_action(img),
                        Err(_) => self.toast(t(self.lang, "history.missing"), NoticeKind::Err),
                    }
                }
            }
            HistAct::Pin => {
                if let Some(item) = self.history.items.get(idx).cloned() {
                    match util::load_rgba(Path::new(&item.path)) {
                        Ok(img) => {
                            let (cx, cy) = crate::capture::cursor_pos();
                            self.add_pin_image(ui, img, (cx - 120, cy - 80));
                        }
                        Err(_) => self.toast(t(self.lang, "history.missing"), NoticeKind::Err),
                    }
                }
            }
            HistAct::Edit => {
                if let Some(item) = self.history.items.get(idx).cloned() {
                    if item.recording {
                        self.studio_async(move |lang|crate::studio::open_recording(Path::new(&item.path),lang));
                        return;
                    }
                    match util::load_rgba(Path::new(&item.path)) {
                        Ok(img) => {
                            let title = Path::new(&item.path)
                                .file_name()
                                .map(|s| s.to_string_lossy().to_string())
                                .unwrap_or_else(|| item.ts.clone());
                            self.open_editor_window(ui, img, &title);
                        }
                        Err(_) => self.toast(t(self.lang, "history.missing"), NoticeKind::Err),
                    }
                }
            }
            HistAct::Ocr => {
                if let Some(item) = self.history.items.get(idx) {
                    match util::load_rgba(Path::new(&item.path)) {
                        Ok(img) => self.start_ocr_job(img),
                        Err(_) => self.toast(t(self.lang, "history.missing"), NoticeKind::Err),
                    }
                }
            }
            HistAct::Delete => {
                if let Some(item)=self.history.items.get(idx) {self.request_history_removal(vec![item.path.clone()],ui);}
            }
            HistAct::Reveal => {
                if let Some(item) = self.history.items.get(idx) {
                    if let Err(error) = util::reveal_file(Path::new(&item.path)) {
                        self.error_toast("toast.failed", &error);
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Hotkeys tab
    // -----------------------------------------------------------------------

    fn hotkeys_tab(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        ui.column().fill().p(24).gap(12).children(|ui| {
            ui.row().w_fill().items_center().gap(12).children(|ui| {
                ui.text(t(lang, "hotkeys.sub")).muted().text_sm();
                ui.spacer();
                if ui.button(t(lang, "common.reset")).small().outline().clicked() { self.reset_hotkeys(); }
            });
            if let Some(err) = &self.hotkey_error {
                ui.text(err.clone()).text_color(Color::hex(0xDC2626)).text_sm();
            }
            ui.scroll().w_fill().h_fill().children(|ui| {
                ui.column().w_fill().gap(8).children(|ui| {
                    for action in Action::ALL {
                        ui.key(action.key(), |ui| {
                            ui.column().w_fill().p(14).gap(10).rounded(12).bordered().bg_surface().children(|ui| {
                                ui.row().w_fill().gap(10).items_center().children(|ui| {
                                    ui.column().gap(3).children(|ui| {
                                        ui.text(t(lang, action.i18n_key())).font_medium();
                                        ui.text(t(lang, action.desc_key())).muted().text_size(12.0);
                                    });
                                    ui.spacer();
                                    let selected = self.hotkey_capture == Some(action);
                                    let label = if selected && self.hotkey_listening {
                                        t(lang, "hotkeys.listening").to_string()
                                    } else if selected && !self.hotkey_draft.is_empty() {
                                        self.hotkey_draft.clone()
                                    } else {
                                        self.cfg.hotkeys.get(action).to_string()
                                    };
                                    let button = ui.button(label).w(190.0).icon(IconName::Keyboard);
                                    let button = if selected { button.primary() } else { button.outline() };
                                    if button.clicked() { self.begin_hotkey_capture(action); }
                                });
                                if self.hotkey_capture == Some(action) {
                                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                                        ui.text(t(lang, if self.hotkey_listening { "hotkeys.modifier_hint" } else { "hotkeys.preview" }))
                                            .muted().text_size(12.0);
                                        ui.spacer();
                                        if ui.button(t(lang, "common.cancel")).small().ghost().clicked() {
                                            self.cancel_hotkey_capture();
                                        }
                                        if ui.button(t(lang, "common.save")).small().primary()
                                            .disabled(self.hotkey_listening || self.hotkey_draft.is_empty()).clicked() {
                                            self.save_hotkey_capture();
                                        }
                                    });
                                }
                            });
                        });
                    }
                });
            });
        });
    }

    // -----------------------------------------------------------------------
    // Settings tab
    // -----------------------------------------------------------------------

    fn settings_tab(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        let mut changed = false;
        let mut autostart_changed = false;

        ui.scroll().w_fill().h_fill().children(|ui| {
            ui.column().w_fill().p(22).gap(14).children(|ui| {
                // ----- capture & saving -----
                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "settings.capture")).font_semibold();
                    changed |= ui.switch(&mut self.cfg.auto_copy, t(lang, "settings.auto_copy")).changed();
                    changed |= ui.switch(&mut self.cfg.auto_save, t(lang, "settings.auto_save")).changed();
                    ui.text(t(lang,"settings.auto_save_hint")).muted().text_size(11.);
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(t(lang, "settings.save_dir"));
                        ui.spacer();
                        let mut dir = self.cfg.save_dir.clone();
                        let edited = ui
                            .text_input(&mut dir)
                            .placeholder(t(lang, "settings.save_dir.hint"))
                            .w(300.0)
                            .changed();
                        if edited {
                            self.cfg.save_dir = dir;
                            changed = true;
                        }
                        if ui.button(t(lang, "common.open_folder")).small().outline().clicked() {
                            let _ = util::open_folder(&self.cfg.save_dir_path());
                        }
                    });
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(t(lang, "settings.export_format"));
                        ui.spacer();
                        let mut fmt = self.cfg.export_format;
                        let edited = ui.select(&mut fmt, &EXPORTS).w(120.0).small().changed();
                        if edited {
                            self.cfg.export_format = fmt;
                            changed = true;
                        }
                    });
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(t(lang, "settings.jpeg_quality"));
                        ui.spacer();
                        changed |= ui.slider(&mut self.cfg.jpeg_quality, 20..=100).w(160.0).changed();
                        ui.text(format!("{}%", self.cfg.jpeg_quality)).mono().text_sm().w(70.0);
                    });
                });

                // ----- general -----
                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "settings.general")).font_semibold();
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.text(t(lang, "settings.language"));
                        ui.spacer();
                        if ui.select(&mut self.cfg.lang, &LANGS).w(160.0).changed() {
                            self.lang = self.cfg.lang;
                            changed = true;
                        }
                    });
                    changed |= ui.switch(&mut self.cfg.close_to_tray, t(lang, "settings.close_to_tray")).changed();
                    changed |= ui.switch(&mut self.cfg.start_in_tray, t(lang, "settings.start_in_tray")).changed();
                    let c = ui.switch(&mut self.cfg.auto_start, t(lang, "settings.auto_start")).changed();
                    if c {
                        changed = true;
                        autostart_changed = true;
                    }
                });

                // ----- recording & long shot -----
                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "settings.record")).font_semibold();
                    ui.text(t(lang, "studio.settings_hint")).muted().text_sm();
                    if ui.button(t(lang, "studio.record")).outline().icon(IconName::Video).clicked() {
                        self.launch_studio(false);
                    }
                    ui.separator();
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(t(lang, "settings.longshot_interval"));
                        ui.spacer();
                        changed |= ui.slider(&mut self.cfg.longshot_interval_ms, 80..=2000).w(160.0).changed();
                        ui.text(format!("{} ms", self.cfg.longshot_interval_ms)).mono().text_sm().w(70.0);
                    });
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(t(lang,"settings.longshot_wait"));ui.spacer();
                        changed |= ui.slider(&mut self.cfg.longshot_wait_seconds,3..=30).w(160.).changed();
                        ui.text(format!("{} s",self.cfg.longshot_wait_seconds)).mono().text_sm().w(70.);
                    });
                    ui.text(t(lang,"settings.longshot_wait_hint")).muted().text_size(11.);
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(t(lang, "settings.autoscroll_step"));
                        ui.spacer();
                        changed |= ui.slider(&mut self.cfg.autoscroll_step, 40..=2000).w(160.0).changed();
                        ui.text(format!("{} px", self.cfg.autoscroll_step)).mono().text_sm().w(70.0);
                    });
                });

                // ----- pin & OCR -----
                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "settings.pin")).font_semibold();
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(t(lang, "settings.pin_opacity"));
                        ui.spacer();
                        changed |= ui.slider(&mut self.cfg.pin_opacity, 0.2..=1.0).w(160.0).changed();
                        ui.text(format!("{:.0}%", self.cfg.pin_opacity * 100.0)).mono().text_sm().w(70.0);
                    });
                    changed |= ui.switch(&mut self.cfg.pin_always_on_top, t(lang, "settings.pin_top")).changed();
                });
                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "settings.ocr")).font_semibold();
                    ui.text(t(lang, "settings.ocr_hint")).muted().text_sm();
                    ui.row().w_fill().gap(8).items_center().children(|ui| {
                        ui.text(t(lang, "settings.ocr_lang"));
                        ui.spacer();
                        changed |= ui.select(&mut self.cfg.ocr_language,&crate::ocr::language_options(lang)).w(215.).changed();
                    });
                });

                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "tr.action")).font_semibold();
                    let cfg = &mut self.cfg.translation;
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.text(t(lang, "tr.target"));
                        ui.spacer();
                        changed |= ui.select(&mut cfg.target, crate::translate::LANGUAGES).w(215.0).changed();
                    });
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.text(t(lang, "tr.provider"));
                        ui.spacer();
                        changed |= ui.select(&mut cfg.custom, &[(false, t(lang, "tr.microsoft")), (true, t(lang, "tr.custom"))]).w(215.0).changed();
                    });
                    if cfg.custom {
                        ui.row().w_fill().gap(12).items_center().children(|ui| {
                            ui.text(t(lang, "tr.api"));
                            if ui.text_input(&mut cfg.endpoint).w_fill().placeholder("https://example.com/translate").changed() {
                                cfg.protected_key.clear();
                                self.key_input.clear();
                                changed = true;
                            }
                        });
                        ui.row().w_fill().gap(8).items_center().children(|ui| {
                            ui.text(t(lang, "tr.key"));
                            let hint = if cfg.protected_key.is_empty() { "Bearer token" } else { "••••••••" };
                            ui.text_input(&mut self.key_input).password().w_fill().placeholder(hint);
                            if ui.button(t(lang, "editor.save")).outline().disabled(self.key_input.trim().is_empty()).clicked() {
                                match cfg.set_key(&self.key_input) {
                                    Ok(()) => { self.key_input.clear(); changed = true; }
                                    Err(e) => { ui.text(e).muted(); }
                                }
                            }
                            if ui.button(t(lang, "tr.clear")).ghost().clicked() {
                                cfg.protected_key.clear(); self.key_input.clear(); changed = true;
                            }
                        });
                        ui.text(t(lang, "tr.protocol")).muted().text_sm();
                    }
                    ui.text(t(lang, "tr.privacy")).muted().text_sm();
                });
                ui.card().w_fill().children(|ui| {
                    ui.row().w_fill().items_center().gap(10).children(|ui| {
                        ui.text(t(lang, "update.title")).font_semibold();
                        ui.text(format!("v{}", env!("CARGO_PKG_VERSION"))).muted();
                        ui.spacer();
                        if self.updates.available.is_some() && ui.button(t(lang, "update.download")).primary().clicked() {
                            util::open_url(crate::update::LATEST);
                        }
                        if ui.button(t(lang, "update.check")).outline().disabled(self.updates.busy()).clicked() { self.updates.check(); }
                    });
                    ui.text(self.updates.status(lang)).muted().text_sm();
                });

                // ----- about -----
                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "settings.about")).font_semibold();
                    for (label, url) in [("about.github", crate::update::PROJECT), ("about.thanks", "https://github.com/getopenscreen/openscreen")] {
                        ui.row().gap(8).items_center().children(|ui| {
                            ui.text(t(lang, label));
                            if ui.button(url.trim_start_matches("https://")).link().small().clicked() { util::open_url(url); }
                        });
                    }
                    ui.text(t(lang, "about.free.desc")).font_medium();
                    ui.row().gap(8).items_center().children(|ui| {
                        ui.text(t(lang, "about.license.desc")).muted();
                        if ui.button("github.com/the-shop/mitnc").link().small().clicked() {
                            util::open_url("https://github.com/the-shop/mitnc");
                        }
                    });
                    ui.text(t(lang, "about.tech.desc")).muted().text_sm();
                    ui.text(format!("GK-Shot v{} · GuoKe", env!("CARGO_PKG_VERSION")))
                        .muted()
                        .text_sm();
                });

                ui.text(t(lang, "settings.rows_hint")).muted().text_sm();
                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "support.title")).font_semibold();
                    let images = support_images();
                    ui.grid_cols(images.len() as u32).w_fill().gap(16).children(|ui| {
                        for (key, image) in images {
                            ui.column().w_fill().items_center().p(12).gap(10).children(|ui| {
                                let (w, h) = image.size();
                                ui.image(image).size(210.0 * w as f32 / h as f32, 210.0);
                                ui.text(t(lang, key)).font_medium();
                            });
                        }
                    });
                });
            });
        });

        if changed {
            self.cfg.save();
            if autostart_changed {
                let _ = crate::config::set_autostart(self.cfg.auto_start);
            }
        }
    }
}
