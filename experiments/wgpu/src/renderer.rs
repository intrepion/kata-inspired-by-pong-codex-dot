use pong_core::{Game, State};
use std::sync::Arc;
use wgpu::util::DeviceExt;
use winit::window::Window;
fn status_code(game: &Game) -> f32 {
    match game.state {
        State::Playing => 0.,
        State::Ready => 1.,
        State::Paused => 2.,
        State::Over if game.scores[0] > game.scores[1] => 3.,
        State::Over if game.scores[1] > game.scores[0] => 4.,
        State::Over => 5.,
    }
}
pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    bind: wgpu::BindGroup,
}
// Rust debug strings are not JSON for all control characters.
fn json_string(value: &str) -> String {
    use std::fmt::Write;
    let mut quoted = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\0'..='\u{001f}' => write!(quoted, "\\u{:04x}", u32::from(c)).unwrap(),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}
impl Renderer {
    pub async fn new(window: Arc<Window>, benchmarking: bool) -> Self {
        let size = window.inner_size();
        #[cfg(not(target_os = "linux"))]
        let descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        #[cfg(target_os = "windows")]
        let descriptor = {
            // Use one Windows backend; never silently fall back.
            let mut descriptor = descriptor;
            descriptor.backends = wgpu::Backends::DX12;
            descriptor
        };
        #[cfg(target_os = "linux")]
        let descriptor = {
            if cfg!(feature = "linux-opengl-probe") {
                let mut descriptor = wgpu::InstanceDescriptor::new_with_display_handle(Box::new(window.clone()));
                descriptor.backends = wgpu::Backends::GL;
                descriptor
            } else {
                let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
                descriptor.backends = wgpu::Backends::VULKAN;
                descriptor
            }
        };
        let instance = wgpu::Instance::new(descriptor);
        let surface = instance.create_surface(window).unwrap();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..Default::default()
            })
            .await
            .unwrap();
        #[cfg(target_os = "linux")]
        {
            let info = adapter.get_info();
            assert_eq!(
                info.backend,
                if cfg!(feature = "linux-opengl-probe") { wgpu::Backend::Gl } else { wgpu::Backend::Vulkan },
            );
            if std::env::var("PONG_WGPU_REPORT_BACKEND").as_deref() == Ok("1") {
                eprintln!(
                    "PONG_WGPU_LINUX_ADAPTER backend={:?} device_type={:?} name={} driver={} driver_info={}",
                    info.backend,
                    info.device_type,
                    json_string(&info.name),
                    json_string(&info.driver),
                    json_string(&info.driver_info),
                );
            }
        }
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .unwrap();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .unwrap();
        // Ask the surface capability API; never assume presentation textures can be read.
        #[cfg(target_os = "windows")]
        let capture_format_supported = true;
        #[cfg(not(target_os = "windows"))]
        let capture_format = config.format;
        #[cfg(all(target_os = "linux", test, not(feature = "linux-opengl-probe")))]
        let capture_format = private_surface_contract::capture_format(capture_format);
        #[cfg(not(target_os = "windows"))]
        let capture_format_supported = matches!(
            capture_format,
            wgpu::TextureFormat::Bgra8Unorm
                | wgpu::TextureFormat::Bgra8UnormSrgb
                | wgpu::TextureFormat::Rgba8Unorm
                | wgpu::TextureFormat::Rgba8UnormSrgb
        );
        if capture_format_supported && surface
            .get_capabilities(&adapter)
            .usages
            .contains(wgpu::TextureUsages::COPY_SRC)
        {
            config.usage |= wgpu::TextureUsages::COPY_SRC;
        }
        surface.configure(&device, &config);
        if benchmarking {
            let info = adapter.get_info();
            println!(
                "PONG_BENCHMARK_BACKEND {{\"schema\":1,\"name\":{},\"vendor\":{},\"device\":{},\"device_type\":\"{:?}\",\"backend\":\"{:?}\",\"driver\":{},\"driver_info\":{},\"configured_present_mode\":\"{:?}\"}}",
                json_string(&info.name),
                info.vendor,
                info.device,
                info.device_type,
                info.backend,
                json_string(&info.driver),
                json_string(&info.driver_info),
                config.present_mode,
            );
        } else if std::env::var("PONG_WGPU_REPORT_BACKEND").as_deref() == Ok("1") {
            let info = adapter.get_info();
            eprintln!(
                "PONG_WGPU_DIAGNOSTIC backend={:?} device_type={:?} configured_present_mode={:?} format={:?}",
                info.backend, info.device_type, config.present_mode, config.format,
            );
        }
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("court state"),
            contents: bytemuck::cast_slice(&[0.0f32; 12]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("analytic court"),
            source: wgpu::ShaderSource::Wgsl(include_str!("court.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&pl),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(config.format.into())],
                compilation_options: Default::default(),
            }),
            multiview_mask: None,
            cache: None,
        });
        Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            uniform,
            bind,
        }
    }
    pub fn resize(&mut self, w: u32, h: u32) -> Result<(), String> {
        if w > 0 && h > 0 {
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(&self.device, &self.config);
        }
        Ok(())
    }
    pub fn dimensions(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }
    /// True only when a surface frame was submitted and present requested.
    pub fn render(&mut self, g: &Game, capture: Option<&std::path::Path>) -> Result<bool, String> {
        let fallback = capture.is_some() && !self.config.usage.contains(wgpu::TextureUsages::COPY_SRC);
        if fallback && !cfg!(all(target_os = "linux", feature = "linux-opengl-probe")) {
            #[cfg(target_os = "windows")]
            let message = "Surface does not support app-owned COPY_SRC capture";
            #[cfg(not(target_os = "windows"))]
            let message = "Surface does not support app-owned RGBA8/BGRA8 COPY_SRC capture";
            return Err(message.into());
        }
        let data = [
            g.player,
            g.cpu,
            g.ball.x,
            g.ball.y,
            self.config.width as f32,
            self.config.height as f32,
            g.scores[0] as f32,
            g.scores[1] as f32,
            status_code(g),
            0.,
            0.,
            0.,
        ];
        self.queue
            .write_buffer(&self.uniform, 0, bytemuck::cast_slice(&data));
        let acquire_frame = || self.surface.get_current_texture();
        #[cfg(all(target_os = "linux", test, not(feature = "linux-opengl-probe")))]
        let acquire_frame = || private_surface_contract::acquire_frame(acquire_frame);
        // fatal-coverage-fixture:start
        #[cfg(raw_wgpu_fatal_probe)]
        let acquire_frame = || {
            if std::env::var("PONG_WGPU_PRIVATE_FATAL_PROBE").as_deref() == Ok("1") {
                wgpu::CurrentSurfaceTexture::Validation
            } else {
                acquire_frame()
            }
        };
        // fatal-coverage-fixture:end
        let frame = match acquire_frame() {
            wgpu::CurrentSurfaceTexture::Success(f)
            | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            wgpu::CurrentSurfaceTexture::Lost | wgpu::CurrentSurfaceTexture::Outdated => {
                self.surface.configure(&self.device, &self.config);
                return if capture.is_some() {
                    Err("Capture target temporarily unavailable".into())
                } else {
                    Ok(false)
                };
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return if capture.is_some() {
                    Err("Capture target temporarily unavailable".into())
                } else {
                    Ok(false)
                }
            }
            wgpu::CurrentSurfaceTexture::Validation => {
                return Err("Surface validation failed".into())
            }
        };
        let drawable = frame.texture.create_view(&Default::default());
        let owned = fallback.then(|| self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("private GL capture intermediate"),
            size: wgpu::Extent3d { width: self.config.width, height: self.config.height, depth_or_array_layers: 1 },
            mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: self.config.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        }));
        let owned_view = owned.as_ref().map(|t| t.create_view(&Default::default()));
        let view = owned_view.as_ref().unwrap_or(&drawable);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        if let Some(view) = owned_view.as_ref() {
            wgpu::util::TextureBlitter::new(&self.device, self.config.format)
                .copy(&self.device, &mut encoder, view, &drawable);
        }
        let readback = if capture.is_some() {
            let format = self.config.format;
            #[cfg(all(target_os = "linux", test, not(feature = "linux-opengl-probe")))]
            let format = private_surface_contract::capture_format(format);
            match format {
                wgpu::TextureFormat::Rgba8Unorm
                | wgpu::TextureFormat::Rgba8UnormSrgb
                | wgpu::TextureFormat::Bgra8Unorm
                | wgpu::TextureFormat::Bgra8UnormSrgb => {}
                other => return Err(format!("Capture pixel format unsupported: {other:?}")),
            }
            #[cfg(all(target_os = "linux", test, not(feature = "linux-opengl-probe")))]
            private_surface_contract::assert_real_capture_format();
            let stride = (self.config.width * 4).div_ceil(256) * 256;
            let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("app capture readback"),
                size: u64::from(stride) * u64::from(self.config.height),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: owned.as_ref().unwrap_or(&frame.texture),
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(stride),
                        rows_per_image: Some(self.config.height),
                    },
                },
                wgpu::Extent3d {
                    width: self.config.width,
                    height: self.config.height,
                    depth_or_array_layers: 1,
                },
            );
            Some((buffer, stride))
        } else {
            None
        };
        self.queue.submit([encoder.finish()]);
        if let (Some(path), Some((buffer, stride))) = (capture, readback) {
            let (tx, rx) = std::sync::mpsc::channel();
            buffer.map_async(wgpu::MapMode::Read, .., move |result| {
                let _ = tx.send(result);
            });
            let polled = self.device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(std::time::Duration::from_secs(5)),
            });
            #[cfg(all(target_os = "linux", test, not(feature = "linux-opengl-probe")))]
            let polled = private_surface_contract::poll_result(polled);
            polled.map_err(|e| e.to_string())?;
            let received = rx.recv_timeout(std::time::Duration::from_secs(1));
            #[cfg(all(target_os = "linux", test, not(feature = "linux-opengl-probe")))]
            let received = private_surface_contract::callback_result(received);
            received.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
            let bytes = buffer.get_mapped_range(..).map_err(|e| e.to_string())?;
            let bgra = matches!(
                self.config.format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            );
            let mut rgb =
                Vec::with_capacity(self.config.width as usize * self.config.height as usize);
            for row in bytes
                .chunks(stride as usize)
                .take(self.config.height as usize)
            {
                for c in row[..self.config.width as usize * 4].as_chunks::<4>().0 {
                    let (r, b) = if bgra { (c[2], c[0]) } else { (c[0], c[2]) };
                    rgb.push((u32::from(r) << 16) | (u32::from(c[1]) << 8) | u32::from(b));
                }
            }
            pong_scenario::Demo::save_rgb(path, &rgb, self.config.width, self.config.height);
            drop(bytes);
            buffer.unmap();
        }
        self.queue.present(frame);
        Ok(true)
    }
}

#[cfg(test)]
mod state_tests {
    use super::*;
    use pong_core::State;
    #[test]
    fn status_code_distinguishes_states_and_winners() {
        let mut game = Game::new(42);
        assert_eq!(status_code(&game), 1.);
        game.start();
        assert_eq!(status_code(&game), 0.);
        game.pause();
        assert_eq!(status_code(&game), 2.);
        game.state = State::Over;
        game.scores = [7, 2];
        assert_eq!(status_code(&game), 3.);
        game.scores = [2, 7];
        assert_eq!(status_code(&game), 4.);
        game.scores = [7, 7];
        assert_eq!(status_code(&game), 5.);
        game.start();
        assert_eq!(status_code(&game), 0.);
    }
}

#[cfg(test)]
mod diagnostic_encoding_tests {
    use super::*;

    #[test]
    fn adapter_labels_escape_quotes_backslashes_and_control_characters() {
        assert_eq!(
            json_string("GPU \"X\"\\driver\n\t\u{0000} ✓"),
            "\"GPU \\\"X\\\"\\\\driver\\u000a\\u0009\\u0000 ✓\""
        );
    }
}

#[cfg(all(test, target_os = "linux", not(feature = "linux-opengl-probe")))]
mod private_surface_contract {
    use super::*;
    use winit::{dpi::LogicalSize, event_loop::EventLoop, platform::x11::EventLoopBuilderExtX11};

    #[derive(Clone, Copy)]
    enum SurfaceStatus {
        Lost,
        Outdated,
        Timeout,
        Occluded,
        Validation,
        Suboptimal,
    }

    thread_local! {
        static SURFACE_STATUS: std::cell::Cell<Option<SurfaceStatus>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn acquire_frame(real: impl FnOnce() -> wgpu::CurrentSurfaceTexture) -> wgpu::CurrentSurfaceTexture {
        use wgpu::CurrentSurfaceTexture::*;
        match SURFACE_STATUS.take() {
            // Do not acquire an image when simulating failure.
            Some(SurfaceStatus::Lost) => Lost,
            Some(SurfaceStatus::Outdated) => Outdated,
            Some(SurfaceStatus::Timeout) => Timeout,
            Some(SurfaceStatus::Occluded) => Occluded,
            Some(SurfaceStatus::Validation) => Validation,
            // Preserve the ownership of the real acquired frame.
            Some(SurfaceStatus::Suboptimal) => match real() {
                Success(frame) | Suboptimal(frame) => Suboptimal(frame),
                _ => panic!("expected an actual frame for the suboptimal success probe"),
            },
            None => real(),
        }
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum ReadbackFault {
        PollTimeout,
        CallbackTimeout,
        Mapping,
    }

    thread_local! {
        static UNSUPPORTED_CAPTURE_FORMAT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        static READBACK_FAULT: std::cell::Cell<Option<ReadbackFault>> = const { std::cell::Cell::new(None) };
    }

    pub(super) fn capture_format(actual: wgpu::TextureFormat) -> wgpu::TextureFormat {
        if UNSUPPORTED_CAPTURE_FORMAT.get() { wgpu::TextureFormat::Rgba16Float } else { actual }
    }

    pub(super) fn assert_real_capture_format() {
        assert!(!UNSUPPORTED_CAPTURE_FORMAT.get(), "synthetic texture formats must never reach the copy");
    }

    pub(super) fn poll_result(real: Result<wgpu::PollStatus, wgpu::PollError>) -> Result<wgpu::PollStatus, wgpu::PollError> {
        // Only substitute after the actual GPU has returned from a successful poll.
        if real.is_ok() && READBACK_FAULT.get() == Some(ReadbackFault::PollTimeout) {
            READBACK_FAULT.set(None);
            Err(wgpu::PollError::Timeout)
        } else {
            real
        }
    }

    type MappingReply = Result<Result<(), wgpu::BufferAsyncError>, std::sync::mpsc::RecvTimeoutError>;
    pub(super) fn callback_result(real: MappingReply) -> MappingReply {
        if !matches!(real, Ok(Ok(()))) {
            return real;
        }
        // The real callback ran and completed. Only vary what the consumer receives.
        match READBACK_FAULT.take() {
            Some(ReadbackFault::CallbackTimeout) => Err(std::sync::mpsc::RecvTimeoutError::Timeout),
            Some(ReadbackFault::Mapping) => Ok(Err(wgpu::BufferAsyncError)),
            None => real,
            _ => panic!("poll fault must have been consumed before receiving the callback"),
        }
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    #[allow(deprecated)]
    fn capture_readback_errors_do_not_write_png_and_the_next_capture_succeeds() {
        assert!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let window = Arc::new(event_loop.create_window(
            Window::default_attributes().with_title("Raw wgpu private readback check")
                .with_inner_size(LogicalSize::new(480., 300.)),
        ).unwrap());
        UNSUPPORTED_CAPTURE_FORMAT.set(true);
        let rejected = pollster::block_on(Renderer::new(window.clone(), false));
        assert!(!rejected.config.usage.contains(wgpu::TextureUsages::COPY_SRC));
        drop(rejected);
        UNSUPPORTED_CAPTURE_FORMAT.set(false);
        let mut renderer = pollster::block_on(Renderer::new(window, false));
        assert!(renderer.config.usage.contains(wgpu::TextureUsages::COPY_SRC));
        let game = Game::new(21);
        let path = std::path::Path::new("failed-readback.png");
        UNSUPPORTED_CAPTURE_FORMAT.set(true);
        assert_eq!(renderer.render(&game, Some(path)).unwrap_err(), "Capture pixel format unsupported: Rgba16Float");
        UNSUPPORTED_CAPTURE_FORMAT.set(false);
        assert!(!path.exists());
        let (width, height) = renderer.dimensions();
        for (fault, expected) in [
            (ReadbackFault::PollTimeout, wgpu::PollError::Timeout.to_string()),
            (ReadbackFault::CallbackTimeout, std::sync::mpsc::RecvTimeoutError::Timeout.to_string()),
            (ReadbackFault::Mapping, wgpu::BufferAsyncError.to_string()),
        ] {
            // Discarded acquired frames are not presented. Use a fresh
            // configuration for each independent failure case.
            renderer.resize(width, height).unwrap();
            READBACK_FAULT.set(Some(fault));
            assert_eq!(renderer.render(&game, Some(path)).unwrap_err(), expected);
            assert!(READBACK_FAULT.get().is_none());
            assert!(!path.exists());
        }
        renderer.resize(width, height).unwrap();
        let recovered = std::path::Path::new("successful-readback.png");
        assert!(renderer.render(&game, Some(recovered)).unwrap());
        assert!(std::fs::read(recovered).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    #[allow(deprecated)]
    fn failed_acquisitions_never_emit_stale_capture_and_the_next_frame_recovers() {
        assert!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let window = Arc::new(event_loop.create_window(
            Window::default_attributes().with_title("Raw wgpu private acquisition check")
                .with_inner_size(LogicalSize::new(480., 300.)),
        ).unwrap());
        let mut renderer = pollster::block_on(Renderer::new(window, false));
        let game = Game::new(21);
        let path = std::path::Path::new("unavailable-surface-acquisition.png");
        assert!(renderer.config.usage.contains(wgpu::TextureUsages::COPY_SRC));
        for status in [SurfaceStatus::Lost, SurfaceStatus::Outdated, SurfaceStatus::Timeout, SurfaceStatus::Occluded] {
            SURFACE_STATUS.set(Some(status));
            assert!(!renderer.render(&game, None).unwrap());
            SURFACE_STATUS.set(Some(status));
            assert_eq!(renderer.render(&game, Some(path)).unwrap_err(), "Capture target temporarily unavailable");
            assert!(!path.exists(), "no stale frame may be written on failed acquisition");
            assert!(renderer.render(&game, None).unwrap());
        }
        SURFACE_STATUS.set(Some(SurfaceStatus::Validation));
        assert_eq!(renderer.render(&game, None).unwrap_err(), "Surface validation failed");
        SURFACE_STATUS.set(Some(SurfaceStatus::Suboptimal));
        assert!(renderer.render(&game, None).unwrap());
        assert!(SURFACE_STATUS.get().is_none());
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    fn frontend_skips_missing_frame_then_exits_on_fatal_validation() {
        use crate::{App, MovementInput};
        use std::time::Instant;
        use winit::{application::ApplicationHandler, dpi::PhysicalSize, event::WindowEvent,
                    event_loop::ActiveEventLoop, window::WindowId};
        struct Probe {
            app: App,
            checked: bool,
        }
        impl ApplicationHandler for Probe {
            fn resumed(&mut self, active: &ActiveEventLoop) {
                self.app.resumed(active);
                let owned = self.app.window.as_ref().unwrap();
                let id = owned.id();
                self.app.resumed(active);
                assert_eq!(self.app.window.as_ref().unwrap().id(), id);
                self.app.window.as_ref().unwrap().request_redraw();
            }
            fn window_event(&mut self, active: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
                if !matches!(event, WindowEvent::RedrawRequested) {
                    return;
                }
                assert!(!self.checked);
                let app = &mut self.app;
                let owned = app.window.take().unwrap();
                assert_eq!(owned.id(), id);
                let renderer = app.renderer.take().unwrap();
                app.about_to_wait(active);
                app.window_event(active, id, WindowEvent::RedrawRequested);
                let size = owned.inner_size();
                app.window = Some(owned);
                app.window_event(active, id, WindowEvent::Resized(size));
                let before = renderer.dimensions();
                app.renderer = Some(renderer);
                for extent in [PhysicalSize::new(0, size.height), PhysicalSize::new(size.width, 0)] {
                    app.window_event(active, id, WindowEvent::Resized(extent));
                    assert_eq!(app.renderer.as_ref().unwrap().dimensions(), before);
                }
                while !app.scenario.finished() {
                    app.scenario.advance(&mut app.game);
                }
                app.acc = 1.0 / 120.0;
                app.window_event(active, id, WindowEvent::Focused(false));
                SURFACE_STATUS.set(Some(SurfaceStatus::Timeout));
                app.window_event(active, id, WindowEvent::RedrawRequested);
                assert!(!active.exiting() && !app.failed);
                assert!(!app.scenario.finished());
                assert!(app.benchmark.is_none(), "failed frame must not start the callback sampler");
                app.window_event(active, id, WindowEvent::RedrawRequested);
                assert!(app.benchmark.is_some());
                SURFACE_STATUS.set(Some(SurfaceStatus::Validation));
                app.window_event(active, id, WindowEvent::RedrawRequested);
                assert!(app.failed && active.exiting(), "fatal renderer errors must stop the frontend");
                self.checked = true;
            }
        }
        assert!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let mut probe = Probe {
            app: App {
                focused: false, benchmarking: true, benchmark: None, scenario: Default::default(),
                window: None, renderer: None, game: Game::new(pong_scenario::SEED),
                demo: None, movement: MovementInput::default(), last: Instant::now(), acc: 0.0, failed: false,
            },
            checked: false,
        };
        event_loop.run_app(&mut probe).unwrap();
        assert!(probe.checked && probe.app.failed);
    }

    #[test]
    #[ignore = "run only on the isolated X11 display with software Vulkan"]
    #[allow(deprecated)]
    fn zero_extent_preserves_surface_and_missing_copy_source_leaves_no_capture() {
        assert!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let window = Arc::new(event_loop.create_window(
            Window::default_attributes().with_title("Raw wgpu private surface check")
                .with_inner_size(LogicalSize::new(900., 500.)),
        ).unwrap());
        let mut renderer = pollster::block_on(Renderer::new(window, false));
        let (width, height) = renderer.dimensions();
        renderer.resize(0, height).unwrap();
        renderer.resize(width, 0).unwrap();
        assert_eq!(renderer.dimensions(), (width, height));
        let usage = renderer.config.usage;
        assert!(usage.contains(wgpu::TextureUsages::COPY_SRC));
        renderer.config.usage.remove(wgpu::TextureUsages::COPY_SRC);
        let game = Game::new(21);
        let output = std::path::Path::new("unavailable-copy-src.png");
        assert!(!output.exists());
        let error = renderer.render(&game, Some(output)).unwrap_err();
        assert_eq!(error, "Surface does not support app-owned RGBA8/BGRA8 COPY_SRC capture");
        assert!(!output.exists());
        renderer.config.usage = usage;
        assert!(renderer.render(&game, None).unwrap());
    }
}


#[cfg(all(test, target_os = "linux", feature = "linux-opengl-probe"))]
mod private_gl_contract {
    use super::*;
    use winit::{dpi::LogicalSize, event_loop::EventLoop, platform::x11::EventLoopBuilderExtX11};

    #[test]
    #[ignore = "run only on the isolated X11 display with software OpenGL"]
    #[allow(deprecated)]
    fn app_owned_gl_capture_survives_surface_without_copy_source() {
        assert!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY").is_some());
        assert_eq!(std::env::var_os("WGPU_TEST_PRIVATE_DISPLAY"), std::env::var_os("DISPLAY"));
        assert_eq!(std::env::var("LIBGL_ALWAYS_SOFTWARE").as_deref(), Ok("1"));
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event_loop = builder.build().unwrap();
        let window = Arc::new(event_loop.create_window(
            Window::default_attributes().with_title("Raw wgpu private GL capture")
                .with_inner_size(LogicalSize::new(480., 300.)),
        ).unwrap());
        let mut renderer = pollster::block_on(Renderer::new(window, false));
        renderer.config.usage.remove(wgpu::TextureUsages::COPY_SRC);
        renderer.surface.configure(&renderer.device, &renderer.config);
        let path = std::path::Path::new("gl-intermediate-capture.png");
        assert!(!path.exists());
        assert!(renderer.render(&Game::new(21), Some(path)).unwrap());
        let png = std::fs::read(path).unwrap();
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n") && png.len() >= 24);
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), renderer.config.width);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), renderer.config.height);
    }
}
