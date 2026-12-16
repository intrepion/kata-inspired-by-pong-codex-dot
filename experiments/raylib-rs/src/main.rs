use pong_core::{Game, State, BALL, H, PADDLE_H, PADDLE_W, W};
use raylib::prelude::*;

/// Reserve a scaled footer below the aspect-preserving court.
const FOOTER_H: f32 = 36.;
fn viewport(width: f32, height: f32) -> (f32, f32, f32) {
    let scale = (width / W).min(height / (H + FOOTER_H)).max(0.001);
    (
        scale,
        (width - W * scale) / 2.0,
        (height - (H + FOOTER_H) * scale) / 2.0,
    )
}

fn status_position(ox: f32, oy: f32, scale: f32) -> (f32, f32) {
    (ox + 15. * scale, oy + (H + 8.) * scale)
}
fn escape_requests_exit(focused: bool, pressed: bool) -> bool { focused && pressed }
fn action_flags(pressed: [bool; 5]) -> (bool, bool, bool) { (pressed[0] || pressed[1] || pressed[2], pressed[3], pressed[4]) }
fn score_text(game: &Game) -> String {
    format!("YOU {} : {} CPU", game.scores[0], game.scores[1])
}
fn benchmark_args(args: &[String]) -> bool {
    let enabled = args.iter().any(|a| a == "--benchmark");
    assert!(
        !enabled || !args.iter().any(|a| a.starts_with("--scripted")),
        "benchmark and replay/capture modes are distinct"
    );
    enabled
}
fn winner_message(game: &Game) -> Option<&'static str> {
    if game.state != State::Over {
        return None;
    }
    Some(if game.scores[0] > game.scores[1] {
        "YOU WIN - ENTER OR R TO RESTART"
    } else if game.scores[1] > game.scores[0] {
        "CPU WINS - ENTER OR R TO RESTART"
    } else {
        "MATCH OVER - ENTER OR R TO RESTART"
    })
}
fn court_message(game: &Game) -> Option<&'static str> {
    match game.state {
        State::Ready => Some("READY - SPACE OR ENTER TO START"),
        State::Paused => Some("PAUSED - SPACE TO RESUME"),
        State::Over => winner_message(game),
        State::Playing => None,
    }
}

const MOVEMENT_KEYS: [KeyboardKey; 4] = [
    KeyboardKey::KEY_UP, KeyboardKey::KEY_W, KeyboardKey::KEY_DOWN, KeyboardKey::KEY_S,
];
fn record_movement_press(key_code: u32, pressed: &mut [bool; 4]) {
    if let Some(i) = MOVEMENT_KEYS.iter().position(|key| *key as u32 == key_code) {
        pressed[i] = true;
    }
}
#[derive(Default)]
struct MovementGate {
    suppressed: [bool; 4],
    was_playing: bool,
    held: [bool; 2],
    pending: [bool; 2],
}
#[derive(Default)]
struct ActionGate { suppressed: [bool; 5], resample: bool }
impl ActionGate {
    fn on_focus_loss(&mut self) { self.resample = true; }
    fn sample(&mut self, held: [bool; 5], pressed: [bool; 5]) -> [bool; 5] {
        if self.resample {
            for i in 0..5 { self.suppressed[i] = held[i] || pressed[i]; }
            self.resample = false;
        }
        for i in 0..5 { if !held[i] && !pressed[i] { self.suppressed[i] = false; } }
        std::array::from_fn(|i| pressed[i] && !self.suppressed[i])
    }
}
impl MovementGate {
    fn next_axis(&mut self) -> f32 {
        let [up, down] = std::mem::take(&mut self.pending);
        (self.held[1] || down) as u8 as f32 - (self.held[0] || up) as u8 as f32
    }
    fn sample_live(&mut self, game: &mut Game, held: [bool; 4],
                   fresh: [bool; 4], pause_pressed: bool) {
        let active = game.state == State::Playing && self.was_playing && !pause_pressed;
        let was_held = self.held;
        let blocked = self.suppressed;
        movement_with_pause(game, self, held, pause_pressed);
        if active {
            let accepted = |i: usize| fresh[i] && !blocked[i] && !self.suppressed[i];
            for (direction, previously_held) in was_held.into_iter().enumerate() {
                let i = direction * 2;
                self.pending[direction] |= !previously_held && (accepted(i) || accepted(i + 1));
            }
        } else {
            self.pending = [false; 2];
        }
    }
    fn finish_frame(&mut self, state: State) {
        self.was_playing &= state == State::Playing;
        if !self.was_playing {
            self.pending = [false; 2];
            self.held = [false; 2];
        }
    }
    fn axis(&mut self, held: [bool; 4], entering_pause: bool) -> f32 {
        for (blocked, down) in self.suppressed.iter_mut().zip(held) {
            *blocked = down && (entering_pause || *blocked);
        }
        let active = std::array::from_fn::<_, 4, _>(|i| held[i] && !self.suppressed[i]);
        self.held = [active[0] || active[1], active[2] || active[3]];
        self.held[1] as u8 as f32 - self.held[0] as u8 as f32
    }
}
fn restart(game: &mut Game, movement: &mut MovementGate) {
    movement.was_playing = false;
    movement.pending = [false; 2];
    game.start();
}
fn movement_with_pause(
    game: &mut Game,
    movement: &mut MovementGate,
    held: [bool; 4],
    pause_pressed: bool,
) -> f32 {
    if pause_pressed {
        if game.state == State::Ready {
            game.start();
        } else {
            game.toggle_pause();
        }
    }
    let playing = game.state == State::Playing;
    let suppress = !playing || !movement.was_playing;
    movement.was_playing = playing;
    movement.axis(held, suppress)
}
fn lose_focus(game: &mut Game, movement: &mut MovementGate, accumulator: &mut f32) {
    movement.was_playing = false;
    movement.pending = [false; 2];
    game.pause();
    *accumulator = 0.;
}
fn step_live_frame(
    game: &mut Game,
    accumulator: &mut f32,
    before: State,
    restarted: bool,
    elapsed: f32,
    mut axis: impl FnMut() -> f32,
) {
    if restarted || before != game.state || game.state != State::Playing {
        // The polling callback reports time from before this frame's actions.
        *accumulator = 0.;
        return;
    }
    if !elapsed.is_finite() {
        return;
    }
    let step = 1. / 120.;
    *accumulator += elapsed.clamp(0., 0.1);
    while *accumulator >= step && game.state == State::Playing {
        game.step(step, axis());
        *accumulator -= step;
    }
    if game.state != State::Playing {
        *accumulator = 0.;
    }
}
fn main() {
    let benchmarking = benchmark_args(&std::env::args().collect::<Vec<_>>());
    let (mut window, thread) = raylib::init()
        .size(W as i32, H as i32)
        .title("Pong / raylib-rs")
        .resizable()
        .build();
    window.set_target_fps(120);
    window.set_exit_key(None);
    let mut game = Game::new(pong_scenario::SEED);
    let mut movement = MovementGate::default();
    let mut actions = ActionGate::default();
    let mut accumulator = 0.0;
    let mut demo = pong_scenario::Demo::from_args();
    let mut scenario = pong_scenario::Scenario::default();
    let mut benchmark = benchmarking.then(|| {
        pong_benchmark::Frames::new(
            window.get_screen_width() as u32,
            window.get_screen_height() as u32,
        )
    });
    while !window.window_should_close() {
        let focused = window.is_window_focused();
        if (demo.is_some() || benchmarking) && escape_requests_exit(focused, window.is_key_pressed(KeyboardKey::KEY_ESCAPE)) { break; }
        if !focused && demo.is_none() && !benchmarking {
            actions.on_focus_loss();
            lose_focus(&mut game, &mut movement, &mut accumulator);
        }
        if focused && demo.is_none() && !benchmarking {
            let keys = [KeyboardKey::KEY_ENTER, KeyboardKey::KEY_KP_ENTER, KeyboardKey::KEY_R, KeyboardKey::KEY_SPACE, KeyboardKey::KEY_ESCAPE];
            let pressed = actions.sample(keys.map(|key| window.is_key_down(key)), keys.map(|key| window.is_key_pressed(key)));
            let (restart_pressed, pause_pressed, quit_pressed) = action_flags(pressed);
            if quit_pressed { break; }
            let state_before_actions = game.state;
            if restart_pressed {
                restart(&mut game, &mut movement);
            }
            let mut fresh = [false; 4];
            // GLFW queues fresh presses even when a release already cleared the snapshot.
            while let Some(key_code) = window.get_key_pressed_number() {
                record_movement_press(key_code, &mut fresh);
            }
            movement.sample_live(
                &mut game,
                MOVEMENT_KEYS.map(|key| window.is_key_down(key)),
                fresh,
                pause_pressed,
            );
            step_live_frame(
                &mut game, &mut accumulator, state_before_actions, restart_pressed,
                window.get_frame_time(), || movement.next_axis(),
            );
            movement.finish_frame(game.state);
        }
        if benchmarking {
            accumulator += window.get_frame_time().min(0.1);
            while accumulator >= pong_scenario::STEP {
                if scenario.finished() {
                    scenario = pong_scenario::Scenario::default();
                    game = Game::new(pong_scenario::SEED);
                }
                scenario.advance(&mut game);
                accumulator -= pong_scenario::STEP;
            }
        }
        if let Some(demo) = &mut demo {
            demo.advance(&mut game, window.get_frame_time());
        }
        let (s, ox, oy) = viewport(
            window.get_screen_width() as f32,
            window.get_screen_height() as f32,
        );
        let mut d = window.begin_drawing(&thread);
        d.clear_background(Color::BLACK);
        d.draw_rectangle_rec(
            Rectangle::new(ox, oy, W * s, H * s),
            Color::new(6, 10, 23, 255),
        );
        for y in (0..500).step_by(25) {
            d.draw_rectangle_rec(
                Rectangle::new(
                    ox + (W / 2.0 - 1.0) * s,
                    oy + y as f32 * s,
                    2.0 * s,
                    12.0 * s,
                ),
                Color::new(45, 64, 89, 255),
            );
        }
        for (x, y) in [(38.0, game.player), (W - 38.0, game.cpu)] {
            d.draw_rectangle_rec(
                Rectangle::new(
                    ox + (x - PADDLE_W / 2.0) * s,
                    oy + (y - PADDLE_H / 2.0) * s,
                    PADDLE_W * s,
                    PADDLE_H * s,
                ),
                Color::new(89, 242, 217, 255),
            );
        }
        d.draw_circle_v(
            Vector2::new(ox + game.ball.x * s, oy + game.ball.y * s),
            BALL * s,
            Color::WHITE,
        );
        let score = score_text(&game);
        let score_size = (24.0 * s).max(10.0) as i32;
        let score_width = d.measure_text(&score, score_size);
        d.draw_text(
            &score,
            (ox + W * s / 2.0 - score_width as f32 / 2.0) as i32,
            (oy + 25.0 * s) as i32,
            score_size,
            Color::WHITE,
        );
        if let Some(message) = court_message(&game) {
            let font_size = (24.0 * s).max(1.0) as i32;
            let width = d.measure_text(message, font_size);
            let x = (ox + W * s / 2.0 - width as f32 / 2.0) as i32;
            let y = (oy + 235.0 * s) as i32;
            let padding = (8.0 * s).max(1.0) as i32;
            d.draw_rectangle(x - padding, y - padding, width + 2 * padding, font_size + 2 * padding, Color::new(6, 10, 23, 255));
            d.draw_text(
                message,
                x,
                y,
                font_size,
                Color::WHITE,
            );
        }
        let (status_x, status_y) = status_position(ox, oy, s);
        let status_lines = [
            format!("{:?} | W/S arrows | Enter/R restart", game.state),
            "Space pause | Esc exit".to_owned(),
        ];
        let mut status_size = (12.0 * s).max(1.0) as i32;
        let available_width = (W - 30.0) * s;
        while status_size > 1
            && status_lines.iter().any(|line| d.measure_text(line, status_size) as f32 > available_width)
        {
            status_size -= 1;
        }
        for (line_index, line) in status_lines.iter().enumerate() {
            d.draw_text(
                line,
                status_x as i32,
                (status_y + line_index as f32 * status_size.max(10) as f32) as i32,
                status_size,
                Color::GRAY,
            );
        }
        if let Some(demo) = &demo {
            d.draw_text(
                &format!("SCRIPTED / tick {}", demo.tick()),
                12,
                12,
                18,
                Color::YELLOW,
            );
        }
        if let Some(demo) = &mut demo {
            if let Some(path) = demo.capture_path() {
                // Flush raylib's draw batch before reading the current backbuffer.
                // Reading after EndDrawing swaps buffers can return the previous frame.
                unsafe {
                    raylib::ffi::rlDrawRenderBatchActive();
                }
                d.load_image_from_screen(&thread)
                    .export_image(path.to_str().expect("UTF-8 capture path"));
                assert!(
                    std::fs::metadata(&path).is_ok_and(|m| m.len() > 0),
                    "capture export failed"
                );
            }
            if demo.finished() {
                break;
            }
        }
        // Drop performs EndDrawing, including raylib's existing target-FPS wait.
        drop(d);
        if let Some(frames) = benchmark.as_mut() {
            if frames.frame(
                window.get_screen_width() as u32,
                window.get_screen_height() as u32,
            ) {
                println!("PONG_BENCHMARK {}", frames.report());
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keypad_enter_has_the_same_restart_action_as_enter() {
        assert_eq!(action_flags([true,false,false,false,false]), (true,false,false));
        assert_eq!(action_flags([false,true,false,false,false]), (true,false,false));
        assert_eq!(action_flags([false,false,true,false,false]), (true,false,false));
        assert_eq!(action_flags([false,false,false,true,false]), (false,true,false));
        assert_eq!(action_flags([false,false,false,false,true]), (false,false,true));
    }
    #[test]
    fn focus_return_requires_release_of_held_actions() {
        for i in 0..5 {
            let mut gate = ActionGate::default(); gate.on_focus_loss();
            let mut held = [false; 5]; held[i] = true;
            assert_eq!(gate.sample(held, held), [false; 5]);
            assert_eq!(gate.sample(held, held), [false; 5]);
            gate.sample([false; 5], [false; 5]);
            assert_eq!(gate.sample(held, held), held);
        }
        let mut gate = ActionGate::default(); gate.on_focus_loss();
        gate.sample([false; 5], [false; 5]);
        assert_eq!(gate.sample([true,false,false,false,false], [true,false,false,false,false]), [true,false,false,false,false]);
        gate.on_focus_loss(); gate.sample([true,false,false,false,false], [true,false,false,false,false]);
        assert_eq!(gate.sample([true,true,false,false,false], [false,true,false,false,false]), [false,true,false,false,false]);
        gate.on_focus_loss(); gate.sample([true,true,false,false,false], [true,true,false,false,false]);
        assert_eq!(gate.sample([false,true,false,false,false], [false,true,false,false,false]), [false; 5]);
        gate.sample([false; 5], [false; 5]);
        assert_eq!(gate.sample([false,true,false,false,false], [false,true,false,false,false]), [false,true,false,false,false]);
    }
    #[test]
    fn escape_only_exits_while_focused() {
        assert!(!escape_requests_exit(false, true));
        assert!(escape_requests_exit(true, true));
        assert!(!escape_requests_exit(true, false));
    }
    #[test]
    fn court_prompt_tracks_nonplaying_states_and_winner() {
        let mut game = Game::new(42);
        assert_eq!(court_message(&game), Some("READY - SPACE OR ENTER TO START"));
        game.start(); assert_eq!(court_message(&game), None);
        game.pause(); assert_eq!(court_message(&game), Some("PAUSED - SPACE TO RESUME"));
        game.state = State::Over;
        game.scores = [7, 2]; assert_eq!(court_message(&game), Some("YOU WIN - ENTER OR R TO RESTART"));
        game.scores = [2, 7]; assert_eq!(court_message(&game), Some("CPU WINS - ENTER OR R TO RESTART"));
        game.scores = [7, 7]; assert_eq!(court_message(&game), Some("MATCH OVER - ENTER OR R TO RESTART"));
        game.start(); assert_eq!(court_message(&game), None);
    }
    #[test]
    fn focus_loss_then_immediate_resume_suppresses_held_key() {
        let mut game = Game::new(42);
        game.start();
        let mut gate = MovementGate::default();
        movement_with_pause(&mut game, &mut gate, [false; 4], false);
        let held = [true, false, false, false];
        assert_eq!(movement_with_pause(&mut game, &mut gate, held, false), -1.);
        let mut accumulator = 0.05;
        lose_focus(&mut game, &mut gate, &mut accumulator);
        assert_eq!(game.state, State::Paused);
        assert_eq!(accumulator, 0.);
        assert_eq!(movement_with_pause(&mut game, &mut gate, held, true), 0.);
        assert_eq!(game.state, State::Playing);
        assert_eq!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
        movement_with_pause(&mut game, &mut gate, [false; 4], false);
        assert_eq!(movement_with_pause(&mut game, &mut gate, held, false), -1.);
    }
    #[test]
    fn status_is_outside_court_and_inside_window() {
        for (width, height) in [(900., 500.), (1800., 1000.), (900., 700.)] {
            let (scale, ox, oy) = viewport(width, height);
            let (x, y) = status_position(ox, oy, scale);
            assert!(y >= oy + H * scale, "status overlaps court");
            assert!(x >= 0. && x < width);
            assert!(y + 14. * scale <= height);
        }
    }
    #[test]
    fn winner_message_tracks_winning_point_and_restart() {
        let mut game = Game::new(42);
        assert_eq!(winner_message(&game), None);
        for (scores, x, vx, message) in [
            (
                [6, 3],
                W + BALL - 1.,
                350.,
                "YOU WIN - ENTER OR R TO RESTART",
            ),
            (
                [2, 6],
                -BALL + 1.,
                -350.,
                "CPU WINS - ENTER OR R TO RESTART",
            ),
        ] {
            game.start();
            game.scores = scores;
            game.serve = 0.;
            game.ball.x = x;
            game.ball.y = H / 2.;
            game.ball.vx = vx;
            game.ball.vy = 0.;
            game.step(0.02, 0.);
            assert_eq!(game.state, State::Over);
            assert_eq!(winner_message(&game), Some(message));
            game.start();
            assert_eq!(winner_message(&game), None);
        }
    }
    #[test]
    fn active_restart_blocks_held_direction_until_release() {
        let mut game = Game::new(42);
        game.start();
        let mut movement = MovementGate::default();
        movement_with_pause(&mut game, &mut movement, [false; 4], false);
        assert_eq!(
            movement_with_pause(&mut game, &mut movement, [true, false, false, false], false),
            -1.
        );
        restart(&mut game, &mut movement);
        assert_eq!(
            movement_with_pause(&mut game, &mut movement, [true, false, false, false], false),
            0.
        );
        movement_with_pause(&mut game, &mut movement, [false; 4], false);
        assert_eq!(
            movement_with_pause(&mut game, &mut movement, [true, false, false, false], false),
            -1.
        );
    }
    #[test]
    fn winning_score_keeps_held_movement_suppressed_on_restart() {
        for i in 0..4 {
            for (scores, x, vx) in [([6, 2], W + BALL - 1., 350.), ([2, 6], -BALL + 1., -350.)] {
                let mut game = Game::new(42);
                game.start();
                let mut gate = MovementGate::default();
                movement_with_pause(&mut game, &mut gate, [false; 4], false);
                let mut held = [false; 4];
                held[i] = true;
                assert_ne!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
                game.scores = scores;
                game.serve = 0.;
                game.ball.x = x;
                game.ball.y = H / 2.;
                game.ball.vx = vx;
                game.ball.vy = 0.;
                game.step(0.02, 0.);
                assert_eq!(game.state, State::Over);
                gate.finish_frame(game.state);
                game.start();
                assert_eq!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
                held[i] = false;
                movement_with_pause(&mut game, &mut gate, held, false);
                held[i] = true;
                assert_ne!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
            }
        }
    }
    #[test]
    fn game_over_between_samples_blocks_held_on_immediate_restart() {
        let mut game = Game::new(42);
        game.start();
        let mut gate = MovementGate::default();
        movement_with_pause(&mut game, &mut gate, [false; 4], false);
        game.state = State::Over;
        gate.finish_frame(game.state);
        game.start();
        assert_eq!(
            movement_with_pause(&mut game, &mut gate, [true, false, false, false], false),
            0.
        );
    }
    #[test]
    fn movement_held_on_same_frame_as_resume_stays_suppressed() {
        let mut game = Game::new(42);
        game.state = State::Paused;
        let mut gate = MovementGate::default();
        let held = [true, false, false, false];
        assert_eq!(movement_with_pause(&mut game, &mut gate, held, true), 0.);
        assert_eq!(game.state, State::Playing);
        assert_eq!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
    }
    #[test]
    fn nonplaying_held_keys_do_not_move_after_resume() {
        for state in [State::Ready, State::Paused, State::Over] {
            for i in 0..4 {
                let mut game = Game::new(42);
                game.state = state;
                let mut gate = MovementGate::default();
                let mut held = [false; 4];
                held[i] = true;
                assert_eq!(
                    movement_with_pause(&mut game, &mut gate, held, false),
                    0.,
                    "{state:?}"
                );
                if state == State::Over {
                    game.start();
                } else {
                    movement_with_pause(&mut game, &mut gate, held, true);
                }
                assert_eq!(game.state, State::Playing);
                assert_eq!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
                held[i] = false;
                movement_with_pause(&mut game, &mut gate, held, false);
                held[i] = true;
                assert_ne!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
            }
        }
    }

    #[test]
    fn pause_suppression_is_per_binding_and_opposites_cancel() {
        let mut gate = MovementGate::default();
        assert_eq!(gate.axis([true, true, false, false], false), -1.);
        assert_eq!(gate.axis([true, true, false, false], true), 0.);
        assert_eq!(gate.axis([true, false, false, false], false), 0.);
        assert_eq!(gate.axis([true, true, false, false], false), -1.);
        assert_eq!(gate.axis([true, true, true, false], false), 0.);
        assert_eq!(gate.axis([false, true, true, false], false), 0.);
    }
    #[test]
    fn pause_suppresses_held_keys_until_release_and_fresh_press() {
        for i in 0..4 {
            let mut game = Game::new(42);
            let mut gate = MovementGate::default();
            let mut held = [false; 4];
            held[i] = true;
            assert_eq!(movement_with_pause(&mut game, &mut gate, held, true), 0.);
            assert_eq!(game.state, State::Playing);
            held[i] = false;
            movement_with_pause(&mut game, &mut gate, held, false);
            held[i] = true;
            assert_ne!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
            assert_eq!(movement_with_pause(&mut game, &mut gate, held, true), 0.);
            assert_eq!(game.state, State::Paused);
            assert_eq!(movement_with_pause(&mut game, &mut gate, held, true), 0.);
            assert_eq!(game.state, State::Playing);
            held[i] = false;
            assert_eq!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
            held[i] = true;
            assert_ne!(movement_with_pause(&mut game, &mut gate, held, false), 0.);
        }
    }
    #[test]
    fn score_text_identifies_both_sides() {
        let mut game = Game::new(42);
        assert_eq!(score_text(&game), "YOU 0 : 0 CPU");
        game.scores = [2, 7];
        assert_eq!(score_text(&game), "YOU 2 : 7 CPU");
    }
    #[test]
    fn benchmark_is_opt_in() {
        assert!(!benchmark_args(&[]));
        assert!(benchmark_args(&["--benchmark".into()]));
    }
    #[test]
    #[should_panic(expected = "benchmark and replay/capture modes are distinct")]
    fn rejects_capture_mixing() {
        benchmark_args(&["--benchmark".into(), "--scripted-test".into()]);
    }
    #[test]
    fn letterboxing_preserves_aspect() {
        assert_eq!(viewport(1800.0, 1072.0), (2.0, 0.0, 0.0));
        assert_eq!(viewport(1000.0, 536.0), (1.0, 50.0, 0.0));
        assert_eq!(viewport(900.0, 736.0), (1.0, 0.0, 100.0));
    }

    #[test]
    fn live_actions_drop_elapsed_and_remainder_then_fresh_time_steps() {
        let mut game = Game::new(42);
        let mut movement = MovementGate::default();
        let mut accumulator = 0.004;
        for (pause_pressed, restart_pressed, expected) in [
            (true, false, State::Playing),
            (true, false, State::Paused),
            (true, false, State::Playing),
            (false, true, State::Playing),
        ] {
            let before = game.state;
            if restart_pressed {
                restart(&mut game, &mut movement);
            }
            movement_with_pause(&mut game, &mut movement, [false; 4], pause_pressed);
            assert_eq!(game.state, expected);
            let player = game.player;
            let serve = game.serve;
            step_live_frame(&mut game, &mut accumulator, before, restart_pressed, 0.1, || 1.);
            assert_eq!((game.player, game.serve, accumulator), (player, serve, 0.));
            if game.state == State::Playing {
                step_live_frame(&mut game, &mut accumulator, State::Playing, false, 0.004, || 1.);
                assert_eq!(game.player, player);
                step_live_frame(&mut game, &mut accumulator, State::Playing, false, 0.006, || 1.);
                assert!(game.player > player);
            }
        }
    }
}

#[cfg(test)]
mod quick_tap_tests {
    use super::*;
    const STEP: f32 = 1. / 120.;

    fn frame(game: &mut Game, gate: &mut MovementGate, acc: &mut f32,
             held: [bool; 4], queue: &[KeyboardKey], elapsed: f32) {
        let mut fresh = [false; 4];
        for key in queue { record_movement_press(*key as u32, &mut fresh); }
        gate.sample_live(game, held, fresh, false);
        step_live_frame(game, acc, State::Playing, false, elapsed, || gate.next_axis());
        gate.finish_frame(game.state);
    }
    #[test]
    fn held_motion_aliases_and_opposing_queued_taps() {
        let mut game = Game::new(42);
        game.start();
        let mut movement = MovementGate::default();
        let mut acc = 0.;
        frame(&mut game, &mut movement, &mut acc, [false; 4], &[], 0.);
        let start = game.player;
        frame(&mut game, &mut movement, &mut acc, [false; 4],
              &[KeyboardKey::KEY_UP, KeyboardKey::KEY_W, KeyboardKey::KEY_S], STEP);
        assert_eq!(game.player, start);
        let mut expected = game.clone();
        for _ in 0..3 { expected.step(STEP, -1.); }
        frame(&mut game, &mut movement, &mut acc, [true, false, false, false],
              &[KeyboardKey::KEY_UP], 3.25 * STEP);
        assert_eq!(game.player, expected.player);
        frame(&mut game, &mut movement, &mut acc, [false; 4],
              &[KeyboardKey::KEY_W], STEP);
        assert_eq!(game.player, expected.player, "alias must not leave a tail");
    }

    #[test]
    fn pending_taps_do_not_survive_transitions() {
        for transition in 0..3 {
            let mut game = Game::new(42);
            game.start();
            let mut movement = MovementGate::default();
            let mut acc = 0.;
            frame(&mut game, &mut movement, &mut acc, [false; 4], &[], 0.);
            frame(&mut game, &mut movement, &mut acc, [false; 4], &[KeyboardKey::KEY_W], 0.);
            match transition {
                0 => lose_focus(&mut game, &mut movement, &mut acc),
                1 => movement.sample_live(&mut game, [false; 4], [false; 4], true),
                _ => restart(&mut game, &mut movement),
            }
            if game.state == State::Paused {
                movement.sample_live(&mut game, [false; 4], [false; 4], true);
            }
            let before = game.player;
            frame(&mut game, &mut movement, &mut acc, [false; 4], &[], 3.25 * STEP);
            assert_eq!(game.player, before);
        }
    }

    #[test]
    fn released_queued_taps_move_once_after_zero_step_frame() {
        let mut lost = Vec::new();
        for (key, expected_axis) in [(KeyboardKey::KEY_UP, -1.), (KeyboardKey::KEY_W, -1.),
                                     (KeyboardKey::KEY_DOWN, 1.), (KeyboardKey::KEY_S, 1.)] {
            let mut game = Game::new(42);
            game.start();
            let mut movement = MovementGate::default();
            let mut acc = 0.;
            let origin = game.player;
            let mut expected = game.clone();
            expected.step(STEP, expected_axis);
            frame(&mut game, &mut movement, &mut acc, [false; 4], &[], 0.);
            frame(&mut game, &mut movement, &mut acc, [false; 4], &[key], 0.25 * STEP);
            assert_eq!(game.player, origin);
            frame(&mut game, &mut movement, &mut acc, [false; 4], &[], 3. * STEP);
            if game.player != expected.player { lost.push((key, game.player, expected.player)); }
            let settled = game.player;
            frame(&mut game, &mut movement, &mut acc, [false; 4], &[], STEP);
            assert_eq!(game.player, settled);
        }
        assert!(lost.is_empty(), "{lost:?}");
    }
}

#[cfg(test)]
mod frame_and_queue_edges {
    use super::*;

    #[test]
    fn action_keys_do_not_fill_the_movement_press_queue() {
        let mut queued = [false; 4];
        record_movement_press(KeyboardKey::KEY_W as u32, &mut queued);
        for key in [
            KeyboardKey::KEY_SPACE,
            KeyboardKey::KEY_R,
            KeyboardKey::KEY_ESCAPE,
        ] {
            record_movement_press(key as u32, &mut queued);
            assert_eq!(queued, [false, true, false, false]);
        }
    }

    #[test]
    fn invalid_elapsed_time_neither_steps_nor_replaces_the_fractional_remainder() {
        let mut game = Game::new(42);
        game.start();
        let mut accumulator = 1. / 300.;
        for elapsed in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            step_live_frame(
                &mut game,
                &mut accumulator,
                State::Playing,
                false,
                elapsed,
                || panic!("invalid elapsed time must not sample input"),
            );
            assert_eq!(accumulator, 1. / 300.);
            assert_eq!(game.state, State::Playing);
        }
    }

    #[test]
    fn winning_point_stops_catch_up_and_discards_the_remaining_time() {
        let mut game = Game::new(42);
        game.start();
        game.scores = [6, 2];
        game.serve = 0.;
        game.ball.x = W + BALL - 1.;
        game.ball.y = H / 2.;
        game.ball.vx = 350.;
        game.ball.vy = 0.;
        let mut samples = 0;
        let mut accumulator = 0.;
        step_live_frame(
            &mut game,
            &mut accumulator,
            State::Playing,
            false,
            0.1,
            || {
                samples += 1;
                0.
            },
        );
        assert_eq!(game.scores, [7, 2]);
        assert_eq!(game.state, State::Over);
        assert_eq!(samples, 1);
        assert_eq!(accumulator, 0.);
    }
}

#[cfg(test)]
mod checked_reacquired_focus_actions {
    use super::*;

    #[test]
    fn queued_press_without_a_held_key_is_not_rearmed_on_focus_return() {
        let mut gate = ActionGate::default();
        let mut press = [false; 5];
        press[0] = true;
        gate.on_focus_loss();
        assert_eq!(gate.sample([false; 5], press), [false; 5]);
        assert_eq!(gate.sample([false; 5], press), [false; 5]);
        assert_eq!(gate.sample([false; 5], [false; 5]), [false; 5]);
        assert_eq!(gate.sample([false; 5], press), press);
    }

    #[test]
    fn previously_suppressed_queued_tap_requires_a_fresh_press() {
        let mut game = Game::new(42);
        game.start();
        let mut gate = MovementGate { was_playing: true, suppressed: [true, false, false, false], ..Default::default() };
        let pressed = [true, false, false, false];
        gate.sample_live(&mut game, [false; 4], pressed, false);
        assert_eq!(gate.next_axis(), 0.);
        gate.sample_live(&mut game, [false; 4], pressed, false);
        assert_eq!(gate.next_axis(), -1.);
        assert_eq!(gate.next_axis(), 0.);
    }
}
