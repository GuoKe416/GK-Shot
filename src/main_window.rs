//! Simplified, light-themed main window built with CPUI widgets.

use std::path::Path;

use cpui::{Bitmap, Color, IconName, Ui};

use crate::app::{GkShotApp, Tab};
use crate::config::{Action, Lang};
use crate::i18n::{t, tf};
use crate::theme::{self, NoticeKind};
use crate::util::{self, ExportFormat};

const LANGS: [(Lang, &str); 2] = [(Lang::Zh, "中文"), (Lang::En, "English")];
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
                ui.row().w_fill().px(24).py(18).gap(12).items_center().bg_surface().children(|ui| {
                    ui.column().gap(4).children(|ui| {
                        let (title, sub) = match self.tab {
                            Tab::Capture => ("nav.home", "page.capture.sub"),
                            Tab::Studio => ("studio.title", "studio.sub"),
                            Tab::History => ("history.title", "page.history.sub"),
                            Tab::Hotkeys => ("hotkeys.title", "page.hotkeys.sub"),
                            Tab::Settings => ("nav.settings", "page.settings.sub"),
                        };
                        ui.text(t(lang, title)).text_size(22.0).font_semibold();
                        ui.text(t(lang, sub)).muted().text_sm();
                    });
                    ui.spacer();
                    if ui.select(&mut self.cfg.lang, &LANGS).w(104.0).small().changed() {
                        self.lang = self.cfg.lang;
                        self.cfg.save();
                    }
                });
                ui.separator();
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
                ui.row().w_fill().px(20).py(9).bg_surface().children(|ui| {
                    ui.text(t(lang, "app.tagline")).muted().text_size(11.0);
                    ui.spacer();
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

    fn titlebar(&mut self, ui: &mut Ui<'_>) {
        let lang = self.lang;
        ui.row().w_fill().h(42).pl(16).gap(8).items_center().bg_surface().drag_window().children(|ui| {
            let logo = Bitmap::from_rgba(32, 32, crate::icon::render_icon(32, [0; 3])).unwrap();
            ui.image(&logo).size(21.0, 21.0);
            ui.text("GK-Shot").font_medium().text_sm();
            ui.text("/  Capture & Studio").muted().text_size(11.0);
            ui.spacer();
            if ui.button("—").ghost().large().w(46).aria_label(t(lang, "window.minimize"))
                .tooltip(t(lang, "window.minimize")).clicked() { ui.minimize_window(); }
            let maximized = ui.window_maximized();
            if ui.button(if maximized { "❐" } else { "□" }).ghost().large().w(46)
                .aria_label(t(lang, "window.maximize")).maximize_button()
                .tooltip(t(lang, "window.maximize")).clicked() { ui.set_window_maximized(!maximized); }
            if ui.button("×").ghost().large().w(46).aria_label(t(lang, "common.close"))
                .tooltip(t(lang, "common.close")).clicked() { ui.request_close(); }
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
        ui.column().fill().p(22).gap(10).children(|ui| {
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                for (label, filter) in [("history.all", None), ("history.images", Some(false)), ("history.recordings", Some(true))] {
                    let button = ui.button(t(lang, label)).small();
                    let button = if self.history_filter == filter { button.primary() } else { button.outline() };
                    if button.clicked() { self.history_filter = filter; }
                }
                let count = self.history.items.iter().filter(|i| self.history_filter.is_none_or(|video| video == i.recording)).count();
                let count = tf(lang, "history.count_label", &[("n", &count.to_string())]);
                ui.text(count).muted();
                ui.spacer();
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
            ui.scroll().w_fill().h_fill().children(|ui| {
                ui.column().w_fill().gap(8).children(|ui| {
                    for (idx, item) in items.iter().enumerate() {
                        if self.history_filter.is_some_and(|video| video != item.recording) { continue; }
                        let exists = Path::new(&item.path).is_file();
                        if !item.recording && !self.thumbs.contains_key(&item.path) {
                            if let Ok(img) = util::load_rgba(Path::new(&item.path)) {
                                let th = util::thumbnail(&img, 120, 72);
                                if let Some(bmp) = Bitmap::from_rgba(th.width(), th.height(), th.as_raw().clone()) {
                                    self.thumbs.insert(item.path.clone(), bmp);
                                }
                            }
                        }
                        ui.key(&item.path, |ui| {
                            ui.row().w_fill().gap(10).items_center().p(8).rounded(10).bordered().bg_surface().children(|ui| {
                                if item.recording {
                                    if ui.button(t(lang, "history.recording")).w(104.0).outline().icon(IconName::Video).disabled(!exists).clicked() {
                                        act = Some((HistAct::Edit, idx));
                                    }
                                } else if let Some(bmp) = self.thumbs.get(&item.path) {
                                    ui.image(bmp).size(104.0, 64.0);
                                } else {
                                    ui.text(t(lang, "history.missing")).muted().text_sm();
                                }
                                ui.column().w_fill().gap(7).children(|ui| {
                                    let name = Path::new(&item.path)
                                        .file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                                    ui.text(name).font_medium().truncate();
                                    let detail = if item.recording {
                                        let duration = item.duration_ms.map(|ms| {
                                            let seconds = (ms / 1000.0).round() as u64;
                                            format!(" · {}:{:02}", seconds / 60, seconds % 60)
                                        }).unwrap_or_default();
                                        format!("{} · {}{} · {}{}", item.ts, t(lang, "history.recording"), duration, util::format_size(item.bytes), if exists { "" } else { t(lang, "history.missing_suffix") })
                                    } else { format!("{} · {}×{} · {}", item.ts, item.w, item.h, util::format_size(item.bytes)) };
                                    ui.text(detail)
                                        .muted().text_sm();
                                    ui.flow().w_fill().gap(6).children(|ui| {
                                        for (key, action) in [
                                            ("common.copy", HistAct::Copy), ("common.pin", HistAct::Pin),
                                            ("common.edit", HistAct::Edit), ("editor.ocr", HistAct::Ocr),
                                            ("common.reveal", HistAct::Reveal), ("common.delete", HistAct::Delete),
                                        ] {
                                            if item.recording && matches!(action, HistAct::Copy | HistAct::Pin | HistAct::Ocr) { continue; }
                                            let key = if action == HistAct::Delete { "history.remove" } else if item.recording && action == HistAct::Edit { "history.edit_recording" } else { key };
                                            if ui.button(t(lang, key)).small().outline().disabled(!exists && action != HistAct::Delete).clicked() { act = Some((action, idx)); }
                                        }
                                    });
                                });
                            });
                        });
                    }
                });
            });
        });

        if let Some((a, idx)) = act {
            self.apply_history_action(a, idx, ui);
        }
    }

    fn apply_history_action(&mut self, a: HistAct, idx: usize, ui: &mut Ui<'_>) {
        match a {
            HistAct::ClearAll => {
                self.history.clear();
                self.thumbs.clear();
                self.toast(t(self.lang, "history.deleted"), NoticeKind::Info);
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
                        if let Err(error) = crate::studio::open_recording(Path::new(&item.path), self.lang) {
                            self.error_toast("toast.failed", &error);
                        }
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
                self.history.remove(idx);
                self.toast(t(self.lang, "history.deleted"), NoticeKind::Info);
            }
            HistAct::Reveal => {
                if let Some(item) = self.history.items.get(idx) {
                    let _ = util::reveal_file(Path::new(&item.path));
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
                        changed |= ui
                            .text_input(&mut self.cfg.ocr_language)
                            .placeholder(t(lang, "settings.ocr_auto"))
                            .w(200.0)
                            .changed();
                    });
                });

                // ----- about -----
                ui.card().w_fill().children(|ui| {
                    ui.text(t(lang, "settings.about")).font_semibold();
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
