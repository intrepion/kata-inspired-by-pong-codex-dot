# Original TypeScript/Canvas Pong coverage

With Node 24, from the repository root:

    npm ci --ignore-scripts
    npm run build
    npm ci --prefix tests/coverage-ts-canvas --ignore-scripts
    node tests/coverage-ts-canvas/node_modules/playwright/cli.js install --only-shell chromium
    npm run --prefix tests/coverage-ts-canvas report

The report counts only authored `game.ts`. It runs unit and browser-handler tests against a disposable
instrumented copy and merges their counters with real Canvas tests served over loopback. The real
browser checks movement, release, pause and focus recovery, the official demo replay, and both final
scores. The win and loss fixtures contain only portable input and timing data. The browser smoke
also checks the emitted, uninstrumented `game.js` without counting it again. No recordings are
saved. Set `PLAYWRIGHT_CHROMIUM_EXECUTABLE` to an existing matching headless shell if needed.

The existing CI tests retain their behavior; this extra diagnostic runs on PRs and does not gate
merges. No release assets, other clients, gameplay source or dependency locks for the app are changed
by this report. The checks retain defensive branches in the denominator, including unreachable
initializer functions and user actions disabled in a replay.

The finished replay's duplicate-export guard remains in the reported denominator. The entry
point schedules one animation frame; each unfinished frame schedules at most one successor, and
the first finished frame exports once without scheduling a successor. No input callback calls
the frame function. A second finished-frame invocation is therefore unreachable through the
shipped browser scheduling path. The test advances the browser clock after completion and verifies
that exactly one download link exists.
