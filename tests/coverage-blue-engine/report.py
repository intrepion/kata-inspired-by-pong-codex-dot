"""Report authored Blue Engine Linux code with private Linux windowed renderer checks (isolated software ICD)."""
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
from private_window import check_live_window, check_winning_frame

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/blue-engine/Cargo.toml"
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
        modules = list(re.finditer(r'^#\[cfg\((?:test|all\(test,[^\n]+)\)\]\nmod [a-z_]+ \{\n[\s\S]*?^}\s*$', source, re.M))
        if len(modules) != source.count("#[cfg(test)]") + source.count("#[cfg(all(test,"):
            raise SystemExit(f"Unexpected inline test module: {path.name}")
        fixtures = list(re.finditer(
            r'^([ \t]*)#\[cfg\((?:all\()?pong_blue_coverage_fixture[^\n]*\n'
            r'(?:[ \t]*(?:let |coverage_fixture::)[^\n]*;\n|[\s\S]*?^\1\}\s*?$)',
            source, re.M,
        ))
        if len(fixtures) != source.count("#[cfg(pong_blue_coverage_fixture)]") + source.count("#[cfg(all(pong_blue_coverage_fixture,"):
            raise SystemExit(f"Unexpected coverage-only fixture in {path.name}")
        modules.extend(fixtures)
        excluded[path] = {
            n for match in modules for n in range(source[:match.start()].count("\n") + 1,
                                                   source[:match.end() - 1].count("\n") + 2)
        }
    return excluded


def measure(work, excluded, source_snapshot):
    # Scope instrumentation to the authored crate. Exporting large
    # dependency mappings adds counters unrelated to this report and LLVM
    # can flag mismatches in inline/generic dependency instantiations.
    wrapper = work / "raw-wgpu-coverage-rustc"
    wrapper.write_text(
        "#!/bin/sh\n"
        'rustc=$1; shift\n'
        'previous=\n'
        'for arg do\n'
        '  if [ "$previous" = --crate-name ] && [ "$arg" = pong_blue_engine ]; then\n'
        '    exec "$rustc" "$@" -C instrument-coverage -Z coverage-options=branch --cfg pong_blue_coverage_fixture\n'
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
    for name in ("PONG_BLUE_TEST_WINNER", "PONG_BLUE_TEST_RECT", "PONG_BLUE_TEST_CAPTURE_FORMAT",
                 "PONG_BLUE_TEST_SCENARIO_ROLLOVER"):
        env.pop(name, None)
    runtime = work / "runtime"
    runtime.mkdir(mode=0o700)
    icd_name = os.environ.get("PONG_TEST_VULKAN_ICD")
    if not icd_name:
        raise SystemExit("Set PONG_TEST_VULKAN_ICD to a specific software Vulkan manifest")
    icd = Path(icd_name).resolve(strict=True)
    details = json.loads(icd.read_text())
    if "lvp" not in Path(details["ICD"]["library_path"]).name:
        raise SystemExit("The Vulkan manifest does not name Mesa lavapipe")

    def executable(*args, build_env=env):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *args, "--locked", "--manifest-path", MANIFEST,
            "--message-format=json", env=build_env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == "pong-blue-engine"}
        if len(paths) != 1:
            raise SystemExit("Expected one Blue Engine executable for this build mode")
        return paths.pop()

    unit = executable("test", "--bin", "pong-blue-engine", "--no-run")
    live = executable("build", "--bin", "pong-blue-engine")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    def verify_replay(binary, xenv, frames, extent, marker):
        result = output(binary, "--scripted-test", "--scripted-captures", frames,
                        env=xenv, stderr=subprocess.STDOUT, timeout=84)
        rows = [json.loads(line) for line in result.splitlines() if line.startswith('{"scenario":')]
        if len(rows) != 13 or rows[-1]["tick"] != 1440 or not rows[-1]["finished"]:
            raise SystemExit("Incomplete Blue Engine replay")
        golden = ROOT / "docs/evidence/rust-core-contact-timing-model-20261112.jsonl"
        expected_rows = [json.loads(line) for line in golden.read_text().splitlines()]
        for expected_row, actual in zip(expected_rows, rows, strict=True):
            for field in ("scenario", "seed", "tick", "state", "scores", "finished"):
                if expected_row[field] != actual[field]:
                    raise SystemExit(f"Unexpected replay {field} at tick {actual['tick']}")
            for expected_position, position in zip(
                [expected_row["player"], expected_row["cpu"], *expected_row["ball"]],
                [actual["player"], actual["cpu"], *actual["ball"]],
                strict=True,
            ):
                if not math.isclose(expected_position, position, abs_tol=0.001, rel_tol=0):
                    raise SystemExit(f"Unexpected replay position at tick {actual['tick']}")
        captures = sorted(frames.glob("tick-*.png"))
        expected = [f"tick-{tick:04}.png" for tick in (120, 240, 480, 600, 1320, 1440)]
        if [p.name for p in captures] != expected:
            raise SystemExit("Wrong six app-owned replay frames")
        for frame in captures:
            with frame.open("rb") as png:
                header = png.read(24)
            if header[:8] != b"\x89PNG\r\n\x1a\n" or len(header) != 24:
                raise SystemExit(f"Invalid replay PNG: {frame.name}")
            if tuple(int.from_bytes(header[i:i+4], "big") for i in (16, 20)) != extent:
                raise SystemExit(f"Unexpected replay PNG size: {frame.name}")
        print(marker)
        return result

    with display(work) as (xenv, _):
        xenv = dict(xenv, LLVM_PROFILE_FILE=str(work / "window-%p-%m.profraw"),
                    VK_DRIVER_FILES=str(icd), VK_ICD_FILENAMES=str(icd),
                    VK_LOADER_LAYERS_DISABLE="~implicit~", WGPU_BACKEND="vulkan",
                    XDG_RUNTIME_DIR=str(runtime), LIBGL_ALWAYS_SOFTWARE="1")
        for key in ("VK_ADD_DRIVER_FILES", "VK_INSTANCE_LAYERS", "VK_LAYER_PATH",
                    "VK_ADD_LAYER_PATH", "WGPU_ADAPTER_NAME", "WGPU_POWER_PREF"):
            xenv.pop(key, None)
        verify_replay(live, xenv, work / "frames", (1000, 680),
                      "Blue Engine replay verified: 13 telemetry states and six app-owned frames.")
        result = output(live, "--benchmark", env=xenv, timeout=45)
        data, = [json.loads(row.removeprefix("PONG_BENCHMARK "))
                 for row in result.splitlines() if row.startswith("PONG_BENCHMARK ")]
        if not data["samples"] or data["metric"] != "frame_callback_interval_ms":
            raise SystemExit("Blue Engine callback timer failed to report")
        print("Blue Engine windowed timer completed (no performance figures reported).")
        rollover = output(live, "--benchmark",
                          env=dict(xenv, PONG_BLUE_TEST_SCENARIO_ROLLOVER="1"), timeout=45)
        if ("Blue Engine primed a completed scenario for the live timer rollover check." not in rollover
                or not any(row.startswith("PONG_BENCHMARK ") for row in rollover.splitlines())):
            raise SystemExit("Blue Engine scenario rollover fixture did not complete")
        print("Blue Engine windowed timer finished after a primed scenario rollover.")
        check_live_window(live, xenv, work)
    winning_work = work / "winning-window"
    winning_work.mkdir()
    with display(winning_work) as (winning_xenv, _):
        check_winning_frame(live, dict(xenv, DISPLAY=winning_xenv["DISPLAY"],
                                       XAUTHORITY=winning_xenv["XAUTHORITY"]), winning_work)
    # Keep independently built mappings: enabling headless in the same Cargo
    # target directory would otherwise replace the instrumented windowed binary.
    headless_env = dict(env, CARGO_TARGET_DIR=str(work / "target-headless"))
    headless = executable("build", "--bin", "pong-blue-engine",
                          "--no-default-features", "--features", "capture-headless",
                          build_env=headless_env)
    headless_run_env = dict(xenv, LLVM_PROFILE_FILE=str(work / "headless-%p-%m.profraw"))
    for key in ("DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "XAUTHORITY"):
        headless_run_env.pop(key, None)
    verify_replay(headless, headless_run_env, work / "headless-frames", (1024, 640),
                  "Blue Engine headless replay verified: 13 telemetry states and six 1024×640 app-owned frames.")
    no_display = subprocess.run(
        [live], env=dict(headless_run_env, LLVM_PROFILE_FILE=str(work / "window-%p-%m.profraw")),
        cwd=ROOT, capture_output=True, text=True, timeout=15,
    )
    if no_display.returncode != 1 or "UpdateLoopError" not in no_display.stderr:
        raise SystemExit("Window startup unexpectedly succeeded without a display")
    print("Blue Engine returned the missing-display startup error (no window opened).")
    rgba_env = dict(headless_run_env, PONG_BLUE_TEST_CAPTURE_FORMAT="rgba", PONG_BLUE_TEST_RECT="1")
    rgba_output = verify_replay(headless, rgba_env, work / "rgba-frames", (1024, 640),
                  "Blue Engine RGBA fixture replay matched the scenario and produced six app-owned frames.")
    if "Blue Engine rectangle safely skipped missing objects and hid zero-height rectangles." not in rgba_output:
        raise SystemExit("Missing rectangle guard fixture result")
    print("Blue Engine rectangle guards safely handled a missing object and zero height.")
    for frame in sorted((work / "headless-frames").glob("*.png")):
        if frame.read_bytes() != (work / "rgba-frames" / frame.name).read_bytes():
            raise SystemExit(f"BGRA and emulated RGBA yielded different pixels for {frame.name}")
    print("Blue Engine BGRA and emulated RGBA encoded byte-identical app-owned PNGs.")
    rejected = work / "rejected-frames"
    invalid = subprocess.run(
        [headless, "--scripted-test", "--scripted-captures", rejected],
        env=dict(headless_run_env, PONG_BLUE_TEST_CAPTURE_FORMAT="unsupported"),
        cwd=ROOT, capture_output=True, text=True, timeout=30,
    )
    if invalid.returncode != 101 or "Unsupported app-frame format R8Unorm" not in invalid.stderr or list(rejected.glob("*.png")):
        raise SystemExit("Headless unsupported format did not fail safely before PNG output")
    print("Blue Engine rejected an unsupported app-frame format before PNG output.")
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
    for label, executable, minimum_runs in (("unit", unit, 1), ("window", live, 6),
                                                ("headless", headless, 3)):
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
        print(f"Pong Blue Engine Linux authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pong-raw-wgpu-coverage-") as scratch:
        before = {file: file.read_bytes() for file in SOURCES}
        measure(Path(scratch), authored_test_lines(), before)
