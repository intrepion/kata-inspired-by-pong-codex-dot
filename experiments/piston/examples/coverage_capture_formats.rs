// A standalone coverage-only entry, so the test-owned window is on the main thread.
#[allow(dead_code)]
mod fixture {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/main.rs"));
    #[cfg(piston_capture_coverage)]
    mod capture_faults {
        use std::cell::Cell;

        #[derive(Clone, Copy, PartialEq, Eq)]
        pub(super) enum Fault { None, WaitTimeout, Disconnect, Unmap }

        thread_local! { static MODE: Cell<Fault> = const { Cell::new(Fault::None) }; }

        pub(super) fn set(value: Fault) { MODE.with(|mode| mode.set(value)); }
        pub(super) fn current() -> Fault { MODE.with(Cell::get) }
    }


    pub(super) fn verify_formats(output: &std::path::Path) {
        let mut window: PistonWindow = WindowSettings::new("Piston private capture formats", [320, 240])
            .build().expect("create the test-owned window");
        let game = Game::new(42);
        let draw_size = [window.surface_config.width, window.surface_config.height];
        let args = RenderArgs {
            ext_dt: 0.,
            window_size: draw_size.map(f64::from),
            draw_size,
        };

        // The capture routine renders to its own texture, not to the swapchain.
        // Set a matching offscreen pipeline without reconfiguring the surface.
        for (format, filename) in [
            (wgpu::TextureFormat::Bgra8Unorm, "bgra.png"),
            (wgpu::TextureFormat::Rgba8Unorm, "rgba.png"),
        ] {
            window.surface_config.format = format;
            window.g2d = G2d::new(window.device.clone(), &window.surface_config);
            let path = output.join(filename);
            capture(&mut window, args, &game, &path).expect("real format capture");
            assert!(path.is_file());
        }

        window.surface_config.format = wgpu::TextureFormat::Rgba16Float;
        window.g2d = G2d::new(window.device.clone(), &window.surface_config);
        let invalid = output.join("unsupported.png");
        let error = capture(&mut window, args, &game, &invalid).unwrap_err();
        assert_eq!(error, "Capture pixel format unsupported: Rgba16Float");
        assert!(!invalid.exists());
        println!("Piston app-owned capture accepted both channel orders and rejected unsupported format.");

        #[cfg(piston_capture_coverage)]
        {
            use capture_faults::{set, Fault};
            window.surface_config.format = wgpu::TextureFormat::Rgba8Unorm;
            window.g2d = G2d::new(window.device.clone(), &window.surface_config);
            for (fault, expected, filename) in [
                (Fault::WaitTimeout, "timed out before the submission", "wait.png"),
                (Fault::Disconnect, "channel is empty and sending half is closed", "channel.png"),
                (Fault::Unmap, "Error occurred when trying to async map a buffer", "map.png"),
            ] {
                let path = output.join(filename);
                set(fault);
                let result = capture(&mut window, args, &game, &path);
                set(Fault::None);
                let error = result.unwrap_err();
                assert!(error.contains(expected), "wrong readback failure for {filename}: {error}");
                assert!(!path.exists());
            }
            println!("Piston capture verified wait timeout, closed callback, and canceled mapping errors.");
        }

    }
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let output = args.next().expect("fresh owned output directory");
    assert!(args.next().is_none());
    fixture::verify_formats(std::path::Path::new(&output));
}
