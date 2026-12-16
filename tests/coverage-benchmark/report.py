"""Measure the callback sampler with deterministic tests, not speed benchmarks."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "crates/pong-benchmark/src/lib.rs"
TOOLCHAIN = "+nightly-2026-11-26"
if set(SOURCE.parent.rglob("*.rs")) != {SOURCE}:
    raise SystemExit("Unknown benchmark sampler source; review the coverage scope")
source_lines = SOURCE.read_text().splitlines()
cutoff = source_lines.index("#[cfg(test)]") + 1
test_lines = source_lines[cutoff:]
if not test_lines or test_lines[0] != "mod tests {" or test_lines.index("}") != len(test_lines) - 1:
    raise SystemExit("Unexpected benchmark sampler test layout")


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


with tempfile.TemporaryDirectory(prefix="pong-benchmark-coverage-") as scratch:
    work = Path(scratch)
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "core-%p-%m.profraw"),
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")
    records = map(json.loads, output("cargo", TOOLCHAIN, "test", "--locked", "-p", "pong-benchmark",
                                     "--lib", "--no-run", "--message-format=json", env=env).splitlines())
    binaries = [item["executable"] for item in records
                if item.get("reason") == "compiler-artifact" and item.get("executable")
                and item["target"]["name"] == "pong_benchmark" and item["profile"]["test"]]
    if len(binaries) != 1:
        raise SystemExit("Expected one exact benchmark sampler test executable")
    exe, = binaries
    subprocess.run([exe], check=True, cwd=ROOT, env=env, timeout=45)
    host = next(line.split(": ", 1)[1] for line in output("rustc", TOOLCHAIN, "-vV").splitlines()
                if line.startswith("host: "))
    llvm = Path(output("rustc", TOOLCHAIN, "--print", "sysroot").strip()) / "lib" / "rustlib" / host / "bin"
    counts = sorted(work.glob("core-*.profraw"))
    if not counts:
        raise SystemExit("Missing sampler profile")
    profile = work / "core.profdata"
    output(llvm / "llvm-profdata", "merge", "-sparse", *counts, "-o", profile)
    flags = (exe, f"-instr-profile={profile}", SOURCE)
    display = output(llvm / "llvm-cov", "show", *flags)
    lines = {}
    for row in display.splitlines():
        match = re.match(r"^\s*(\d+)\|\s*([\d.]+[A-Za-z]?)\s*\|", row)
        if match and int(match[1]) < cutoff:
            line = int(match[1])
            if line in lines:
                raise SystemExit("Duplicate authored line in LLVM report")
            lines[line] = match[2] != "0"
    raw = json.loads(output(llvm / "llvm-cov", "export", *flags))
    entries = [item for data in raw["data"] for item in data["files"]
               if Path(item["filename"]).resolve() == SOURCE]
    entry, = entries
    branches = [branch for branch in entry["branches"] if branch[0] < cutoff]
    for line, covered in lines.items():
        if not covered:
            print(f"Uncovered authored line: {line}")
    for branch in branches:
        if min(branch[4:6]) == 0:
            print(f"Uncovered authored branch: {branch[0]}:{branch[1]} counts {branch[4:6]}")
    for label, covered, total in (
        ("lines", sum(lines.values()), len(lines)),
        ("branches", sum(sum(hits > 0 for hits in b[4:6]) for b in branches), 2 * len(branches)),
    ):
        if total == 0:
            raise SystemExit(f"No authored {label} mapped")
        print(f"Pong benchmark sampler authored {label}: {covered}/{total} ({covered / total:.2%})")
