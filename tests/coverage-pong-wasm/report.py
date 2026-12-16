"""Report host instrumentation of the authored Rust WebAssembly bridge."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "crates/pong-wasm/src/lib.rs"
TOOLCHAIN = "+" + (sys.argv[1] if len(sys.argv) > 1 else "nightly-2026-11-26")
sources = set(SOURCE.parent.rglob("*.rs"))
if sources != {SOURCE}:
    raise SystemExit("Inspect pong-wasm source inventory before claiming whole-crate coverage")
source_lines = SOURCE.read_text().splitlines()
cutoff = source_lines.index("#[cfg(test)]") + 1
# Test module is one top-level block followed by exactly one test-only file.
# Fail if authored runtime code is added after the currently measured prefix.
test_lines = source_lines[cutoff:]
if not test_lines or test_lines.pop(0) != "mod demo_tests {":
    raise SystemExit("Unexpected inline test layout")
end = test_lines.index("}")
tail = [line for line in test_lines[end + 1 :] if line]
if tail:
    raise SystemExit("Unexpected code after the inline tests")


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


with tempfile.TemporaryDirectory(prefix="pong-wasm-coverage-") as scratch:
    work = Path(scratch)
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "core-%p-%m.profraw"),
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")
    records = map(json.loads, output("cargo", TOOLCHAIN, "test", "--locked", "-p", "pong-wasm",
                                     "--lib", "--no-run", "--message-format=json", env=env).splitlines())
    binaries = [item["executable"] for item in records
                if item.get("reason") == "compiler-artifact" and item.get("executable")
                and item["target"]["name"] == "pong_wasm" and item["profile"]["test"]]
    if len(binaries) != 1:
        raise SystemExit("Expected one exact WASM ABI test executable")
    exe, = binaries
    subprocess.run([exe], check=True, cwd=ROOT, env=env, timeout=45)
    host = next(line.split(": ", 1)[1] for line in output("rustc", TOOLCHAIN, "-vV").splitlines()
                if line.startswith("host: "))
    llvm = Path(output("rustc", TOOLCHAIN, "--print", "sysroot").strip()) / "lib" / "rustlib" / host / "bin"
    counts = sorted(work.glob("core-*.profraw"))
    if not counts:
        raise SystemExit("Missing WASM ABI profile")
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
            if label == "lines":
                raise SystemExit("No authored lines mapped")
            print("Pong WASM bridge authored branches: no LLVM branch counters; ABI match arms covered by lines and tests")
        else:
            print(f"Pong WASM bridge authored {label}: {covered}/{total} ({covered / total:.2%})")
