use pong_low_level_common::App;
#[cfg(not(target_os = "macos"))]
use std::rc::Rc;
use std::{num::NonZeroU32, time::Instant};
#[cfg(target_os = "macos")]
mod appkit;
#[cfg(target_os = "macos")]
use appkit::KeyCode;
#[cfg(not(target_os = "macos"))]
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};
#[derive(Default)]
struct Frontend {
    focused: bool,
    app: App,
    movement_held: [bool; 4],
    pending_movement: [bool; 2],
    demo: Option<pong_scenario::Demo>,
    benchmarking: bool,
    benchmark: Option<pong_benchmark::Frames>,
    bench_scenario: pong_scenario::Scenario,
    bench_accumulator: f32,
    #[cfg(not(target_os = "macos"))]
    window: Option<Rc<Window>>,
    #[cfg(not(target_os = "macos"))]
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    last: Option<Instant>,
}
impl Frontend {
    fn movement_key(&mut self, key: KeyCode, pressed: bool) {
        let index = match key {
            KeyCode::KeyW => 0,
            KeyCode::ArrowUp => 1,
            KeyCode::KeyS => 2,
            KeyCode::ArrowDown => 3,
            _ => return,
        };
        let pair = index / 2 * 2;
        if pressed && !self.movement_held[pair] && !self.movement_held[pair + 1] {
            self.pending_movement[index / 2] = true;
        }
        self.movement_held[index] = pressed;
        self.app.up = self.movement_held[0] || self.movement_held[1];
        self.app.down = self.movement_held[2] || self.movement_held[3];
    }
    fn tick_live(&mut self, elapsed: f32) {
        let (up, down) = (self.app.up, self.app.down);
        let pending = &mut self.pending_movement;
        self.app.tick_with_axis(elapsed, || {
            let [tap_up, tap_down] = std::mem::take(pending);
            (down || tap_down) as u8 as f32 - (up || tap_up) as u8 as f32
        });
        if self.app.game.state != pong_low_level_common::State::Playing {
            self.pending_movement = [false; 2];
        }
    }
    fn clear_movement(&mut self) {
        self.movement_held = [false; 4];
        self.pending_movement = [false; 2];
        self.app.blur();
        self.last = None;
    }
    fn handle_focused_key(
        &mut self,
        focused: bool,
        key: KeyCode,
        pressed: bool,
        repeat: bool,
    ) -> bool {
        focused && self.handle_key(key, pressed, repeat)
    }
    fn handle_key(&mut self, key: KeyCode, pressed: bool, repeat: bool) -> bool {
        if self.app.game.state == pong_low_level_common::State::Over
            && pressed
            && !repeat
            && matches!(key, KeyCode::Space | KeyCode::KeyR)
        {
            self.clear_movement();
        }
        match key {
            key @ (KeyCode::KeyW | KeyCode::ArrowUp | KeyCode::KeyS | KeyCode::ArrowDown) => {
                if !pressed
                    || (!repeat && self.app.game.state == pong_low_level_common::State::Playing)
                {
                    self.movement_key(key, pressed);
                }
            }
            KeyCode::Space if pressed && !repeat => {
                let was_playing = self.app.game.state == pong_low_level_common::State::Playing;
                if !was_playing {
                    self.clear_movement();
                }
                self.app.action();
                if was_playing && self.app.game.state == pong_low_level_common::State::Paused {
                    self.clear_movement();
                }
            }
            KeyCode::KeyR if pressed && !repeat => {
                self.clear_movement();
                self.app.restart();
            }
            KeyCode::Escape if pressed => return true,
            _ => {}
        }
        false
    }
    fn advance_frame(&mut self) {
        let now = Instant::now();
        let elapsed = self
            .last
            .replace(now)
            .map_or(0., |t| (now - t).as_secs_f32());
        if self.benchmarking {
            self.bench_accumulator += elapsed.clamp(0., 0.1);
            while self.bench_accumulator >= pong_scenario::STEP {
                if self.bench_scenario.finished() {
                    self.bench_scenario = pong_scenario::Scenario::default();
                    self.app.game = pong_low_level_common::Game::new(pong_scenario::SEED);
                }
                self.bench_scenario.advance(&mut self.app.game);
                self.bench_accumulator -= pong_scenario::STEP;
            }
        } else if let Some(demo) = &mut self.demo {
            demo.advance(&mut self.app.game, elapsed);
        } else {
            self.tick_live(elapsed);
        }
    }
}
#[cfg(not(target_os = "macos"))]
impl ApplicationHandler for Frontend {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let w = Rc::new(
            el.create_window(
                Window::default_attributes()
                    .with_title("Pong softbuffer")
                    .with_inner_size(winit::dpi::LogicalSize::new(900., 500.)),
            )
            .unwrap(),
        );
        let ctx = softbuffer::Context::new(w.clone()).unwrap();
        self.surface = Some(softbuffer::Surface::new(&ctx, w.clone()).unwrap());
        if self.benchmarking {
            let size = w.inner_size();
            self.benchmark = Some(pong_benchmark::Frames::new(size.width, size.height));
            self.app.game = pong_low_level_common::Game::new(pong_scenario::SEED);
        }
        self.focused = w.has_focus();
        self.window = Some(w);
        self.last = Some(Instant::now());
    }
    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if !focused && self.demo.is_none() && !self.benchmarking {
                    self.clear_movement();
                }
            }
            WindowEvent::KeyboardInput { event, .. }
                if self.demo.is_none() && !self.benchmarking =>
            {
                let pressed = event.state == ElementState::Pressed;
                if let PhysicalKey::Code(key) = event.physical_key {
                    if self.handle_focused_key(self.focused, key, pressed, event.repeat) {
                        el.exit();
                    }
                }
            }
            WindowEvent::RedrawRequested => {
                self.advance_frame();
                let w = self.window.as_ref().unwrap();
                let size = w.inner_size();
                if let (Some(width), Some(height)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                {
                    let s = self.surface.as_mut().unwrap();
                    s.resize(width, height).unwrap();
                    let mut b = s.buffer_mut().unwrap();
                    pong_low_level_common::raster(&self.app, &mut b, size.width, size.height);
                    if let Some(path) = self.demo.as_mut().and_then(|d| d.capture_path()) {
                        pong_scenario::Demo::save_rgb(&path, &b, size.width, size.height);
                    }
                    b.present().unwrap();
                    // Callback boundary after CPU raster + present submission, not display time.
                    if let Some(bench) = &mut self.benchmark {
                        if bench.frame(size.width, size.height) {
                            println!("PONG_BENCHMARK {}", bench.report());
                            el.exit();
                        }
                    }
                }
                w.set_title(&self.app.title(if self.benchmarking {
                    "softbuffer / BENCHMARK"
                } else if self.demo.is_some() {
                    "softbuffer / SCRIPTED"
                } else {
                    "softbuffer / CPU"
                }));
                if self.demo.as_ref().is_some_and(|d| d.finished()) {
                    el.exit();
                }
            }
            _ => {}
        }
    }
    fn new_events(&mut self, _: &ActiveEventLoop, cause: winit::event::StartCause) {
        if matches!(
            cause,
            winit::event::StartCause::ResumeTimeReached { .. } | winit::event::StartCause::Init
        ) {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        el.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + std::time::Duration::from_millis(8),
        ));
    }
}
fn benchmark_args(args: &[String]) -> bool {
    let enabled = args.iter().any(|a| a == "--benchmark");
    assert!(
        !enabled || !args.iter().any(|a| a.starts_with("--scripted")),
        "benchmark and replay/capture modes are distinct"
    );
    enabled
}
#[cfg(not(target_os = "macos"))]
fn main() {
    let benchmarking = benchmark_args(&std::env::args().collect::<Vec<_>>());
    EventLoop::new()
        .unwrap()
        .run_app(&mut Frontend {
            demo: pong_scenario::Demo::from_args(),
            benchmarking,
            ..Frontend::default()
        })
        .unwrap();
}

#[cfg(target_os = "macos")]
fn main() {
    let benchmarking = benchmark_args(&std::env::args().collect::<Vec<_>>());
    appkit::run(Frontend {
        demo: pong_scenario::Demo::from_args(),
        benchmarking,
        ..Frontend::default()
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn benchmark_is_opt_in() {
        assert!(!benchmark_args(&[]));
        assert!(!benchmark_args(&["--scripted-test".into()]));
        assert!(benchmark_args(&["--benchmark".into()]));
    }
    #[test]
    #[should_panic(expected = "benchmark and replay/capture modes are distinct")]
    fn rejects_capture_mixing() {
        benchmark_args(&["--benchmark".into(), "--scripted-captures".into()]);
    }
}

#[cfg(test)]
mod movement_tests {
    use super::*;
    #[test]
    fn unfocused_key_actions_do_not_resume_or_restart() {
        let mut f = Frontend::default();
        f.app.game.start();
        f.app.game.scores = [3, 2];
        f.clear_movement();
        f.handle_focused_key(false, KeyCode::Space, true, false);
        assert_eq!(f.app.game.state, pong_low_level_common::State::Paused);
        f.handle_focused_key(false, KeyCode::KeyR, true, false);
        assert_eq!(f.app.game.state, pong_low_level_common::State::Paused);
        assert_eq!(f.app.game.scores, [3, 2]);
        f.handle_focused_key(true, KeyCode::Space, true, false);
        assert_eq!(f.app.game.state, pong_low_level_common::State::Playing);
    }
    #[test]
    fn active_restart_suppresses_movement_until_fresh_press() {
        let mut f = Frontend::default();
        f.app.game.start();
        f.handle_key(KeyCode::KeyW, true, false);
        assert!(f.app.up);
        f.handle_key(KeyCode::KeyR, true, false);
        assert!(!f.app.up);
        f.handle_key(KeyCode::KeyW, true, true);
        assert!(!f.app.up);
        f.handle_key(KeyCode::KeyW, false, false);
        f.handle_key(KeyCode::KeyW, true, false);
        assert!(f.app.up);
    }
    #[test]
    fn held_movement_does_not_carry_through_match_end_restart() {
        use pong_low_level_common::{State, BALL, H, W};
        for key in [
            KeyCode::KeyW,
            KeyCode::ArrowUp,
            KeyCode::KeyS,
            KeyCode::ArrowDown,
        ] {
            for restart in [KeyCode::Space, KeyCode::KeyR] {
                let mut f = Frontend::default();
                f.app.game.start();
                f.handle_key(key, true, false);
                f.app.game.scores = [6, 2];
                f.app.game.serve = 0.;
                f.app.game.ball.x = W + BALL - 1.;
                f.app.game.ball.y = H / 2.;
                f.app.game.ball.vx = 350.;
                f.app.game.ball.vy = 0.;
                f.app.game.step(0.02, 0.);
                assert_eq!(f.app.game.state, State::Over);
                f.handle_key(restart, true, false);
                assert_eq!(f.app.game.state, State::Playing);
                assert!(!f.app.up && !f.app.down, "{key:?} {restart:?}");
                f.handle_key(key, true, true);
                assert!(!f.app.up && !f.app.down);
                f.handle_key(key, false, false);
                f.handle_key(key, true, false);
                assert!(f.app.up || f.app.down);
            }
        }
    }

    #[test]
    fn nonplaying_presses_do_not_rearm_after_start() {
        use pong_low_level_common::State;
        for state in [State::Ready, State::Paused, State::Over] {
            for key in [
                KeyCode::KeyW,
                KeyCode::ArrowUp,
                KeyCode::KeyS,
                KeyCode::ArrowDown,
            ] {
                let mut f = Frontend::default();
                f.app.game.state = state;
                f.handle_key(key, true, false);
                f.handle_key(KeyCode::Space, true, false);
                assert_eq!(f.app.game.state, State::Playing);
                assert!(!f.app.up && !f.app.down, "{state:?} {key:?}");
                f.handle_key(key, true, true);
                assert!(!f.app.up && !f.app.down);
                f.handle_key(key, false, false);
                f.handle_key(key, true, false);
                assert!(f.app.up || f.app.down);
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
            let mut f = Frontend::default();
            f.handle_key(KeyCode::Space, true, false);
            f.handle_key(key, true, false);
            assert!(f.app.up || f.app.down);
            f.handle_key(KeyCode::Space, true, false);
            assert_eq!(f.app.game.state, pong_low_level_common::State::Paused);
            assert!(!f.app.up && !f.app.down);
            f.handle_key(KeyCode::Space, true, false);
            assert_eq!(f.app.game.state, pong_low_level_common::State::Playing);
            f.handle_key(key, true, true);
            assert!(!f.app.up && !f.app.down, "repeat restored held movement");
            f.handle_key(key, false, false);
            f.handle_key(key, true, false);
            assert!(f.app.up || f.app.down, "fresh press should move");
        }
    }
    #[test]
    fn action_keys_preserve_start_pause_restart_and_quit() {
        let mut f = Frontend::default();
        assert!(!f.handle_key(KeyCode::Space, false, false));
        assert_eq!(f.app.game.state, pong_low_level_common::State::Ready);
        f.handle_key(KeyCode::Space, true, false);
        assert_eq!(f.app.game.state, pong_low_level_common::State::Playing);
        f.handle_key(KeyCode::Space, true, true);
        assert_eq!(f.app.game.state, pong_low_level_common::State::Playing);
        f.handle_key(KeyCode::Space, true, false);
        assert_eq!(f.app.game.state, pong_low_level_common::State::Paused);
        f.handle_key(KeyCode::Space, true, false);
        assert_eq!(f.app.game.state, pong_low_level_common::State::Playing);
        f.app.game.scores = [2, 4];
        f.handle_key(KeyCode::KeyR, true, false);
        assert_eq!(f.app.game.scores, [0, 0]);
        assert!(f.handle_key(KeyCode::Escape, true, false));
    }
    #[test]
    fn aliases_remain_active_until_each_binding_releases() {
        for (a, b, up) in [
            (KeyCode::KeyW, KeyCode::ArrowUp, true),
            (KeyCode::KeyS, KeyCode::ArrowDown, false),
        ] {
            for (first, second) in [(a, b), (b, a)] {
                let mut f = Frontend::default();
                f.movement_key(first, true);
                f.movement_key(second, true);
                f.movement_key(first, false);
                assert!(
                    if up { f.app.up } else { f.app.down },
                    "other alias is still held"
                );
                f.movement_key(second, false);
                assert!(!f.app.up && !f.app.down);
            }
        }
    }
    #[test]
    fn repeats_opposites_and_focus_clear_are_safe() {
        let mut f = Frontend::default();
        f.movement_key(KeyCode::KeyW, true);
        f.movement_key(KeyCode::KeyW, true);
        f.movement_key(KeyCode::KeyW, false);
        assert!(!f.app.up);
        f.movement_key(KeyCode::ArrowUp, true);
        f.movement_key(KeyCode::KeyS, true);
        assert!(f.app.up && f.app.down);
        f.clear_movement();
        assert!(!f.app.up && !f.app.down);
        f.movement_key(KeyCode::KeyW, true);
        f.movement_key(KeyCode::KeyW, false);
        assert!(
            !f.app.up && !f.app.down,
            "blur must also clear alias storage"
        );
    }
}

#[cfg(test)]
mod transition_clock_adapter_test {
    use super::*;
    #[test]
    fn focused_restart_discards_stale_frame_then_advances() {
        let mut f = Frontend::default();
        f.handle_focused_key(true, KeyCode::KeyR, true, false);
        f.handle_focused_key(true, KeyCode::KeyS, true, false);
        assert!(f.app.down);
        f.app.tick(0.1);
        assert_eq!(f.app.game.player, 250.);
        f.app.tick(1. / 60.);
        assert!(f.app.game.player > 250.);
    }
}

#[cfg(test)]
mod combined_clock_candidate_tests {
    use super::*;
    use pong_low_level_common::State;
    fn redraw(f: &mut Frontend, elapsed: f32) {
        let elapsed = if f.last.replace(Instant::now()).is_some() {
            elapsed
        } else {
            0.
        };
        f.app.tick(elapsed);
    }
    #[test]
    fn fractional_ready_and_paused_elapsed_does_not_advance_after_start_or_resume() {
        let mut f = Frontend::default();
        for entering in [true, false] {
            if !entering {
                f.handle_focused_key(true, KeyCode::Space, true, false);
                assert_eq!(f.app.game.state, State::Paused);
            }
            f.app.tick(0.004);
            f.last = Some(Instant::now());
            f.handle_focused_key(true, KeyCode::Space, true, false);
            assert_eq!(f.app.game.state, State::Playing);
            redraw(&mut f, 0.1);
            f.handle_focused_key(true, KeyCode::KeyS, true, false);
            let before = f.app.game.player;
            redraw(&mut f, 0.005);
            assert_eq!(f.app.game.player, before);
            redraw(&mut f, 0.005);
            assert!(f.app.game.player > before);
        }
    }
    #[test]
    fn escape_and_repeated_actions_keep_existing_behavior() {
        let mut f = Frontend::default();
        assert!(!f.handle_focused_key(true, KeyCode::Space, true, true));
        assert_eq!(f.app.game.state, State::Ready);
        assert!(!f.handle_focused_key(true, KeyCode::KeyR, true, true));
        assert_eq!(f.app.game.state, State::Ready);
        assert!(f.handle_focused_key(true, KeyCode::Escape, true, false));
        assert!(f.handle_focused_key(true, KeyCode::Escape, true, true));
        assert!(!f.handle_focused_key(true, KeyCode::Escape, false, false));
        assert!(!f.handle_focused_key(false, KeyCode::Escape, true, false));
    }
    #[test]
    fn stale_time_is_discarded_once_for_start_resume_and_restart() {
        let mut f = Frontend::default();
        for key in [
            KeyCode::Space,
            KeyCode::Space,
            KeyCode::Space,
            KeyCode::KeyR,
        ] {
            f.last = Some(Instant::now());
            f.handle_focused_key(true, key, true, false);
            assert!(f.last.is_none());
            let before = f.app.game.player;
            redraw(&mut f, 0.1);
            assert_eq!(f.app.game.player, before);
            if f.app.game.state == State::Playing {
                f.handle_focused_key(true, KeyCode::KeyS, true, false);
                redraw(&mut f, 1. / 60.);
                assert!(f.app.game.player > before);
            }
        }
    }
}

#[cfg(test)]
mod quick_tap_tests {
    use super::*;
    const STEP: f32 = 1. / 120.;

    #[test]
    fn quick_press_then_release_survives_zero_step_and_moves_once_on_catch_up() {
        let mut lost = Vec::new();
        for (key, axis) in [
            (KeyCode::KeyW, -1.),
            (KeyCode::ArrowUp, -1.),
            (KeyCode::KeyS, 1.),
            (KeyCode::ArrowDown, 1.),
        ] {
            let mut f = Frontend::default();
            f.app.game.start();
            let initial = f.app.game.player;
            let mut expected = f.app.game.clone();
            expected.step(STEP, axis);
            f.handle_focused_key(true, key, true, false);
            f.handle_focused_key(true, key, false, false);
            f.tick_live(0.25 * STEP);
            assert_eq!(f.app.game.player, initial);
            f.tick_live(3. * STEP);
            if f.app.game.player != expected.player {
                lost.push((key, f.app.game.player, expected.player));
            }
            let settled = f.app.game.player;
            f.tick_live(STEP);
            assert_eq!(f.app.game.player, settled);
        }
        assert!(lost.is_empty(), "{lost:?}");
    }
}

#[cfg(test)]
mod quick_tap_guard_tests {
    use super::*;
    const STEP: f32 = 1. / 120.;

    #[test]
    fn held_keys_continue_and_aliases_do_not_create_a_tail() {
        let mut f = Frontend::default();
        f.app.game.start();
        let mut expected = f.app.game.clone();
        f.handle_key(KeyCode::KeyW, true, false);
        f.tick_live(3.25 * STEP);
        for _ in 0..3 {
            expected.step(STEP, -1.);
        }
        assert_eq!(f.app.game.player, expected.player);
        f.handle_key(KeyCode::ArrowUp, true, false);
        f.handle_key(KeyCode::KeyW, false, false);
        f.handle_key(KeyCode::ArrowUp, false, false);
        f.tick_live(STEP);
        assert_eq!(f.app.game.player, expected.player);
    }

    #[test]
    fn opposed_taps_cancel_and_transitions_clear_pending_movement() {
        let mut f = Frontend::default();
        f.app.game.start();
        let origin = f.app.game.player;
        for key in [KeyCode::KeyW, KeyCode::KeyS] {
            f.handle_key(key, true, false);
            f.handle_key(key, false, false);
        }
        f.tick_live(STEP);
        assert_eq!(f.app.game.player, origin);
        for transition in [None, Some(KeyCode::Space), Some(KeyCode::KeyR)] {
            f.handle_key(KeyCode::KeyW, true, false);
            f.handle_key(KeyCode::KeyW, false, false);
            if let Some(key) = transition {
                f.handle_key(key, true, false);
            } else {
                f.clear_movement();
            }
            if f.app.game.state == pong_low_level_common::State::Paused {
                f.handle_key(KeyCode::Space, true, false);
            }
            f.handle_key(KeyCode::KeyW, true, true);
            f.tick_live(STEP);
            f.tick_live(3.25 * STEP);
            assert_eq!(f.app.game.player, origin);
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod renderer_adapter_tests {
    use super::*;
    use winit::platform::x11::EventLoopBuilderExtX11;

    #[test]
    #[ignore = "requires an authenticated private X11 test display"]
    fn frontend_draws_and_restores_after_its_own_focus_callbacks() {
        #[derive(Default)]
        struct Check {
            frontend: Frontend,
            passed: bool,
        }
        impl ApplicationHandler for Check {
            fn resumed(&mut self, el: &ActiveEventLoop) {
                let f = &mut self.frontend;
                f.benchmarking = true;
                f.resumed(el);
                f.resumed(el);
                let id = f.window.as_ref().unwrap().id();
                assert!(f.benchmark.is_some());
                f.last = Some(Instant::now() - std::time::Duration::from_millis(25));
                f.window_event(el, id, WindowEvent::RedrawRequested);
                assert!(f.bench_scenario.tick() > 0);
                let mut fixture = pong_low_level_common::Game::new(pong_scenario::SEED);
                while !f.bench_scenario.finished() {
                    f.bench_scenario.advance(&mut fixture);
                }
                f.last = Some(Instant::now() - std::time::Duration::from_millis(25));
                f.window_event(el, id, WindowEvent::RedrawRequested);
                assert!(!f.bench_scenario.finished());
                let benchmark_state = f.app.game.state;
                f.window_event(el, id, WindowEvent::Focused(false));
                assert_eq!(f.app.game.state, benchmark_state);
                f.benchmark = None;
                f.benchmarking = false;
                f.app.restart();
                f.window_event(el, id, WindowEvent::Focused(true));
                assert!(f.focused);
                let before = f.app.game.player;
                f.handle_focused_key(true, KeyCode::KeyW, true, false);
                f.last = Some(Instant::now() - std::time::Duration::from_millis(25));
                f.window_event(el, id, WindowEvent::RedrawRequested);
                assert_eq!(f.app.game.player, before, "restart discards the first elapsed interval");
                f.last = Some(Instant::now() - std::time::Duration::from_millis(25));
                f.window_event(el, id, WindowEvent::RedrawRequested);
                assert!(f.app.game.player < before);
                f.handle_focused_key(true, KeyCode::KeyW, false, false);
                let stopped = f.app.game.player;
                f.last = Some(Instant::now() - std::time::Duration::from_millis(25));
                f.window_event(el, id, WindowEvent::RedrawRequested);
                assert_eq!(f.app.game.player, stopped);
                f.handle_focused_key(true, KeyCode::ArrowDown, true, false);
                f.last = Some(Instant::now() - std::time::Duration::from_millis(25));
                f.window_event(el, id, WindowEvent::RedrawRequested);
                assert!(f.app.game.player > stopped);
                f.handle_focused_key(true, KeyCode::ArrowDown, false, false);
                f.window_event(el, id, WindowEvent::Focused(false));
                assert!(!f.focused);
                assert_eq!(f.app.game.state, pong_low_level_common::State::Paused);
                f.handle_focused_key(f.focused, KeyCode::Space, true, false);
                assert_eq!(f.app.game.state, pong_low_level_common::State::Paused);
                f.window_event(el, id, WindowEvent::Focused(true));
                f.handle_focused_key(f.focused, KeyCode::Space, true, false);
                assert_eq!(f.app.game.state, pong_low_level_common::State::Playing);
                f.app.game.state = pong_low_level_common::State::Over;
                f.handle_focused_key(true, KeyCode::KeyR, false, false);
                f.handle_focused_key(true, KeyCode::KeyR, true, true);
                assert_eq!(f.app.game.state, pong_low_level_common::State::Over);
                f.window_event(el, id, WindowEvent::RedrawRequested);
                f.handle_focused_key(true, KeyCode::KeyR, true, false);
                assert_eq!(f.app.game.state, pong_low_level_common::State::Playing);
                f.about_to_wait(el);
                self.passed = true;
                f.window_event(el, id, WindowEvent::CloseRequested);
            }

            fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
        }
        let mut check = Check::default();
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        builder.build().unwrap().run_app(&mut check).unwrap();
        assert!(check.passed);
    }
}

#[cfg(test)]
mod unknown_movement_key_tests {
    use super::*;

    #[test]
    fn a_nonmovement_key_cannot_replace_a_queued_movement_tap() {
        let mut f = Frontend::default();
        f.app.game.start();
        let initial = f.app.game.player;
        f.movement_key(KeyCode::ArrowUp, true);
        f.movement_key(KeyCode::ArrowUp, false);
        f.movement_key(KeyCode::Escape, true);
        f.movement_key(KeyCode::Escape, false);
        f.tick_live(pong_scenario::STEP);
        let moved = f.app.game.player;
        assert!(moved < initial);
        f.tick_live(pong_scenario::STEP);
        assert_eq!(f.app.game.player, moved);
    }
}
