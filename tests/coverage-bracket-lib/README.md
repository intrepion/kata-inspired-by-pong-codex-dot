# Bracket-lib coverage

`report.py --unit-only` runs the hosted unit report without a display or an
OpenGL claim. Run `report.py` without that flag for the full authored Linux
report, using the private X11 harness and a software OpenGL renderer. It
checks normal controls and close, scripted replay, a complete timer run,
and closing the window before the timer completes.

A separate coverage-only executable grants the native loop exactly one
additional callback after the real sampler reports. The check requires
one benchmark result followed by the extra callback, and no second
result. The ordinary executable is built without that cfg; only the
fixture scaffolding, not the production sampling decision, is excluded
from the report.

The remaining Space-key branch outcome cannot occur: the code records
that the game is Playing and immediately calls `Game::toggle_pause`,
which transitions Playing to Paused synchronously. The report retains
this outcome in its denominator.
