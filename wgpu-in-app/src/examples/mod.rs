use app_surface::{AppSurface, SurfaceFrame};

#[allow(dead_code)]
pub trait Example {
    fn resize(&mut self, _app_surface: &AppSurface) {}
    /// view_format: None uses default. msaa_line returns Some(format)
    fn view_format(&self) -> Option<wgpu::TextureFormat> { None }
    /// Render to an externally-provided view. Frame lifecycle managed by WgpuCanvas.
    fn render(&mut self, app_surface: &AppSurface, view: &wgpu::TextureView);
    /// Backward compat (desktop etc.)
    fn enter_frame(&mut self, app_surface: &AppSurface) {
        let (frame, view) = app_surface.get_current_frame_view(self.view_format());
        self.render(app_surface, &view);
        frame.present();
    }
}

pub struct Empty;
impl Empty {
    pub fn new(_app_surface: &AppSurface) -> Self {
        Empty {}
    }
}
impl Example for Empty {
    fn render(&mut self, _app_surface: &AppSurface, _view: &wgpu::TextureView) {}
}

mod boids;
pub use boids::Boids;

mod msaa_line;
pub use msaa_line::MSAALine;

mod cube;
pub use cube::Cube;

mod point_gen;
mod water;
pub use water::Water;

mod shadow;
pub use shadow::Shadow;

mod hdr_image_view;
pub use hdr_image_view::HDRImageView;
