"""Exercise the Windows build of the shared Winit frontend without desktop input."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from verify_appkit_replay import verify_replay
from windows_window import verify_window

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/softbuffer/Cargo.toml"
SOURCE = MANIFEST.parent / "src/main.rs"
TOOLCHAIN = "+nightly-2026-11-26"


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


def measure(work):
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "tgt"),
               LLVM_PROFILE_FILE=str(work / "softbuffer-%p-%m.profraw"),
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch")
    def executable(*args):
        records = map(json.loads, output("cargo", TOOLCHAIN, *args, "--locked",
                      "--manifest-path", MANIFEST, "--message-format=json", env=env).splitlines())
        path, = {entry["executable"] for entry in records if entry.get("target", {}).get("name")
                 == "pong-softbuffer" and entry.get("executable")}
        return path

    unit = executable("test", "--bin", "pong-softbuffer", "--no-run")
    live = executable("build", "--bin", "pong-softbuffer")
    subprocess.run([unit], env=env, cwd=work, check=True, timeout=45)
    verify_replay(live, "Windows Softbuffer", env=env, cwd=work)
    verify_window(live, env, work)
    timer = subprocess.run([live, "--benchmark"], env=env, cwd=work, check=True,
                           text=True, stdout=subprocess.PIPE, timeout=28)
    summary, = [json.loads(row.removeprefix("PONG_BENCHMARK ")) for row in timer.stdout.splitlines()
                if row.startswith("PONG_BENCHMARK ")]
    if summary["samples"] <= 0 or summary["metric"] != "frame_callback_interval_ms":
        raise SystemExit("Windows Softbuffer timer produced no callback samples")
    print("Windows Softbuffer callback timer contract passed (no performance figures reported).")
    host = next(row.removeprefix("host: ") for row in output("rustc", TOOLCHAIN, "-vV").splitlines()
                if row.startswith("host: "))
    llvm = Path(output("rustc", TOOLCHAIN, "--print", "sysroot").strip()) / "lib" / "rustlib" / host / "bin"
    profiles = sorted(work.glob("softbuffer-*.profraw"))
    if len(profiles) < 4:
        raise SystemExit("Missing a Windows unit, native replay, window or timer profile")
    profile = work / "softbuffer.profdata"
    output(llvm / "llvm-profdata.exe", "merge", "-sparse", *profiles, "-o", profile)
    native = (live, f"--object={unit}", f"-instr-profile={profile}", SOURCE)
    scope = re.search(r"\n#\[cfg\(test\)\]\nmod [a-z_]+ \{", SOURCE.read_text())
    if not scope:
        raise SystemExit("Could not locate the authored source cutoff")
    last = SOURCE.read_text()[:scope.start()].count("\n") + 1
    lines = {}
    for record in output(llvm / "llvm-cov.exe", "export", "-format=lcov", *native).splitlines():
        if record.startswith("DA:"):
            number, hits, *_ = record[3:].split(",")
            number = int(number)
            if number <= last:
                lines[number] = lines.get(number, False) or int(hits) > 0
    entries = json.loads(output(llvm / "llvm-cov.exe", "export", *native))["data"]
    entry, = [f for group in entries for f in group["files"]
              if Path(f["filename"]).resolve() == SOURCE.resolve()]
    branches = {}
    for l1, c1, l2, c2, yes, no, *_ in entry["branches"]:
        if l1 <= last:
            for outcome, hits in enumerate((yes, no)):
                loc = l1, c1, l2, c2, outcome
                branches[loc] = branches.get(loc, False) or hits > 0
    for label, counters in (("lines", lines), ("branches", branches)):
        if not counters:
            raise SystemExit(f"No Windows Softbuffer {label} mapped")
        print(f"Windows Softbuffer authored {label}: {sum(counters.values())}/{len(counters)}")
        print(f"Uncovered Windows Softbuffer {label}: {[k for k, hit in sorted(counters.items()) if not hit]}")


if __name__ == "__main__":
    if sys.platform != "win32" or os.environ.get("GITHUB_ACTIONS") != "true":
        raise SystemExit("This test creates windows only on an isolated Windows CI runner")
    with tempfile.TemporaryDirectory(prefix="pong-softbuffer-") as temp:
        measure(Path(temp))
