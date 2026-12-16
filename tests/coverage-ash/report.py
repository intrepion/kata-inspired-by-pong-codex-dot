"""Report authored Ash Linux code with private software-Vulkan renderer checks."""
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
MANIFEST = ROOT / "experiments/ash/Cargo.toml"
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
        modules = list(re.finditer(r'^#\[cfg\((?:test|all\(test, target_os = "(?:linux|macos)"\))\)\]\nmod [a-z_]+ \{\n[\s\S]*?^}\s*$', source, re.M))
        if len(modules) != source.count("#[cfg(test)]") + source.count("#[cfg(all(test,"):
            raise SystemExit(f"Unexpected inline test module: {path.name}")
        seams = list(re.finditer(
            r'^ +#\[cfg\(all\(target_os = "linux", test\)\)\]\n'
            r' +(?:private_vulkan_contract::fail_after\(private_vulkan_contract::InitStage::[A-Za-z]+\)\?'
            r'|let formats = private_vulkan_contract::surface_formats\(formats\)'
            r'|let caps = private_vulkan_contract::capture_caps\(caps\)'
            r'|let acquire = \|\| private_vulkan_contract::acquire_result\(acquire\)'
            r'|let presentation = private_vulkan_contract::present_result\(presentation\)'
            r'|let supported = private_vulkan_contract::instance_extensions\(supported\)'
            r'|let ext = private_vulkan_contract::surface_extensions\(ext\)'
            r'|private_vulkan_contract::surface_format\(&mut format, &formats\)'
            r'|let caps = private_vulkan_contract::swapchain_limits\(caps, width, height\)'
            r'|let requirements = private_vulkan_contract::capture_memory\(requirements\)'
            r'|let families = private_vulkan_contract::queue_families\(families\)'
            r'|let supports_present = \|\| private_vulkan_contract::present_support\(supports_present\)'
            r'|private_vulkan_contract::assert_real_format_before_native_call\(\)'
            r'|let size = ash_key_contracts::fixture_extent\(size\)'
            r'|let create_surface = \|\| private_vulkan_contract::surface_creation\(create_surface\));$',
            source, re.M))
        if len(seams) != (19 if path.name == "renderer.rs" else 1) or len(seams) != source.count(
                '#[cfg(all(target_os = "linux", test))]'):
            raise SystemExit(f"Unexpected test-only failure fixtures: {path.name}")
        excluded[path] = {
            n for match in modules for n in range(source[:match.start()].count("\n") + 1,
                                                   source[:match.end()].count("\n") + 1)
        }
        for match in seams:
            start = source[:match.start()].count("\n") + 1
            excluded[path].update((start, start + 1))
    return excluded


def measure(work, excluded, source_snapshot, counter_output):
    # Scope instrumentation to the authored crate. Exporting large
    # dependency mappings adds counters unrelated to this report and LLVM
    # can flag mismatches in inline/generic dependency instantiations.
    wrapper = work / "ash-coverage-rustc"
    wrapper.write_text(
        "#!/bin/sh\n"
        'rustc=$1; shift\n'
        'previous=\n'
        'for arg do\n'
        '  if [ "$previous" = --crate-name ] && [ "$arg" = pong_ash ]; then\n'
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
                 and item["target"]["name"] == "pong-ash"}
        if len(paths) != 1:
            raise SystemExit("Expected one Ash executable for this build mode")
        return paths.pop()

    unit = executable("test", "--bin", "pong-ash", "--no-run")
    live = executable("build", "--bin", "pong-ash")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    with display(work) as (xenv, _):
        xenv = dict(xenv, LLVM_PROFILE_FILE=str(work / "window-%p-%m.profraw"),
                    VK_DRIVER_FILES=str(icd), VK_ICD_FILENAMES=str(icd),
                    VK_LOADER_LAYERS_DISABLE="~implicit~", WGPU_BACKEND="vulkan",
                    XDG_RUNTIME_DIR=str(runtime))
        for key in ("VK_ADD_DRIVER_FILES", "VK_INSTANCE_LAYERS", "VK_LAYER_PATH",
                    "VK_ADD_LAYER_PATH", "WGPU_ADAPTER_NAME", "WGPU_POWER_PREF"):
            xenv.pop(key, None)
        renderer_env = dict(xenv, LLVM_PROFILE_FILE=env["LLVM_PROFILE_FILE"],
                            ASH_TEST_PRIVATE_DISPLAY=xenv["DISPLAY"])
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer::private_vulkan_contract::empty_swapchain_and_zero_extent_can_recover_without_a_stale_capture"],
                       cwd=work, env=renderer_env, timeout=20, check=True)
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer::private_vulkan_contract::partial_initialization_failures_can_reopen_and_render"],
                       cwd=work, env=renderer_env, timeout=30, check=True)
        print("Ash recovered and rendered after seven Vulkan initialization failures including surface creation.")
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer::private_vulkan_contract::surface_rejection_does_not_leave_a_stale_swapchain_or_block_recovery"],
                       cwd=work, env=renderer_env, timeout=20, check=True)
        print("Ash rejected missing or unsupported formats, capture support, and capture memory, then recovered.")
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer::private_vulkan_contract::frame_status_requests_rebuild_or_propagates_error"],
                       cwd=work, env=renderer_env, timeout=25, check=True)
        print("Ash rebuilt after out-of-date and suboptimal frames, and propagated surface loss.")
        for test in ("fatal_resize_event_exits_frontend", "fatal_rebuild_exits_frontend_after_recoverable_redraw",
                     "fatal_draw_exits_frontend"):
            subprocess.run([unit, "--ignored", "--exact", f"renderer::private_vulkan_contract::{test}"],
                           cwd=work, env=renderer_env, timeout=20, check=True)
        print("Ash frontend recovered a stale swapchain and cleanly exited on three fatal renderer paths.")
        for test in ("terminal_replay_retries_its_frame_before_exiting",
                     "benchmark_ignores_unpresented_frame_and_reseeds_finished_scenario"):
            subprocess.run([unit, "--ignored", "--exact", f"renderer::private_vulkan_contract::{test}"],
                           cwd=work, env=renderer_env, timeout=20, check=True)
        print("Ash retried the final replay frame and skipped benchmark sampling on an unpresented frame.")
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer::private_vulkan_contract::selects_compatible_queue_and_supported_swapchain_fallbacks"],
                       cwd=work, env=renderer_env, timeout=20, check=True)
        print("Ash rejected queues missing graphics, presentation or swapchain support, then recovered and presented.")
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer::private_vulkan_contract::zero_area_edges_do_not_leave_a_phantom_ball"],
                       cwd=work, env=renderer_env, timeout=20, check=True)
        print("Ash readback confirmed zero-area rectangles leave no phantom ball.")
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer::private_vulkan_contract::late_redraw_does_not_extend_completed_benchmark"],
                       cwd=work, env=renderer_env, timeout=35, check=True)
        print("Ash ignored a late redraw after benchmark completion.")
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer::private_vulkan_contract::zero_window_extent_skips_draw_until_real_size_returns"],
                       cwd=work, env=renderer_env, timeout=20, check=True)
        print("Ash skipped both zero-extent redraw cases and resumed at the real size.")
        live_controls(live, xenv, work)
        invalid = work / "no-vulkan-driver.json"
        invalid.write_text('{"file_format_version":"1.0.0","ICD":{"library_path":"./unavailable.so","api_version":"1.0.0"}}')
        failed = subprocess.run([live], cwd=work, text=True, capture_output=True, timeout=8,
                                env=dict(xenv, VK_DRIVER_FILES=str(invalid), VK_ICD_FILENAMES=str(invalid)))
        if failed.returncode != 1 or "Cannot initialize Vulkan:" not in failed.stderr:
            raise SystemExit("Invalid Vulkan loader setup did not produce the expected clean failure")
        print("Ash reports unavailable Vulkan and exits cleanly.")
        frames = work / "frames"
        result = scripted_with_ignored_keys(live, xenv, work, frames)
        rows = [json.loads(line) for line in result.splitlines() if line.startswith("{")]
        if len(rows) != 13 or rows[-1]["tick"] != 1440 or not rows[-1]["finished"]:
            raise SystemExit("Incomplete Ash replay")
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
        print("Ash replay verified: 13 telemetry states and six app-owned frames.")
        print("Ash replay ignored native Escape, restart and Space input.")
        result = guarded_timer(live, xenv, work)
        data, = [json.loads(row.removeprefix("PONG_BENCHMARK "))
                 for row in result.splitlines() if row.startswith("PONG_BENCHMARK ")]
        if (not data["samples"] or data["metric"] != "frame_callback_interval_ms"
                or not data["resized"]):
            raise SystemExit("Ash callback timer failed to report")
        print("Ash guarded timer handled action keys, focus and resize (no performance figures reported).")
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
    if any(file.read_bytes() != content for file, content in source_snapshot.items()):
        raise SystemExit("Source changed during measurement; discard the report")
    for label, counters in (("lines", lines), ("branches", branches)):
        if not counters:
            raise SystemExit(f"Missing authored {label} counters")
        missed = [loc for loc, hit in sorted(counters.items()) if not hit]
        count = len(counters)
        covered = count - len(missed)
        print(f"Pong Ash Linux authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")

    if counter_output is not None:
        payload = {
            "scope": "ash-authored-linux",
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
    parser.add_argument("--counter-output", type=Path, help="Write exact authored counters to a new JSON file")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="pong-ash-coverage-") as scratch:
        before = {file: file.read_bytes() for file in SOURCES}
        measure(Path(scratch), authored_test_lines(), before, args.counter_output)
