# Shared web controller checks

The native report measures the authored controller with built-in unit tests.
The separate browser fixture uses the same controller code compiled as WebAssembly.
It checks exact query keys (including near misses and a key with a value),
the 13 reports and six retained SVG frames, and the no-window fallback in a
dedicated worker. It serves files only on a fresh localhost port.

The native report cannot execute `Session::default`'s browser-only replay
activation. The WebAssembly fixture exercises both outcomes of that decision.
In the pinned replay, `END_TICK` is 1440, also the final capture tick.
The replay loop's capture branch runs first and breaks; later calls are blocked
by its finished check before entering the loop. The nested end-of-step
`finished()` condition therefore cannot be true with this scenario.
The uncovered outcome remains in the reported native denominator.
