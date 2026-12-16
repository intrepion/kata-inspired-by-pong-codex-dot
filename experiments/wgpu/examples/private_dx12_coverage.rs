#[cfg(target_os = "windows")]
mod windows {
    use std::sync::Arc;
    use winit::{
        application::ApplicationHandler,
        dpi::LogicalSize,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        window::{Window, WindowId},
    };

    #[allow(dead_code)]
    mod renderer {
        include!("../src/renderer.rs");

        pub(super) fn verify(window: Arc<Window>) {
            // The flag emits adapter metadata; this probe never runs the frame timer.
            let mut renderer = pollster::block_on(Renderer::new(window, true));
            renderer.config.usage.remove(wgpu::TextureUsages::COPY_SRC);
            let path = std::path::Path::new("dx12-refused-capture.png");
            assert!(!path.exists());
            let error = renderer.render(&Game::new(21), Some(path)).unwrap_err();
            assert_eq!(error, "Surface does not support app-owned COPY_SRC capture");
            assert!(!path.exists());
        }
    }

    struct Contract(bool);
    impl ApplicationHandler for Contract {
        fn resumed(&mut self, active: &ActiveEventLoop) {
            let hidden = Arc::new(active.create_window(Window::default_attributes()
                .with_title("Private hidden raw wgpu DX12 check")
                .with_visible(false)
                .with_inner_size(LogicalSize::new(480., 300.))).unwrap());
            assert_eq!(hidden.is_visible(), Some(false), "do not show a window");
            renderer::verify(hidden);
            self.0 = true;
            active.exit();
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    pub(super) fn verify() {
        let mut contract = Contract(false);
        EventLoop::new().unwrap().run_app(&mut contract).unwrap();
        assert!(contract.0);
        println!("Hidden DX12 constructor and no-copy capture diagnostic verified.");
    }
}

#[cfg(target_os = "windows")]
fn main() {
    assert_eq!(std::env::var("PONG_WGPU_PRIVATE_DX12_COVERAGE").as_deref(), Ok("1"),
               "run only as an explicit private DX12 coverage check");
    windows::verify();
}

#[cfg(not(target_os = "windows"))]
fn main() {
    eprintln!("The private DX12 constructor check requires Windows.");
    std::process::exit(2);
}
