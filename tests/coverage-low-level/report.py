"""Measure the authored low-level input, timing, rendering, and raster helpers."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/low-level-common/Cargo.toml"
SOURCE = MANIFEST.parent / "src/lib.rs"
TOOLCHAIN = "+nightly-2026-11-26"


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


def authored_end():
    if set(SOURCE.parent.rglob("*.rs")) != {SOURCE}:
        raise SystemExit("Unknown source file; review scope")
    source = SOURCE.read_text()
    tests_only = re.compile(r"(?:\s*#\[cfg\(test\)\]\nmod [a-z_]+ \{\n[\s\S]*?^}\s*)+\Z", re.M)
    match = tests_only.search(source)
    if not match or "#[cfg(test)]" in source[:match.start()]:
        raise SystemExit("Expected a consecutive suffix of inline test modules")
    return len(source[:match.start()].splitlines())


def measure(work, last):
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "low-level-%p-%m.profraw"),
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")
    records = map(json.loads, output(
        "cargo", TOOLCHAIN, "test", "--locked", "--manifest-path", MANIFEST,
        "--no-run", "--message-format=json", env=env).splitlines())
    binaries = sorted({item["executable"] for item in records
                       if item.get("reason") == "compiler-artifact"
                       and item.get("executable") and item["profile"]["test"]})
    if len(binaries) < 2:
        raise SystemExit("Expected library and raster integration test executables")
    for binary in binaries:
        subprocess.run([binary], check=True, timeout=45, cwd=ROOT, env=env)
    profiles = sorted(work.glob("low-level-*.profraw"))
    if len(profiles) < len(binaries):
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
        print(f"Pong shared low-level authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pong-low-level-coverage-") as scratch:
        measure(Path(scratch), authored_end())
