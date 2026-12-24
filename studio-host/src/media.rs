//! A small native waiting window appears only when video components are not ready yet.
use super::*;
use gk_media_runtime::{Manager, Status};

pub fn prepare(root: &Path, gui: bool) -> Result<bool> {
    let manager = Manager::new(root);
    let directory = if let Some(directory) = manager.local_directory() {
        directory
    } else if gui {
        // Keep CPUI's waiting window and Tao's editor event loop in separate processes.
        let result = std::process::Command::new(env::current_exe()?)
            .arg("--gk-video-setup")
            .status()?;
        if !result.success() {
            return Ok(false);
        }
        match manager.local_directory() {
            Some(directory) => directory,
            None => return Ok(false), // The user closed the preparation window.
        }
    } else {
        manager.prepare()?
    };
    env::set_var(
        "OPENSCREEN_FFMPEG_PATH",
        directory.join("ffmpeg-shared.exe"),
    );
    env::set_var("GK_SHOT_FFMPEG_DIR", &directory);
    let paths = std::iter::once(directory).chain(
        env::var_os("PATH")
            .map(|v| env::split_paths(&v).collect::<Vec<_>>())
            .unwrap_or_default(),
    );
    env::set_var("PATH", env::join_paths(paths)?);
    Ok(true)
}

pub fn setup_window(root: &Path) -> Result<()> {
    let manager = Manager::new(root);
    let zh = env::var("GK_SHOT_LOCALE").as_deref() != Ok("en");
    if !manager.start_on_request(|| {
        env::var("GK_SHOT_VIDEO_DOWNLOAD_APPROVED").as_deref() == Ok("1")
            || gk_media_runtime::confirm_download(zh)
    }) {
        return Ok(());
    }
    cpui::run(
        cpui::Options::new(STUDIO)
            .app_id("com.gk-shot.video-setup")
            .size(560., 260.)
            .theme(crate::video_prompt::theme())
            .decorations(false)
            .resizable(false),
        DownloadWindow {
            manager,
            zh,
            waking: false,
        },
    )?;
    Ok(())
}

struct DownloadWindow {
    manager: Manager,
    zh: bool,
    waking: bool,
}
impl cpui::App for DownloadWindow {
    fn update(&mut self, app: &mut cpui::AppControl<'_>) {
        if !self.waking {
            self.waking = true;
            let manager = self.manager.clone();
            let waker = app.waker();
            thread::spawn(move || loop {
                // Wake the application even when the setup window is idle or minimized.
                let ready = manager.status().ready();
                waker.wake();
                if ready {
                    break;
                }
                thread::sleep(Duration::from_millis(150));
            });
        }
        if self.manager.status().ready() {
            app.quit();
        }
        if app.windows().is_empty() {
            app.quit();
        }
    }

    fn ui(&mut self, ui: &mut cpui::Ui<'_>) {
        ui.column()
            .fill()
            .p(24)
            .gap(16)
            .bg_surface()
            .children(|ui| {
                ui.row()
                    .w_fill()
                    .gap(10)
                    .items_center()
                    .drag_window()
                    .children(|ui| {
                        ui.text("GK-Shot Studio").font_semibold();
                        ui.spacer();
                        if ui
                            .button("")
                            .icon(cpui::IconName::Close)
                            .icon_only()
                            .ghost()
                            .clicked()
                        {
                            ui.request_close();
                        }
                    });
                let state = self.manager.status();
                let (label, progress) = match &state {
                    Status::Downloading { received, total } => (
                        format!(
                            "{}  {:.1}%  ·  {:.1} / {:.1} MiB",
                            if self.zh {
                                "正在下载视频组件"
                            } else {
                                "Downloading video components"
                            },
                            *received as f64 / (*total).max(1) as f64 * 100.,
                            *received as f64 / 1048576.,
                            *total as f64 / 1048576.
                        ),
                        Some(*received as f64 / (*total).max(1) as f64),
                    ),
                    Status::Failed(_) => (
                        if self.zh {
                            "视频组件下载失败"
                        } else {
                            "Video component download failed"
                        }
                        .into(),
                        None,
                    ),
                    Status::Verifying => (
                        if self.zh {
                            "正在校验视频组件…"
                        } else {
                            "Verifying video components…"
                        }
                        .into(),
                        Some(1.),
                    ),
                    Status::Extracting => (
                        if self.zh {
                            "正在安装视频组件…"
                        } else {
                            "Installing video components…"
                        }
                        .into(),
                        Some(1.),
                    ),
                    _ => (
                        if self.zh {
                            "正在准备视频组件…"
                        } else {
                            "Preparing video components…"
                        }
                        .into(),
                        None,
                    ),
                };
                ui.text(&label).text_sm();
                ui.progress(progress);
                if let Status::Failed(error) = state {
                    ui.row().w_fill().items_center().children(|ui| {
                        ui.text(if self.zh {
                            "请检查网络后重试"
                        } else {
                            "Check your connection and retry"
                        })
                        .muted()
                        .text_sm();
                        ui.spacer();
                        if ui
                            .button(if self.zh { "重试" } else { "Retry" })
                            .small()
                            .tooltip(&error)
                            .clicked()
                        {
                            self.manager.start();
                        }
                    });
                } else {
                    ui.text(if self.zh {
                        "仅首次使用需要下载，完成后自动打开工作室。"
                    } else {
                        "Downloaded once. Studio opens automatically when ready."
                    })
                    .muted()
                    .text_sm();
                }
            });
        ui.request_repaint_after(Duration::from_millis(150));
    }
}
