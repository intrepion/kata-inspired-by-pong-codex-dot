"""Report authored Bracket-lib Linux code with private OpenGL renderer checks."""
import argparse
import json
import math
import os
from pathlib import Path
import re
import subprocess
import tempfile
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'coverage-softbuffer'))
from private_x11 import display
from window_probe import close_during_timer, live as live_controls

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/bracket-lib/Cargo.toml"
SOURCES = {MANIFEST.parent / "src/main.rs"}
TOOLCHAIN = "+nightly-2026-11-26"


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


def authored_test_lines():
    if set((MANIFEST.parent / "src").rglob("*.rs")) != SOURCES:
        raise SystemExit("Unknown authored source file; review coverage scope")
    excluded = {}
    for path in SOURCES:
        source = path.read_text()
        modules = list(re.finditer(r"^#\[cfg\(test\)\]\nmod [a-z_]+ \{\n[\s\S]*?^}\s*$", source, re.M))
        if len(modules) != source.count("#[cfg(test)]"):
            raise SystemExit(f"Unexpected inline test module: {path.name}")
        seams = list(re.finditer(r"^ +// coverage-fixture:start\n[\s\S]*?^ +// coverage-fixture:end$", source, re.M))
        if len(seams) != 3 or any("#[cfg(bracket_benchmark_coverage)]" not in m[0] for m in seams):
            raise SystemExit("Unexpected Bracket-lib fixture scope")
        excluded[path] = {
            n for match in modules + seams for n in range(source[:match.start()].count("\n") + 1,
                                                   source[:match.end()].count("\n") + 1)
        }
    return excluded


def measure(work, excluded, source_snapshot, unit_only):
    # Scope instrumentation to the authored crate. Exporting large
    # dependency mappings adds counters unrelated to this report and LLVM
    # can flag mismatches in inline/generic dependency instantiations.
    wrapper = work / "bracket-lib-coverage-rustc"
    wrapper.write_text(
        "#!/bin/sh\n"
        'rustc=$1; shift\n'
        'previous=\n'
        'for arg do\n'
        '  if [ "$previous" = --crate-name ] && [ "$arg" = pong_bracket_lib ]; then\n'
        '    exec "$rustc" "$@" -C instrument-coverage -Z coverage-options=branch\n'
        '  fi\n'
        '  previous=$arg\n'
        'done\n'
        'exec "$rustc" "$@"\n'
    )
    wrapper.chmod(0o700)
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "unit-%p-%m.profraw"),
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="0",
               RUSTC_WRAPPER=str(wrapper), RUSTC_WORKSPACE_WRAPPER="",
               RUSTFLAGS="")
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    def executable(*args, rustc_args=()):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *args, "--locked", "--manifest-path", MANIFEST,
            "--message-format=json", *rustc_args, env=env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == "pong-bracket-lib"}
        if len(paths) != 1:
            raise SystemExit("Expected one Bracket-lib executable for this build mode")
        return paths.pop()

    unit = executable("test", "--bin", "pong-bracket-lib", "--no-run")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    runs = [("unit", unit, 1)]
    if not unit_only:
        runtime = work / "runtime"
        runtime.mkdir(mode=0o700)
        live = executable("build", "--bin", "pong-bracket-lib")
        with display(work) as (xenv, _):
            xenv = dict(xenv, LLVM_PROFILE_FILE=str(work / "window-%p-%m.profraw"),
                        LIBGL_ALWAYS_SOFTWARE="1", XDG_RUNTIME_DIR=str(runtime),
                        WAYLAND_DISPLAY="not-an-open-socket-pong-test")
            live_controls(live, xenv, work)
            frames = work / "frames"
            result = output(live, "--scripted-test", "--scripted-captures", frames,
                            env=xenv, stderr=subprocess.STDOUT, timeout=44)
            if "using process-local X11/XWayland fallback" not in result:
                raise SystemExit("Expected process-local Bracket-lib X11 selection")
            print("Bracket-lib process-local fallback selected the isolated X11 display.")
            rows = [json.loads(line) for line in result.splitlines() if line.startswith("{")]
            if len(rows) != 13 or rows[-1]["tick"] != 1440 or not rows[-1]["finished"]:
                raise SystemExit("Incomplete Bracket-lib replay")
            expected_rows = [json.loads(line) for line in
                             (ROOT / "docs/evidence/rust-core-contact-timing-model-20261112.jsonl").read_text().splitlines()]
            for expected_row, actual in zip(expected_rows, rows, strict=True):
                for key in ("scenario", "seed", "tick", "state", "scores", "finished"):
                    if expected_row[key] != actual[key]:
                        raise SystemExit(f"Unexpected Bracket-lib replay {key} at tick {actual['tick']}")
                for x, y in zip([expected_row["player"], expected_row["cpu"], *expected_row["ball"]],
                                [actual["player"], actual["cpu"], *actual["ball"]], strict=True):
                    if not math.isclose(x, y, abs_tol=0.001, rel_tol=0):
                        raise SystemExit(f"Unexpected Bracket-lib replay position at tick {actual['tick']}")
            captures = sorted(frames.glob("tick-*.png"))
            expected = [f"tick-{tick:04}.png" for tick in (120, 240, 480, 600, 1320, 1440)]
            if [p.name for p in captures] != expected:
                raise SystemExit("Wrong six app-owned replay frames")
            for frame in captures:
                with frame.open("rb") as png:
                    header = png.read(24)
                if header[:8] != b"\x89PNG\r\n\x1a\n" or len(header) != 24:
                    raise SystemExit(f"Invalid replay PNG: {frame.name}")
                if tuple(int.from_bytes(header[i:i+4], "big") for i in (16, 20)) != (720, 480):
                    raise SystemExit(f"Unexpected replay PNG size: {frame.name}")
            print("Bracket-lib replay verified: 13 telemetry states and six app-owned frames.")
            explicit = dict(xenv, WINIT_UNIX_BACKEND="x11")
            result = output(live, "--benchmark", env=explicit, stderr=subprocess.STDOUT, timeout=40)
            if "using process-local X11/XWayland fallback" in result:
                raise SystemExit("An explicit X11 backend choice must not be overridden")
            print("Bracket-lib respected the explicit backend in the isolated timer run.")
            data, = [json.loads(row.removeprefix("PONG_BENCHMARK "))
                     for row in result.splitlines() if row.startswith("PONG_BENCHMARK ")]
            if not data["samples"] or data["metric"] != "frame_callback_interval_ms":
                raise SystemExit("Bracket-lib callback timer failed to report")
            print("Bracket-lib callback timer contract passed (no performance figures reported).")
            close_during_timer(live, explicit, work)
            normal = work / "bracket-lib-normal"
            Path(live).rename(normal)
            fixture = executable("rustc", "--bin", "pong-bracket-lib",
                                 rustc_args=("--", "--cfg", "bracket_benchmark_coverage"))
            result = output(fixture, "--benchmark",
                            env=dict(explicit, LLVM_PROFILE_FILE=str(work / "fixture-%p-%m.profraw")),
                            stderr=subprocess.STDOUT, timeout=40)
            reports = [row for row in result.splitlines() if row.startswith("PONG_BENCHMARK ")]
            order = [row for row in result.splitlines()
                     if row.startswith("PONG_BENCHMARK ") or row == "PONG_TEST_POST_BENCHMARK_TICK"]
            if len(reports) != 1 or order != [reports[0], "PONG_TEST_POST_BENCHMARK_TICK"]:
                raise SystemExit("Extra native callback must follow one report and not emit a second")
            print("Bracket-lib did not sample again on a native callback after completion.")
        runs.extend([("window", normal, 4), ("fixture", fixture, 1)])
    else:
        print("Bracket-lib unit-only scope; no display or rendering exercised.")
    host = next(line.split(": ", 1)[1] for line in output("rustc", TOOLCHAIN, "-vV").splitlines()
                if line.startswith("host: "))
    llvm = Path(output("rustc", TOOLCHAIN, "--print", "sysroot").strip()) / "lib" / "rustlib" / host / "bin"

    def export(label, *args):
        result = subprocess.run([llvm / "llvm-cov", "export", *args], cwd=ROOT, text=True,
                                capture_output=True, check=True)
        if result.stderr.strip():
            raise SystemExit(f"Unexpected LLVM diagnostics in {label}: {result.stderr}")
        return result.stdout

    lines, branches, seen_sources = {}, {}, set()
    # Test instantiations of generic graphics functions may not share the
    # executable's profile hash. Export each mapping with only its own data.
    for label, executable, minimum_runs in runs:
        profiles = sorted(work.glob(f"{label}-*.profraw"))
        if len(profiles) < minimum_runs:
            raise SystemExit(f"Missing exact profiles for {label}")
        profile = work / f"{label}.profdata"
        output(llvm / "llvm-profdata", "merge", "-sparse", *profiles, "-o", profile)
        args = (executable, f"-instr-profile={profile}", *sorted(SOURCES))
        source = None
        for row in export(label, "-format=lcov", *args).splitlines():
            if row.startswith("SF:"):
                source = Path(row[3:]).resolve()
            if source in SOURCES and row.startswith("DA:"):
                number, hits, *_ = row[3:].split(",")
                number = int(number)
                if number not in excluded[source]:
                    key = source.name, number
                    lines[key] = lines.get(key, False) or int(hits) > 0
        raw = json.loads(export(label, *args))
        for entry in (item for block in raw["data"] for item in block["files"]):
            source = Path(entry["filename"]).resolve()
            if source not in SOURCES:
                continue
            seen_sources.add(source)
            for first, first_col, end, end_col, yes, no, *_ in entry["branches"]:
                if first not in excluded[source]:
                    for outcome, hits in enumerate((yes, no)):
                        key = source.name, first, first_col, end, end_col, outcome
                        branches[key] = branches.get(key, False) or hits > 0
    if seen_sources != SOURCES:
        raise SystemExit("One or more authored sources have no counters")
    if any(file.read_bytes() != content for file, content in source_snapshot.items()):
        raise SystemExit("Source changed during measurement; discard the report")
    for label, counters in (("lines", lines), ("branches", branches)):
        if not counters:
            raise SystemExit(f"Missing authored {label} counters")
        missed = [loc for loc, hit in sorted(counters.items()) if not hit]
        count = len(counters)
        covered = count - len(missed)
        scope = "unit-only" if unit_only else "Linux full local window"
        print(f"Pong Bracket-lib {scope} authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--unit-only", action="store_true",
                        help="Do not claim rendering, replay, or live-control execution")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="pong-bracket-lib-coverage-") as scratch:
        before = {file: file.read_bytes() for file in SOURCES}
        measure(Path(scratch), authored_test_lines(), before, args.unit_only)
