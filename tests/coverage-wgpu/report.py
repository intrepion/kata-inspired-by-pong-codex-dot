"""Report authored raw wgpu Linux code with private software-Vulkan renderer checks."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'coverage-softbuffer'))
from private_x11 import display
from window_probe import guarded_timer, live as live_controls, scripted_with_ignored_keys

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/wgpu/Cargo.toml"
SOURCES = {MANIFEST.parent / "src" / p for p in ("main.rs", "renderer.rs")}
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
        excluded[path] = {
            n for match in modules for n in range(source[:match.start()].count("\n") + 1,
                                                   source[:match.end()].count("\n") + 1)
        }
        seams = list(re.finditer(
            r'^ +#\[cfg\(all\(target_os = "linux", test, not\(feature = "linux-opengl-probe"\)\)\)\]\n'
            r' +(?:let acquire_frame = \|\| private_surface_contract::acquire_frame\(acquire_frame\)'
            r'|let capture_format = private_surface_contract::capture_format\(capture_format\)'
            r'|let format = private_surface_contract::capture_format\(format\)'
            r'|private_surface_contract::assert_real_capture_format\(\)'
            r'|let polled = private_surface_contract::poll_result\(polled\)'
            r'|let received = private_surface_contract::callback_result\(received\));$',
            source, re.M))
        if len(seams) != (6 if path.name == "renderer.rs" else 0):
            raise SystemExit(f"Unexpected raw wgpu test-only acquisition fixture: {path.name}")
        for match in seams:
            start = source[:match.start()].count("\n") + 1
            excluded[path].update((start, start + 1))
        fatal_seams = list(re.finditer(
            r'^        // fatal-coverage-fixture:start\n[\s\S]*?^        // fatal-coverage-fixture:end$',
            source, re.M))
        if len(fatal_seams) != (1 if path.name == "renderer.rs" else 0):
            raise SystemExit(f"Unexpected raw wgpu fatal exit fixture: {path.name}")
        for match in fatal_seams:
            start = source[:match.start()].count("\n") + 1
            excluded[path].update(range(start, start + match[0].count("\n") + 1))
    return excluded


def measure(work, excluded, source_snapshot, opengl, counter_output):
    # Scope instrumentation to the authored crate. Exporting large
    # dependency mappings adds counters unrelated to this report and LLVM
    # can flag mismatches in inline/generic dependency instantiations.
    wrapper = work / "raw-wgpu-coverage-rustc"
    wrapper.write_text(
        "#!/bin/sh\n"
        'rustc=$1; shift\n'
        'previous=\n'
        'for arg do\n'
        '  if [ "$previous" = --crate-name ] && [ "$arg" = pong_wgpu ]; then\n'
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
    driver_env = {"WGPU_BACKEND": "gl", "LIBGL_ALWAYS_SOFTWARE": "1"} if opengl else {}
    if not opengl:
        icd_name = os.environ.get("PONG_TEST_VULKAN_ICD")
        if not icd_name:
            raise SystemExit("Set PONG_TEST_VULKAN_ICD to a specific software Vulkan manifest")
        icd = Path(icd_name).resolve(strict=True)
        details = json.loads(icd.read_text())
        if "lvp" not in Path(details["ICD"]["library_path"]).name:
            raise SystemExit("The Vulkan manifest does not name Mesa lavapipe")
        driver_env = {"VK_DRIVER_FILES": str(icd), "VK_ICD_FILENAMES": str(icd),
                      "VK_LOADER_LAYERS_DISABLE": "~implicit~", "WGPU_BACKEND": "vulkan"}
    features = ("--features", "linux-opengl-probe") if opengl else ()

    def build_executable(*args, rustc_args=()):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *args, *features, "--locked", "--manifest-path", MANIFEST,
            "--message-format=json", *rustc_args, env=env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == "pong-wgpu"}
        if len(paths) != 1:
            raise SystemExit("Expected one raw wgpu executable for this build mode")
        return paths.pop()

    unit = build_executable("test", "--bin", "pong-wgpu", "--no-run")
    live = build_executable("build", "--bin", "pong-wgpu")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    with display(work) as (xenv, _):
        xenv = dict(xenv, LLVM_PROFILE_FILE=str(work / "window-%p-%m.profraw"),
                    XDG_RUNTIME_DIR=str(runtime), PONG_WGPU_REPORT_BACKEND="1", **driver_env)
        for key in ("VK_ADD_DRIVER_FILES", "VK_INSTANCE_LAYERS", "VK_LAYER_PATH",
                    "VK_ADD_LAYER_PATH", "WGPU_ADAPTER_NAME", "WGPU_POWER_PREF"):
            xenv.pop(key, None)
        renderer_env = dict(xenv, LLVM_PROFILE_FILE=env["LLVM_PROFILE_FILE"],
                            WGPU_TEST_PRIVATE_DISPLAY=xenv["DISPLAY"])
        if opengl:
            subprocess.run([unit, "--ignored", "--exact",
                            "renderer::private_gl_contract::app_owned_gl_capture_survives_surface_without_copy_source"],
                           cwd=work, env=renderer_env, timeout=25, check=True)
            print("Raw wgpu OpenGL captured through an app-owned intermediate without surface COPY_SRC.")
        else:
            subprocess.run([unit, "--ignored", "--exact",
                            "renderer::private_surface_contract::zero_extent_preserves_surface_and_missing_copy_source_leaves_no_capture"],
                           cwd=work, env=renderer_env, timeout=25, check=True)
            subprocess.run([unit, "--ignored", "--exact",
                            "renderer::private_surface_contract::failed_acquisitions_never_emit_stale_capture_and_the_next_frame_recovers"],
                           cwd=work, env=renderer_env, timeout=25, check=True)
            print("Raw wgpu rejects stale captures after missing frames and recovers to a real present.")
            subprocess.run([unit, "--ignored", "--exact",
                            "renderer::private_surface_contract::frontend_skips_missing_frame_then_exits_on_fatal_validation"],
                           cwd=work, env=renderer_env, timeout=25, check=True)
            print("Raw wgpu frontend skipped an unpresented frame, resumed sampling, and exited on fatal validation.")
            subprocess.run([unit, "--ignored", "--exact",
                            "renderer::private_surface_contract::capture_readback_errors_do_not_write_png_and_the_next_capture_succeeds"],
                           cwd=work, env=renderer_env, timeout=25, check=True)
            print("Raw wgpu capture rejects unsupported formats and readback errors without writing PNGs.")
        live_controls(live, xenv, work)
        frames = work / "frames"
        result = scripted_with_ignored_keys(live, xenv, work, frames)
        needed_backend = "Gl" if opengl else "Vulkan"
        if not any(f"PONG_WGPU_LINUX_ADAPTER backend={needed_backend} device_type=Cpu" in row
                   for row in result.splitlines()):
            raise SystemExit(f"Expected a CPU-only {needed_backend} adapter")
        print(f"Raw wgpu software {'OpenGL' if opengl else 'Vulkan'} adapter verified.")
        rows = [json.loads(line) for line in result.splitlines() if line.startswith("{")]
        if len(rows) != 13 or rows[-1]["tick"] != 1440 or not rows[-1]["finished"]:
            raise SystemExit("Incomplete Raw wgpu replay")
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
        print("Raw wgpu replay verified: 13 telemetry states and six app-owned frames.")
        print("Raw wgpu replay ignored native Escape, Return, restart and Space input.")
        if not opengl:
            result = guarded_timer(live, xenv, work)
            data, = [json.loads(row.removeprefix("PONG_BENCHMARK "))
                     for row in result.splitlines() if row.startswith("PONG_BENCHMARK ")]
            if (not data["samples"] or data["metric"] != "frame_callback_interval_ms"
                    or not data["resized"]):
                raise SystemExit("Raw wgpu callback timer failed to report")
            print("Raw wgpu guarded timer handled action keys, focus and resize (no performance figures reported).")
            normal = work / "normal-pong-wgpu"
            Path(live).rename(normal)
            fatal = build_executable("rustc", "--bin", "pong-wgpu",
                                     rustc_args=("--", "--cfg", "raw_wgpu_fatal_probe"))
            fatal_env = dict(xenv, PONG_WGPU_PRIVATE_FATAL_PROBE="1",
                             LLVM_PROFILE_FILE=str(work / "fatal-%p-%m.profraw"))
            failed = subprocess.run([fatal], cwd=work, env=fatal_env, text=True, capture_output=True, timeout=20)
            if failed.returncode != 1 or "Render: Surface validation failed" not in failed.stderr:
                raise SystemExit("Expected injected surface validation to exit the raw wgpu process with code 1")
            print("Raw wgpu standalone process returned exit code 1 after a fatal renderer result.")
            live = normal
    runs = [("unit", unit, 1), ("window", live, 3)]
    if not opengl:
        runs.append(("fatal", fatal, 1))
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
        scope = "Linux OpenGL" if opengl else "Linux"
        print(f"Pong raw wgpu {scope} authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")

    if counter_output is not None:
        payload = {
            "scope": "raw-wgpu-authored-linux-" + ("opengl" if opengl else "vulkan"),
            "head": output("git", "rev-parse", "HEAD").strip(),
            "source_sha256": {
                path.name: hashlib.sha256(content).hexdigest()
                for path, content in sorted(source_snapshot.items())
            },
            "lines": [(*loc, hit) for loc, hit in sorted(lines.items())],
            "branches": [(*loc, hit) for loc, hit in sorted(branches.items())],
        }
        with counter_output.open("x") as receipt:
            json.dump(payload, receipt, sort_keys=True)
            receipt.write("\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--opengl", action="store_true", help="Measure the optional software OpenGL build")
    parser.add_argument("--counter-output", type=Path, help="Write exact authored counters to a new JSON file")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="pong-raw-wgpu-coverage-") as scratch:
        before = {file: file.read_bytes() for file in SOURCES}
        measure(Path(scratch), authored_test_lines(), before, args.opengl, args.counter_output)
