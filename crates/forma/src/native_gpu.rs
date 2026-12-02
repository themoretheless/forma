//! Shared native GPU surface lifecycle for standalone and reusable hosts.
//! Surface retries and occlusion are reported to each host's event-loop policy.
use std::sync::Arc;
use winit::window::Window;
#[cfg(target_os = "macos")]
#[path = "metal_resize.rs"]
pub(crate) mod metal_resize;

/// Applies the resize policy to this window's Metal layer, for hosts that create their own surface.
#[cfg(target_os = "macos")]
pub fn configure_metal_layer(window: &Window) -> Result<(), String> {
    metal_resize::configure(window)
}

/// Show/hide this window's GPU layer when switching presentation paths.
/// Other platforms use the active surface directly.
pub fn set_visible(window: &Window, visible: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        metal_resize::set_visible(window, visible)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (window, visible);
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Presentation {
    Presented,
    ZeroSize,
    Occluded,
    Retry,
}

pub struct GpuWindow {
    surface: wgpu::Surface<'static>,
    renderer: crate::gpu::Renderer,
    config: wgpu::SurfaceConfiguration,
}
impl GpuWindow {
    pub async fn new(window: Arc<Window>) -> Result<Self, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(
            Box::new(window.clone()),
        ));
        let surface = instance
            .create_surface(window.clone())
            .map_err(|e| e.to_string())?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .map_err(|e| e.to_string())?;
        let size = window.inner_size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or("No GPU surface configuration")?;
        // Prefer encoded-color target, matching CPU compositing exactly.
        if let Some(format) = surface
            .get_capabilities(&adapter)
            .formats
            .into_iter()
            .find(|f| !f.is_srgb())
        {
            config.format = format;
        }
        config.present_mode = wgpu::PresentMode::Fifo;
        let renderer = crate::gpu::Renderer::new(&adapter, config.format).await?;
        surface.configure(&renderer.device, &config);
        #[cfg(target_os = "macos")]
        metal_resize::configure(&window)?;
        println!(
            "Renderer: GPU vector / {:?} ({}) / {}",
            adapter.get_info().backend,
            renderer.memory_architecture.as_str(),
            adapter.get_info().name
        );
        Ok(Self {
            surface,
            renderer,
            config,
        })
    }
    #[cfg(feature = "native-test-hooks")]
    pub(crate) fn inject_device_loss_for_testing(&self) {
        self.renderer
            .inject_device_loss_for_testing("injected NativeHost device loss (test hook)".into());
    }

    /// Service completion errors without acquiring a drawable or rendering.
    pub fn poll_idle(&self) -> Result<bool, String> {
        self.renderer.check_health()?;
        Ok(crate::gpu::device_queue_idle(&self.renderer.device))
    }

    /// Non-allocating snapshot of live GPU renderer resources.
    pub fn resource_stats(&self) -> crate::gpu::GpuResourceStats {
        self.renderer.resource_stats()
    }

    pub fn draw(
        &mut self,
        scene: &impl crate::display_list::RenderScene,
        window: &Window,
    ) -> Result<Presentation, String> {
        self.draw_with_underlay(scene, window, |_, _, _, _, _, _, _| Ok(false))
    }

    pub fn draw_with_underlay(
        &mut self,
        scene: &impl crate::display_list::RenderScene,
        window: &Window,
        underlay: impl FnOnce(
            &wgpu::Device,
            &wgpu::Queue,
            &wgpu::TextureView,
            wgpu::TextureFormat,
            u32,
            u32,
            f32,
        ) -> Result<bool, String>,
    ) -> Result<Presentation, String> {
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return Ok(Presentation::ZeroSize);
        }
        // Device loss can make acquisition return Timeout forever. Detect the
        // driver fault before touching the surface, allowing host CPU fallback.
        self.renderer.check_health()?;
        if self.config.width != size.width || self.config.height != size.height {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.renderer.device, &self.config);
        }
        let mut suboptimal = false;
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame) => frame,
            wgpu::CurrentSurfaceTexture::Suboptimal(frame) => {
                suboptimal = true;
                frame
            }
            wgpu::CurrentSurfaceTexture::Occluded => return Ok(Presentation::Occluded),
            wgpu::CurrentSurfaceTexture::Timeout => {
                return Ok(Presentation::Retry);
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.renderer.device, &self.config);
                return Ok(Presentation::Retry);
            }
            e => return Err(format!("GPU surface: {e:?}")),
        };
        // AppKit can resize while the next drawable is being acquired. Always
        // address the actual target, not an earlier Window::inner_size snapshot.
        let target_size = frame.texture.size();
        let scale = window.scale_factor() as f32;
        let view = frame.texture.create_view(&Default::default());
        let has_underlay = underlay(
            &self.renderer.device,
            &self.renderer.queue,
            &view,
            self.config.format,
            target_size.width,
            target_size.height,
            scale,
        )?;
        let viewport = crate::gpu::Viewport::new(target_size.width, target_size.height, scale);
        if has_underlay {
            self.renderer.draw_overlay(scene, &view, viewport)?;
        } else {
            self.renderer.draw(scene, &view, viewport, true, true)?;
        }
        window.pre_present_notify();
        self.renderer.queue.present(frame);
        if suboptimal {
            self.config.width = 0;
            window.request_redraw();
        }
        Ok(Presentation::Presented)
    }
}
