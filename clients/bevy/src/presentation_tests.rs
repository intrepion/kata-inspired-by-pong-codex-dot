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
