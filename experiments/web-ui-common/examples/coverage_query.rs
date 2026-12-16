// Test-only entry point. These helpers do not ship with the game.
#[cfg(target_arch = "wasm32")]
use pong_web_ui_common::Session;

#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn default_session_is_scripted() -> u32 {
    let mut session = Session::default();
    session.start();
    (session.game.state != pong_core::State::Playing) as u32
}

#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn drive_default_replay() -> u32 {
    let mut session = Session::default();
    if session.completed_demo_exports().is_some() {
        return u32::MAX;
    }
    for _ in 0..1600 {
        session.tick(1.0 / 120.0);
    }
    match session.completed_demo_exports() {
        Some(result) => ((result.reports.len() as u32) << 16) | result.captures.len() as u32,
        None => 0,
    }
}

fn main() {}
