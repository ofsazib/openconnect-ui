//! One egui window on the Agent's own winit loop (task 011, ADR 0005): a winit `Window`, its
//! `egui_winit::State` (with the AccessKit adapter) and a wgpu (Metal) surface, device and egui
//! renderer. Made on demand with the running loop's `ActiveEventLoop` and dropped on close, so
//! no window, surface or device exists while no window is open. It knows nothing about what it
//! draws: the caller passes the frame's UI.
//!
//! The macOS appearance (task 042): [`EguiWindow::appearance`] reads the window's
//! `effectiveAppearance` through winit's `Window::theme`, and [`appearance_change`] maps
//! winit's `ThemeChanged` (sent when winit's key-value observer of `effectiveAppearance`
//! fires) to an [`Appearance`]; no `unsafe` and no `AppKit` call of its own.
//!
//! The adapter and device are requested with [`crate::ui::poll_ready_once`] (wgpu 30's native
//! futures are ready on first poll); a pending one fails the open, so the main thread never
//! waits on a future.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::ViewportId;
use ocui_core::theme::Appearance;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::{Window, WindowAttributes, WindowId};

use crate::ui::poll_ready_once;
use crate::ui::tray::UserEvent;

/// Why a window could not be opened (closed list; no OS message text).
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum WindowError {
    /// winit refused to create the window.
    #[error("cannot create the window")]
    Create,
    /// wgpu refused the window's surface.
    #[error("cannot create the drawing surface")]
    Surface,
    /// No GPU adapter or device was ready on first poll, or none fits the surface.
    #[error("gpu not ready")]
    GpuNotReady,
}

/// An open egui window. See the module docs.
pub struct EguiWindow {
    window: Arc<Window>,
    state: egui_winit::State,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    renderer: egui_wgpu::Renderer,
    shown: bool,
    repaint_at: Option<Instant>,
}

impl EguiWindow {
    /// Opens a hidden window with `attrs`, sets up egui, AccessKit and wgpu, and returns it; it
    /// is shown after its first frame.
    ///
    /// # Errors
    /// The [`WindowError`] of the step that failed.
    pub fn open(
        event_loop: &ActiveEventLoop,
        attrs: WindowAttributes,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, WindowError> {
        let window = Arc::new(
            event_loop
                .create_window(attrs.with_visible(false))
                .map_err(|_| WindowError::Create)?,
        );
        let ctx = egui::Context::default();
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a display scale factor fits an f32"
        )]
        let scale = window.scale_factor() as f32;
        let mut state =
            egui_winit::State::new(ctx, ViewportId::ROOT, event_loop, Some(scale), None, None);
        state.init_accesskit(event_loop, &window, proxy);

        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::METAL;
        let instance = wgpu::Instance::new(desc);
        let surface = instance
            .create_surface(Arc::clone(&window))
            .map_err(|_| WindowError::Surface)?;
        let adapter = poll_ready_once(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .and_then(Result::ok)
        .ok_or(WindowError::GpuNotReady)?;
        let (device, queue) = poll_ready_once(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("egui window"),
            ..Default::default()
        }))
        .and_then(Result::ok)
        .ok_or(WindowError::GpuNotReady)?;
        let formats = surface.get_capabilities(&adapter).formats;
        let format = egui_wgpu::preferred_framebuffer_format(&formats)
            .map_err(|_| WindowError::GpuNotReady)?;
        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            format,
            view_formats: vec![format],
            ..surface
                .get_default_config(&adapter, size.width.max(1), size.height.max(1))
                .ok_or(WindowError::GpuNotReady)?
        };
        surface.configure(&device, &config);
        let renderer =
            egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
        if let Ok(side) = usize::try_from(device.limits().max_texture_dimension_2d) {
            state.set_max_texture_side(side);
        }
        Ok(Self {
            window,
            state,
            device,
            queue,
            surface,
            config,
            renderer,
            shown: false,
            repaint_at: Some(Instant::now()),
        })
    }

    /// The window's id.
    #[must_use]
    pub fn id(&self) -> WindowId {
        self.window.id()
    }

    /// The window's egui context (the theme is installed and applied on it, task 042).
    #[must_use]
    pub fn egui_ctx(&self) -> &egui::Context {
        self.state.egui_ctx()
    }

    /// The window's macOS appearance now (`Window::theme`; `Light` when winit reports none).
    #[must_use]
    pub fn appearance(&self) -> Appearance {
        self.window.theme().map_or(Appearance::Light, appearance_of)
    }

    /// Sets the window title (the password prompt's, when it is reused for another Profile).
    pub fn set_title(&self, title: &str) {
        self.window.set_title(title);
    }

    /// Asks for a redraw.
    pub fn request_redraw(&self) {
        self.window.request_redraw();
    }

    /// Brings the window to the front and gives it focus.
    pub fn focus(&self) {
        crate::platform::activate_app();
        self.window.set_visible(true);
        self.window.focus_window();
    }

    /// The window's outer frame in points (its physical position and size over its own scale
    /// factor; task 043.01, the popover self-test); `None` when winit can't read the position.
    #[must_use]
    pub fn outer_frame(&self) -> Option<ocui_core::popover::Rect> {
        let pos = self.window.outer_position().ok()?;
        let size = self.window.outer_size();
        let scale = self.window.scale_factor();
        Some(ocui_core::popover::Rect {
            x: f64::from(pos.x) / scale,
            y: f64::from(pos.y) / scale,
            w: f64::from(size.width) / scale,
            h: f64::from(size.height) / scale,
        })
    }

    /// Moves the window's top-left corner to `at` (task 043: the popover's placement).
    pub fn set_outer_position(&self, at: winit::dpi::LogicalPosition<f64>) {
        self.window.set_outer_position(at);
    }

    /// Asks for a new inner size (task 043: the popover follows its content).
    pub fn request_inner_size(&self, size: winit::dpi::LogicalSize<f64>) {
        let _ = self.window.request_inner_size(size);
    }

    /// Feeds a window event to egui; a resize reconfigures the surface. Asks for a redraw when
    /// egui wants one.
    pub fn on_event(&mut self, event: &WindowEvent) {
        if let WindowEvent::Resized(size) = event
            && size.width > 0
            && size.height > 0
        {
            self.config.width = size.width;
            self.config.height = size.height;
            self.surface.configure(&self.device, &self.config);
        }
        if self.state.on_window_event(&self.window, event).repaint {
            self.window.request_redraw();
        }
    }

    /// Feeds an AccessKit event of this window to egui.
    pub fn on_accesskit(&mut self, event: &accesskit_winit::WindowEvent) {
        match event {
            accesskit_winit::WindowEvent::InitialTreeRequested => {
                self.state.egui_ctx().enable_accesskit();
                self.window.request_redraw();
            }
            accesskit_winit::WindowEvent::ActionRequested(request) => {
                self.state.on_accesskit_action_request(request.clone());
                self.window.request_redraw();
            }
            accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                self.state.egui_ctx().disable_accesskit();
            }
        }
    }

    /// When egui next wants a frame (`None`: only on input).
    #[must_use]
    pub const fn repaint_at(&self) -> Option<Instant> {
        self.repaint_at
    }

    /// Asks for a redraw when the repaint time has come.
    pub fn poll_repaint(&self, now: Instant) {
        if self.repaint_at.is_some_and(|at| at <= now) {
            self.window.request_redraw();
        }
    }

    /// Runs one egui frame with `run_ui` and presents it; the window is shown after the first.
    pub fn frame(&mut self, mut run_ui: impl FnMut(&mut egui::Ui)) {
        let input = self.state.take_egui_input(&self.window);
        let ctx = self.state.egui_ctx().clone();
        let mut full = ctx.run_ui(input, |ui| run_ui(ui));
        self.state
            .handle_platform_output(&self.window, std::mem::take(&mut full.platform_output));
        let delay = full
            .viewport_output
            .get(&ViewportId::ROOT)
            .map_or(Duration::MAX, |v| v.repaint_delay);
        self.repaint_at = Instant::now().checked_add(delay);
        let jobs = ctx.tessellate(std::mem::take(&mut full.shapes), full.pixels_per_point);
        self.paint(&jobs, &mut full.textures_delta, full.pixels_per_point);
        if !self.shown {
            self.shown = true;
            self.focus();
        }
    }

    fn paint(
        &mut self,
        jobs: &[egui::ClippedPrimitive],
        textures: &mut egui::TexturesDelta,
        pixels_per_point: f32,
    ) {
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [self.config.width, self.config.height],
            pixels_per_point,
        };
        for (id, deltas) in &textures.set {
            for delta in deltas {
                self.renderer
                    .update_texture(&self.device, &self.queue, *id, delta);
            }
        }
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let extra =
            self.renderer
                .update_buffers(&self.device, &self.queue, &mut encoder, jobs, &screen);
        let frame = match self.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Some(f),
            _ => {
                self.surface.configure(&self.device, &self.config);
                self.window.request_redraw();
                None
            }
        };
        if let Some(frame) = &frame {
            let view = frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            let color = self.state.egui_ctx().global_style().visuals.panel_fill;
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("settings"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(color.r()) / 255.0,
                            g: f64::from(color.g()) / 255.0,
                            b: f64::from(color.b()) / 255.0,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                ..Default::default()
            });
            self.renderer
                .render(&mut pass.forget_lifetime(), jobs, &screen);
        }
        self.queue
            .submit(extra.into_iter().chain([encoder.finish()]));
        if let Some(frame) = frame {
            self.window.pre_present_notify();
            self.queue.present(frame);
        }
        for id in &textures.free {
            self.renderer.free_texture(id);
        }
        textures.set.clear();
        textures.free.clear();
    }
}

/// The appearance of a winit theme (closed: two variants each).
const fn appearance_of(theme: winit::window::Theme) -> Appearance {
    match theme {
        winit::window::Theme::Light => Appearance::Light,
        winit::window::Theme::Dark => Appearance::Dark,
    }
}

/// The new appearance of a `ThemeChanged` event; `None` for every other event (task 042).
#[must_use]
pub const fn appearance_change(event: &WindowEvent) -> Option<Appearance> {
    match event {
        WindowEvent::ThemeChanged(theme) => Some(appearance_of(*theme)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use winit::window::Theme;

    use super::*;

    /// AC 5 (platform message): `ThemeChanged` maps to its appearance; other events to none.
    #[test]
    fn appearance_change_maps_theme_events() {
        assert_eq!(
            appearance_change(&WindowEvent::ThemeChanged(Theme::Dark)),
            Some(Appearance::Dark)
        );
        assert_eq!(
            appearance_change(&WindowEvent::ThemeChanged(Theme::Light)),
            Some(Appearance::Light)
        );
        for other in [
            WindowEvent::Focused(true),
            WindowEvent::CloseRequested,
            WindowEvent::RedrawRequested,
        ] {
            assert_eq!(appearance_change(&other), None, "{other:?}");
        }
    }
}
