//! Shared native confirmation UI; run in a helper process before either app's event loop.
use cpui::{App, AppControl, Color, IconName, Key, Options, Ui};
use std::sync::{Arc, atomic::{AtomicBool,Ordering}};

pub fn theme() -> cpui::Theme {
    let mut t=cpui::Theme::light();
    t.background=Color::hex(0xF7F9FD); t.surface=Color::hex(0xFFFFFF);
    t.foreground=Color::hex(0x1C263D);t.muted_foreground=Color::hex(0x738097);
    t.border=Color::hex(0xE4EAF4);t.accent=Color::hex(0x2F6BFF);
    t.radius=10.;t.radius_lg=16.;t.motion=0.16;t
}
fn tr(zh:bool,cn:&'static str,en:&'static str)->&'static str {if zh {cn} else {en}}

pub fn content(ui:&mut Ui<'_>, zh:bool) -> Option<bool> {
    let mut answer=None;
    let spec=gk_media_runtime::manifest();
    let download=spec.archive_bytes as f64/1048576.;
    let installed=spec.files.iter().map(|f|f.bytes).sum::<u64>() as f64/1048576.;
    ui.column().fill().bg_surface().bordered().children(|ui| {
        ui.row().w_fill().px(24).py(12).items_center().drag_window().children(|ui| {
            ui.text("GK-Shot").font_semibold().text_size(12.);
            ui.text("/  Video Studio").muted().text_size(11.);
            ui.spacer();
            if ui.button("").icon(IconName::Close).icon_only().small().ghost().tooltip(tr(zh,"暂不下载","Not now")).clicked() {answer=Some(false);}
        });
        ui.column().w_fill().px(28).gap(16).children(|ui| {
            ui.row().w_fill().gap(14).items_center().children(|ui| {
                ui.column().size(52.,52.).rounded(16).bg(Color::hex(0xECF2FF)).items_center().justify_center().children(|ui| {
                    ui.icon(IconName::Video).size(26.).text_color(Color::hex(0x2F6BFF));
                });
                ui.column().gap(5).children(|ui| {
                    ui.text(tr(zh,"启用视频工作室","Enable Video Studio")).font_semibold().text_size(23.);
                    ui.text(tr(zh,"下载一次，即可开始录制与剪辑","One download to start recording and editing")).muted().text_size(12.);
                });
            });
            ui.text(tr(zh,"录屏、视频导出与滤镜处理需要 FFmpeg 视频组件。","Recording, video export and filters require FFmpeg components.")).text_size(12.);
            ui.grid_cols(2).w_fill().gap(12).children(|ui| {
                for (label,value) in [(tr(zh,"下载大小","Download"),format!("{download:.1} MiB")),(tr(zh,"安装后占用","Disk space"),format!("{installed:.1} MiB"))] {
                    ui.column().w_fill().p(15).gap(5).rounded(12).bg(Color::hex(0xF5F7FC)).children(|ui| {
                        ui.text(label).muted().text_size(11.);ui.text(value).font_semibold().text_size(22.);
                    });
                }
            });
            ui.column().w_fill().p(14).gap(10).rounded(10).bordered().children(|ui| {
                for (icon,text) in [
                    (IconName::Globe,tr(zh,"优先使用 npmmirror 国内镜像，GitHub 备用","npmmirror first, GitHub as fallback")),
                    (IconName::Download,tr(zh,"支持断点续传，下载进度将在窗口底部显示","Resumable download with progress in the main window")),
                    (IconName::Check,tr(zh,"稍后可再次下载，截图与识字始终可用","You can download later. Capture and OCR stay available")),
                ] {
                    ui.row().w_fill().gap(9).items_center().children(|ui| {
                        ui.icon(icon).size(15.).text_color(Color::hex(0x738097));ui.text(text).muted().text_size(11.);
                    });
                }
            });
        });
        ui.spacer();
        ui.row().w_fill().px(28).py(20).gap(10).items_center().children(|ui| {
            ui.text(tr(zh,"按需下载 · 自动校验","On demand · Verified")).muted().text_size(10.);
            ui.spacer();
            if ui.button(tr(zh,"暂不下载","Not now")).outline().clicked() {answer=Some(false);}
            if ui.button(tr(zh,"下载并继续","Download & continue")).icon(IconName::Download).primary().clicked() {answer=Some(true);}
        });
    });
    if ui.key_pressed(Key::Escape) {answer=Some(false);}
    answer
}
struct Prompt {zh:bool,approved:Arc<AtomicBool>}
impl App for Prompt {
    fn ui(&mut self,ui:&mut Ui<'_>) {
        if let Some(answer)=content(ui,self.zh) {self.approved.store(answer,Ordering::Release);ui.quit();}
    }
    fn update(&mut self,app:&mut AppControl<'_>) {if app.windows().is_empty() {app.quit();}}
}
pub fn run(zh:bool)->bool {
    let approved=Arc::new(AtomicBool::new(false));
    let result=cpui::run(Options::new("GK-Shot · Video Studio").app_id("com.gk-shot.video-confirm")
        .size(560.,426.).decorations(false).resizable(false).theme(theme()),Prompt{zh,approved:approved.clone()});
    result.is_ok() && approved.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmation_fits_both_languages_and_escape_declines() {
        struct Preview {zh:bool,answer:Option<bool>}
        impl App for Preview {fn ui(&mut self,ui:&mut Ui<'_>) {if let Some(answer)=content(ui,self.zh) {self.answer=Some(answer);}}}
        for (zh,name) in [(true,"zh"),(false,"en")] {
            let mut app=Preview {zh,answer:None};let mut ctx=cpui::Context::new(theme());let mut target=cpui::Offscreen::new(560.,426.,1.25).unwrap();
            for _ in 0..3 {ctx.frame(&mut target,&mut app);}
            let s=target.snapshot();
            let img=image::RgbaImage::from_fn(s.width,s.height,|x,y| {let p=s.pixels[(y*s.width+x) as usize];image::Rgba([(p>>16) as u8,(p>>8) as u8,p as u8,(p>>24) as u8])});
            std::fs::create_dir_all("target/capture-ui-validation").unwrap();
            img.save(format!("target/capture-ui-validation/video-confirm-{name}.png")).unwrap();
            ctx.input.keys.push(Key::Escape);ctx.frame(&mut target,&mut app);
            assert_eq!(app.answer,Some(false));
        }
    }
}
