//! Minimal WASM ABI: all simulation remains in pong-core; JS only draws and handles input.
use pong_core::*;
use std::cell::RefCell;
thread_local! {static GAME:RefCell<Game>=RefCell::new(Game::new(42));}
#[no_mangle]
pub extern "C" fn init(seed: u32) {
    GAME.with(|g| *g.borrow_mut() = Game::new(seed as u64));
}
#[no_mangle]
pub extern "C" fn start() {
    GAME.with(|g| g.borrow_mut().start());
}
#[no_mangle]
pub extern "C" fn toggle_pause() {
    GAME.with(|g| g.borrow_mut().toggle_pause());
}
#[no_mangle]
pub extern "C" fn pause() {
    GAME.with(|g| g.borrow_mut().pause());
}
#[no_mangle]
pub extern "C" fn step(dt: f32, input: f32) {
    GAME.with(|g| g.borrow_mut().step(dt, input));
}
#[no_mangle]
pub extern "C" fn value(index: u32) -> f32 {
    GAME.with(|g| {
        let g = g.borrow();
        match index {
            0 => g.player,
            1 => g.cpu,
            2 => g.ball.x,
            3 => g.ball.y,
            4 => g.scores[0] as f32,
            5 => g.scores[1] as f32,
            6 => match g.state {
                State::Ready => 0.,
                State::Playing => 1.,
                State::Paused => 2.,
                State::Over => 3.,
            },
            7 => g.serve,
            _ => 0.,
        }
    })
}

// Browser adapters own scheduling and canvas export, never the scenario timeline.
thread_local! {
    static SCENARIO: RefCell<pong_scenario::Scenario> = RefCell::default();
    static REPORT: RefCell<String> = RefCell::new(String::new());
}
#[no_mangle]
pub extern "C" fn demo_init() {
    init(pong_scenario::SEED as u32);
    SCENARIO.with(|s| *s.borrow_mut() = Default::default());
}
#[no_mangle]
pub extern "C" fn demo_step() {
    SCENARIO.with(|s| GAME.with(|g| s.borrow_mut().advance(&mut g.borrow_mut())));
}
#[no_mangle]
pub extern "C" fn demo_tick() -> u32 {
    SCENARIO.with(|s| s.borrow().tick())
}
#[no_mangle]
pub extern "C" fn demo_finished() -> bool {
    SCENARIO.with(|s| s.borrow().finished())
}
#[no_mangle]
pub extern "C" fn demo_capture_due() -> bool {
    pong_scenario::CAPTURE_TICKS.contains(&demo_tick())
}
/// Pointer valid until the next demo_report call; copy immediately in JS.
#[no_mangle]
pub extern "C" fn demo_report() -> *const u8 {
    REPORT.with(|r| {
        *r.borrow_mut() = SCENARIO.with(|s| GAME.with(|g| s.borrow().report(&g.borrow())));
        r.borrow().as_ptr()
    })
}
#[no_mangle]
pub extern "C" fn demo_report_len() -> usize {
    REPORT.with(|r| r.borrow().len())
}

#[cfg(test)]
mod demo_tests {
    use super::*;
    #[test]
    fn abi_fields_follow_simulation_during_pause_resume_and_restart() {
        let mut expected = Game::new(73);
        init(73);
        assert_eq!(value(6), 0.);
        assert_eq!(value(1234), 0., "unknown ABI slots return zero");
        start();
        expected.start();
        for _ in 0..20 {
            step(1. / 120., -1.);
            expected.step(1. / 120., -1.);
        }
        let snapshot = [
            expected.player,
            expected.cpu,
            expected.ball.x,
            expected.ball.y,
            expected.scores[0] as f32,
            expected.scores[1] as f32,
            1.,
            expected.serve,
        ];
        assert_eq!((0..8).map(value_for_test).collect::<Vec<_>>(), snapshot);
        pause();
        assert_eq!(value(6), 2.);
        step(0.02, 1.);
        assert_eq!(value(0), snapshot[0]);
        toggle_pause();
        step(0.02, 1.);
        assert_eq!(value(6), 1.);
        assert!(value(0) > snapshot[0]);
        start();
        assert_eq!([value(0), value(4), value(5)], [H / 2., 0., 0.]);
    }

    fn value_for_test(index: u32) -> f32 {
        value(index)
    }

    #[test]
    fn abi_reports_terminal_state_and_telemetry_length() {
        init(42);
        start();
        // A terminal Game is observable through state slot 6, regardless of winner.
        GAME.with(|game| {
            let mut game = game.borrow_mut();
            game.scores = [0, WIN];
            game.state = State::Over;
        });
        assert_eq!(value(6), 3.);
        assert_eq!(value(5), WIN as f32);
        let pointer = demo_report();
        assert!(!pointer.is_null());
        REPORT.with(|report| assert_eq!(demo_report_len(), report.borrow().len()));
        assert!(demo_report_len() > 0);
    }

    #[test]
    fn exported_replay_matches_shared_scenario() {
        let mut expected = Game::new(pong_scenario::SEED);
        let mut scenario = pong_scenario::Scenario::default();
        demo_init();
        let mut captures = Vec::new();
        while !demo_finished() {
            demo_step();
            scenario.advance(&mut expected);
            assert_eq!(demo_tick(), scenario.tick());
            if demo_capture_due() {
                captures.push(demo_tick());
            }
        }
        assert_eq!(captures, pong_scenario::CAPTURE_TICKS);
        demo_report();
        REPORT.with(|r| assert_eq!(*r.borrow(), scenario.report(&expected)));
        demo_step();
        assert_eq!(demo_tick(), pong_scenario::END_TICK);
        demo_init();
        assert_eq!(demo_tick(), 0);
    }
}
