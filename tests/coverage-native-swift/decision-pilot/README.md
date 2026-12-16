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

The two render failure cases make the test responses nil after a successful
native image render or PNG encode, respectively. They verify the original
guard and error text, not that a real GPU or encoder failure occurred.
The defensive replay nil-check after a step cannot happen in the authored app:
the outer guard requires a replay, the only assignment creates it in init,
and the step mutates the contained replay without assigning nil.

The Release simulator smoke uses an unmodified app. It exercises the live
game accessor and verifies the replay flag is ignored. Debug and Release
coverage denominators are not combined.
