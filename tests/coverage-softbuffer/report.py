"""Report authored Softbuffer frontend source compiled on Linux, not the AppKit backend."""
import json
import sys
import os
from pathlib import Path
import re
import subprocess
import tempfile
from private_x11 import display, interactive

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/softbuffer/Cargo.toml"
SOURCE = MANIFEST.parent / "src/main.rs"
TOOLCHAIN = "+nightly-2026-11-26"


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


def authored_end():
    if set(SOURCE.parent.rglob("*.rs")) != {SOURCE, SOURCE.parent / "appkit.rs"}:
        raise SystemExit("Unknown source file; review scope")
    source = SOURCE.read_text()
    tests_only = re.compile(r"(?:\s*#\[cfg\((?:test|all\(test, target_os = \"linux\"\))\)\]\nmod [a-z_]+ \{\n[\s\S]*?^}\s*)+\Z", re.M)
    match = tests_only.search(source)
    if not match or "#[cfg(test)]" in source[:match.start()]:
        raise SystemExit("Expected a consecutive suffix of inline test modules")
    return len(source[:match.start()].splitlines())


def measure(work, last):
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "softbuffer-%p-%m.profraw"),
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")
    def executable(*args):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *args, "--locked", "--manifest-path", MANIFEST,
            "--message-format=json", env=env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == "pong-softbuffer"}
        if len(paths) != 1:
            raise SystemExit("Expected one Softbuffer executable for this build mode")
        return paths.pop()

    unit = executable("test", "--bin", "pong-softbuffer", "--no-run")
    live = executable("build", "--bin", "pong-softbuffer")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    with display(work) as (xenv, server):
        xenv = dict(xenv, LLVM_PROFILE_FILE=env["LLVM_PROFILE_FILE"])
        subprocess.run([unit, "--ignored", "--exact",
                        "renderer_adapter_tests::frontend_draws_and_restores_after_its_own_focus_callbacks"],
                       check=True, timeout=15, cwd=ROOT, env=xenv)
        interactive(live, xenv, server, work)
        frames = work / "frames"
        result = interactive(live, xenv, server, work, captures=frames)
        rows = [json.loads(line) for line in result.splitlines() if line.startswith("{")]
        if len(rows) != 13 or rows[-1]["tick"] != 1440 or not rows[-1]["finished"]:
            raise SystemExit("Incomplete Softbuffer replay")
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
        print("Softbuffer replay verified: 13 telemetry states and six app-owned frames.")
        result = interactive(live, xenv, server, work, benchmark=True)
        entry, = [json.loads(line.removeprefix("PONG_BENCHMARK "))
                  for line in result.splitlines() if line.startswith("PONG_BENCHMARK ")]
        assert entry["metric"] == "frame_callback_interval_ms"
        assert entry["samples"] > 0 and entry["resized"] is True
        print("Softbuffer callback timer contract passed (no performance figures reported).")
    binaries = [unit, live]
    profiles = sorted(work.glob("softbuffer-*.profraw"))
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
        print(f"Pong Softbuffer Linux authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pong-softbuffer-coverage-") as scratch:
        measure(Path(scratch), authored_end())
