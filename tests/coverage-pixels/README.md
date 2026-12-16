# Pixels coverage

The authored report runs unit tests, isolated X11 window tests, and the
software Vulkan timer and replay. The test-owned renderer is exercised with
a real oversized surface resize, repeated resume, a zero-size notification,
and a render error injected after a successful real render. No test hook is
compiled in the normal application. The replay probe verifies that live
keyboard and focus events do not interrupt the deterministic exports.

The false post-pause outcome in `handle_key` stays in the denominator.
If the key handler was playing before Space, `Game::toggle_pause` always
changes it to Paused synchronously, before the next condition is evaluated.
