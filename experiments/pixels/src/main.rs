use pixels::{Pixels, ScalingMode, SurfaceTexture};
use pong_core::{Game, State, BALL, H, PADDLE_H, PADDLE_W, W};
use std::{sync::Arc, time::Instant};
fn exit_status(failed: bool) -> std::process::ExitCode {
    if failed { std::process::ExitCode::FAILURE } else { std::process::ExitCode::SUCCESS }
}
fn operation_failed<E: std::fmt::Display>(failed: &mut bool, operation: &str, result: Result<(), E>) -> bool {
    if let Err(err) = result {
        eprintln!("{operation}: {err}");
        *failed = true;
        true
    } else {
        false
    }
}
fn scaling_mode(width: u32, height: u32) -> ScalingMode {
    if width < W as u32 || height < H as u32 {
        ScalingMode::Fill
    } else {
        ScalingMode::PixelPerfect
    }
}
use winit::{
    application::ApplicationHandler,
    event::{ElementState, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    keyboard::{KeyCode, PhysicalKey},
    window::{Window, WindowId},
};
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
    failed: bool,
    focused: bool,
    window: Option<Arc<Window>>,
    pixels: Option<Pixels<'static>>,
    game: Game,
    demo: Option<pong_scenario::Demo>,
    benchmarking: bool,
    benchmark: Option<pong_benchmark::Frames>,
    scenario: pong_scenario::Scenario,
    movement: MovementInput,
    last: Instant,
    acc: f32,
}
impl ApplicationHandler for App {
    fn resumed(&mut self, e: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let w = Arc::new(
            e.create_window(
                Window::default_attributes()
                    .with_title("Pong pixels")
                    .with_inner_size(winit::dpi::LogicalSize::new(W, H)),
            )
            .unwrap(),
        );
        let s = w.inner_size();
        let mut pixels = Pixels::new(
            W as u32,
            H as u32,
            SurfaceTexture::new(s.width, s.height, w.clone()),
        ).unwrap();
        pixels.set_scaling_mode(scaling_mode(s.width, s.height));
        // Setting the mode alone does not recompute the pixels scaling matrix.
        pixels.resize_surface(s.width, s.height).unwrap();
        self.pixels = Some(pixels);
        if self.benchmarking {
            self.benchmark = Some(pong_benchmark::Frames::new(s.width, s.height));
        }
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
                    if let Some(p) = self.pixels.as_mut() {
                        p.set_scaling_mode(scaling_mode(s.width, s.height));
                        if operation_failed(&mut self.failed, "Resize", p.resize_surface(s.width, s.height)) {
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
                if let Some(p) = self.pixels.as_mut() {
                    draw(p.frame_mut(), &self.game);
                    if let Some(path) = self.demo.as_mut().and_then(|d| d.capture_path()) {
                        // Exact application RGBA source buffer, not GPU-scaled output.
                        let rgb: Vec<u32> = p
                            .frame()
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|c| {
                                (u32::from(c[0]) << 16) | (u32::from(c[1]) << 8) | u32::from(c[2])
                            })
                            .collect();
                        pong_scenario::Demo::save_rgb(&path, &rgb, W as u32, H as u32);
                    }
                    let rendered = p.render();
                    #[cfg(all(test, target_os = "linux"))]
                    let rendered = window_fault_tests::render_result(rendered);
                    if operation_failed(&mut self.failed, "Render", rendered) {
                        e.exit();
                        return;
                    }
                }
                if let (Some(frames), Some(w)) = (&mut self.benchmark, &self.window) {
                    let size = w.inner_size();
                    if frames.frame(size.width, size.height) {
                        println!("PONG_BENCHMARK {}", frames.report());
                        e.exit();
                        return;
                    }
                }
                if self.demo.as_ref().is_some_and(|d| d.finished()) {
                    e.exit();
                }
                if let Some(w) = &self.window {
                    w.set_title(&format!(
                        "Pong pixels {} | {} : {} | {:?} | Arrows/W/S • Enter restart • Space pause",
                        if self.demo.is_some() { "SCRIPTED" } else { "" },
                        self.game.scores[0], self.game.scores[1], self.game.state
                    ));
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
fn state_message(game: &Game) -> Option<&'static str> {
    match game.state {
        State::Ready => Some("READY"),
        State::Paused => Some("PAUSED"),
        State::Playing => None,
        State::Over if game.scores[0] > game.scores[1] => Some("YOU WIN"),
        State::Over if game.scores[1] > game.scores[0] => Some("CPU WINS"),
        State::Over => Some("OVER"),
    }
}
fn status_glyph(ch: u8) -> [u8; 7] {
    match ch {
        b'A' => [14, 17, 17, 31, 17, 17, 17],
        b'C' => [14, 17, 16, 16, 16, 17, 14],
        b'D' => [30, 17, 17, 17, 17, 17, 30],
        b'E' => [31, 16, 16, 30, 16, 16, 31],
        b'I' => [14, 4, 4, 4, 4, 4, 14],
        b'M' => [17, 27, 21, 21, 17, 17, 17],
        b'N' => [17, 25, 21, 19, 17, 17, 17],
        b'O' => [14, 17, 17, 17, 17, 17, 14],
        b'P' => [30, 17, 17, 30, 16, 16, 16],
        b'R' => [30, 17, 17, 30, 20, 18, 17],
        b'S' => [15, 16, 16, 14, 1, 1, 30],
        b'T' => [31, 4, 4, 4, 4, 4, 4],
        b'U' => [17, 17, 17, 17, 17, 17, 14],
        b'V' => [17, 17, 17, 17, 17, 10, 4],
        b'W' => [17, 17, 17, 21, 21, 21, 10],
        b'Y' => [17, 17, 10, 4, 4, 4, 4],
        _ => [0; 7],
    }
}
fn instruction(game: &Game) -> Option<&'static str> {
    match game.state {
        State::Ready => Some("ENTER TO START"),
        State::Paused => Some("SPACE TO RESUME"),
        State::Over => Some("ENTER TO RESTART"),
        State::Playing => None,
    }
}
fn draw_small_text(frame: &mut [u8], text: &str, left: usize, top: usize) {
    const CELL: usize = 2;
    for (index, ch) in text.bytes().enumerate() {
        for (row, bits) in status_glyph(ch).into_iter().enumerate() {
            for col in 0..5 {
                if bits & (1 << (4 - col)) != 0 {
                    for y in (top + row * CELL)..(top + (row + 1) * CELL) {
                        for x in (left + index * 6 * CELL + col * CELL)..(left + index * 6 * CELL + (col + 1) * CELL) {
                            let offset = (y * W as usize + x) * 4;
                            frame[offset..offset + 4].copy_from_slice(&[220, 230, 245, 255]);
                        }
                    }
                }
            }
        }
    }
}
fn draw(frame: &mut [u8], g: &Game) {
    for (i, p) in frame.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = (i % W as usize) as f32;
        let y = (i / W as usize) as f32;
        let paddle = (x - 38.0).abs() < PADDLE_W / 2.0 && (y - g.player).abs() < PADDLE_H / 2.0
            || (x - (W - 38.0)).abs() < PADDLE_W / 2.0 && (y - g.cpu).abs() < PADDLE_H / 2.0;
        let ball = (x - g.ball.x).powi(2) + (y - g.ball.y).powi(2) < BALL * BALL;
        let net = (x - W / 2.0).abs() < 1.0 && (y as u32 % 25) < 12;
        p.copy_from_slice(&if ball {
            [240, 250, 255, 255]
        } else if paddle {
            [89, 242, 217, 255]
        } else if net {
            [45, 64, 89, 255]
        } else {
            [6, 10, 23, 255]
        });
    }
    if let Some(message) = state_message(g) {
        const CELL: usize = 4;
        let left = (W as usize - message.len() * 6 * CELL) / 2;
        // Clear the scene behind the non-playing message so a ball or net
        // crossing a glyph cannot make its text ambiguous.
        for y in 152..196 {
            for x in (left - 8)..(left + message.len() * 6 * CELL + 8) {
                let offset = (y * W as usize + x) * 4;
                frame[offset..offset + 4].copy_from_slice(&[6, 10, 23, 255]);
            }
        }
        for (index, ch) in message.bytes().enumerate() {
            for (row, bits) in status_glyph(ch).into_iter().enumerate() {
                for col in 0..5 {
                    if bits & (1 << (4 - col)) == 0 {
                        continue;
                    }
                    for y in (160 + row * CELL)..(160 + (row + 1) * CELL) {
                        for x in (left + index * 6 * CELL + col * CELL)
                            ..(left + index * 6 * CELL + (col + 1) * CELL)
                        {
                            let offset = (y * W as usize + x) * 4;
                            frame[offset..offset + 4].copy_from_slice(&[255, 180, 80, 255]);
                        }
                    }
                }
            }
        }
    }
    if let Some(text) = instruction(g) {
        let left = (W as usize - text.len() * 12) / 2;
        // Back the hint so the net and ball cannot obscure its letters.
        for y in 198..220 {
            for x in (left - 5)..(left + text.len() * 12 + 5) {
                let offset = (y * W as usize + x) * 4;
                frame[offset..offset + 4].copy_from_slice(&[6, 10, 23, 255]);
            }
        }
        draw_small_text(frame, text, left, 202);
    }
    draw_small_text(frame, "YOU", 343, 5);
    draw_small_text(frame, "CPU", 521, 5);
    // Draw scores in the court so they remain visible without a window title.
    const DIGITS: [u8; 10] = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f];
    const SEGMENTS: [(usize, usize, usize, usize); 7] = [
        (0, 0, 22, 4),
        (18, 0, 4, 20),
        (18, 18, 4, 20),
        (0, 34, 22, 4),
        (0, 18, 4, 20),
        (0, 0, 4, 20),
        (0, 17, 22, 4),
    ];
    for (origin_x, score) in [(350usize, g.scores[0]), (528, g.scores[1])] {
        let bits = DIGITS[score.min(9) as usize];
        for (index, &(dx, dy, width, height)) in SEGMENTS.iter().enumerate() {
            if bits & (1 << index) == 0 {
                continue;
            }
            for y in (25 + dy)..(25 + dy + height) {
                for x in (origin_x + dx)..(origin_x + dx + width) {
                    let offset = (y * W as usize + x) * 4;
                    frame[offset..offset + 4].copy_from_slice(&[220, 230, 245, 255]);
                }
            }
        }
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

fn main() -> std::process::ExitCode {
    let benchmarking = benchmark_args(&std::env::args().collect::<Vec<_>>());
    let e = EventLoop::new().unwrap();
    e.set_control_flow(ControlFlow::Poll);
    let mut a = App {
        failed: false,
        focused: false,
        window: None,
        pixels: None,
        game: Game::new(pong_scenario::SEED),
        benchmarking,
        benchmark: None,
        scenario: pong_scenario::Scenario::default(),
        demo: pong_scenario::Demo::from_args(),
        movement: MovementInput::default(),
        last: Instant::now(),
        acc: 0.0,
    };
    e.run_app(&mut a).unwrap();
    exit_status(a.failed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn runtime_renderer_failures_are_not_successful_process_exits() {
        let mut failed = false;
        assert!(!operation_failed(&mut failed, "Render", Ok::<(), pixels::Error>(())));
        assert_eq!(exit_status(failed), std::process::ExitCode::SUCCESS);
        assert!(operation_failed(&mut failed, "Render", Err::<(), _>(pixels::Error::Validation)));
        assert_eq!(exit_status(failed), std::process::ExitCode::FAILURE);
        assert!(!operation_failed(&mut failed, "Render", Ok::<(), pixels::Error>(())));
        assert_eq!(exit_status(failed), std::process::ExitCode::FAILURE);
        let mut resize_failed = false;
        assert!(operation_failed(&mut resize_failed, "Resize", Err::<(), _>(pixels::TextureError::TextureWidth(u32::MAX))));
        assert_eq!(exit_status(resize_failed), std::process::ExitCode::FAILURE);
    }
    #[test]
    fn small_surfaces_use_aspect_preserving_downscale() {
        for (width, height) in [(320, 240), (899, 500), (900, 499)] {
            assert!(matches!(scaling_mode(width, height), ScalingMode::Fill), "{width}x{height} needs downscaling");
        }
        for (width, height) in [(900, 500), (1200, 800), (1800, 1000)] {
            assert!(matches!(scaling_mode(width, height), ScalingMode::PixelPerfect), "{width}x{height} retains integer scaling");
        }
    }
    #[test]
    fn court_shows_state_and_distinguishes_winner() {
        let mut game = Game::new(42);
        let render = |game: &Game| {
            let mut frame = vec![0; W as usize * H as usize * 4];
            draw(&mut frame, game);
            frame
                .chunks_exact(4)
                .filter(|pixel| *pixel == [255, 180, 80, 255])
                .count()
        };
        assert_eq!(state_message(&game), Some("READY"));
        assert!(render(&game) > 100, "Ready indicator");
        game.start();
        assert_eq!(state_message(&game), None);
        assert_eq!(render(&game), 0, "no label in play");
        game.pause();
        assert_eq!(state_message(&game), Some("PAUSED"));
        assert!(render(&game) > 100, "Paused indicator");
        game.state = State::Over;
        game.scores = [7, 2];
        assert_eq!(state_message(&game), Some("YOU WIN"));
        let player = render(&game);
        game.scores = [2, 7];
        assert_eq!(state_message(&game), Some("CPU WINS"));
        let cpu = render(&game);
        assert!(player > 100 && cpu > 100);
        assert_ne!(player, cpu);
        game.scores = [7, 7];
        assert_eq!(state_message(&game), Some("OVER"));
        assert!(render(&game) > 100, "defensive tie fallback");
    }
    #[test]
    fn message_backdrop_clears_ball_only_outside_play() {
        let mut game = Game::new(42);
        game.ball.x = 390.;
        game.ball.y = 155.;
        let mut frame = vec![0; W as usize * H as usize * 4];
        draw(&mut frame, &game);
        let offset = (155 * W as usize + 390) * 4;
        assert_eq!(&frame[offset..offset + 4], &[6, 10, 23, 255]);
        game.state = State::Playing;
        draw(&mut frame, &game);
        assert_eq!(&frame[offset..offset + 4], &[240, 250, 255, 255]);
    }
    #[test]
    fn court_displays_current_scores_without_window_title() {
        let mut game = Game::new(42);
        game.scores = [0, 1];
        let mut frame = vec![0; W as usize * H as usize * 4];
        draw(&mut frame, &game);
        let pixel =
            |x: usize, y: usize| &frame[(y * W as usize + x) * 4..(y * W as usize + x) * 4 + 4];
        assert_eq!(pixel(355, 25), &[220, 230, 245, 255]);
        assert_eq!(pixel(547, 30), &[220, 230, 245, 255]);
        assert_eq!(pixel(533, 25), &[6, 10, 23, 255]);
    }
    #[test]
    fn court_identifies_sides_and_gives_state_specific_instructions() {
        for text in ["YOU", "CPU", "ENTER TO START", "SPACE TO RESUME", "ENTER TO RESTART"] {
            for ch in text.bytes().filter(|c| *c != b' ') {
                assert!(status_glyph(ch).iter().any(|row| *row != 0), "missing glyph {ch}");
            }
        }
        let mut game = Game::new(42);
        let mut frame = vec![0; W as usize * H as usize * 4];
        assert_eq!(instruction(&game), Some("ENTER TO START"));
        draw(&mut frame, &game);
        let pixel = |frame: &[u8], x: usize, y: usize| frame[(y * W as usize + x) * 4..(y * W as usize + x) * 4 + 4].to_vec();
        assert_eq!(pixel(&frame, 343, 5), [220,230,245,255]); // Y
        assert_eq!(pixel(&frame, 523, 5), [220,230,245,255]); // C
        let hint_pixels = |frame: &[u8]| (198..220).flat_map(|y| (300..600).map(move |x| (y * W as usize + x) * 4)).filter(|&i| frame[i..i+4] == [220,230,245,255]).count();
        assert!(hint_pixels(&frame) > 0);
        game.start(); assert_eq!(instruction(&game), None); draw(&mut frame, &game); assert_eq!(hint_pixels(&frame), 0);
        game.pause(); assert_eq!(instruction(&game), Some("SPACE TO RESUME")); draw(&mut frame, &game); assert!(hint_pixels(&frame) > 0);
        game.state = State::Over; assert_eq!(instruction(&game), Some("ENTER TO RESTART")); draw(&mut frame, &game); assert!(hint_pixels(&frame) > 0);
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
    fn framebuffer_has_opaque_background_paddles_and_ball() {
        let mut frame = vec![0; W as usize * H as usize * 4];
        let game = Game::new(42);
        draw(&mut frame, &game);
        let pixel =
            |x: usize, y: usize| &frame[(y * W as usize + x) * 4..(y * W as usize + x) * 4 + 4];
        assert_eq!(pixel(0, 0), &[6, 10, 23, 255]);
        assert_eq!(pixel(38, game.player as usize), &[89, 242, 217, 255]);
        assert_eq!(
            pixel(game.ball.x as usize, game.ball.y as usize),
            &[240, 250, 255, 255]
        );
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
    fn a_tap_cancels_the_held_opposite_direction_for_one_physics_step() {
        for (held, tap, sign) in [
            (KeyCode::ArrowUp, KeyCode::KeyS, -1.),
            (KeyCode::KeyW, KeyCode::ArrowDown, -1.),
            (KeyCode::ArrowDown, KeyCode::KeyW, 1.),
            (KeyCode::KeyS, KeyCode::ArrowUp, 1.),
        ] {
            let mut game = Game::new(7);
            game.start();
            let mut movement = MovementInput::default();
            movement.key(held, true);
            movement.step(&mut game);
            let position = game.player;
            movement.key(tap, true);
            movement.key(tap, false);
            movement.step(&mut game);
            assert_eq!(game.player, position);
            movement.step(&mut game);
            assert!((game.player - position) * sign > 0.);
            movement.key(held, false);
            let position = game.player;
            movement.step(&mut game);
            assert_eq!(game.player, position);
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod window_fault_tests {
    use super::*;
    use std::cell::Cell;
    use winit::{dpi::PhysicalSize, platform::x11::EventLoopBuilderExtX11};

    thread_local! { static FAIL_RENDER: Cell<bool> = const { Cell::new(false) }; }

    pub(super) fn render_result(result: Result<(), pixels::Error>) -> Result<(), pixels::Error> {
        if FAIL_RENDER.with(Cell::get) && result.is_ok() {
            Err(pixels::Error::Validation)
        } else {
            result
        }
    }

    struct Probe(App, bool);

    impl ApplicationHandler for Probe {
        fn resumed(&mut self, e: &ActiveEventLoop) {
            let id = WindowId::dummy();
            self.0.about_to_wait(e);
            self.0.window_event(e, id, WindowEvent::RedrawRequested);
            self.0.window_event(e, id, WindowEvent::Resized(PhysicalSize::new(350, 250)));
            assert!(self.0.window.is_none() && self.0.pixels.is_none() && !self.0.failed);
            self.0.resumed(e);
            let first = self.0.window.clone().expect("owned test window");
            self.0.resumed(e);
            assert!(Arc::ptr_eq(&first, self.0.window.as_ref().unwrap()));
            for size in [PhysicalSize::new(0, 250), PhysicalSize::new(350, 0)] {
                self.0.window_event(e, first.id(), WindowEvent::Resized(size));
                assert!(!self.0.failed);
            }
            if self.1 {
                FAIL_RENDER.with(|armed| armed.set(true));
                self.0.window_event(e, first.id(), WindowEvent::RedrawRequested);
                FAIL_RENDER.with(|armed| armed.set(false));
            } else {
                self.0.window_event(e, first.id(), WindowEvent::Resized(PhysicalSize::new(u32::MAX, 1)));
            }
            assert!(self.0.failed);
        }
        fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
    }

    #[test]
    #[ignore = "requires the coverage report's isolated X11/Vulkan session"]
    fn owned_window_failures_stop_the_event_loop() {
        let mut builder = EventLoop::builder();
        builder.with_x11().with_any_thread(true);
        let event = builder.build().unwrap();
        let render = match std::env::var("PONG_PIXELS_REPORT_FAULT").as_deref() {
            Ok("render") => true,
            Ok("resize") => false,
            _ => panic!("explicit resize or render test mode required"),
        };
        let mut probe = Probe(App {
            failed: false, focused: false, window: None, pixels: None,
            game: Game::new(pong_scenario::SEED), demo: None, benchmarking: false,
            benchmark: None, scenario: pong_scenario::Scenario::default(),
            movement: MovementInput::default(), last: Instant::now(), acc: 0.0,
        }, render);
        event.run_app(&mut probe).unwrap();
        assert_eq!(exit_status(probe.0.failed), std::process::ExitCode::FAILURE);
        println!("Pixels window fault exited after {} error.", if render { "render" } else { "resize" });
    }
}
