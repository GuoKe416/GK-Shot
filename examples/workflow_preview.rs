//! Deterministic renderer fixture; never opens windows, reads a profile or injects OS input.
#![allow(dead_code)]
#[path = "../src/capture.rs"] mod capture;
#[path = "../src/config.rs"] mod config;
#[path = "../src/clipboard.rs"] mod clipboard;
#[path = "../src/editor.rs"] mod editor;
#[path = "../src/http.rs"] mod http;
#[path = "../src/i18n.rs"] mod i18n;
#[path = "../src/input.rs"] mod input;
#[path = "../src/ocr.rs"] mod ocr;
#[path = "../src/overlay.rs"] mod overlay;
#[path = "../src/pin.rs"] mod pin;
#[path = "../src/shape.rs"] mod shape;
#[path = "../src/theme.rs"] mod theme;
#[path = "../src/translate.rs"] mod translate;
#[path = "../src/util.rs"] mod util;
#[path = "../src/shell.rs"] mod shell;
use cpui::{App, Color, Context, Frame, Offscreen, Rect, Ui};
use std::{path::Path, time::Instant};

struct PinFixture { pin:pin::PinWindow, removed:bool }
impl App for PinFixture {
    fn ui(&mut self,ui:&mut Ui<'_>) {
        if matches!(self.pin.ui(ui,config::Lang::Zh),Some(pin::PinCmd::Close)) {self.removed=true;}
    }
    fn paint(&mut self,_tag:u32,frame:&mut Frame<'_>,rect:Rect) {self.pin.paint(frame,rect);}
}
struct EditorFixture(editor::Editor);
impl App for EditorFixture {
    fn ui(&mut self,ui:&mut Ui<'_>) {
        ui.column().fill().p(12).gap(8).children(|ui| {
            self.0.toolbar_ui(ui,config::Lang::Zh);
            ui.custom_area(1,700.,260.);
        });
    }
    fn paint(&mut self,_tag:u32,frame:&mut Frame<'_>,rect:Rect) {self.0.paint(frame,(rect.x,rect.y),1.,rect);}
}
struct OverlayFixture(overlay::CaptureOverlay);
impl App for OverlayFixture {
    fn ui(&mut self,ui:&mut Ui<'_>) {
        let (w,h)=ui.window_size();let ov=&mut self.0;
        ui.stack().size(w,h).children(|ui| {
            ui.custom_area(1,w,h);
            ov.place_toolbar();let r=ov.toolbar_rect();
            let (_,response)=ui.column().absolute().left(r.x).top(r.y).w(r.w).p(6).gap(4).rounded(8).bg_surface().bordered().shadow_md().children_with_response(|ui| {
                ov.editor.as_mut().unwrap().toolbar_ui(ui,config::Lang::Zh);
            });
            ov.toolbar_bounds=Some(response.rect());
            let view=ov.editor_rect();let ed=ov.editor.as_mut().unwrap();
            ed.text_popup_ui(ui,config::Lang::Zh,(view.x,view.y),view.w/ed.width() as f32,view);
        });
    }
    fn paint(&mut self,_tag:u32,frame:&mut Frame<'_>,rect:Rect) {self.0.paint(frame,rect);}
}
fn pixels(target:&Offscreen)->image::RgbaImage {
    let s=target.snapshot();
    image::RgbaImage::from_fn(s.width,s.height,|x,y|{
        let p=s.pixels[(y*s.width+x)as usize];
        image::Rgba([(p>>16)as u8,(p>>8)as u8,p as u8,(p>>24)as u8])
    })
}
fn main()->Result<(),Box<dyn std::error::Error>> {
    let out=Path::new("target/workflow-validation");std::fs::create_dir_all(out)?;
    let cfg=config::AppConfig::default();
    let mut image=image::RgbaImage::from_pixel(680,260,image::Rgba([24,42,60,255]));
    shape::draw_text(&mut image,"GK-Shot · 扫描与图标测试",util::Pt::new(25.,40.),28.,Color::hex(0xE5F5FF));
    let pins=vec![
        pin::PinWindow::new_text(101,"GK-Shot  \n悬停后文字仍可完整阅读   \r\n".into(),(0,0),1.25,&cfg),
        pin::PinWindow::new_image(102,image.clone(),(0,0),1.25,&cfg),
        pin::PinWindow::new_color(103,Color::hex(0x65D5B0),(0,0),1.25,&cfg),
    ];
    for pin in pins {
        let mut app=PinFixture{pin,removed:false};
        let mut target=Offscreen::new_transparent(800.,500.,1.25)?;
        let mut ctx=Context::new(theme::app_theme());
        for _ in 0..3 {ctx.frame(&mut target,&mut app);}
        let normal=pixels(&target);
        ctx.input.pointer=Some((20.,50.));
        for _ in 0..3 {ctx.frame(&mut target,&mut app);}
        let hover=pixels(&target);
        let w=((app.pin.size.0.max(80.)+28.)*1.25).ceil()as u32;
        let h=((app.pin.size.1+32.)*1.25).ceil()as u32;
        let content=image::imageops::crop_imm(&normal,0,40,w,h-40).to_image();
        let hovered_content=image::imageops::crop_imm(&hover,0,40,w,h-40).to_image();
        assert_eq!(content,hovered_content,"Hover must never cover or change pinned content");
        image::imageops::crop_imm(&hover,0,0,w,h).to_image().save(out.join(format!("pin-{}-hover.png",app.pin.id)))?;
        // The last icon is outside the content's upper-right corner.
        ctx.input.pointer=Some((app.pin.size.0.max(80.)+16.,16.));
        ctx.frame(&mut target,&mut app);
        ctx.input.pressed=true;ctx.input.down=true;
        ctx.frame(&mut target,&mut app);
        ctx.input.released=true;ctx.input.down=false;
        ctx.frame(&mut target,&mut app);
        assert!(app.removed,"Remove pin icon must respond for pin {}",app.pin.id);
    }
    let mut editor=editor::Editor::new(image);
    editor.scanning=Some(Instant::now());editor.scan_label="正在识别…".into();
    let mut target=Offscreen::new(740.,470.,1.25)?;
    let mut ctx=Context::new(theme::app_theme());
    let mut app=EditorFixture(editor);
    ctx.frame(&mut target,&mut app);ctx.frame(&mut target,&mut app);
    pixels(&target).save(out.join("capture-toolbar.png"))?;
    let mut screenshot=image::RgbaImage::from_pixel(1000,700,image::Rgba([229,235,245,255]));
    for y in 100..530 {for x in 120..820 {screenshot.put_pixel(x,y,image::Rgba([255,255,255,255]));}}
    shape::draw_text(&mut screenshot,"GK-Shot 截图工作区",util::Pt::new(160.,140.),32.,Color::hex(0x182338));
    shape::draw_text(&mut screenshot,"拖动选区调整位置，拖动边框调整大小",util::Pt::new(160.,205.),24.,Color::hex(0x62738C));
    let mut overlay=overlay::CaptureOverlay::new(overlay::OverlayMode::Screenshot,screenshot,(0,0),1000,700,1.25);
    overlay.handle_input(&input::UiInput {pointer:Some((96.,80.)),pressed:true,down:true,..Default::default()});
    overlay.handle_input(&input::UiInput {pointer:Some((656.,424.)),released:true,..Default::default()});
    let mut app=OverlayFixture(overlay);let mut target=Offscreen::new(800.,560.,1.25)?;let mut ctx=Context::new(theme::app_theme());
    for _ in 0..3 {ctx.frame(&mut target,&mut app);}
    assert!(app.0.toolbar_bounds.unwrap().h<=50.,"Default toolbar must stay compact: {:?}",app.0.toolbar_bounds);
    pixels(&target).save(out.join("compact-selection.png"))?;
    app.0.editor.as_mut().unwrap().tool=editor::Tool::Text;
    app.0.handle_input(&input::UiInput {pointer:Some((160.,235.)),pressed:true,down:true,..Default::default()});
    app.0.editor.as_mut().unwrap().text_edit.as_mut().unwrap().text="在选区内输入文字".into();
    for _ in 0..3 {ctx.frame(&mut target,&mut app);}
    pixels(&target).save(out.join("inline-text.png"))?;
    println!("PASS image/text/color hover leaves content unchanged; all external remove icons respond");
    println!("Screenshots: {}",out.display());
    Ok(())
}
