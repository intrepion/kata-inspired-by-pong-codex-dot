use pong_core::Game;
use pong_scenario::{Scenario, SEED};

fn main() {
    let mut scenario = Scenario::default();
    let mut game = Game::new(SEED);
    let resting = game.player;
    for _ in 0..10 {
        scenario.advance(&mut game);
        assert_eq!(game.player, resting, "the future input must not apply early");
    }
    assert_eq!(scenario.tick(), 10);
    scenario.advance(&mut game);
    assert_eq!(scenario.tick(), 11);
    assert!(game.player < resting, "the first input applies at its start tick");
    println!("Delayed input fixture passed: no early movement, movement at tick 10.");
}
