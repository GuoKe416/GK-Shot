//! Image view transforms. Zooming never resamples the exported image or its annotations.
use cpui::Rect;

#[derive(Default)]
pub struct Viewport {
    pub scale: Option<f32>,
    pub pan: (f32,f32),
    pub drag: Option<(f32,f32)>,
}
impl Viewport {
    pub fn fit(&mut self) { self.scale=None;self.pan=(0.,0.); }
    pub fn layout(&mut self, area:Rect, image:(f32,f32))->((f32,f32),f32) {
        let k=self.scale.unwrap_or_else(||(area.w/image.0).min(area.h/image.1).min(2.)).max(0.005);
        for (pan,over) in [(&mut self.pan.0,(image.0*k-area.w).max(0.)/2.),(&mut self.pan.1,(image.1*k-area.h).max(0.)/2.)] {
            *pan=pan.clamp(-over,over);
        }
        ((area.x+(area.w-image.0*k)/2.+self.pan.0,area.y+(area.h-image.1*k)/2.+self.pan.1),k)
    }
    pub fn zoom(&mut self, area:Rect, image:(f32,f32), anchor:(f32,f32), factor:f32) {
        let (origin,k)=self.layout(area,image);
        let next=(k*factor).clamp(0.005,8.);
        self.scale=Some(next);
        self.pan=(anchor.0-(anchor.0-origin.0)*next/k-area.x-(area.w-image.0*next)/2.,
            anchor.1-(anchor.1-origin.1)*next/k-area.y-(area.h-image.1*next)/2.);
        self.layout(area,image);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn long_image_can_be_read_and_panned_without_changing_anchor() {
        let area=Rect::new(10.,90.,1000.,600.);let image=(1800.,18000.);
        let mut v=Viewport::default();let (origin,k)=v.layout(area,image);
        assert!((k-600./18000.).abs()<0.0001);
        let anchor=(500.,390.);let p=((anchor.0-origin.0)/k,(anchor.1-origin.1)/k);
        v.zoom(area,image,anchor,1./k);
        let (origin,k)=v.layout(area,image);assert_eq!(k,1.);
        assert!(((anchor.0-origin.0)/k-p.0).abs()<0.01);
        assert!(((anchor.1-origin.1)/k-p.1).abs()<0.01);
        v.pan.1=1e9;let (origin,_)=v.layout(area,image);assert_eq!(origin.1,area.y);
        v.pan.1=-1e9;let (origin,_)=v.layout(area,image);assert_eq!(origin.1+image.1,area.y+area.h);
        v.fit();assert_eq!(v.scale,None);assert_eq!(v.pan,(0.,0.));
    }
}
