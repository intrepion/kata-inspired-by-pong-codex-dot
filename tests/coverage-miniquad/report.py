"""Report authored Miniquad Linux code with private OpenGL renderer checks."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'coverage-softbuffer'))
from private_x11 import display

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/miniquad/Cargo.toml"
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
    if not match or "#[cfg(test)]" in source[:match.start()]:
        raise SystemExit("Expected a consecutive suffix of inline test modules")
    return len(source[:match.start()].splitlines())


def measure(work, last):
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "miniquad-%p-%m.profraw"),
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")
    def executable(*args):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *args, "--locked", "--manifest-path", MANIFEST,
            "--message-format=json", env=env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == "pong-miniquad"}
        if len(paths) != 1:
            raise SystemExit("Expected one Miniquad executable for this build mode")
        return paths.pop()

    unit = executable("test", "--bin", "pong-miniquad", "--no-run")
    live = executable("build", "--bin", "pong-miniquad")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    with display(work) as (xenv, _):
        xenv = dict(xenv, LLVM_PROFILE_FILE=env["LLVM_PROFILE_FILE"],
                    PONG_MINIQUAD_PRIVATE_DISPLAY=xenv["DISPLAY"], LIBGL_ALWAYS_SOFTWARE="1")
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer_adapter_tests::renderer_dispatches_local_control_and_focus_callbacks"],
                       check=True, timeout=15, cwd=ROOT, env=xenv)
        frames = work / "frames"
        result = output(live, "--scripted-test", "--scripted-captures", frames, env=xenv, timeout=30)
        rows = [json.loads(line) for line in result.splitlines() if line.startswith("{")]
        if len(rows) != 13 or rows[-1]["tick"] != 1440 or not rows[-1]["finished"]:
            raise SystemExit("Incomplete Miniquad replay")
        captures = sorted(frames.glob("tick-*.png"))
        expected = [f"tick-{tick:04}.png" for tick in (120, 240, 480, 600, 1320, 1440)]
        if [p.name for p in captures] != expected:
            raise SystemExit("Wrong six app-owned replay frames")
        for frame in captures:
            header = frame.read_bytes()[:24]
            if header[:8] != b"\x89PNG\r\n\x1a\n" or len(header) != 24:
                raise SystemExit(f"Invalid replay PNG: {frame.name}")
            if tuple(int.from_bytes(header[i:i+4], "big") for i in (16,20)) != (900,500):
                raise SystemExit(f"Unexpected replay PNG size: {frame.name}")
        print("Miniquad replay verified: 13 telemetry states and six app-owned frames.")
        result = output(live, "--benchmark", env=xenv, timeout=32)
        data, = [json.loads(row.removeprefix("PONG_BENCHMARK "))
                 for row in result.splitlines() if row.startswith("PONG_BENCHMARK ")]
        if not data["samples"] or data["metric"] != "frame_callback_interval_ms":
            raise SystemExit("Miniquad callback timer failed to report")
        print("Miniquad callback timer contract passed (no performance figures reported).")
    binaries = [unit, live]
    profiles = sorted(work.glob("miniquad-*.profraw"))
    if len(profiles) < 4:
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
            if number <= last:
                lines[number] = lines.get(number, False) or int(hits) > 0
    raw = json.loads(output(llvm / "llvm-cov", "export", *args))
    entries = [item for block in raw["data"] for item in block["files"]
               if Path(item["filename"]).resolve() == SOURCE]
    entry, = entries
    branches = {}
    # A generic helper can be instantiated separately in two test executables.
    # Count a branch once per source span and outcome, not once per instance.
    for first, first_col, end, end_col, yes, no, *_ in entry["branches"]:
        if first <= last:
            for outcome, hits in enumerate((yes, no)):
                key = first, first_col, end, end_col, outcome
                branches[key] = branches.get(key, False) or hits > 0
    for label, counters in (("lines", lines), ("branches", branches)):
        if not counters:
            raise SystemExit(f"Missing authored {label} counters")
        missed = [loc for loc, hit in sorted(counters.items()) if not hit]
        count = len(counters)
        covered = count - len(missed)
        print(f"Pong Miniquad Linux authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pong-miniquad-coverage-") as scratch:
        measure(Path(scratch), authored_end())
