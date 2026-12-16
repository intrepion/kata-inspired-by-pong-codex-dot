# Piston authored coverage

The report combines authored line and branch locations from the native unit
suite, the application on a fresh private X11 display, and the capture-only
example on that display. The shipped binary does not compile the example's
fault switches. The report keeps those test-only expressions out of its totals.

The example renders to offscreen textures using both RGBA and BGRA formats,
checks unsupported-format rejection, and exercises the three readback errors
without emitting a frame. It uses a simulated poll timeout after a real device
poll, a channel whose callback drops its sender, and a buffer canceled with
the real mapping API. The ordinary capture still runs against the application
without faults.

The two untaken outcomes remain in the denominator. The function receives a
required capture path and immediately wraps it in `Some`, so its optional
capture check cannot take the false branch. The readback is then always
`Some` unless the function already returned an unsupported-format error.
Consequently the later paired match cannot skip readback on the live path.
