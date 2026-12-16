"""Build a test-only host object and exercise the real Rust AppKit loop on CI."""
import os
from pathlib import Path
import shlex
import shutil
import subprocess


def check_window_events(build, work, source, env):
    if os.environ.get("GITHUB_ACTIONS") != "true":
        raise SystemExit("The AppKit window fixture runs only on a disposable CI desktop")
    xcrun = shutil.which("xcrun")
    if not xcrun:
        raise SystemExit("Apple xcrun is required for the native window fixture")
    fixture = Path(__file__).with_name("window_fixture.m").resolve()
    shim_dir = work / "appkit-shim"
    shim_dir.mkdir()
    shim = shim_dir / "xcrun"
    # Intercept only the exact compiler call from Softbuffer's build.rs.
    # The archive, SDK, framework linkage and Rust source remain unchanged.
    q = shlex.quote
    resolved_source = source.resolve()
    define = '-DPONG_COVERAGE_HOST_SOURCE="' + str(resolved_source) + '"'
    shim.write_text(
        "#!/bin/bash\n"
        "set -euo pipefail\n"
        'if [[ "${1:-}" == --sdk && "${2:-}" == macosx && "${3:-}" == clang ]]; then\n'
        "  args=()\n"
        '  replaced=0\n'
        '  for arg in "$@"; do\n'
        '    if [[ "$arg" == src/appkit_host.m ]]; then\n'
        f"      args+=({q(str(fixture))} {q(define)})\n"
        "      replaced=1\n"
        "    else\n"
        '      args+=("$arg")\n'
        "    fi\n"
        "  done\n"
        f'  if (( replaced )); then exec {q(xcrun)} "${{args[@]}}"; fi\n'
        "fi\n"
        f'exec {q(xcrun)} "$@"\n'
    )
    shim.chmod(0o700)
    variant_env = dict(env, CARGO_TARGET_DIR=str(work / "fixture-target"),
                       PATH=str(shim_dir) + os.pathsep + env["PATH"])
    fixture_bin = build("build", "--bin", "pong-softbuffer", build_env=variant_env)
    for mode, expected in (("escape", "Escape"), ("close", "close")):
        run = subprocess.run(
            [fixture_bin], env=dict(env, PONG_APPKIT_WINDOW_COVERAGE=mode), cwd=work,
            check=True, timeout=15, stderr=subprocess.PIPE, text=True,
        )
        expected_lines = {
            "AppKit fixture delivered one zero-width metrics response.",
            f"AppKit fixture observed native {expected} event.",
        }
        if set(run.stderr.splitlines()) & expected_lines != expected_lines:
            raise SystemExit(f"Missing AppKit window fixture evidence for {mode}: {run.stderr}")
        print(f"AppKit normal loop verified a zero-size frame followed by native {expected}.")
    return fixture_bin
