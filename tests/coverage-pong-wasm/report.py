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


def report_match_outcomes(raw):
    # Rust/LLVM maps match arms as expression regions rather than true/false
    # branch records. Require an exact region for each authored outcome.
    authored = [line.split("//", 1)[0] for line in source_lines[:cutoff - 1]]
    code = "\n".join(authored)
    if re.findall(r"\bmatch\s+([^\n{]+)\s*\{", code) != ["index ", "g.state "]:
        raise SystemExit("Review the authored match inventory before measuring outcomes")
    if re.search(r"\b(?:if|while|for|loop)\b|&&|\|\||\?", code):
        raise SystemExit("Review the coverage inventory for additional authored decisions")
    expressions = {}
    pattern = r"^\s*(?P<key>[0-7_]|State::(?:Ready|Playing|Paused|Over)) => (?P<body>.*?),?$"
    for number, line in enumerate(authored, 1):
        if "=>" not in line:
            continue
        match = re.fullmatch(pattern, line)
        if not match or match["key"] in expressions:
            raise SystemExit("Review the authored match arm")
        start = match.start("body")
        body = match["body"]
        if match["key"] == "6":
            if body != "match g.state {":
                raise SystemExit("Expected nested game-state dispatch")
            start += len("match ")
            body = "g.state"
        expressions[match["key"]] = (number, start + 1, number, start + len(body) + 1)
    expected = {str(i) for i in range(8)} | {"_"} | {
        f"State::{state}" for state in ("Ready", "Playing", "Paused", "Over")}
    if expressions.keys() != expected:
        raise SystemExit("Expected all 9 ABI index arms and 4 game-state arms")
    observed = {loc: [] for loc in expressions.values()}
    for block in raw["data"]:
        for function in block["functions"]:
            for first, col, last, end, count, file, _, kind in function["regions"]:
                loc = (first, col, last, end)
                if kind == 0 and loc in observed and Path(function["filenames"][file]).resolve() == SOURCE:
                    observed[loc].append(count)
    for arm, loc in expressions.items():
        counts = observed[loc]
        if len(counts) != 1:
            raise SystemExit(f"Missing or ambiguous LLVM expression region for {arm}")
        print(f"Pong WASM bridge match arm {arm}: {counts[0]} executions")
    hits = sum(counts[0] > 0 for counts in observed.values())
    print(f"Pong WASM bridge authored match outcomes: {hits}/{len(expected)} "
          f"({hits / len(expected):.2%}) from LLVM expression regions")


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
            print("Pong WASM bridge authored branches: no LLVM branch counters")
            report_match_outcomes(raw)
        else:
            print(f"Pong WASM bridge authored {label}: {covered}/{total} ({covered / total:.2%})")
