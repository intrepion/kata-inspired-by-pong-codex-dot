"""Combine unit and app-owned replay coverage for the Rust AppKit adapter."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from host_report import measure_native_host
from window_fixture import check_window_events


ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/softbuffer/Cargo.toml"
SOURCE = MANIFEST.parent / "src/appkit.rs"
TOOLCHAIN = "+nightly-2026-11-26"


def output(*args, **kwargs):
    return subprocess.check_output(args, text=True, cwd=ROOT, **kwargs)


def measure(work):
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "appkit-%p-%m.profraw"),
               CARGO_INCREMENTAL="0", RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")

    def executable(*params, build_env=env):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *params, "--locked", "--manifest-path", MANIFEST,
            "--message-format=json", env=build_env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == "pong-softbuffer"}
        path, = paths
        return path

    unit = executable("test", "--no-run")
    live = executable("build", "--bin", "pong-softbuffer")
    subprocess.run([unit], env=env, cwd=work, check=True, timeout=30)
    subprocess.run([sys.executable, Path(__file__).with_name("verify_appkit_replay.py"), live],
                   env=env, cwd=work, check=True, timeout=45)
    timing = subprocess.run([live, "--benchmark"], env=env, cwd=work, check=True,
                            stdout=subprocess.PIPE, text=True, timeout=30)
    sample, = [json.loads(line.removeprefix("PONG_BENCHMARK "))
               for line in timing.stdout.splitlines() if line.startswith("PONG_BENCHMARK ")]
    if not (sample["metric"] == "frame_callback_interval_ms" and sample["samples"] > 0):
        raise SystemExit("AppKit timer did not report completed callback sampling")
    print("AppKit callback timer contract passed (no performance figures reported).")
    fixture = check_window_events(executable, work, SOURCE.with_name("appkit_host.m"), env)
    profiles = sorted(work.glob("appkit-*.profraw"))
    if len(profiles) < 5:
        raise SystemExit("Missing AppKit unit, replay, timer or window fixture profile")
    host = next(line.split(": ", 1)[1] for line in output("rustc", TOOLCHAIN, "-vV").splitlines()
                if line.startswith("host: "))
    llvm = Path(output("rustc", TOOLCHAIN, "--print", "sysroot").strip()) / "lib" / "rustlib" / host / "bin"
    profile = work / "appkit.profdata"
    output(llvm / "llvm-profdata", "merge", "-sparse", *profiles, "-o", profile)
    args = (live, f"--object={unit}", f"--object={fixture}", f"-instr-profile={profile}", SOURCE)
    src = SOURCE.read_text().splitlines()
    cutoff = src.index("#[cfg(test)]") + 1
    module = src[cutoff:]
    if not module or module[0] != "mod event_bridge_tests {" or module.index("}") != len(module) - 1:
        raise SystemExit("Unexpected AppKit test suffix")
    lines = {}
    for record in output(llvm / "llvm-cov", "export", "-format=lcov", *args).splitlines():
        if record.startswith("DA:"):
            number, hits, *_ = record[3:].split(",")
            line = int(number)
            if line < cutoff:
                lines[line] = lines.get(line, False) or int(hits) > 0
    raw = json.loads(output(llvm / "llvm-cov", "export", *args))
    matches = [item for block in raw["data"] for item in block["files"]
               if Path(item["filename"]).resolve() == SOURCE]
    entry, = matches
    branches = {}
    for l1, c1, l2, c2, yes, no, *_ in entry["branches"]:
        if l1 < cutoff:
            for outcome, hits in enumerate((yes, no)):
                key = l1, c1, l2, c2, outcome
                branches[key] = branches.get(key, False) or hits > 0
    for label, counters in (("lines", lines), ("branches", branches)):
        if not counters:
            raise SystemExit(f"No authored AppKit {label} mapped")
        print(f"Pong Rust AppKit authored {label}: {sum(counters.values())}/{len(counters)} "
              f"({sum(counters.values()) / len(counters):.2%})")
        missing = [location for location, hit in sorted(counters.items()) if not hit]
        if missing:
            print(f"Uncovered AppKit authored {label}: {missing}")


if __name__ == "__main__":
    if sys.platform != "darwin":
        sys.exit("The Rust AppKit adapter can only be measured on macOS")
    with tempfile.TemporaryDirectory(prefix="pong-appkit-source-coverage-") as directory:
        measure(Path(directory))
        measure_native_host(Path(directory), os.environ)
