"""Report native-instrumented authored web controller code, excluding test modules."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "experiments/web-ui-common/src/lib.rs"
TOOLCHAIN = "+" + (sys.argv[1] if len(sys.argv) > 1 else "nightly-2026-11-26")
sources = set(SOURCE.parent.rglob("*.rs"))
if sources != {SOURCE}:
    raise SystemExit("Inspect pong-wasm source inventory before claiming whole-crate coverage")
source_lines = SOURCE.read_text().splitlines()
tests = []
for index, line in enumerate(source_lines):
    if line != "#[cfg(test)]":
        continue
    if source_lines[index + 1] not in {"mod tests {", "mod focus_tests {"}:
        raise SystemExit("Unexpected test module; audit coverage scope")
    end = source_lines.index("}", index + 2)
    tests.append((index + 1, end + 1))
if len(tests) != 2:
    raise SystemExit("Expected both explicit test modules")


def authored(line):
    return not any(first <= line <= last for first, last in tests)


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


with tempfile.TemporaryDirectory(prefix="pong-web-common-coverage-") as scratch:
    work = Path(scratch)
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "core-%p-%m.profraw"),
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")
    records = map(json.loads, output("cargo", TOOLCHAIN, "test", "--locked", "--manifest-path",
                                     "experiments/web-ui-common/Cargo.toml",
                                     "--lib", "--no-run", "--message-format=json", env=env).splitlines())
    binaries = [item["executable"] for item in records
                if item.get("reason") == "compiler-artifact" and item.get("executable")
                and item["target"]["name"] == "pong_web_ui_common" and item["profile"]["test"]]
    if len(binaries) != 1:
        raise SystemExit("Expected one exact web controller test executable")
    exe, = binaries
    subprocess.run([exe], check=True, cwd=ROOT, env=env, timeout=45)
    host = next(line.split(": ", 1)[1] for line in output("rustc", TOOLCHAIN, "-vV").splitlines()
                if line.startswith("host: "))
    llvm = Path(output("rustc", TOOLCHAIN, "--print", "sysroot").strip()) / "lib" / "rustlib" / host / "bin"
    counts = sorted(work.glob("core-*.profraw"))
    if not counts:
        raise SystemExit("Missing web controller profile")
    profile = work / "core.profdata"
    output(llvm / "llvm-profdata", "merge", "-sparse", *counts, "-o", profile)
    flags = (exe, f"-instr-profile={profile}", SOURCE)
    display = output(llvm / "llvm-cov", "show", *flags)
    lines = {}
    for row in display.splitlines():
        match = re.match(r"^\s*(\d+)\|\s*([\d.]+[A-Za-z]?)\s*\|", row)
        if match and authored(int(match[1])):
            line = int(match[1])
            if line in lines:
                raise SystemExit("Duplicate authored line in LLVM report")
            lines[line] = match[2] != "0"
    raw = json.loads(output(llvm / "llvm-cov", "export", *flags))
    entries = [item for data in raw["data"] for item in data["files"]
               if Path(item["filename"]).resolve() == SOURCE]
    entry, = entries
    branches = [branch for branch in entry["branches"] if authored(branch[0])]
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
        else:
            print(f"Pong web controller authored host {label}: {covered}/{total} ({covered / total:.2%})")

print("Native instrumentation only. The wasm32 location-query branch is not executed here.")
