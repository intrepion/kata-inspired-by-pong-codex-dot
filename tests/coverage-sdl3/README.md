# SDL3 frontend coverage

The ordinary instrumented app handles the positive renderer, input, replay, and timing
checks. Four backend error cases are tested separately in an isolated executable made by
linking identical authored Rust code with the coverage-only SDL response fixture. Nothing
installs or replaces an SDL library and the fixture is not linked into published builds.
The coverage tool retains the full authored denominator. Its fixture checks window creation,
rectangle drawing, pixel readback and format conversion failure responses, and checks that
failed frames do not yield capture files.

The title-conversion error is retained in the denominator: the pinned `sdl3 0.22.1`
`Window::set_title` returns a Rust `NulError` only if the string passed to `CString::new`
contains an interior zero byte. The callers select one of three fixed SDL3 backend
labels. The shared title adds only fixed display strings, a fixed game-state name, and
decimal scores. No user-provided title text reaches this call.
