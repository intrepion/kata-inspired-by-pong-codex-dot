"""Report authored Pixels Linux code with private software-Vulkan renderer checks."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'coverage-softbuffer'))
from private_x11 import display
from window_probe import guarded_replay, guarded_timer, live as live_controls

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/pixels/Cargo.toml"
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
        modules = list(re.finditer(r'^#\[cfg\((?:test|all\(test, target_os = "linux"\))\)\]\nmod [a-z_]+ \{\n[\s\S]*?^}\s*$', source, re.M))
        if len(modules) != source.count("#[cfg(test)]") + (path.name == "main.rs"):
            raise SystemExit(f"Unexpected inline test module: {path.name}")
        excluded[path] = {
            n for match in modules for n in range(source[:match.start()].count("\n") + 1,
                                                   source[:match.end()].count("\n") + 1)
        }
        if path.name == "main.rs":
            test_hook = ('                    #[cfg(all(test, target_os = "linux"))]\n'
                         '                    let rendered = window_fault_tests::render_result(rendered);\n')
            if source.count(test_hook) != 1:
                raise SystemExit("Unexpected Pixels test hook")
            start = source[:source.index(test_hook)].count("\n") + 1
            excluded[path].update([start, start + 1])
    return excluded


def measure(work, excluded):
    # Scope instrumentation to the authored crate. Exporting large
    # dependency mappings adds counters unrelated to this report and LLVM
    # can flag mismatches in inline/generic dependency instantiations.
    wrapper = work / "pixels-coverage-rustc"
    wrapper.write_text(
        "#!/bin/sh\n"
        'rustc=$1; shift\n'
        'previous=\n'
        'for arg do\n'
        '  if [ "$previous" = --crate-name ] && [ "$arg" = pong_pixels ]; then\n'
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
    runtime = work / "runtime"
    runtime.mkdir(mode=0o700)
    icd_name = os.environ.get("PONG_TEST_VULKAN_ICD")
    if not icd_name:
        raise SystemExit("Set PONG_TEST_VULKAN_ICD to a specific software Vulkan manifest")
    icd = Path(icd_name).resolve(strict=True)
    details = json.loads(icd.read_text())
    if "lvp" not in Path(details["ICD"]["library_path"]).name:
        raise SystemExit("The Vulkan manifest does not name Mesa lavapipe")

    def executable(*args):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *args, "--locked", "--manifest-path", MANIFEST,
            "--message-format=json", env=env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == "pong-pixels"}
        if len(paths) != 1:
            raise SystemExit("Expected one Pixels executable for this build mode")
        return paths.pop()

    unit = executable("test", "--bin", "pong-pixels", "--no-run")
    live = executable("build", "--bin", "pong-pixels")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    with display(work) as (xenv, _):
        xenv = dict(xenv, LLVM_PROFILE_FILE=str(work / "window-%p-%m.profraw"),
                    VK_DRIVER_FILES=str(icd), VK_ICD_FILENAMES=str(icd),
                    VK_LOADER_LAYERS_DISABLE="~implicit~", WGPU_BACKEND="vulkan",
                    XDG_RUNTIME_DIR=str(runtime))
        for key in ("VK_ADD_DRIVER_FILES", "VK_INSTANCE_LAYERS", "VK_LAYER_PATH",
                    "VK_ADD_LAYER_PATH", "WGPU_ADAPTER_NAME", "WGPU_POWER_PREF"):
            xenv.pop(key, None)
        for fault in ("resize", "render"):
            result = output(unit, "--ignored", "--exact", "window_fault_tests::owned_window_failures_stop_the_event_loop",
                            "--nocapture", env=dict(xenv, PONG_PIXELS_REPORT_FAULT=fault,
                                LLVM_PROFILE_FILE=str(work / "unit-%p-%m.profraw")),
                            stderr=subprocess.STDOUT, timeout=30)
            marker = f"Pixels window fault exited after {fault} error."
            if marker not in result:
                raise SystemExit(f"Missing expected renderer failure: {result}")
            print(marker)
        live_controls(live, xenv, work)
        frames = work / "frames"
        result = guarded_replay(live, xenv, work, frames)
        rows = [json.loads(line) for line in result.splitlines() if line.startswith("{")]
        if len(rows) != 13 or rows[-1]["tick"] != 1440 or not rows[-1]["finished"]:
            raise SystemExit("Incomplete Pixels replay")
        captures = sorted(frames.glob("tick-*.png"))
        expected = [f"tick-{tick:04}.png" for tick in (120, 240, 480, 600, 1320, 1440)]
        if [p.name for p in captures] != expected:
            raise SystemExit("Wrong six app-owned replay frames")
        for frame in captures:
            with frame.open("rb") as png:
                header = png.read(24)
            if header[:8] != b"\x89PNG\r\n\x1a\n" or len(header) != 24:
                raise SystemExit(f"Invalid replay PNG: {frame.name}")
            if tuple(int.from_bytes(header[i:i+4], "big") for i in (16, 20)) != (900, 500):
                raise SystemExit(f"Unexpected replay PNG size: {frame.name}")
        print("Pixels replay ignored live keys and verified 13 telemetry states and six app-owned frames.")
        result = guarded_timer(live, xenv, work)
        data, = [json.loads(row.removeprefix("PONG_BENCHMARK "))
                 for row in result.splitlines() if row.startswith("PONG_BENCHMARK ")]
        if (not data["samples"] or data["metric"] != "frame_callback_interval_ms"
                or not data["resized"]):
            raise SystemExit("Pixels callback timer failed to report")
        print("Pixels guarded timer handled action keys, focus and resize (no performance figures reported).")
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
    for label, executable, minimum_runs in (("unit", unit, 1), ("window", live, 3)):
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
    for label, counters in (("lines", lines), ("branches", branches)):
        if not counters:
            raise SystemExit(f"Missing authored {label} counters")
        missed = [loc for loc, hit in sorted(counters.items()) if not hit]
        count = len(counters)
        covered = count - len(missed)
        print(f"Pong Pixels Linux authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pong-pixels-coverage-") as scratch:
        measure(Path(scratch), authored_test_lines())
