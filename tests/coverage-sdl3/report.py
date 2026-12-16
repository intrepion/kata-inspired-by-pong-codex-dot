"""Report authored SDL3 frontend coverage in the software offscreen renderer."""
import json
import sys
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from mode_probe import scripted_and_timed
import sys

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/sdl3/Cargo.toml"
SOURCE = MANIFEST.parent / "src/main.rs"
TOOLCHAIN = "+nightly-2026-11-26"


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


def authored_end():
    if set(SOURCE.parent.rglob("*.rs")) != {SOURCE}:
        raise SystemExit("Unknown source file; review scope")
    source = SOURCE.read_text()
    tests_only = re.compile(r"(?:\s*#\[cfg\((?:test|all\(test, target_os = \"linux\"\))\)\]\nmod [a-z_]+ \{\n[\s\S]*?^}\s*)+\Z", re.M)
    match = tests_only.search(source)
    if not match:
        raise SystemExit("Expected a consecutive suffix of inline test modules")
    production_prefix = source[:match.start()]
    hook = (
        "        #[cfg(test)]\n"
        "        event_queue_adapter_test::after_present(&sdl, &app, focused, canvas.window().id());\n"
    )
    if production_prefix.count(hook) != 1 or "#[cfg(test)]" in production_prefix.replace(hook, ""):
        raise SystemExit("Unexpected inline test seam; review the coverage scope")
    first = production_prefix[:production_prefix.index(hook)].count("\n") + 1
    return len(production_prefix.splitlines()), {first, first + 1}


def measure(work, scope):
    last, excluded = scope
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "sdl3-%p-%m.profraw"), SDL_VIDEODRIVER="offscreen",
               SDL_RENDER_DRIVER="software",
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")
    extra = ["--no-default-features"] if "--system-sdl" in sys.argv[1:] else []
    if not extra:
        # Override configure flags only for this disposable SDL source build.
        # Neither the package build flags nor installed system libraries change.
        cmake = shutil.which("cmake")
        if not cmake:
            raise SystemExit("cmake is required for the locked SDL3 source build")
        wrapper = work / "test-cmake"
        wrapper.write_text(
            '#!/bin/bash\nset -eu\n'
            'case "${1:-}" in */sdl3-src-*/SDL)\n'
            '  set -- "$@" -DSDL_X11=ON -DSDL_WAYLAND=OFF -DSDL_KMSDRM=OFF'
            ' -DSDL_OFFSCREEN=ON -DSDL_UNIX_CONSOLE_BUILD=ON'
            ' -DSDL_OPENGL=OFF -DSDL_OPENGLES=OFF -DSDL_VULKAN=OFF;;\n'
            'esac\nexec "$PONG_TEST_REAL_CMAKE" "$@"\n'
        )
        wrapper.chmod(0o700)
        env.update(CMAKE=str(wrapper), PONG_TEST_REAL_CMAKE=cmake)


    def executable(*args, link=()):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *args, "--locked", "--manifest-path", MANIFEST, *extra,
            "--message-format=json", *link, env=env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == "pong-sdl3"}
        if len(paths) != 1:
            raise SystemExit("Expected one SDL3 executable for this build mode")
        return paths.pop()

    unit = executable("test", "--bin", "pong-sdl3", "--no-run")
    live = executable("build", "--bin", "pong-sdl3")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    subprocess.run([unit, "--ignored", "--exact",
                    "event_queue_adapter_test::own_event_queue_drives_live_controls_without_os_input"],
                   check=True, timeout=20, cwd=ROOT, env=env)
    frames = work / "frames"
    result = output(live, "--scripted-test", "--scripted-captures", frames,
                    env=env, timeout=35)
    rows = [json.loads(line) for line in result.splitlines() if line.startswith("{")]
    if len(rows) != 13 or rows[-1]["tick"] != 1440 or not rows[-1]["finished"]:
        raise SystemExit("Incomplete SDL3 replay")
    captures = sorted(frames.glob("tick-*.png"))
    expected = [f"tick-{tick:04}.png" for tick in (120, 240, 480, 600, 1320, 1440)]
    if [p.name for p in captures] != expected:
        raise SystemExit("Wrong six app-owned replay frames")
    for frame in captures:
        with frame.open("rb") as file:
            header = file.read(24)
        if header[:8] != b"\x89PNG\r\n\x1a\n" or len(header) != 24:
            raise SystemExit(f"Invalid replay PNG: {frame.name}")
        if tuple(int.from_bytes(header[i:i+4], "big") for i in (16, 20)) != (900, 500):
            raise SystemExit(f"Unexpected replay PNG size: {frame.name}")
    print("SDL3 replay verified: 13 telemetry states and six app-owned frames.")
    xreplay, result = scripted_and_timed(live, env, work)
    xrows = [json.loads(line) for line in xreplay.splitlines() if line.startswith("{")]
    if xrows != rows:
        raise SystemExit("SDL3 replay changed when given live action keys or focus events")
    print("SDL3 ignored live actions during replay; offscreen and X11 telemetry matched.")
    measurements = [json.loads(line.removeprefix("PONG_BENCHMARK "))
                    for line in result.splitlines() if line.startswith("PONG_BENCHMARK ")]
    result, = measurements
    if result["metric"] != "frame_callback_interval_ms" or result["samples"] <= 0:
        raise SystemExit("SDL3 callback timer failed to report")
    print("SDL3 callback timer contract passed (no performance figures reported).")
    rejected = subprocess.run([live], env=dict(env, SDL_VIDEODRIVER="pong-test-no-such-driver"),
                              cwd=work, capture_output=True, text=True, timeout=10)
    if rejected.returncode == 0 or "pong-test-no-such-driver" not in rejected.stderr:
        raise SystemExit("SDL3 did not report an unavailable video backend")
    print("SDL3 rejects an unavailable video backend without opening a window.")
    # Preserve the ordinary linked binary before building the error fixture.
    # Only the isolated Rust app is relinked; installed SDL is never modified.
    ordinary = work / "pong-sdl3-ordinary"
    shutil.copy2(live, ordinary)
    wrapper = work / "sdl-failures.o"
    compiler = shutil.which("cc")
    if not compiler:
        raise SystemExit("A C compiler is needed for the SDL error fixture")
    subprocess.run([compiler, "-std=c11", "-Wall", "-Wextra", "-Werror", "-c",
                    Path(__file__).with_name("sdl_failures.c"), "-o", wrapper],
                   check=True, timeout=30)
    flags = [f"-Clink-arg={wrapper}"] + [
        f"-Clink-arg=-Wl,--wrap={symbol}" for symbol in
        ("SDL_CreateWindowWithProperties", "SDL_RenderFillRect",
         "SDL_RenderReadPixels", "SDL_ConvertSurface")
    ]
    fixture = executable("rustc", "--bin", "pong-sdl3", link=("--", *flags))
    for failure in ("window", "rectangle", "readback", "convert"):
        output_dir = work / f"failure-{failure}"
        args = [fixture, "--scripted-test", "--scripted-captures", output_dir]
        rejected = subprocess.run(args, env=dict(env, PONG_TEST_SDL_FAILURE=failure), cwd=work,
                                  capture_output=True, text=True, timeout=20)
        if rejected.returncode == 0 or f"Pong SDL test fixture: {failure}" not in rejected.stderr:
            raise SystemExit(f"SDL {failure} did not return the isolated diagnostic: {rejected.stderr}")
        if list(output_dir.glob("*.png")):
            raise SystemExit(f"SDL {failure} wrote a frame despite the failure")
        print(f"SDL3 returned the injected {failure} error without a frame.")
    binaries = [unit, ordinary, fixture]
    profiles = sorted(work.glob("sdl3-*.profraw"))
    if len(profiles) < 6:
        raise SystemExit("Missing exact profile buffers")
    host = next(line.split(": ", 1)[1] for line in output("rustc", TOOLCHAIN, "-vV").splitlines()
                if line.startswith("host: "))
    llvm = Path(output("rustc", TOOLCHAIN, "--print", "sysroot").strip()) / "lib" / "rustlib" / host / "bin"
    profile = work / "low-level.profdata"
    output(llvm / "llvm-profdata", "merge", "-sparse", *profiles, "-o", profile)
    args = (binaries[0], *(f"--object={exe}" for exe in binaries[1:]), f"-instr-profile={profile}", SOURCE)
    lines = {}
    for row in output(llvm / "llvm-cov", "export", "-format=lcov", *args).splitlines():
        if row.startswith("DA:"):
            number, hits, *_ = row[3:].split(",")
            number = int(number)
            if number <= last and number not in excluded:
                lines[number] = lines.get(number, False) or int(hits) > 0
    raw = json.loads(output(llvm / "llvm-cov", "export", *args))
    entries = [item for block in raw["data"] for item in block["files"]
               if Path(item["filename"]).resolve() == SOURCE]
    entry, = entries
    branches = {}
    # A generic helper can be instantiated separately in two test executables.
    # Count a branch once per source span and outcome, not once per instance.
    for first, first_col, end, end_col, yes, no, *_ in entry["branches"]:
        if first <= last and first not in excluded:
            for outcome, hits in enumerate((yes, no)):
                key = first, first_col, end, end_col, outcome
                branches[key] = branches.get(key, False) or hits > 0
    for label, counters in (("lines", lines), ("branches", branches)):
        if not counters:
            raise SystemExit(f"Missing authored {label} counters")
        missed = [loc for loc, hit in sorted(counters.items()) if not hit]
        count = len(counters)
        covered = count - len(missed)
        print(f"Pong SDL3 Linux authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")


if __name__ == "__main__":
    if sys.argv[1:] not in ([], ["--system-sdl"]):
        sys.exit("Usage: report.py [--system-sdl]")
    with tempfile.TemporaryDirectory(prefix="pong-sdl3-coverage-") as scratch:
        measure(Path(scratch), authored_end())
