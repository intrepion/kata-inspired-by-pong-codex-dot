use pong_low_level_common::{raster, App, State};

#[test]
fn tied_terminal_snapshot_has_a_neutral_title_and_restart_hint() {
    // App exposes its backing state to adapters loading snapshots. A tie is
    // not produced by ordinary scoring, but rendering must not name a winner.
    let mut app = App::default();
    app.game.state = State::Over;
    app.game.scores = [7, 7];
    let title = app.title("fixture");
    assert!(title.contains("MATCH OVER | 7 : 7"), "{title}");
    assert!(!title.contains("YOU WIN") && !title.contains("CPU WINS"));
    let orange: Vec<_> = app
        .rectangles()
        .into_iter()
        .filter(|rect| rect.color == [255, 180, 80])
        .collect();
    assert!(!orange.is_empty(), "the restart instruction stays visible");
    assert!(orange.iter().all(|rect| rect.y >= 290.));
    app.action();
    assert_eq!(app.game.state, State::Playing);
    assert_eq!(app.game.scores, [0, 0]);
}

#[test]
fn a_truncated_pixel_buffer_gets_only_the_drawable_prefix() {
    let (width, height) = (90, 50);
    let app = App::default();
    let mut full = vec![0; (width * height) as usize];
    raster(&app, &mut full, width, height);
    let n = 101;
    let canary = 0xdead_beef;
    let mut storage = vec![canary; n + 2];
    raster(&app, &mut storage[1..=n], width, height);
    assert_eq!(&storage[1..=n], &full[..n]);
    assert_eq!([storage[0], storage[n + 1]], [canary; 2]);
}

#[test]
fn fixed_step_samples_only_fresh_time_and_release_stops_movement() {
    let mut app = App::default();
    app.action();
    let mut samples = 0;
    for elapsed in [f32::INFINITY, 0.1, -1., 0.001] {
        app.tick_with_axis(elapsed, || {
            samples += 1;
            1.
        });
    }
    assert_eq!(samples, 0, "transition discards elapsed before new play");
    let initial = app.game.player;
    app.tick_with_axis(0.016, || {
        samples += 1;
        1.
    });
    assert_eq!(samples, 2);
    assert!(app.game.player > initial);
    let moved = app.game.player;
    app.up = true;
    app.down = true;
    app.tick(0.016);
    assert_eq!(app.game.player, moved, "opposing inputs cancel");
    app.blur();
    assert!(!app.up && !app.down);
    assert_eq!(app.game.state, State::Paused);
}
