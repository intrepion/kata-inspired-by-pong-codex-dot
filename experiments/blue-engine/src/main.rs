use blue_engine::{prelude::*, primitive_shapes::square};
use pong_core::*;
use std::time::Instant;

#[cfg(any(feature = "windowed", test))]
fn benchmark_args(args: &[String]) -> bool {
    let enabled = args.iter().any(|a| a == "--benchmark");
    assert!(
        !enabled || !args.iter().any(|a| a.starts_with("--scripted")),
        "benchmark and replay/capture modes are distinct"
    );
    enabled
}
#[cfg(any(feature = "windowed", test))]
#[derive(Default)]
struct MovementGate {
    suppressed: [bool; 4],
    was_playing: bool,
    held: [bool; 2],
    pending: [bool; 2],
}
#[cfg(feature = "windowed")]
const MOVEMENT_KEYS: [KeyCode; 4] = [KeyCode::KeyW, KeyCode::ArrowUp, KeyCode::KeyS, KeyCode::ArrowDown];
#[cfg(any(feature = "windowed", test))]
#[derive(Default)]
struct ActionGate { suppressed: [bool; 5], resample: bool }
#[cfg(any(feature = "windowed", test))]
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
#[cfg(any(feature = "windowed", test))]
impl MovementGate {
    fn next_axis(&mut self) -> f32 {
        let [up, down] = std::mem::take(&mut self.pending);
        (self.held[1] || down) as u8 as f32 - (self.held[0] || up) as u8 as f32
    }
    fn sample_live(&mut self, state: State, held: [bool; 4], fresh: [bool; 4], changed: bool) {
        let active = state == State::Playing && self.was_playing && !changed;
        let was_held = self.held;
        let blocked = self.suppressed;
        sample_movement(state, self, held, changed);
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
    fn axis(&mut self, held: [bool; 4], entering_pause: bool) -> f32 {
        for (blocked, down) in self.suppressed.iter_mut().zip(held) {
            *blocked = down && (entering_pause || *blocked);
        }
        let active = std::array::from_fn::<_, 4, _>(|i| held[i] && !self.suppressed[i]);
        self.held = [active[0] || active[1], active[2] || active[3]];
        self.held[1] as u8 as f32 - self.held[0] as u8 as f32
    }
}
#[cfg(any(feature = "windowed", test))]
impl MovementGate {
    fn finish_frame(&mut self, state: State) {
        self.was_playing &= state == State::Playing;
        if !self.was_playing { self.pending = [false; 2]; }
    }
}
#[cfg(any(feature = "windowed", test))]
fn sample_movement(state: State, gate: &mut MovementGate, held: [bool; 4], entering_pause: bool) -> f32 {
    let playing = state == State::Playing;
    let suppress = entering_pause || !playing || !gate.was_playing;
    gate.was_playing = playing;
    gate.axis(held, suppress)
}
#[cfg(any(feature = "windowed", test))]
fn restart(game: &mut Game, gate: &mut MovementGate) { gate.was_playing = false; game.start(); }
#[cfg(any(feature = "windowed", test))]
fn apply_live_actions(
    game: &mut Game,
    movement: &mut MovementGate,
    actions: [bool; 5],
) -> bool {
    let before = game.state;
    if actions[0] || actions[4] {
        if game.state == State::Paused {
            game.toggle_pause();
        } else if game.state != State::Playing {
            game.start();
        }
    }
    if actions[1] {
        restart(game, movement);
    }
    if actions[2] {
        game.toggle_pause();
    }
    if actions[3] {
        game.pause();
    }
    actions[1] || before != game.state
}
#[cfg(any(feature = "windowed", test))]
fn step_live_frame(game: &mut Game, accumulator: &mut f32, changed: bool, elapsed: f32, mut axis: impl FnMut() -> f32) {
    if changed || game.state != State::Playing {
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
#[cfg(any(feature = "windowed", test))]
fn status_label(game: &Game) -> &'static str {
    match game.state {
        State::Ready => "Ready", State::Playing => "Playing", State::Paused => "Paused",
        State::Over if game.scores[0] > game.scores[1] => "YOU WIN",
        State::Over if game.scores[1] > game.scores[0] => "CPU WINS",
        State::Over => "Match over",
    }
}
fn court_message(game: &Game) -> Option<&'static str> {
    match game.state {
        State::Ready => Some("READY"), State::Playing => None, State::Paused => Some("PAUSED"),
        State::Over if game.scores[0] > game.scores[1] => Some("YOU WIN"),
        State::Over if game.scores[1] > game.scores[0] => Some("CPU WINS"),
        State::Over => Some("OVER"),
    }
}
fn zero_score_parts(score: u32) -> [(f32, f32, f32, f32); 4] {
    let visible = if score == 0 { 1. } else { 0. };
    [
        (0., 0., 2. * visible, 18.),
        (6., 0., 2. * visible, 18.),
        (2., 0., 4. * visible, 2.),
        (2., 16., 4. * visible, 2.),
    ]
}
fn glyph(ch: u8) -> [u8; 7] {
    match ch {
        b'A'=>[14,17,17,31,17,17,17], b'C'=>[14,17,16,16,16,17,14],
        b'D'=>[30,17,17,17,17,17,30], b'E'=>[31,16,16,30,16,16,31],
        b'I'=>[14,4,4,4,4,4,14], b'M'=>[17,27,21,21,17,17,17], b'N'=>[17,25,21,19,17,17,17],
        b'O'=>[14,17,17,17,17,17,14], b'P'=>[30,17,17,30,16,16,16],
        b'R'=>[30,17,17,30,20,18,17], b'S'=>[15,16,16,14,1,1,30],
        b'T'=>[31,4,4,4,4,4,4], b'U'=>[17,17,17,17,17,17,14], b'V'=>[17,17,17,17,17,10,4],
        b'W'=>[17,17,17,21,21,21,10], b'Y'=>[17,17,10,4,4,4,4],
        _=>[0;7],
    }
}
// Each row of a five-column glyph has at most three contiguous runs.
fn glyph_runs(bits: u8) -> [Option<(usize, usize)>; 3] {
    let mut runs = [None; 3];
    let mut count = 0;
    let mut col = 0;
    while col < 5 {
        if bits & (1 << (4-col)) == 0 { col += 1; continue; }
        let start = col;
        while col < 5 && bits & (1 << (4-col)) != 0 { col += 1; }
        runs[count] = Some((start, col-start));
        count += 1;
    }
    runs
}
fn score_label_parts() -> Vec<(f32, f32, f32, f32)> {
    let mut parts = Vec::new();
    for (left, text) in [(330., b"YOU"), (500., b"CPU")] {
        for (ch, character) in text.iter().enumerate() {
            for (row, bits) in glyph(*character).iter().enumerate() {
                for (start, len) in glyph_runs(*bits).into_iter().flatten() {
                    parts.push((left + (ch * 6 + start) as f32 * 2., 45. + row as f32 * 2., len as f32 * 2., 2.));
                }
            }
        }
    }
    parts
}
fn hint_message(state: State) -> &'static str {
    match state {
        State::Ready => "ENTER TO START",
        State::Paused => "SPACE TO RESUME",
        State::Over => "ENTER TO RESTART",
        State::Playing => "",
    }
}
fn hint_state_changed(previous: &mut Option<State>, current: State) -> bool {
    if *previous == Some(current) {
        return false;
    }
    *previous = Some(current);
    true
}
fn hint_parts(message: &str) -> Vec<(f32, f32, f32, f32)> {
    let mut parts = Vec::new();
    let left = (W - message.len() as f32 * 12.) / 2.;
    for (ch, character) in message.bytes().enumerate() {
        for (row, bits) in glyph(character).iter().enumerate() {
            for (start, len) in glyph_runs(*bits).into_iter().flatten() {
                parts.push((left + (ch * 6 + start) as f32 * 2., 202. + row as f32 * 2., len as f32 * 2., 2.));
            }
        }
    }
    parts
}
fn rect(engine: &mut Engine, name: &str, x: f32, y: f32, width: f32, height: f32, z: f32) {
    if let Some(object) = engine.objects.get_mut(name) {
        // Hide zero-sized score markers without creating a singular inverse matrix.
        object.set_visibility(width > 0. && height > 0.);
        if width <= 0. || height <= 0. {
            return;
        }
        // Blue Engine's square spans -1..1 and Y points up; pong-core uses top-down pixels.
        // set_scale is multiplicative in Blue Engine 0.10; resize resets the matrix.
        object.resize([width / 2., height / 2., 1.]);
        object.set_position([x + width / 2. - W / 2., H / 2. - y - height / 2., z]);
    }
}
#[cfg(all(feature = "windowed", feature = "capture-headless"))]
compile_error!("Use --no-default-features --features capture-headless for headless export");
fn main() -> Result<(), blue_engine::error::Error> {
    #[cfg(feature = "capture-headless")]
    assert!(
        !std::env::args().any(|a| a == "--benchmark"),
        "benchmark requires windowed build"
    );
    #[cfg(feature = "windowed")]
    let benchmarking = benchmark_args(&std::env::args().collect::<Vec<_>>());
    #[cfg(feature = "windowed")]
    let mut benchmark: Option<pong_benchmark::Frames> = None;
    #[cfg(feature = "windowed")]
    let mut benchmark_done = false;
    #[cfg(feature = "windowed")]
    let mut scenario = pong_scenario::Scenario::default();
    #[cfg(all(pong_blue_coverage_fixture, feature = "windowed"))]
    coverage_fixture::prime_scenario_if_requested(&mut scenario, benchmarking);
    let mut engine = Engine::new_config(EngineSettings {
        width: if cfg!(feature = "capture-headless") {
            1024
        } else {
            1000
        },
        height: if cfg!(feature = "capture-headless") {
            640
        } else {
            680
        },
        title: "Pong Blue Engine",
        present_mode: blue_engine::wgpu::PresentMode::AutoVsync,
        ..Default::default()
    })?;
    #[cfg(all(pong_blue_coverage_fixture, feature = "capture-headless"))]
    coverage_fixture::check_rect_if_requested(&mut engine);
    engine.renderer.set_clear_color(0.047, 0.129, 0.118, 1.);
    for name in ["court", "player", "cpu", "ball"] {
        square(
            name,
            ObjectSettings::default(),
            &mut engine.renderer,
            &mut engine.objects,
        )?;
        let color = if name == "court" {
            [0.082, 0.247, 0.216]
        } else {
            [0.85, 1., 0.68]
        };
        engine
            .objects
            .get_mut(name)
            .unwrap()
            .set_color(color[0], color[1], color[2], 1.);
    }
    engine
        .objects
        .get_mut("ball")
        .unwrap()
        .set_color(1., 1., 1., 1.);
    rect(&mut engine, "court", 0., 0., W, H, -0.1);
    for i in 0..18 {
        let name = format!("net-{i}");
        square(
            &name,
            ObjectSettings::default(),
            &mut engine.renderer,
            &mut engine.objects,
        )?;
        engine
            .objects
            .get_mut(name.as_str())
            .unwrap()
            .set_color(0.27, 0.43, 0.35, 1.);
        rect(&mut engine, &name, 449., i as f32 * 28., 2., 12., 0.);
    }
    for side in 0..2 {
        for part in 0..4 {
            let name = format!("score-zero-{side}-{part}");
            square(&name, ObjectSettings::default(), &mut engine.renderer, &mut engine.objects)?;
            engine.objects.get_mut(name.as_str()).unwrap().set_color(0.85, 1., 0.68, 1.);
            rect(&mut engine, &name, 0., 0., 0., 0., 0.);
        }
        for point in 0..WIN {
            let name = format!("score-{side}-{point}");
            square(
                &name,
                ObjectSettings::default(),
                &mut engine.renderer,
                &mut engine.objects,
            )?;
            engine
                .objects
                .get_mut(name.as_str())
                .unwrap()
                .set_color(0.85, 1., 0.68, 1.);
            rect(&mut engine, &name, 0., 0., 0., 0., 0.);
        }
    }
    // Score ownership is static; create the label runs once, not every frame.
    for (i, (x, y, width, height)) in score_label_parts().into_iter().enumerate() {
        let name = format!("score-label-{i}");
        square(&name, ObjectSettings::default(), &mut engine.renderer, &mut engine.objects)?;
        engine.objects.get_mut(name.as_str()).unwrap().set_color(0.85, 1., 0.68, 1.);
        rect(&mut engine, &name, x, y, width, height, 0.);
    }
    square("status-panel", ObjectSettings::default(), &mut engine.renderer, &mut engine.objects)?;
    engine.objects.get_mut("status-panel").unwrap().set_color(0.047, 0.129, 0.118, 1.);
    rect(&mut engine, "status-panel", 0., 0., 0., 0., 0.1);
    // Reuse fixed rectangles for the glyph runs instead of allocating GPU objects per frame.
    for i in 0..8*7*3 {
        let name = format!("status-{i}");
        square(&name, ObjectSettings::default(), &mut engine.renderer, &mut engine.objects)?;
        engine.objects.get_mut(name.as_str()).unwrap().set_color(1., 0.75, 0.32, 1.);
        rect(&mut engine, &name, 0., 0., 0., 0., 0.1);
    }
    let hints = [State::Ready, State::Paused, State::Over].map(|state| hint_parts(hint_message(state)));
    let hint_capacity = hints.iter().map(Vec::len).max().unwrap_or(0);
    square("hint-panel", ObjectSettings::default(), &mut engine.renderer, &mut engine.objects)?;
    engine.objects.get_mut("hint-panel").unwrap().set_color(0.047, 0.129, 0.118, 1.);
    rect(&mut engine, "hint-panel", 0., 0., 0., 0., 0.1);
    for i in 0..hint_capacity {
        let name = format!("hint-{i}");
        square(&name, ObjectSettings::default(), &mut engine.renderer, &mut engine.objects)?;
        engine.objects.get_mut(name.as_str()).unwrap().set_color(0.85, 1., 0.68, 1.);
        rect(&mut engine, &name, 0., 0., 0., 0., 0.2);
    }
    let mut game = Game::new(pong_scenario::SEED);
    let mut demo = pong_scenario::Demo::from_args();
    #[cfg(feature = "windowed")]
    if demo.as_ref().is_some_and(|d| d.captures_enabled()) {
        engine.renderer.enable_window_captures();
    }
    #[cfg(feature = "capture-headless")]
    assert!(demo.is_some(), "headless export requires --scripted-test");
    #[cfg(feature = "capture-headless")]
    let mut pending: Option<(std::path::PathBuf, u8)> = None;

    let mut previous = Instant::now();
    let mut previous_hint_state = None;
    #[cfg(feature = "windowed")]
    let mut accumulator = 0.;
    #[cfg(feature = "windowed")]
    let mut movement_gate = MovementGate::default();
    #[cfg(feature = "windowed")]
    let mut action_gate = ActionGate::default();
    #[cfg(feature = "windowed")]
    let mut title = String::new();
    #[cfg(feature = "windowed")]
    let mut dimensions = (0, 0);
    #[cfg(feature = "capture-headless")]
    {
        engine.camera.set_projection(Projection::Orthographic {
            zoom: (W + 30.).max((H + 30.) * 1.6),
        });
        engine.camera.update_view_projection(&mut engine.renderer);
    }
    #[cfg(all(pong_blue_coverage_fixture, feature = "windowed"))]
    let mut pending_test_winner = std::env::var_os("PONG_BLUE_TEST_WINNER").is_some();
    engine.update_loop(move |engine| {
        let now = Instant::now();
        let dt = now.duration_since(previous).as_secs_f32().min(0.1);
        previous = now;
        #[cfg(feature = "windowed")]
        if engine.renderer.window_capture_pending() { return; }
        #[cfg(feature = "capture-headless")]
        if let Some((path, remaining)) = &mut pending {
            if *remaining > 0 { *remaining -= 1; return; }
            let rgba = &engine.renderer.headless_texture_data;
            let (width, height) = (engine.renderer.config.width, engine.renderer.config.height);
            assert_eq!(rgba.len(), width as usize * height as usize * 4);
            use blue_engine::wgpu::TextureFormat;
            let format = engine.renderer.config.format;
            #[cfg(pong_blue_coverage_fixture)]
            let (rgba, format) = coverage_fixture::readback(rgba, format);
            let bgra = match format {
                TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => true,
                TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => false,
                other => panic!("Unsupported app-frame format {other:?}"),
            };
            let rgb: Vec<u32> = rgba.as_chunks::<4>().0.iter().map(|p| { let (r,b) = if bgra {(p[2],p[0])} else {(p[0],p[2])}; (u32::from(r)<<16)|(u32::from(p[1])<<8)|u32::from(b) }).collect();
            pong_scenario::Demo::save_rgb(path, &rgb, width, height);
            pending = None;
        }
        if demo.as_ref().is_some_and(|d| d.finished()) { std::process::exit(0); }
        if let Some(demo) = &mut demo { demo.advance(&mut game, dt); }
        #[cfg(feature = "windowed")]
        if benchmarking {
            accumulator+=dt;
            while accumulator>=pong_scenario::STEP {
                if scenario.finished() { scenario=pong_scenario::Scenario::default();game=Game::new(pong_scenario::SEED); }
                scenario.advance(&mut game);
                accumulator-=pong_scenario::STEP;
            }
        }
        #[cfg(feature="windowed")]
        if demo.is_none() && !benchmarking {
        let focused = engine.window.as_ref().is_some_and(|window| window.has_focus());
        if !focused {
            action_gate.on_focus_loss();
            let input = &engine.simple_input;
            let held = [input.key_held(KeyCode::KeyW), input.key_held(KeyCode::ArrowUp), input.key_held(KeyCode::KeyS), input.key_held(KeyCode::ArrowDown)];
            movement_gate.sample_live(State::Paused, held, [false; 4], true);
            game.pause();
            accumulator = 0.;
        } else {
            let input = &engine.simple_input;
            let keys = [KeyCode::Enter, KeyCode::KeyR, KeyCode::Space, KeyCode::Escape, KeyCode::NumpadEnter];
            let actions = action_gate.sample(keys.map(|key| input.key_held(key)), keys.map(|key| input.key_pressed(key)));
            let changed = apply_live_actions(&mut game, &mut movement_gate, actions);
            // The press edge is still available if a release already cleared the held snapshot.
            movement_gate.sample_live(game.state, MOVEMENT_KEYS.map(|key| input.key_held(key)),
                MOVEMENT_KEYS.map(|key| input.key_pressed(key)), changed);
            step_live_frame(&mut game, &mut accumulator, changed, dt, || movement_gate.next_axis());
            movement_gate.finish_frame(game.state);
        }
        }
        #[cfg(feature = "windowed")]
        if let Some(window) = engine.window.as_ref() {
            let size = window.inner_size();
            if size.width > 0 && size.height > 0 && dimensions != (size.width, size.height) {
                dimensions = (size.width, size.height);
                let aspect = size.width as f32 / size.height as f32;
                engine.camera.set_projection(Projection::Orthographic { zoom: (W + 30.).max((H + 30.) * aspect) });
                engine.camera.update_view_projection(&mut engine.renderer);
            }
            let next = format!("Pong Blue Engine | YOU {} : {} CPU | {} | Enter: play | W/S/arrows | Space: pause | R: restart",game.scores[0],game.scores[1],status_label(&game));
            if title != next { window.set_title(&next); title = next; }
        }
        rect(engine, "player", 32., game.player-PADDLE_H/2., PADDLE_W, PADDLE_H, 0.);
        rect(engine, "cpu", W-44., game.cpu-PADDLE_H/2., PADDLE_W, PADDLE_H, 0.);
        // Keep the ball in front of the net and paddles, but behind status panels.
        rect(engine, "ball", game.ball.x-BALL, game.ball.y-BALL, BALL*2., BALL*2., 0.05);
        for side in 0..2 {
            for (part, (x, y, width, height)) in zero_score_parts(game.scores[side]).into_iter().enumerate() {
                rect(engine, &format!("score-zero-{side}-{part}"), 330. + side as f32 * 170. + x, 20. + y, width, height, 0.);
            }
            for point in 0..WIN {
            let name = format!("score-{side}-{point}");
            let width = if point < game.scores[side] { 8. } else { 0. };
            rect(engine, &name, 330.+side as f32*170.+point as f32*12., 20., width, 18., 0.);
        }}
        let message = court_message(&game).unwrap_or("");
        let left = (W - message.len() as f32 * 24.) / 2.;
        rect(engine, "status-panel", left-8., 152., if message.is_empty() {0.} else {message.len() as f32*24.+16.}, 44., 0.1);
        for i in 0..8*7*3 {
            let ch = i / 21; let row = i / 3 % 7; let run = i % 3;
            let segment = message.as_bytes().get(ch).and_then(|c| glyph_runs(glyph(*c)[row])[run]);
            let (x, width) = segment.map_or((0., 0.), |(start, len)| (left + ch as f32*24. + start as f32*4., len as f32*4.));
            rect(engine, &format!("status-{i}"), x, 160. + row as f32*4., width, if width > 0. {4.} else {0.}, 0.2);
        }
        #[cfg(all(pong_blue_coverage_fixture, feature = "windowed"))]
        if pending_test_winner && game.state == State::Playing {
            pending_test_winner = false;
            game.scores = [WIN - 1, 0];
            game.serve = 0.;
            game.ball.x = W + BALL - 1.;
            game.ball.vx = 350.;
            game.ball.vy = 0.;
        }
        if hint_state_changed(&mut previous_hint_state, game.state) {
            let hint = hint_message(game.state);
            let hint_left = (W - hint.len() as f32 * 12.) / 2.;
            rect(engine, "hint-panel", hint_left - 5., 198., if hint.is_empty() { 0. } else { hint.len() as f32 * 12. + 10. }, 22., 0.1);
            let parts = match game.state {
                State::Ready => Some(&hints[0]),
                State::Paused => Some(&hints[1]),
                State::Over => Some(&hints[2]),
                State::Playing => None,
            };
            for i in 0..hint_capacity {
                let (x, y, width, height) = parts.and_then(|p| p.get(i)).copied().unwrap_or((0., 0., 0., 0.));
                rect(engine, &format!("hint-{i}"), x, y, width, height, 0.2);
            }
        }
        #[cfg(feature="windowed")]
        if benchmarking && !benchmark_done {
            let (width,height)=(engine.renderer.config.width,engine.renderer.config.height);
            let frames=benchmark.get_or_insert_with(||pong_benchmark::Frames::new(width,height));
            if frames.frame(width,height) {
                benchmark_done=true;
                println!("PONG_BENCHMARK {}",frames.report());
                engine.window.close_engine();
            }
        }
        #[cfg(feature = "windowed")]
        if let Some(path) = demo.as_mut().and_then(|d| d.capture_path()) {
            engine.renderer.request_window_capture(path);
        }
        #[cfg(feature = "capture-headless")]
        if let Some(path) = demo.as_mut().and_then(|d| d.capture_path()) {
            // Rendering precedes changed-object upload in the framework loop.
            pending = Some((path, 1));
        }
    })?;
    // Blue Engine drops its window before camera/object GPU references. Keep the
    // native display alive until all renderer-owned resources have been dropped.
    #[cfg(feature = "windowed")]
    {
        let window_lifetime = engine.window.window.clone();
        drop(engine);
        drop(window_lifetime);
    }
    Ok(())
}

#[cfg(test)]
mod benchmark_tests {
    use super::benchmark_args;
    #[test]
    fn active_restart_suppresses_movement_until_fresh_press() {
        use super::*;
        let mut game = Game::new(42); game.start();
        let mut gate = MovementGate::default();
        sample_movement(game.state, &mut gate, [false; 4], false);
        let held = [true, false, false, false];
        assert_eq!(sample_movement(game.state, &mut gate, held, false), -1.);
        restart(&mut game, &mut gate);
        assert_eq!(sample_movement(game.state, &mut gate, held, false), 0.);
        sample_movement(game.state, &mut gate, [false; 4], false);
        assert_eq!(sample_movement(game.state, &mut gate, held, false), -1.);
    }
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
mod input_tests {
    use super::*;
    #[test]
    fn live_actions_drop_elapsed_and_remainder_then_fresh_time_steps() {
        let mut game = Game::new(42);
        let mut movement = MovementGate::default();
        let mut accumulator = 0.004;
        for (key, expected) in [
            (0, State::Playing),
            (2, State::Paused),
            (2, State::Playing),
            (1, State::Playing),
        ] {
            let mut actions = [false; 5];
            actions[key] = true;
            let changed = apply_live_actions(&mut game, &mut movement, actions);
            assert!(changed);
            assert_eq!(game.state, expected);
            let player = game.player;
            let serve = game.serve;
            step_live_frame(&mut game, &mut accumulator, changed, 0.1, || 1.);
            assert_eq!((game.player, game.serve, accumulator), (player, serve, 0.));
            if game.state == State::Playing {
                step_live_frame(&mut game, &mut accumulator, false, 0.004, || 1.);
                assert_eq!(game.player, player);
                step_live_frame(&mut game, &mut accumulator, false, 0.006, || 1.);
                assert!(game.player > player);
            }
        }
    }
    #[test]
    fn hint_geometry_updates_on_first_frame_and_state_transitions_only() {
        let mut previous = None;
        for state in [State::Ready, State::Playing, State::Paused, State::Playing, State::Over, State::Playing] {
            assert!(hint_state_changed(&mut previous, state));
            assert!(!hint_state_changed(&mut previous, state));
        }
    }
    #[test]
    fn court_hints_match_state_and_have_visible_glyphs() {
        for (state, expected) in [(State::Ready, "ENTER TO START"), (State::Paused, "SPACE TO RESUME"), (State::Over, "ENTER TO RESTART")] {
            assert_eq!(hint_message(state), expected);
            for ch in expected.bytes().filter(|ch| *ch != b' ') {
                assert!(glyph(ch).iter().any(|row| *row != 0), "missing glyph {}", ch as char);
            }
            assert!(!hint_parts(expected).is_empty());
        }
        assert_eq!(hint_message(State::Playing), "");
        assert!(hint_parts("").is_empty());
    }
    #[test]
    fn score_labels_cover_both_sides_below_the_pips() {
        let parts = score_label_parts();
        assert!(parts.iter().any(|(x, _, _, _)| *x < W / 2.));
        assert!(parts.iter().any(|(x, _, _, _)| *x > W / 2.));
        assert!(parts.iter().all(|(x, y, width, height)| *x >= 330. && *x + *width <= 536. && *y >= 45. && *y + *height <= 59.));
    }
    #[test]
    fn zero_score_outline_hides_for_positive_scores() {
        assert_eq!(zero_score_parts(0), [(0., 0., 2., 18.), (6., 0., 2., 18.), (2., 0., 4., 2.), (2., 16., 4., 2.)]);
        for score in [1, 7] {
            assert!(zero_score_parts(score).iter().all(|part| part.2 == 0.));
        }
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
    }
    #[test]
    fn keypad_enter_is_independently_gated_on_focus_return() {
        let mut gate = ActionGate::default();
        gate.on_focus_loss();
        gate.sample([true,false,false,false,false], [true,false,false,false,false]);
        assert_eq!(gate.sample([true,false,false,false,true], [false,false,false,false,true]), [false,false,false,false,true]);
        gate.on_focus_loss();
        gate.sample([false,false,false,false,true], [false,false,false,false,true]);
        assert_eq!(gate.sample([true,false,false,false,true], [true,false,false,false,false]), [true,false,false,false,false]);
    }
    #[test]
    fn status_names_winner_and_clears_after_restart() {
        let mut game = Game::new(42);
        assert_eq!(status_label(&game), "Ready");
        game.start(); assert_eq!(status_label(&game), "Playing");
        game.pause(); assert_eq!(status_label(&game), "Paused");
        for (scores, x, vx, expected) in [([6, 2], W + BALL - 1., 350., "YOU WIN"), ([2, 6], -BALL + 1., -350., "CPU WINS")] {
            game.start(); game.scores = scores; game.serve = 0.; game.ball.x = x; game.ball.y = H / 2.; game.ball.vx = vx; game.ball.vy = 0.;
            game.step(0.02, 0.); assert_eq!(status_label(&game), expected);
            game.start(); assert_eq!(status_label(&game), "Playing");
        }
    }
    #[test]
    fn court_messages_cover_states_and_glyph_runs() {
        let mut game = Game::new(42);
        assert_eq!(court_message(&game), Some("READY"));
        game.start(); assert_eq!(court_message(&game), None);
        game.pause(); assert_eq!(court_message(&game), Some("PAUSED"));
        for (scores, expected) in [([7, 1], "YOU WIN"), ([1, 7], "CPU WINS"), ([7, 7], "OVER")] {
            game.state = State::Over; game.scores = scores;
            assert_eq!(court_message(&game), Some(expected));
            assert!(expected.len() <= 8);
            for ch in expected.bytes().filter(|ch| *ch != b' ') { assert_ne!(glyph(ch), [0;7]); }
        }
        for bits in 0..32 {
            let reconstructed = glyph_runs(bits).into_iter().flatten().fold(0, |value, (start, len)| value | (((1 << len)-1) << (5-start-len)));
            assert_eq!(reconstructed, bits);
        }
    }
    #[test]
    fn first_playing_sample_suppresses_held_key() {
        let mut gate=MovementGate::default();
        assert_eq!(sample_movement(State::Playing,&mut gate,[true,false,false,false],false),0.);
        assert_eq!(sample_movement(State::Playing,&mut gate,[true,false,false,false],false),0.);
        sample_movement(State::Playing,&mut gate,[false;4],false);
        assert_eq!(sample_movement(State::Playing,&mut gate,[true,false,false,false],false),-1.);
    }
    #[test]
    fn winning_score_keeps_held_movement_suppressed_on_restart() {
        for i in 0..4 {
            for (scores,x,vx) in [([6,2],W+BALL-1.,350.),([2,6],-BALL+1.,-350.)] {
                let mut game=Game::new(42);game.start();let mut gate=MovementGate::default();
                let mut held=[false;4];sample_movement(game.state,&mut gate,held,false);
                held[i]=true;assert_ne!(sample_movement(game.state,&mut gate,held,false),0.);
                game.scores=scores;game.serve=0.;game.ball.x=x;game.ball.y=H/2.;game.ball.vx=vx;game.ball.vy=0.;
                game.step(0.02,0.);assert_eq!(game.state,State::Over);
                gate.finish_frame(game.state);game.start();assert_eq!(sample_movement(game.state,&mut gate,held,false),0.);
                held[i]=false;sample_movement(game.state,&mut gate,held,false);held[i]=true;assert_ne!(sample_movement(game.state,&mut gate,held,false),0.);
            }
        }
    }
    #[test]
    fn nonplaying_held_keys_do_not_move_after_resume() {
        for state in [State::Ready, State::Paused, State::Over] {
            for i in 0..4 {
                let mut gate=MovementGate::default(); let mut held=[false;4]; held[i]=true;
                assert_eq!(sample_movement(state,&mut gate,held,false),0.,"{state:?}");
                assert_eq!(sample_movement(State::Playing,&mut gate,held,false),0.);
                held[i]=false; sample_movement(State::Playing,&mut gate,held,false);
                held[i]=true; assert_ne!(sample_movement(State::Playing,&mut gate,held,false),0.);
            }
        }
    }

    #[test]
    fn held_movement_stays_suppressed_through_resume() {
        for index in 0..4 {
            let mut gate = MovementGate::default();
            let mut held = [false; 4];
            held[index] = true;
            assert_ne!(gate.axis(held, false), 0.);
            assert_eq!(gate.axis(held, true), 0.);
            assert_eq!(gate.axis(held, false), 0.);
            held[index] = false;
            assert_eq!(gate.axis(held, false), 0.);
            held[index] = true;
            assert_ne!(gate.axis(held, false), 0.);
        }
    }
    #[test]
    fn aliases_and_opposing_keys_remain_independent() {
        let mut gate = MovementGate::default();
        assert_eq!(gate.axis([true, false, false, false], true), 0.);
        assert_eq!(gate.axis([true, true, false, false], false), -1.);
        assert_eq!(gate.axis([true, true, true, false], false), 0.);
        assert_eq!(gate.axis([true, false, true, false], false), 1.);
        assert_eq!(gate.axis([false, false, true, false], false), 1.);
        assert_eq!(gate.axis([true, false, true, false], false), 0.);
    }

}

#[cfg(all(test, feature = "windowed"))]
mod quick_tap_tests {
    use super::*;
    const STEP: f32 = 1. / 120.;

    fn frame(g: &mut Game, gate: &mut MovementGate, acc: &mut f32,
             held: [bool; 4], fresh: Option<KeyCode>, elapsed: f32) {
        gate.sample_live(g.state, held, MOVEMENT_KEYS.map(|key| Some(key) == fresh), false);
        step_live_frame(g, acc, false, elapsed, || gate.next_axis());
        gate.finish_frame(g.state);
    }

    #[test]
    fn held_aliases_and_opposition() {
        let mut g = Game::new(42);
        g.start();
        let mut gate = MovementGate::default();
        let mut acc = 0.;
        frame(&mut g, &mut gate, &mut acc, [false; 4], None, 0.);
        let initial = g.player;
        gate.sample_live(g.state, [false; 4], [true, true, true, false], false);
        step_live_frame(&mut g, &mut acc, false, STEP, || gate.next_axis());
        assert_eq!(g.player, initial);
        let mut expected = g.clone();
        for _ in 0..3 { expected.step(STEP, -1.); }
        frame(&mut g, &mut gate, &mut acc, [true, false, false, false], Some(KeyCode::KeyW), 3.25 * STEP);
        assert_eq!(g.player, expected.player);
        frame(&mut g, &mut gate, &mut acc, [false; 4], Some(KeyCode::ArrowUp), STEP);
        assert_eq!(g.player, expected.player, "alias cannot add residual movement");
    }

    #[test]
    fn transition_drops_pending_motion() {
        for action in [1, 2, 3] {
            let mut g = Game::new(42);
            g.start();
            let mut gate = MovementGate::default();
            let mut acc = 0.;
            frame(&mut g, &mut gate, &mut acc, [false; 4], None, 0.);
            frame(&mut g, &mut gate, &mut acc, [false; 4], Some(KeyCode::KeyW), 0.);
            let mut actions = [false; 5];
            actions[action] = true;
            assert!(apply_live_actions(&mut g, &mut gate, actions));
            gate.sample_live(g.state, [false; 4], [false; 4], true);
            if g.state == State::Paused {
                assert!(apply_live_actions(&mut g, &mut gate, [true, false, false, false, false]));
                gate.sample_live(g.state, [false; 4], [false; 4], true);
            }
            let initial = g.player;
            frame(&mut g, &mut gate, &mut acc, [false; 4], None, 3.25 * STEP);
            assert_eq!(g.player, initial);
        }
    }
    #[test]
    fn released_taps_survive_zero_step_and_advance_once_during_catch_up() {
        let mut lost = Vec::new();
        for (key, axis) in [(KeyCode::KeyW, -1.), (KeyCode::ArrowUp, -1.),
                            (KeyCode::KeyS, 1.), (KeyCode::ArrowDown, 1.)] {
            let mut game = Game::new(42);
            game.start();
            let initial = game.player;
            let mut expected = game.clone();
            expected.step(STEP, axis);
            let mut gate = MovementGate::default();
            let mut acc = 0.;
            frame(&mut game, &mut gate, &mut acc, [false; 4], None, 0.);
            frame(&mut game, &mut gate, &mut acc, [false; 4], Some(key), 0.25 * STEP);
            assert_eq!(game.player, initial);
            frame(&mut game, &mut gate, &mut acc, [false; 4], None, 3. * STEP);
            if game.player != expected.player { lost.push((key, game.player, expected.player)); }
            let settled = game.player;
            frame(&mut game, &mut gate, &mut acc, [false; 4], None, STEP);
            assert_eq!(game.player, settled);
        }
        assert!(lost.is_empty(), "{lost:?}");
    }
}

#[cfg(all(test, feature = "windowed"))]
mod checked_windowed_contracts {
    use super::*;

    #[test]
    fn nonfinite_wall_time_preserves_the_pending_physics_step() {
        let mut game = Game::new(7);
        game.start();
        let mut accumulator = 1. / 240.;
        let expected_remainder = accumulator;
        let initial = game.player;
        let mut calls = 0;
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            step_live_frame(&mut game, &mut accumulator, false, invalid, || {
                calls += 1;
                -1.
            });
            assert_eq!(accumulator, expected_remainder);
            assert_eq!(game.player, initial);
        }
        step_live_frame(&mut game, &mut accumulator, false, 1. / 240., || {
            calls += 1;
            -1.
        });
        assert_eq!(calls, 1);
        assert!(game.player < initial);
    }

    #[test]
    fn each_five_column_glyph_row_round_trips_through_visible_runs() {
        for row in 0..32u8 {
            let mut restored = 0;
            let mut previous_end = None;
            for (start, len) in glyph_runs(row).into_iter().flatten() {
                assert!(len > 0 && start + len <= 5);
                if let Some(end) = previous_end {
                    assert!(start > end, "adjacent pixels should form one run");
                }
                for column in start..start + len {
                    restored |= 1 << (4 - column);
                }
                previous_end = Some(start + len);
            }
            assert_eq!(restored, row);
        }
    }
}

#[cfg(test)]
mod coverage_goal_tests {
    use super::*;

    #[test]
    fn suppressed_start_edge_must_clear_before_it_can_act_again() {
        let mut actions = ActionGate::default();
        let enter = [true, false, false, false, false];
        actions.on_focus_loss();
        assert_eq!(actions.sample(enter, enter), [false; 5]);
        assert_eq!(actions.sample([false; 5], enter), [false; 5]);
        assert_eq!(actions.sample([false; 5], [false; 5]), [false; 5]);
        assert_eq!(actions.sample(enter, enter), enter);
    }

    #[test]
    fn held_down_axis_survives_ticks_without_latching_after_release() {
        let mut movement = MovementGate::default();
        movement.sample_live(State::Playing, [false; 4], [false; 4], false);
        let down = [false, false, false, true];
        movement.sample_live(State::Playing, down, down, false);
        assert_eq!(movement.next_axis(), 1.);
        assert_eq!(movement.next_axis(), 1.);
        movement.sample_live(State::Playing, [false; 4], [false; 4], false);
        assert_eq!(movement.next_axis(), 0.);
    }

    #[test]
    fn start_keys_during_play_preserve_the_current_match() {
        for key in [0, 4] {
            let mut game = Game::new(42);
            game.start();
            game.scores = [2, 3];
            let mut movement = MovementGate::default();
            let mut actions = [false; 5];
            actions[key] = true;
            assert!(!apply_live_actions(&mut game, &mut movement, actions));
            assert_eq!(game.state, State::Playing);
            assert_eq!(game.scores, [2, 3]);
        }
    }

    #[test]
    fn winning_point_stops_catchup_even_if_time_remains() {
        let mut game = Game::new(42);
        game.start();
        game.scores = [WIN - 1, 0];
        game.serve = 0.;
        game.ball.x = W + BALL - 1.;
        game.ball.vx = 350.;
        game.ball.vy = 0.;
        let mut remainder = 0.002;
        let mut input_polls = 0;
        step_live_frame(&mut game, &mut remainder, false, 0.08, || {
            input_polls += 1;
            0.
        });
        assert_eq!(game.state, State::Over);
        assert_eq!(game.scores, [WIN, 0]);
        assert_eq!(input_polls, 1);
        assert_eq!(remainder, 0.);
    }

    #[test]
    fn tied_terminal_state_has_a_neutral_title_and_court_message() {
        let mut game = Game::new(42);
        game.state = State::Over;
        game.scores = [WIN, WIN];
        assert_eq!(status_label(&game), "Match over");
        assert_eq!(court_message(&game), Some("OVER"));
    }

    #[test]
    fn frame_in_nonplaying_state_drops_elapsed_without_polling_input() {
        for state in [State::Ready, State::Paused, State::Over] {
            let mut game = Game::new(42);
            game.state = state;
            let mut remainder = 0.003;
            step_live_frame(&mut game, &mut remainder, false, 0.08, || {
                panic!("nonplaying frame requested movement input")
            });
            assert_eq!(game.state, state);
            assert_eq!(remainder, 0.);
        }
    }
}

#[cfg(pong_blue_coverage_fixture)]
mod coverage_fixture {
    #[cfg(feature = "capture-headless")]
    use super::*;

    #[cfg(feature = "windowed")]
    pub(super) fn prime_scenario_if_requested(scenario: &mut pong_scenario::Scenario, benchmarking: bool) {
        if std::env::var_os("PONG_BLUE_TEST_SCENARIO_ROLLOVER").is_none() {
            return;
        }
        assert!(benchmarking);
        let mut game = pong_core::Game::new(pong_scenario::SEED);
        while !scenario.finished() { scenario.advance(&mut game); }
        println!("Blue Engine primed a completed scenario for the live timer rollover check.");
    }

    #[cfg(feature = "capture-headless")]
    pub(super) fn check_rect_if_requested(engine: &mut Engine) {
        if std::env::var_os("PONG_BLUE_TEST_RECT").is_none() {
            return;
        }
        let name = "coverage-rectangle";
        rect(engine, name, 0., 0., 20., 12., 0.);
        assert!(engine.objects.get_mut(name).is_none());
        square(name, ObjectSettings::default(), &mut engine.renderer, &mut engine.objects)
            .expect("software renderer should create a square");
        rect(engine, name, 0., 0., 20., 0., 0.);
        assert!(!engine.objects.get_mut(name).unwrap().is_visible);
        rect(engine, name, 0., 0., 20., 12., 0.);
        assert!(engine.objects.get_mut(name).unwrap().is_visible);
        engine.objects.remove(name);
        println!("Blue Engine rectangle safely skipped missing objects and hid zero-height rectangles.");
    }

    #[cfg(feature = "capture-headless")]
    pub(super) fn readback(
        bytes: &[u8],
        format: blue_engine::wgpu::TextureFormat,
    ) -> (std::borrow::Cow<'_, [u8]>, blue_engine::wgpu::TextureFormat) {
        use blue_engine::wgpu::TextureFormat;
        use std::borrow::Cow;
        let selected = std::env::var("PONG_BLUE_TEST_CAPTURE_FORMAT").ok();
        match selected.as_deref() {
            Some("rgba") => {
                // Emulate RGBA delivery without mutating the GPU texture or its format.
                assert_eq!(format, TextureFormat::Bgra8UnormSrgb);
                let mut pixels = bytes.to_vec();
                for pixel in pixels.chunks_exact_mut(4) { pixel.swap(0, 2); }
                (Cow::Owned(pixels), TextureFormat::Rgba8UnormSrgb)
            }
            Some("unsupported") => (Cow::Borrowed(bytes), TextureFormat::R8Unorm),
            None => (Cow::Borrowed(bytes), format),
            Some(value) => panic!("unknown capture fixture {value}"),
        }
    }
}
