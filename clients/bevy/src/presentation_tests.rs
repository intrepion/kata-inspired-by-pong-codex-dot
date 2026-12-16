use super::*;

#[test]
fn present_reports_each_winner_and_clears_status_on_restart() {
    for (scores, x, vx, expected) in [
        ([6, 2], W + BALL - 1., 350., "You won! - Enter to play again"),
        ([2, 6], -BALL + 1., -350., "Computer wins - Enter to play again"),
    ] {
        let mut game = Game::new(42);
        game.start();
        game.scores = scores;
        game.serve = 0.;
        game.ball.x = x;
        game.ball.y = H / 2.;
        game.ball.vx = vx;
        game.ball.vy = 0.;
        game.step(0.02, 0.);
        assert_eq!(game.state, State::Over);

        let mut app = App::new();
        app.insert_resource(Match(game)).add_systems(Update, present);
        let status = app.world_mut().spawn((Text2d::new(""), Status)).id();
        let score = app.world_mut().spawn((Text2d::new(""), Score)).id();
        app.update();
        assert_eq!(app.world().get::<Text2d>(status).unwrap().0, expected);
        let scores = app.world().resource::<Match>().0.scores;
        assert_eq!(app.world().get::<Text2d>(score).unwrap().0, format!("YOU  {} : {}  CPU", scores[0], scores[1]));

        app.world_mut().resource_mut::<Match>().0.start();
        app.update();
        assert_ne!(app.world().get::<Text2d>(status).unwrap().0, expected);
        assert_eq!(app.world().get::<Text2d>(score).unwrap().0, "YOU  0 : 0  CPU");
    }
}

#[test]
fn nonfinite_frame_time_preserves_clock_and_pending_input() {
    let mut game = Game::new(42);
    game.start();
    const RESIDUAL: f32 = 1. / 480.;
    for elapsed in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let mut clock = RESIDUAL;
        let mut pending = [true, false, false, false];
        let player_y = game.player;
        advance_live_frame(&mut game, &mut clock, false, elapsed, [false; 4], &mut pending);
        assert_eq!(clock, RESIDUAL);
        assert_eq!(pending, [true, false, false, false]);
        assert_eq!(game.player, player_y);
    }
}

#[test]
fn first_capture_accepts_only_the_projected_court_and_dash_pattern() {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    let projection = CaptureProjection {
        size: UVec2::new(4, 4),
        court: [UVec2::ZERO, UVec2::X, UVec2::Y, UVec2::ONE],
        dashes: [(UVec2::new(2, 0), UVec2::new(0, 1), 3),
                 (UVec2::new(2, 2), UVec2::new(0, 3), 3)],
    };
    let mut frame = bevy::image::Image::new_fill(
        Extent3d { width: 4, height: 4, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[21, 63, 55, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    assert!(!projection.matches(&frame), "solid fill has no projected dashes");
    for offset in [8, 40] {
        frame.data.as_mut().unwrap()[offset..offset+4].copy_from_slice(&[91, 133, 108, 255]);
    }
    assert!(projection.matches(&frame));
    let mut wrong_size = projection.clone();
    wrong_size.size.x += 1;
    assert!(!wrong_size.matches(&frame));
    frame.data.as_mut().unwrap()[0] = 0;
    assert!(!projection.matches(&frame), "the court probe must also match");
}

#[test]
fn absent_and_unfocused_windows_discard_buffered_movement() {
    let mut game = Game::new(42);
    game.start();
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<ButtonInput<KeyCode>>()
        .add_message::<KeyboardInput>()
        .insert_resource(Match(game))
        .insert_resource(Clock(0.03))
        .insert_resource(MovementGate { pending: [true; 4], was_playing: true, ..default() })
        .insert_resource(Replay { demo: None, pending: None, first_probe: None })
        .insert_resource(Benchmark {
            enabled: false, done: false, frames: None, scenario: Default::default(),
        })
        .add_systems(Update, input_and_simulation);
    app.update();
    assert_eq!(app.world().resource::<Match>().0.state, State::Playing);
    assert_eq!(app.world().resource::<Clock>().0, 0.);
    assert_eq!(app.world().resource::<MovementGate>().pending, [false; 4]);

    app.world_mut().spawn((Window { focused: false, ..default() }, PrimaryWindow));
    app.world_mut().resource_mut::<Clock>().0 = 0.03;
    app.world_mut().resource_mut::<MovementGate>().pending = [true; 4];
    app.update();
    assert_eq!(app.world().resource::<Match>().0.state, State::Paused);
    assert_eq!(app.world().resource::<Clock>().0, 0.);
    assert_eq!(app.world().resource::<MovementGate>().pending, [false; 4]);
}

fn capture_camera() -> Camera {
    use bevy::camera::RenderTargetInfo;
    let mut camera = Camera::default();
    camera.computed.target_info = Some(RenderTargetInfo {
        physical_size: UVec2::new(1000, 720),
        scale_factor: 1.,
    });
    camera.computed.clip_from_view = Mat4::from_scale(Vec3::new(0.00225, 2. / 720., 1.));
    camera
}

#[test]
fn projection_requires_a_target_and_a_visible_court_and_dash() {
    let transform = GlobalTransform::default();
    assert!(CaptureProjection::snapshot(&Camera::default(), &transform).is_none());
    let mut camera = capture_camera();
    camera.computed.clip_from_view = Mat4::ZERO;
    assert!(CaptureProjection::snapshot(&camera, &transform).is_none());
    camera.computed.clip_from_view = Mat4::from_scale(Vec3::new(0.0015, 2. / 720., 1.));
    assert!(CaptureProjection::snapshot(&camera, &transform).is_none());
    camera.computed.clip_from_view = Mat4::from_scale(Vec3::new(0.01, 2. / 720., 1.));
    assert!(CaptureProjection::snapshot(&camera, &transform).is_none());
    let offscreen = GlobalTransform::from(Transform::from_xyz(900., 0., 0.));
    assert!(CaptureProjection::snapshot(&capture_camera(), &offscreen).is_none());
    let ready = CaptureProjection::snapshot(&capture_camera(), &transform).unwrap();
    assert_eq!(ready.size, UVec2::new(1000, 720));
    assert!(ready.court[0].x < 500 && ready.court[0].y < 360);
    assert!(ready.court[3].x > 500 && ready.court[3].y > 360);
}

#[test]
fn first_capture_requires_two_consecutive_matching_ready_readbacks() {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    use bevy::render::view::screenshot::ScreenshotCaptured;
    use std::{fs, path::PathBuf, time::{Instant, SystemTime, UNIX_EPOCH}};

    struct TestDir(PathBuf);
    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let directory = std::env::temp_dir().join(format!("pong-bevy-fixture-{}-{nonce}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let directory = TestDir(directory);
    let output = directory.0.join("tick-0120.png");
    let camera = capture_camera();
    let target = CaptureProjection::snapshot(&camera, &GlobalTransform::default()).unwrap();
    let mut app = App::new();
    app.insert_resource(Replay {
        demo: None,
        pending: Some((output.clone(), Instant::now())),
        first_probe: Some(FirstProbe {
            path: output.clone(),
            result: Default::default(),
            previous: None,
            attempts: 0,
            projection: None,
            needs_request: true,
        }),
    })
    .add_message::<AppExit>()
    .add_systems(Update, (request_projected_first_probe, capture_demo).chain());
    app.update();
    assert_eq!(app.world().resource::<Replay>().first_probe.as_ref().unwrap().attempts, 0);
    app.world_mut().spawn((Camera2d, camera, GlobalTransform::default()));
    let mut image = bevy::image::Image::new_fill(
        Extent3d { width: target.size.x, height: target.size.y, depth_or_array_layers: 1 },
        TextureDimension::D2,
        &[21, 63, 55, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    for (i, (ready, alternate)) in [(false, false), (true, false), (true, true), (true, true)]
        .into_iter().enumerate()
    {
        app.update();
        let world = app.world_mut();
        let entity = world.query_filtered::<Entity, With<Screenshot>>().single(world).unwrap();
        let data = image.data.as_mut().unwrap();
        for (dash, _, _) in target.dashes {
            let index = (dash.y * target.size.x + dash.x) as usize * 4;
            data[index..index + 4].copy_from_slice(if ready { &[91, 133, 108, 255] } else { &[21, 63, 55, 255] });
        }
        if alternate {
            data[0] = 22; // A visible change outside the readiness samples.
        }
        world.trigger(ScreenshotCaptured { entity, image: image.clone() });
        assert!(world.despawn(entity));
        assert!(!output.exists());
        app.update();
        assert_eq!(output.exists(), i == 3);
    }
    let replay = app.world().resource::<Replay>();
    assert!(replay.first_probe.is_none());
    assert!(replay.pending.is_none());
    assert_eq!(fs::read(output).unwrap(), fs::read(directory.0.join(".first-attempt-4.png")).unwrap());
}

#[test]
fn winning_physics_tick_discards_remaining_time_and_pending_motion() {
    let mut game = Game::new(42);
    game.start();
    game.serve = 0.;
    game.scores = [6, 0];
    game.ball.x = W + BALL - 1.;
    game.ball.vx = 350.;
    let mut clock = 0.;
    let mut pending = [true, false, false, false];
    advance_live_frame(&mut game, &mut clock, false, 0.1, [false; 4], &mut pending);
    assert_eq!(game.scores, [7, 0]);
    assert_eq!(game.state, State::Over);
    assert_eq!(clock, 0.);
    assert_eq!(pending, [false; 4]);
}

#[test]
fn benchmark_does_not_start_sampling_without_a_drawable_window() {
    let mut app = App::new();
    app.insert_resource(Benchmark {
        enabled: true,
        frames: None,
        done: false,
        scenario: Default::default(),
    })
    .add_message::<AppExit>()
    .add_systems(Update, sample_benchmark);
    app.update();
    assert!(app.world().resource::<Benchmark>().frames.is_none());
    let entity = app.world_mut().spawn((PrimaryWindow, Window::default())).id();
    for (width, height) in [(0, 720), (1000, 0)] {
        app.world_mut().get_mut::<Window>(entity).unwrap().resolution.set_physical_resolution(width, height);
        app.update();
        assert!(app.world().resource::<Benchmark>().frames.is_none());
    }
    app.world_mut().get_mut::<Window>(entity).unwrap().resolution.set_physical_resolution(1000, 720);
    app.update();
    assert!(app.world().resource::<Benchmark>().frames.is_some());
}

#[test]
fn enter_resumes_without_restarting_the_paused_match() {
    let mut game = Game::new(42);
    game.start();
    game.scores = [1, 3];
    game.pause();
    let mut gate = MovementGate::default();
    assert!(apply_live_actions(&mut game, &mut gate, false, true, false));
    assert_eq!(game.state, State::Playing);
    assert_eq!(game.scores, [1, 3]);
}

#[test]
fn nonplaying_frame_discards_time_and_queued_taps_without_a_transition() {
    for state in [State::Ready, State::Paused, State::Over] {
        let mut game = Game::new(42);
        game.state = state;
        let position = game.player;
        let mut clock = 0.05;
        let mut pending = [true, false, true, false];
        advance_live_frame(&mut game, &mut clock, false, 0.1, [true; 4], &mut pending);
        assert_eq!(game.state, state);
        assert_eq!(game.player, position);
        assert_eq!(clock, 0.);
        assert_eq!(pending, [false; 4]);
    }
}

#[test]
fn resizing_keeps_perspective_projection_unchanged() {
    let mut app = App::new();
    app.insert_resource(Match(Game::new(42))).add_systems(Update, present);
    let window = app.world_mut().spawn((
        PrimaryWindow,
        Window { resolution: (800, 400).into(), ..default() },
    )).id();
    let camera = app.world_mut().spawn(Projection::Perspective(bevy::camera::PerspectiveProjection {
        fov: 0.65, near: 0.2, far: 25., ..default()
    })).id();
    app.update();
    app.world_mut().get_mut::<Window>(window).unwrap().resolution.set_physical_resolution(1200, 600);
    app.update();
    let Projection::Perspective(actual) = app.world().get::<Projection>(camera).unwrap() else {
        panic!("resizing changed the projection type");
    };
    assert_eq!((actual.fov, actual.near, actual.far), (0.65, 0.2, 25.));
}

#[test]
fn completed_benchmark_does_not_resample_a_drawable_window() {
    let mut app = App::new();
    app.insert_resource(Benchmark {
        enabled: true,
        frames: None,
        done: true,
        scenario: Default::default(),
    })
    .add_message::<AppExit>()
    .add_systems(Update, sample_benchmark);
    app.world_mut().spawn((PrimaryWindow, Window::default()));
    app.update();
    assert!(app.world().resource::<Benchmark>().frames.is_none());
}

#[test]
fn capture_rejects_infinite_viewport_coordinates() {
    let mut camera = capture_camera();
    let transform = GlobalTransform::default();
    camera.computed.clip_from_view = Mat4::from_scale(Vec3::new(f32::MAX, 2. / 720., 1.));
    let ndc = camera.world_to_ndc(&transform, Vec3::new(-320., 210., 0.)).unwrap();
    assert!(ndc.x.is_infinite());
    assert!(CaptureProjection::snapshot(&camera, &transform).is_none());
}

#[cfg(target_os = "windows")]
#[test]
fn windows_first_checkpoint_requests_the_projection_probe_only_once() {
    use std::path::PathBuf;
    let output = PathBuf::from("private-bevy-test-do-not-write");
    let mut demo = Demo::new(Some(output.clone()));
    let mut game = Game::new(pong_scenario::SEED);
    for _ in 0..30 {
        if demo.tick() == 120 { break; }
        demo.advance(&mut game, 0.1);
    }
    assert_eq!(demo.tick(), 120);
    let mut app = App::new();
    app.insert_resource(Replay { demo: Some(demo), pending: None, first_probe: None })
        .add_message::<AppExit>()
        .add_systems(Update, capture_demo);
    app.update();
    let first = output.join("tick-0120.png");
    let replay = app.world().resource::<Replay>();
    let probe = replay.first_probe.as_ref().unwrap();
    assert_eq!(probe.path, first);
    assert!(probe.needs_request && probe.attempts == 0 && probe.projection.is_none());
    assert_eq!(replay.pending.as_ref().unwrap().0, first);
    // Complete the first checkpoint in test state; the next actual scenario
    // checkpoint should schedule the ordinary screenshot component instead.
    {
        let mut replay = app.world_mut().resource_mut::<Replay>();
        replay.pending = None;
        replay.first_probe = None;
        let demo = replay.demo.as_mut().unwrap();
        for _ in 0..30 {
            if demo.tick() == 240 { break; }
            demo.advance(&mut game, 0.1);
        }
        assert_eq!(demo.tick(), 240);
    }
    app.update();
    let world = app.world_mut();
    assert!(world.resource::<Replay>().first_probe.is_none());
    assert_eq!(world.resource::<Replay>().pending.as_ref().unwrap().0, output.join("tick-0240.png"));
    assert_eq!(world.query_filtered::<Entity, With<Screenshot>>().iter(world).count(), 1);
    assert!(!output.exists());
}
