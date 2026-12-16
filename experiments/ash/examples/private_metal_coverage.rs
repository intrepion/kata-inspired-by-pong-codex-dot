#[cfg(target_os = "macos")]
#[allow(dead_code)]
#[path = "../src/renderer.rs"]
mod renderer;

#[cfg(target_os = "macos")]
mod mac {
    use super::renderer;
    use std::rc::Rc;
    use winit::{
        application::ApplicationHandler,
        dpi::LogicalSize,
        event::WindowEvent,
        event_loop::{ActiveEventLoop, EventLoop},
        platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS},
        window::{Window, WindowId},
    };

    struct Contract(bool);

    impl ApplicationHandler for Contract {
        fn resumed(&mut self, active: &ActiveEventLoop) {
            let hidden = Rc::new(active.create_window(Window::default_attributes()
                .with_title("Private hidden Ash surface check")
                .with_visible(false)
                .with_inner_size(LogicalSize::new(480., 300.))).unwrap());
            assert_eq!(hidden.is_visible(), Some(false), "stop rather than show a window");
            let renderer = unsafe { renderer::Renderer::new(hidden, false) }.unwrap();
            drop(renderer);
            self.0 = true;
            active.exit();
        }

        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    pub(super) fn run() {
        let mut builder = EventLoop::builder();
        builder.with_activation_policy(ActivationPolicy::Prohibited)
            .with_activate_ignoring_other_apps(false).with_default_menu(false);
        let mut contract = Contract(false);
        builder.build().unwrap().run_app(&mut contract).unwrap();
        assert!(contract.0);
        println!("Unshown AppKit window initialized and released the real Ash Metal surface.");
    }
}

#[cfg(target_os = "macos")]
fn main() {
    assert_eq!(std::env::var("PONG_ASH_PRIVATE_METAL_COVERAGE").as_deref(), Ok("1"),
               "run only as an explicit private Metal coverage check");
    mac::run();
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("The private Metal constructor check requires macOS.");
    std::process::exit(2);
}
