# Report-only Swift app decision pilot

Xcode's native line coverage remains the source of truth for the original
application. This pilot runs separately on an isolated exact-source archive and
observes selected original conditions without replacing their results. It is
not comprehensive branch coverage. Changes require reviewing the exact app
source hashes and updating the decision map. Missing trace entries are reported
as unobserved, never passed.

The copied test app can choose a missing bundle resource, set a regular file
as the replay output parent, or move its own replay directory before a capture
to exercise real native API failures. The app's original guards, renderer,
error handlers and status remain responsible for the behavior under test. These
helpers are not compiled into ordinary builds. The only published probe output
is decision IDs and values, not screenshots or simulator data.
