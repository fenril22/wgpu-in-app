use crate::examples::*;
use app_surface::{AppSurface, SurfaceFrame};

struct OffscreenState {
    texture: wgpu::Texture,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
}

pub struct WgpuCanvas {
    pub app_surface: AppSurface,
    example: Box<dyn Example>,
    default_format: wgpu::TextureFormat,
    offscreen: bool,
    offscreen_state: Option<OffscreenState>,
    /// Raw IOSurface pointer set from Swift. When set, offscreen texture is backed by this IOSurface.
    iosurface_ptr: *mut std::ffi::c_void,
    /// Dimensions of the IOSurface (set alongside iosurface_ptr)
    iosurface_width: u32,
    iosurface_height: u32,
    /// Saved surface dimensions before entering offscreen mode, for restoring on exit
    saved_surface_width: u32,
    saved_surface_height: u32,
    /// Saved surface format before entering offscreen mode
    saved_surface_format: wgpu::TextureFormat,
    /// Current example index, needed for re-creating example on offscreen mode change
    current_example_index: i32,
}

// Safety: WgpuCanvas is only accessed from the main thread via FFI
unsafe impl Send for WgpuCanvas {}
unsafe impl Sync for WgpuCanvas {}

#[allow(dead_code)]
impl WgpuCanvas {
    pub fn new(app_surface: AppSurface, idx: i32) -> Self {
        let example = Box::new(Empty::new(&app_surface));
        let default_format = app_surface.config.format;

        let mut instance = WgpuCanvas {
            app_surface,
            example,
            default_format,
            offscreen: false,
            offscreen_state: None,
            iosurface_ptr: std::ptr::null_mut(),
            iosurface_width: 0,
            iosurface_height: 0,
            saved_surface_width: 0,
            saved_surface_height: 0,
            saved_surface_format: default_format,
            current_example_index: idx,
        };
        instance.change_example(idx);

        if let Some(callback) = instance.app_surface.callback_to_app {
            callback(0);
        }
        instance
    }

    pub fn set_offscreen_mode(&mut self, offscreen: bool) {
        if self.offscreen == offscreen {
            return;
        }
        self.offscreen = offscreen;

        if offscreen {
            // Save original surface size and format
            self.saved_surface_width = self.app_surface.config.width;
            self.saved_surface_height = self.app_surface.config.height;
            self.saved_surface_format = self.app_surface.config.format;
            // Create offscreen texture
            self.ensure_offscreen_state();

            // If offscreen format differs from current config format (e.g. HDR example uses
            // Rgba16Float but IOSurface is Bgra8Unorm), we must re-create the example with
            // the offscreen format so its pipeline matches.
            if let Some(ref state) = self.offscreen_state {
                let need_resize = state.width != self.saved_surface_width
                    || state.height != self.saved_surface_height;
                // Compare ignoring sRGB suffix: Bgra8Unorm vs Bgra8UnormSrgb
                // are the same underlying format, no pipeline re-creation needed.
                let need_format_change = state.format.remove_srgb_suffix()
                    != self.saved_surface_format.remove_srgb_suffix();

                if need_format_change {
                    self.app_surface.ctx.config.width = state.width;
                    self.app_surface.ctx.config.height = state.height;
                    self.app_surface.ctx.update_config_format(state.format);
                    self.example = Self::create_a_example_with_format(
                        &mut self.app_surface,
                        self.current_example_index,
                        Some(state.format),
                    );
                } else if need_resize {
                    self.app_surface.ctx.config.width = state.width;
                    self.app_surface.ctx.config.height = state.height;
                    self.example.resize(&self.app_surface);
                }
            }
        } else {
            self.offscreen_state = None;
            // Restore original surface size
            if self.saved_surface_width > 0 && self.saved_surface_height > 0 {
                self.app_surface.ctx.config.width = self.saved_surface_width;
                self.app_surface.ctx.config.height = self.saved_surface_height;
            }
            // Restore original format and re-create example if format changed
            if self.app_surface.config.format.remove_srgb_suffix()
                != self.saved_surface_format.remove_srgb_suffix()
            {
                self.app_surface.ctx.update_config_format(self.saved_surface_format);
                self.example = Self::create_a_example(
                    &mut self.app_surface,
                    self.current_example_index,
                );
            }
            self.app_surface.surface.configure(
                &self.app_surface.device,
                &self.app_surface.config,
            );
            // Resize example back to surface dimensions
            self.example.resize(&self.app_surface);
        }
    }

    /// Set an IOSurface pointer for zero-copy offscreen rendering.
    /// The IOSurface must remain valid while offscreen mode is active.
    /// Pass null to clear.
    pub fn set_offscreen_iosurface(&mut self, ptr: *mut std::ffi::c_void, width: u32, height: u32) {
        if self.iosurface_ptr != ptr || self.iosurface_width != width || self.iosurface_height != height {
            self.offscreen_state = None;
        }
        self.iosurface_ptr = ptr;
        self.iosurface_width = width;
        self.iosurface_height = height;
    }

    pub fn enter_frame(&mut self) {
        if self.offscreen {
            self.enter_frame_offscreen();
        } else {
            self.enter_frame_surface();
        }
    }

    fn enter_frame_surface(&mut self) {
        let view_format = self.example.view_format();
        let (frame, view) = self.app_surface.get_current_frame_view(view_format);
        self.example.render(&self.app_surface, &view);
        frame.present();
    }

    fn enter_frame_offscreen(&mut self) {
        self.ensure_offscreen_state();

        let view_format = self.example.view_format();
        let os = self.offscreen_state.as_ref().unwrap();
        // Use config.format for the view (matches pipeline target format).
        // Don't add sRGB suffix — offscreen textures use the format as-is.
        let format = view_format.unwrap_or(self.app_surface.config.format);
        let view = os.texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("offscreen view"),
            format: Some(format),
            ..Default::default()
        });

        self.example.render(&self.app_surface, &view);

        // Submit to ensure GPU work completes (important for IOSurface sharing)
        self.app_surface.queue.submit(std::iter::empty());
    }

    fn ensure_offscreen_state(&mut self) {
        if !self.iosurface_ptr.is_null() {
            self.ensure_offscreen_state_iosurface();
        } else {
            self.ensure_offscreen_state_default();
        }
    }

    /// Create offscreen texture backed by IOSurface (zero-copy path)
    #[cfg(target_vendor = "apple")]
    fn ensure_offscreen_state_iosurface(&mut self) {
        let w = self.iosurface_width;
        let h = self.iosurface_height;
        let format = wgpu::TextureFormat::Bgra8Unorm;

        if let Some(ref state) = self.offscreen_state {
            if state.width == w && state.height == h && state.format == format {
                return;
            }
        }

        match self.create_iosurface_backed_texture(w, h, format) {
            Some(texture) => {
                println!("Created IOSurface-backed offscreen texture: {}x{}", w, h);
                self.offscreen_state = Some(OffscreenState { texture, width: w, height: h, format });
            }
            None => {
                println!("Failed to create IOSurface-backed texture, falling back to default");
                self.ensure_offscreen_state_default();
            }
        }
    }

    #[cfg(not(target_vendor = "apple"))]
    fn ensure_offscreen_state_iosurface(&mut self) {
        self.ensure_offscreen_state_default();
    }

    /// Create a wgpu texture backed by the IOSurface using Metal HAL
    #[cfg(target_vendor = "apple")]
    fn create_iosurface_backed_texture(&self, w: u32, h: u32, format: wgpu::TextureFormat) -> Option<wgpu::Texture> {
        use metal::foreign_types::ForeignType;
        use objc::*;

        let iosurface = self.iosurface_ptr;
        if iosurface.is_null() {
            return None;
        }

        let device = &self.app_surface.device;

        unsafe {
            let hal_device_guard = device.as_hal::<wgpu::hal::api::Metal>()?;
            let raw_device: &metal::DeviceRef = hal_device_guard.raw_device();

            // Create MTLTextureDescriptor via the metal crate
            let descriptor = metal::TextureDescriptor::new();
            descriptor.set_texture_type(metal::MTLTextureType::D2);
            descriptor.set_pixel_format(metal::MTLPixelFormat::BGRA8Unorm);
            descriptor.set_width(w as u64);
            descriptor.set_height(h as u64);
            descriptor.set_storage_mode(metal::MTLStorageMode::Shared);
            descriptor.set_usage(metal::MTLTextureUsage::RenderTarget | metal::MTLTextureUsage::ShaderRead);

            // Create texture from IOSurface via objc msg_send
            // Metal API: -[MTLDevice newTextureWithDescriptor:iosurface:plane:]
            let mtl_texture_ptr: *mut metal::MTLTexture = msg_send![raw_device,
                newTextureWithDescriptor: descriptor.as_ptr()
                iosurface: iosurface
                plane: 0u64
            ];

            if mtl_texture_ptr.is_null() {
                println!("Failed to create MTLTexture from IOSurface");
                return None;
            }

            // Wrap into metal crate's Texture (takes ownership of the +1 retain from new*)
            let metal_texture = metal::Texture::from_ptr(mtl_texture_ptr);

            // Create wgpu-hal Metal texture struct
            let hal_texture = wgpu::hal::metal::Device::texture_from_raw(
                metal_texture,
                format,
                metal::MTLTextureType::D2,
                1, // array_layers
                1, // mip_levels
                wgpu::hal::CopyExtent { width: w, height: h, depth: 1 },
            );

            // Wrap into high-level wgpu texture
            let desc = wgpu::TextureDescriptor {
                label: Some("iosurface_offscreen"),
                size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[format, format.add_srgb_suffix()],
            };

            let texture = device.create_texture_from_hal::<wgpu::hal::api::Metal>(hal_texture, &desc);
            Some(texture)
        }
    }

    #[cfg(not(target_vendor = "apple"))]
    fn create_iosurface_backed_texture(&self, _w: u32, _h: u32, _format: wgpu::TextureFormat) -> Option<wgpu::Texture> {
        None
    }

    /// Create a regular offscreen texture (fallback, not IOSurface-backed)
    fn ensure_offscreen_state_default(&mut self) {
        let w = self.app_surface.config.width;
        let h = self.app_surface.config.height;
        let format = self.app_surface.config.format;

        if let Some(ref state) = self.offscreen_state {
            if state.width == w && state.height == h && state.format == format {
                return;
            }
        }

        let texture = self.app_surface.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen_texture"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &if format.is_srgb() {
                vec![format, format.remove_srgb_suffix()]
            } else {
                vec![format.add_srgb_suffix(), format]
            },
        });

        self.offscreen_state = Some(OffscreenState { texture, width: w, height: h, format });
    }

    pub fn resize(&mut self) {
        self.app_surface.resize_surface();
        self.example.resize(&self.app_surface);
    }

    pub fn change_example(&mut self, index: i32) {
        self.current_example_index = index;
        self.app_surface.ctx.update_config_format(self.default_format);
        self.example = Self::create_a_example(&mut self.app_surface, index);
        self.offscreen_state = None;
    }

    fn create_a_example(app_surface: &mut AppSurface, index: i32) -> Box<dyn Example> {
        Self::create_a_example_with_format(app_surface, index, None)
    }

    fn create_a_example_with_format(
        app_surface: &mut AppSurface,
        index: i32,
        format_override: Option<wgpu::TextureFormat>,
    ) -> Box<dyn Example> {
        if index == 0 {
            Box::new(Boids::new(app_surface))
        } else if index == 1 {
            Box::new(MSAALine::new(app_surface))
        } else if index == 2 {
            Box::new(Cube::new(app_surface))
        } else if index == 3 {
            Box::new(Water::new(app_surface))
        } else if index == 4 {
            Box::new(Shadow::new(app_surface))
        } else {
            Box::new(HDRImageView::new_with_format(app_surface, format_override))
        }
    }
}
