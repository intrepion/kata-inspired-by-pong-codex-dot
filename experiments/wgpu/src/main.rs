mod renderer;
use pong_core::{Game, State, H, W};
use renderer::Renderer;
use std::{sync::Arc, time::Instant};
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};
fn window_title(game: &Game) -> String {
    let status = match game.state {
        State::Ready => "Ready", State::Playing => "Playing", State::Paused => "Paused",
        State::Over if game.scores[0] > game.scores[1] => "YOU WIN",
        State::Over if game.scores[1] > game.scores[0] => "CPU WINS",
        State::Over => "Match over",
    };
    format!("Pong raw wgpu | YOU {} : {} CPU | {} | Arrows/W/S • Enter restart • Space pause", game.scores[0], game.scores[1], status)
}
fn benchmark_args(args: &[String]) -> bool {
    let enabled = args.iter().any(|a| a == "--benchmark");
    assert!(
        !enabled || !args.iter().any(|a| a.starts_with("--scripted")),
        "benchmark and replay/capture modes are distinct"
    );
    enabled
}
#[derive(Default)]
struct MovementInput {
    held: [bool; 4],
    pending: [bool; 2],
}
impl MovementInput {
    fn key(&mut self, key: KeyCode, pressed: bool) {
        let binding = match key {
            KeyCode::ArrowUp => 0,
            KeyCode::KeyW => 1,
            KeyCode::ArrowDown => 2,
            KeyCode::KeyS => 3,
            _ => return,
        };
        let first = binding / 2 * 2;
        if pressed && !self.held[first] && !self.held[first + 1] {
            self.pending[binding / 2] = true;
        }
        self.held[binding] = pressed;
    }
    fn axis(&self) -> f32 {
        (self.held[2] || self.held[3]) as u8 as f32 - (self.held[0] || self.held[1]) as u8 as f32
    }
    fn step(&mut self, game: &mut Game) {
        let pending = std::mem::take(&mut self.pending);
        let axis = if pending == [false; 2] {
            self.axis()
        } else {
            (pending[1] || self.held[2] || self.held[3]) as u8 as f32
                - (pending[0] || self.held[0] || self.held[1]) as u8 as f32
        };
        game.step(1.0 / 120.0, axis);
    }

    fn clear(&mut self) {
        self.held = [false; 4];
        self.pending = [false; 2];
    }
}
fn handle_key(
    game: &mut Game,
    movement: &mut MovementInput,
    key: KeyCode,
    pressed: bool,
    repeat: bool,
) -> bool {
    if !pressed || (!repeat && game.state == State::Playing) {
        movement.key(key, pressed);
    }
    let previous = game.state;
    match key {
        KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::KeyR if pressed && !repeat => {
            movement.clear();
            game.start();
        }
        KeyCode::Space if pressed && !repeat => {
            if game.state == State::Ready {
                game.start();
            } else {
                let was_playing = game.state == State::Playing;
                game.toggle_pause();
                if was_playing && game.state == State::Paused {
                    movement.clear();
                }
            }
        }
        KeyCode::Escape if pressed => return true,
        _ => {}
    }
    if previous == State::Over && game.state == State::Playing {
        movement.clear();
    }
    false
}

fn handle_focused_key(
    game: &mut Game,
    movement: &mut MovementInput,
    focused: bool,
    key: KeyCode,
    pressed: bool,
    repeat: bool,
) -> bool {
    focused && handle_key(game, movement, key, pressed, repeat)
}

fn handle_live_key(game: &mut Game, movement: &mut MovementInput, focused: bool, key: KeyCode, pressed: bool, repeated: bool, acc: &mut f32, last: &mut Instant, now: Instant) -> bool {
    let before = game.state;
    let quit = handle_focused_key(game, movement, focused, key, pressed, repeated);
    let restart = focused && pressed && !repeated && matches!(key, KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::KeyR);
    if before != game.state || restart { *acc = 0.; *last = now; }
    quit
}
fn handle_live_focus(game: &mut Game, movement: &mut MovementInput, focused: bool, acc: &mut f32, last: &mut Instant, now: Instant) {
    if !focused { movement.clear(); game.pause(); }
    *acc = 0.;
    *last = now;
}

struct App {
    focused: bool,
    benchmarking: bool,
    benchmark: Option<pong_benchmark::Frames>,
    scenario: pong_scenario::Scenario,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    game: Game,
    demo: Option<pong_scenario::Demo>,
    movement: MovementInput,
    last: Instant,
    acc: f32,
    failed: bool,
}
impl ApplicationHandler for App {
    fn resumed(&mut self, e: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let w = Arc::new(
            e.create_window(
                Window::default_attributes()
                    .with_title("Pong raw wgpu")
                    .with_inner_size(winit::dpi::LogicalSize::new(W, H)),
            )
            .unwrap(),
        );
        self.renderer = Some(pollster::block_on(Renderer::new(
            w.clone(),
            self.benchmarking,
        )));
        self.focused = w.has_focus();
        self.window = Some(w);
        self.last = Instant::now();
    }
    fn window_event(&mut self, e: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => e.exit(),
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if self.demo.is_none() && !self.benchmarking {
                    handle_live_focus(&mut self.game, &mut self.movement, focused, &mut self.acc, &mut self.last, Instant::now());
                }
            }
            WindowEvent::Resized(s) => {
                if s.width > 0 && s.height > 0 {
                    if let Some(p) = self.renderer.as_mut() {
                        if let Err(err) = p.resize(s.width, s.height) {
                            eprintln!("Resize: {err}");
                            e.exit();
                        }
                    }
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if self.demo.is_none() && !self.benchmarking =>
            {
                let pressed = event.state == ElementState::Pressed;
                if let PhysicalKey::Code(k) = event.physical_key {
                    if handle_live_key(
                        &mut self.game,
                        &mut self.movement,
                        self.focused,
                        k,
                        pressed,
                        event.repeat,
                        &mut self.acc,
                        &mut self.last,
                        Instant::now(),
                    ) {
                        e.exit();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                if let Some(demo) = &mut self.demo {
                    demo.advance(&mut self.game, (now - self.last).as_secs_f32());
                } else {
                    self.acc += (now - self.last).as_secs_f32().min(0.1);
                }
                self.last = now;
                while self.acc >= 1.0 / 120.0 {
                    if self.benchmarking {
                        if self.scenario.finished() {
                            self.scenario = pong_scenario::Scenario::default();
                            self.game = Game::new(pong_scenario::SEED);
                        }
                        self.scenario.advance(&mut self.game);
                    } else {
                        self.movement.step(&mut self.game);
                    }
                    self.acc -= 1.0 / 120.0;
                }
                if let Some(p) = self.renderer.as_mut() {
                    let capture = self.demo.as_mut().and_then(|d| d.capture_path());
                    match p.render(&self.game, capture.as_deref()) {
                        Ok(true) if self.benchmarking => {
                            let (width, height) = p.dimensions();
                            let frames = self
                                .benchmark
                                .get_or_insert_with(|| pong_benchmark::Frames::new(width, height));
                            if frames.frame(width, height) {
                                println!("PONG_BENCHMARK {}", frames.report());
                                e.exit();
                                return;
                            }
                        }
                        Ok(_) => {}
                        Err(err) => {
                            eprintln!("Render: {err}");
                            self.failed = true;
                            e.exit();
                            return;
                        }
                    }
                }
                if self.demo.as_ref().is_some_and(|d| d.finished()) {
                    e.exit();
                }
                if let Some(w) = &self.window {
                    w.set_title(&window_title(&self.game));
                }
            }
            _ => {}
        }
    }
    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}
fn main() {
    let benchmarking = benchmark_args(&std::env::args().collect::<Vec<_>>());
    let e = EventLoop::new().unwrap();
    e.set_control_flow(ControlFlow::Poll);
    let mut a = App {
        focused: false,
        benchmarking,
        benchmark: None,
        scenario: pong_scenario::Scenario::default(),
        window: None,
        renderer: None,
        game: Game::new(pong_scenario::SEED),
        demo: pong_scenario::Demo::from_args(),
        movement: MovementInput::default(),
        last: Instant::now(),
        acc: 0.0,
        failed: false,
    };
    e.run_app(&mut a).unwrap();
    if a.failed {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod benchmark_tests {
    use super::benchmark_args;
    #[test]
    fn opt_in_only() {
        assert!(!benchmark_args(&[]));
        assert!(benchmark_args(&["--benchmark".into()]));
    }
    #[test]
    #[should_panic(expected = "distinct")]
    fn reject_combined_modes() {
        benchmark_args(&["--benchmark".into(), "--scripted-test".into()]);
    }
}

#[cfg(test)]
mod movement_tests {
    use super::*;
    #[test]
    fn focus_changes_discard_stalled_time_and_clear_movement() {
        use std::time::Duration;
        let mut game=Game::new(42);game.start();let mut movement=MovementInput::default();movement.key(KeyCode::KeyW,true);
        let base=Instant::now();let mut last=base;let mut acc=0.007;let lost=base+Duration::from_millis(50);
        handle_live_focus(&mut game,&mut movement,false,&mut acc,&mut last,lost);
        assert_eq!(game.state,State::Paused);assert_eq!(movement.axis(),0.);assert_eq!(acc,0.);assert_eq!(last,lost);
        let regained=lost+Duration::from_secs(4);
        handle_live_focus(&mut game,&mut movement,true,&mut acc,&mut last,regained);
        assert_eq!(game.state,State::Paused);assert_eq!(acc,0.);assert_eq!(last,regained);
    }
    #[test]
    fn action_transitions_discard_old_clock_time() {
        use std::time::Duration;
        let mut game=Game::new(42);let mut movement=MovementInput::default();let base=Instant::now();let mut last=base;let mut acc=0.007;
        let start=base+Duration::from_secs(1);
        handle_live_key(&mut game,&mut movement,true,KeyCode::Enter,true,false,&mut acc,&mut last,start);
        assert_eq!(game.state,State::Playing);assert_eq!(acc,0.);assert_eq!(last,start);
        acc=0.007;let pause=start+Duration::from_millis(20);
        handle_live_key(&mut game,&mut movement,true,KeyCode::Space,true,false,&mut acc,&mut last,pause);
        assert_eq!(game.state,State::Paused);assert_eq!(acc,0.);assert_eq!(last,pause);
        acc=0.006;let resume=pause+Duration::from_secs(3);
        handle_live_key(&mut game,&mut movement,true,KeyCode::Space,true,false,&mut acc,&mut last,resume);
        assert_eq!(game.state,State::Playing);assert_eq!(acc,0.);assert_eq!(last,resume);
        acc=0.006;let restart=resume+Duration::from_millis(10);
        handle_live_key(&mut game,&mut movement,true,KeyCode::NumpadEnter,true,false,&mut acc,&mut last,restart);
        assert_eq!(acc,0.);assert_eq!(last,restart);
        acc=0.004;
        handle_live_key(&mut game,&mut movement,true,KeyCode::KeyW,true,false,&mut acc,&mut last,restart+Duration::from_millis(1));
        handle_live_key(&mut game,&mut movement,false,KeyCode::KeyR,true,false,&mut acc,&mut last,restart+Duration::from_millis(2));
        handle_live_key(&mut game,&mut movement,true,KeyCode::KeyR,true,true,&mut acc,&mut last,restart+Duration::from_millis(3));
        assert_eq!(acc,0.004);assert_eq!(last,restart,"ignored or movement input must not reset timing");
    }
    #[test]
    fn escape_repeat_behavior_is_preserved() {
        let mut game = Game::new(42);
        let mut movement = MovementInput::default();
        assert!(!handle_focused_key(&mut game, &mut movement, false, KeyCode::Escape, true, false));
        assert!(handle_focused_key(&mut game, &mut movement, true, KeyCode::Escape, true, true));
        assert!(!handle_focused_key(&mut game, &mut movement, true, KeyCode::Escape, false, false));
        assert!(handle_focused_key(&mut game, &mut movement, true, KeyCode::Escape, true, false));
    }
    #[test]
    fn repeated_movement_after_focus_loss_cannot_rearm() {
        for key in [KeyCode::KeyW,KeyCode::ArrowUp,KeyCode::KeyS,KeyCode::ArrowDown] {
            let mut game=Game::new(42);game.start();let mut movement=MovementInput::default();
            handle_focused_key(&mut game,&mut movement,true,key,true,false);assert_ne!(movement.axis(),0.);
            game.pause();movement.clear();
            handle_focused_key(&mut game,&mut movement,false,key,true,true);assert_eq!(movement.axis(),0.);
            handle_focused_key(&mut game,&mut movement,true,KeyCode::Space,true,false);assert_eq!(game.state,State::Playing);
            handle_focused_key(&mut game,&mut movement,true,key,true,true);assert_eq!(movement.axis(),0.,"repeat {key:?}");
            handle_focused_key(&mut game,&mut movement,true,key,false,false);
            handle_focused_key(&mut game,&mut movement,true,key,true,false);assert_ne!(movement.axis(),0.);
        }
    }
    #[test]
    fn title_identifies_winner_and_resets() {
        use pong_core::BALL;
        let mut game = Game::new(42);
        assert!(window_title(&game).contains("YOU 0 : 0 CPU | Ready"));
        game.start(); assert!(window_title(&game).contains("Playing"));
        game.pause(); assert!(window_title(&game).contains("Paused"));
        for (scores, x, vx, expected) in [([6, 2], W + BALL - 1., 350., "YOU 7 : 2 CPU | YOU WIN"), ([2, 6], -BALL + 1., -350., "YOU 2 : 7 CPU | CPU WINS")] {
            game.start(); game.scores = scores; game.serve = 0.;
            game.ball.x = x; game.ball.y = H / 2.; game.ball.vx = vx; game.ball.vy = 0.;
            game.step(0.02, 0.);
            assert!(window_title(&game).contains(expected));
            game.start(); assert!(window_title(&game).contains("YOU 0 : 0 CPU | Playing"));
        }
        game.state = State::Over; game.scores = [7, 7];
        assert!(window_title(&game).contains("Match over"));
    }
    #[test]
    fn unfocused_key_actions_do_not_resume_or_restart() {
        let mut game = Game::new(42);
        game.start();
        game.scores = [3, 2];
        game.pause();
        let mut movement = MovementInput::default();
        handle_focused_key(&mut game, &mut movement, false, KeyCode::Space, true, false);
        assert_eq!(game.state, State::Paused);
        handle_focused_key(&mut game, &mut movement, false, KeyCode::KeyR, true, false);
        assert_eq!(game.state, State::Paused);
        assert_eq!(game.scores, [3, 2]);
        handle_focused_key(&mut game, &mut movement, true, KeyCode::Space, true, false);
        assert_eq!(game.state, State::Playing);
    }
    #[test]
    fn keypad_enter_starts_and_ignores_repeat_release_and_unfocused_input() {
        let mut game = Game::new(42);
        let mut movement = MovementInput::default();
        handle_focused_key(&mut game, &mut movement, false, KeyCode::NumpadEnter, true, false);
        assert_eq!(game.state, State::Ready);
        handle_key(&mut game, &mut movement, KeyCode::NumpadEnter, false, false);
        handle_key(&mut game, &mut movement, KeyCode::NumpadEnter, true, true);
        assert_eq!(game.state, State::Ready);
        handle_key(&mut game, &mut movement, KeyCode::NumpadEnter, true, false);
        assert_eq!(game.state, State::Playing);
        game.scores = [3, 2];
        handle_key(&mut game, &mut movement, KeyCode::NumpadEnter, true, true);
        assert_eq!(game.scores, [3, 2]);
        handle_key(&mut game, &mut movement, KeyCode::NumpadEnter, true, false);
        assert_eq!(game.scores, [0, 0]);
    }
    #[test]
    fn active_restart_clears_held_movement_until_fresh_press() {
        for restart in [KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::KeyR] {
            let mut game = Game::new(42);
            game.start();
            let mut movement = MovementInput::default();
            handle_key(&mut game, &mut movement, KeyCode::KeyW, true, false);
            handle_key(&mut game, &mut movement, restart, true, false);
            assert_eq!(movement.axis(), 0.);
            handle_key(&mut game, &mut movement, KeyCode::KeyW, true, true);
            assert_eq!(movement.axis(), 0.);
            handle_key(&mut game, &mut movement, KeyCode::KeyW, false, false);
            handle_key(&mut game, &mut movement, KeyCode::KeyW, true, false);
            assert_eq!(movement.axis(), -1.);
        }
    }
    #[test]
    fn held_movement_does_not_carry_through_match_end_restart() {
        use pong_core::{Ball, BALL, H, W};
        for key in [
            KeyCode::KeyW,
            KeyCode::ArrowUp,
            KeyCode::KeyS,
            KeyCode::ArrowDown,
        ] {
            for restart in [KeyCode::Enter, KeyCode::NumpadEnter, KeyCode::KeyR] {
                let mut game = Game::new(42);
                game.start();
                let mut input = MovementInput::default();
                handle_key(&mut game, &mut input, key, true, false);
                game.scores = [6, 2];
                game.serve = 0.;
                game.ball = Ball {
                    x: W + BALL - 1.,
                    y: H / 2.,
                    vx: 350.,
                    vy: 0.,
                };
                game.step(0.02, 0.);
                assert_eq!(game.state, State::Over);
                handle_key(&mut game, &mut input, restart, true, false);
                assert_eq!(game.state, State::Playing);
                assert_eq!(input.axis(), 0., "{key:?} {restart:?}");
                handle_key(&mut game, &mut input, key, true, true);
                assert_eq!(input.axis(), 0.);
                handle_key(&mut game, &mut input, key, false, false);
                handle_key(&mut game, &mut input, key, true, false);
                assert_ne!(input.axis(), 0.);
            }
        }
    }

    #[test]
    fn nonplaying_presses_do_not_rearm_after_start() {
        for state in [State::Ready, State::Paused, State::Over] {
            for key in [
                KeyCode::KeyW,
                KeyCode::ArrowUp,
                KeyCode::KeyS,
                KeyCode::ArrowDown,
            ] {
                let mut game = Game::new(42);
                game.state = state;
                let mut movement = MovementInput::default();
                handle_key(&mut game, &mut movement, key, true, false);
                handle_key(&mut game, &mut movement, KeyCode::Enter, true, false);
                assert_eq!(game.state, State::Playing);
                assert_eq!(movement.axis(), 0., "{state:?} {key:?}");
                handle_key(&mut game, &mut movement, key, true, true);
                assert_eq!(movement.axis(), 0.);
                handle_key(&mut game, &mut movement, key, false, false);
                handle_key(&mut game, &mut movement, key, true, false);
                assert_ne!(movement.axis(), 0.);
            }
        }
    }

    #[test]
    fn explicit_pause_clears_movement_until_fresh_press() {
        for key in [
            KeyCode::KeyW,
            KeyCode::ArrowUp,
            KeyCode::KeyS,
            KeyCode::ArrowDown,
        ] {
            let mut game = Game::new(42);
            let mut movement = MovementInput::default();
            handle_key(&mut game, &mut movement, KeyCode::Enter, true, false);
            handle_key(&mut game, &mut movement, key, true, false);
            assert_ne!(movement.axis(), 0.);
            handle_key(&mut game, &mut movement, KeyCode::Space, true, false);
            assert_eq!(game.state, State::Paused);
            assert_eq!(movement.axis(), 0.);
            handle_key(&mut game, &mut movement, KeyCode::Space, true, false);
            assert_eq!(game.state, State::Playing);
            handle_key(&mut game, &mut movement, key, true, true);
            assert_eq!(movement.axis(), 0., "repeat must not restore cleared input");
            handle_key(&mut game, &mut movement, key, false, false);
            handle_key(&mut game, &mut movement, key, true, false);
            assert_ne!(movement.axis(), 0., "fresh press must move");
        }
    }
    #[test]
    fn action_keys_keep_start_pause_restart_and_quit_behavior() {
        let mut game = Game::new(42);
        let mut movement = MovementInput::default();
        assert!(!handle_key(
            &mut game,
            &mut movement,
            KeyCode::Space,
            false,
            false
        ));
        assert_eq!(game.state, State::Ready);
        handle_key(&mut game, &mut movement, KeyCode::Space, true, false);
        assert_eq!(game.state, State::Playing);
        handle_key(&mut game, &mut movement, KeyCode::Space, true, true);
        assert_eq!(game.state, State::Playing);
        handle_key(&mut game, &mut movement, KeyCode::Space, true, false);
        assert_eq!(game.state, State::Paused);
        handle_key(&mut game, &mut movement, KeyCode::Space, true, false);
        assert_eq!(game.state, State::Playing);
        game.scores = [2, 4];
        handle_key(&mut game, &mut movement, KeyCode::KeyR, true, false);
        assert_eq!(game.scores, [0, 0]);
        assert!(handle_key(
            &mut game,
            &mut movement,
            KeyCode::Escape,
            true,
            false
        ));
    }
    #[test]
    fn aliases_release_independently_in_both_orders() {
        for (a, b, axis) in [
            (KeyCode::ArrowUp, KeyCode::KeyW, -1.),
            (KeyCode::ArrowDown, KeyCode::KeyS, 1.),
        ] {
            for (first, second) in [(a, b), (b, a)] {
                let mut input = MovementInput::default();
                input.key(first, true);
                input.key(second, true);
                input.key(first, false);
                assert_eq!(input.axis(), axis);
                input.key(second, false);
                assert_eq!(input.axis(), 0.);
            }
        }
    }
    #[test]
    fn repeat_opposite_and_focus_clear() {
        let mut input = MovementInput::default();
        input.key(KeyCode::KeyW, true);
        input.key(KeyCode::KeyW, true);
        assert_eq!(input.axis(), -1.);
        input.key(KeyCode::ArrowDown, true);
        assert_eq!(input.axis(), 0.);
        input.clear();
        assert_eq!(input.axis(), 0.);
        input.key(KeyCode::KeyW, false);
        assert_eq!(input.axis(), 0.);
    }
}

#[cfg(test)]
mod quick_tap_audit {
    use super::*;
    const STEP: f32 = 1.0 / 120.0;
    fn sample(game: &mut Game, movement: &mut MovementInput, acc: &mut f32, elapsed: f32) {
        *acc += elapsed.min(0.1);
        // Same fixed-step held-axis sampling as live RedrawRequested (not replay/benchmark).
        while *acc >= STEP {
            movement.step(game);
            *acc -= STEP;
        }
    }
    #[test]
    fn held_control_advances_every_catch_up_step() {
        let mut game = Game::new(42); game.start();
        let mut expected = game.clone();
        let mut movement = MovementInput::default();
        let mut acc = 0.;
        handle_focused_key(&mut game, &mut movement, true, KeyCode::KeyW, true, false);
        sample(&mut game, &mut movement, &mut acc, 3.25 * STEP);
        for _ in 0..3 { expected.step(STEP, -1.); }
        assert_eq!(game.player, expected.player);
    }
    #[test]
    fn released_before_first_step_should_move_once_on_catch_up() {
        let mut lost = Vec::new();
        for (key, axis) in [(KeyCode::KeyW, -1.), (KeyCode::ArrowUp, -1.),
                            (KeyCode::KeyS, 1.), (KeyCode::ArrowDown, 1.)] {
            let mut game = Game::new(42); game.start();
            let mut expected = game.clone();
            expected.step(STEP, axis);
            let initial = game.player;
            let mut movement = MovementInput::default();
            let mut last = Instant::now();
            let now = last;
            let mut acc = 0.;
            for pressed in [true, false] {
                handle_live_key(&mut game, &mut movement, true, key, pressed, false, &mut acc, &mut last, now);
            }
            sample(&mut game, &mut movement, &mut acc, 0.25 * STEP);
            assert_eq!(game.player, initial);
            sample(&mut game, &mut movement, &mut acc, 3. * STEP);
            if game.player != expected.player { lost.push((key, game.player, expected.player)); }
            let settled = game.player;
            sample(&mut game, &mut movement, &mut acc, STEP);
            assert_eq!(game.player, settled);
        }
        assert!(lost.is_empty(), "{lost:?}");
    }

    #[test]
    fn aliases_do_not_enqueue_a_tail_and_opposites_cancel() {
        let mut game = Game::new(42);
        game.start();
        let mut movement = MovementInput::default();
        let mut acc = 0.;
        handle_focused_key(&mut game, &mut movement, true, KeyCode::KeyW, true, false);
        sample(&mut game, &mut movement, &mut acc, STEP);
        let settled = game.player;
        for (key, pressed) in [(KeyCode::ArrowUp, true), (KeyCode::KeyW, false),
                               (KeyCode::ArrowUp, false)] {
            handle_focused_key(&mut game, &mut movement, true, key, pressed, false);
        }
        sample(&mut game, &mut movement, &mut acc, STEP);
        for key in [KeyCode::KeyW, KeyCode::KeyS] {
            for pressed in [true, false] {
                handle_focused_key(&mut game, &mut movement, true, key, pressed, false);
            }
        }
        sample(&mut game, &mut movement, &mut acc, STEP);
        assert_eq!(game.player, settled);
    }

    #[test]
    fn transitions_discard_pending_taps_and_repeat_cannot_requeue() {
        for transition in 0..3 {
            let mut game = Game::new(42);
            game.start();
            let initial = game.player;
            let mut movement = MovementInput::default();
            let mut acc = 0.;
            let mut last = Instant::now();
            let now = last;
            for pressed in [true, false] {
                handle_focused_key(&mut game, &mut movement, true, KeyCode::KeyW, pressed, false);
            }
            match transition {
                0 => handle_live_focus(&mut game, &mut movement, false, &mut acc, &mut last, now),
                1 => { handle_focused_key(&mut game, &mut movement, true, KeyCode::Space, true, false); }
                _ => { handle_focused_key(&mut game, &mut movement, true, KeyCode::KeyR, true, false); }
            }
            if game.state == State::Paused {
                handle_focused_key(&mut game, &mut movement, true, KeyCode::Space, true, false);
            }
            handle_focused_key(&mut game, &mut movement, true, KeyCode::KeyW, true, true);
            sample(&mut game, &mut movement, &mut acc, 3.25 * STEP);
            assert_eq!(game.player, initial, "transition={transition}");
        }
    }
}


#[cfg(test)]
mod mixed_input_contract {
    use super::*;

    #[test]
    fn fresh_opposite_tap_cancels_a_held_alias_for_one_step() {
        for (held, tapped, direction) in [
            (KeyCode::KeyW, KeyCode::KeyS, -1.0),
            (KeyCode::KeyS, KeyCode::KeyW, 1.0),
            (KeyCode::ArrowUp, KeyCode::KeyS, -1.0),
            (KeyCode::ArrowDown, KeyCode::KeyW, 1.0),
        ] {
            let mut game = Game::new(21);
            game.start();
            let mut movement = MovementInput::default();
            movement.key(held, true);
            movement.step(&mut game);
            let before = game.player;
            movement.key(tapped, true);
            movement.key(tapped, false);
            movement.step(&mut game);
            assert_eq!(game.player, before);
            movement.step(&mut game);
            assert!((game.player - before) * direction > 0.0);
        }
    }
}
