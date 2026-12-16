"""Measure authored Ratatui code with the unit suite and disposable app-only PTYs."""
import json
import sys
import os
from pathlib import Path
import re
import subprocess
import tempfile
from error_probe import verify_errors

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/ratatui/Cargo.toml"
SOURCE = MANIFEST.parent / "src/main.rs"
TOOLCHAIN = "+nightly-2026-11-26"


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


def authored_end():
    if set(SOURCE.parent.rglob("*.rs")) != {SOURCE}:
        raise SystemExit("Unknown source file; review scope")
    source = SOURCE.read_text()
    tests_only = re.compile(r"(?:\s*#\[cfg\(test\)\]\nmod [a-z_]+ \{\n[\s\S]*?^}\s*)+\Z", re.M)
    match = tests_only.search(source)
    if not match:
        raise SystemExit("Expected a consecutive suffix of inline test modules")
    production = source[:match.start()]
    hook = "    #[cfg(test)]\n    cleanup_panic_test::panic_if_armed();\n"
    if production.count(hook) != 1 or "#[cfg(test)]" in production.replace(hook, ""):
        raise SystemExit("Unexpected in-line test seam")
    line = production[:production.index(hook)].count("\n") + 1
    return len(production.splitlines()), {line, line + 1}


def measure(work, scope):
    last, exclude = scope
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "ratatui-%p-%m.profraw"),
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")
    def executable(*args):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *args, "--locked", "--manifest-path", MANIFEST,
            "--message-format=json", env=env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == "pong-ratatui"}
        if len(paths) != 1:
            raise SystemExit("Expected one Ratatui executable for this build mode")
        return paths.pop()

    unit = executable("test", "--bin", "pong-ratatui", "--no-run")
    live = executable("build", "--bin", "pong-ratatui")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    for label, flags in [
        ("enhanced", []), ("fallback", ["--fallback"]),
        ("forced", ["--forced-press-only"]), ("tiny", ["--small-restart"]),
        ("exit", ["--ctrl-c"]), ("fallback-exit", ["--fallback-ctrl-c"]),
    ]:
        subprocess.run([sys.executable, ROOT / "scripts/verify-ratatui-enhanced-pty.py",
                        live, work / f"{label}.terminal", *flags],
                       check=True, cwd=ROOT, env=env, timeout=22)
    for flag in ("--scripted-cells", "--scripted-captures"):
        rejected = subprocess.run([live, flag], check=False, text=True,
                                  capture_output=True, cwd=work, env=env, timeout=5)
        if rejected.returncode <= 0 or "cell export requires --scripted-test" not in rejected.stderr:
            raise SystemExit(f"Ratatui must reject out-of-mode cell export: {flag}")
    print("Ratatui correctly rejected both out-of-mode cell exports.")
    captures = work / "cells"
    result = output(live, "--scripted-test", "--scripted-cells", captures, env=env, timeout=15)
    rows = [json.loads(line) for line in result.splitlines() if line.startswith("{")]
    if len(rows) != 13 or rows[-1]["tick"] != 1440:
        raise SystemExit("Incomplete scripted Ratatui telemetry")
    for suffix in ("json", "txt"):
        if len(list(captures.glob(f"*.{suffix}"))) != 6:
            raise SystemExit(f"Missing {suffix} in-memory game cell exports")
    for frame in captures.glob("*.json"):
        data = json.loads(frame.read_text())
        if (data["width"], data["height"], len(data["cells"])) != (100, 30, 3000):
            raise SystemExit(f"Unexpected Ratatui cell geometry: {frame.name}")
    print("Ratatui replay verified: 13 telemetry states and six styled cell frames.")
    verify_errors(unit, live, env, work)
    binaries = [unit, live]
    profiles = sorted(work.glob("ratatui-*.profraw"))
    if len(profiles) < 10:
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
            if number <= last and number not in exclude:
                lines[number] = lines.get(number, False) or int(hits) > 0
    raw = json.loads(output(llvm / "llvm-cov", "export", *args))
    entries = [item for block in raw["data"] for item in block["files"]
               if Path(item["filename"]).resolve() == SOURCE]
    entry, = entries
    branches = {}
    # A generic helper can be instantiated separately in two test executables.
    # Count a branch once per source span and outcome, not once per instance.
    for first, first_col, end, end_col, yes, no, *_ in entry["branches"]:
        if first <= last and first not in exclude:
            for outcome, hits in enumerate((yes, no)):
                key = first, first_col, end, end_col, outcome
                branches[key] = branches.get(key, False) or hits > 0
    for label, counters in (("lines", lines), ("branches", branches)):
        if not counters:
            raise SystemExit(f"Missing authored {label} counters")
        missed = [loc for loc, hit in sorted(counters.items()) if not hit]
        count = len(counters)
        covered = count - len(missed)
        print(f"Pong Ratatui authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pong-ratatui-coverage-") as scratch:
        measure(Path(scratch), authored_end())
