"""Measure the production Objective-C bridge with Apple Clang's coverage tools."""
import json
import signal
from pathlib import Path
import subprocess


def measure_native_host(work, env):
    fixture = Path(__file__).with_name("verify_native_host.m")
    source = fixture.resolve().parents[2] / "experiments/softbuffer/src/appkit_host.m"
    native = work / "appkit-host-coverage"
    raw = work / "appkit-host.profraw"
    profile = work / "appkit-host.profdata"
    subprocess.run(
        ["/usr/bin/xcrun", "clang", "-fobjc-arc", "-fprofile-instr-generate",
         "-fcoverage-mapping", "-framework", "AppKit", fixture, "-o", native],
        check=True, timeout=30,
    )
    subprocess.run([native], cwd=work, env=dict(env, LLVM_PROFILE_FILE=str(raw)),
                   check=True, timeout=20)
    # Darwin continuous profiling flushes branch counters through the deliberate
    # abort, without a signal handler changing the production teardown path.
    failure_raw = work / "appkit-host-off-main.profraw"
    failure = subprocess.run(
        ["/bin/bash", "-c", 'ulimit -c 0; exec "$@"', "off-main",
         native, "--off-main-teardown"], cwd=work,
        env=dict(env, LLVM_PROFILE_FILE=str(failure_raw) + "%c"), timeout=15,
    )
    if failure.returncode != -signal.SIGABRT or not failure_raw.is_file():
        raise SystemExit(f"Off-main AppKit teardown failed to prove native abort: {failure.returncode}")
    print("Objective-C AppKit verified that off-main teardown aborts.")
    subprocess.run(["/usr/bin/xcrun", "llvm-profdata", "merge", "-sparse",
                    raw, failure_raw, "-o", profile], check=True, timeout=20)
    files = json.loads(subprocess.check_output(
        ["/usr/bin/xcrun", "llvm-cov", "export", native, f"-instr-profile={profile}", source],
        text=True, timeout=20,
    ))["data"][0]["files"]
    report, = [item for item in files if Path(item["filename"]).resolve() == source.resolve()]
    for label in ("lines", "branches"):
        totals = report["summary"][label]
        if not totals["count"]:
            raise SystemExit(f"No Objective-C AppKit {label} mapped")
        print(f"Objective-C AppKit authored {label}: {totals['covered']}/{totals['count']}")
    missing = [(l1, c1, l2, c2, direction) for l1, c1, l2, c2, yes, no, *_ in report["branches"]
               for direction, hits in enumerate((yes, no)) if hits == 0]
    if missing:
        print(f"Uncovered Objective-C AppKit authored branches: {missing}")
