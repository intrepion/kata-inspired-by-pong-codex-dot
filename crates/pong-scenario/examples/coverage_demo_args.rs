// Standalone helper for the optional tests. Calls the real argv parser without
// touching any player directory. Test harness supplies a disposable workspace.
use pong_scenario::Demo;

fn main() {
    match Demo::from_args() {
        None => println!("ordinary launch"),
        Some(demo) if demo.captures_enabled() => println!("replay with captures"),
        Some(_) => println!("replay without captures"),
    }
}
