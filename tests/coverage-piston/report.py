"""Report authored Piston Linux code with private OpenGL renderer checks."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import sys
sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'coverage-softbuffer'))
from private_x11 import display
from window_probe import live as live_controls

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = ROOT / "experiments/piston/Cargo.toml"
SOURCES = {MANIFEST.parent / "src" / p for p in ("main.rs", "clock.rs")}
TOOLCHAIN = "+nightly-2026-11-26"


def output(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, text=True, **kwargs)


def authored_test_lines():
    if set((MANIFEST.parent / "src").rglob("*.rs")) != SOURCES:
        raise SystemExit("Unknown authored source file; review coverage scope")
    excluded = {}
    for path in SOURCES:
        source = path.read_text()
        modules = list(re.finditer(r"^#\[cfg\(test\)\]\nmod [a-z_]+ \{\n[\s\S]*?^}\s*$", source, re.M))
        if len(modules) != source.count("#[cfg(test)]"):
            raise SystemExit(f"Unexpected inline test module: {path.name}")
        excluded[path] = {
            n for match in modules for n in range(source[:match.start()].count("\n") + 1,
                                                   source[:match.end()].count("\n") + 1)
        }
    # The example injects three small, explicitly cfg-gated seams into the
    # otherwise identical function. Its private-only counters are not authored.
    main = MANIFEST.parent / "src/main.rs"
    source = main.read_text().splitlines()
    gates = {
        'let fault = capture_faults::current();': 1,
        'if fault == capture_faults::Fault::Disconnect { return; }': 1,
        'if fault == capture_faults::Fault::Unmap { buffer.unmap(); }': 1,
        'let completed = if fault == capture_faults::Fault::WaitTimeout {': 5,
    }
    actual = [(line, source[line + 1].strip()) for line, text in enumerate(source)
              if text.strip() == "#[cfg(piston_capture_coverage)]"]
    if sorted(text for _, text in actual) != sorted(gates):
        raise SystemExit("Unexpected Piston readback fixture scope")
    for line, text in actual:
        excluded[main].update(range(line + 1, line + 2 + gates[text]))
    return excluded


def measure(work, excluded):
    # Scope instrumentation to the authored crate. Exporting large
    # dependency mappings adds counters unrelated to this report and LLVM
    # can flag mismatches in inline/generic dependency instantiations.
    wrapper = work / "piston-coverage-rustc"
    wrapper.write_text(
        "#!/bin/sh\n"
        'rustc=$1; shift\n'
        'previous=\n'
        'for arg do\n'
        '  if [ "$previous" = --crate-name ] && [ "$arg" = coverage_capture_formats ]; then\n'
        '    exec "$rustc" "$@" --cfg piston_capture_coverage -C instrument-coverage -Z coverage-options=branch\n'
        '  fi\n'
        '  if [ "$previous" = --crate-name ] && [ "$arg" = pong_piston ]; then\n'
        '    exec "$rustc" "$@" -C instrument-coverage -Z coverage-options=branch\n'
        '  fi\n'
        '  previous=$arg\n'
        'done\n'
        'exec "$rustc" "$@"\n'
    )
    wrapper.chmod(0o700)
    env = dict(os.environ, CARGO_TARGET_DIR=str(work / "target"),
               LLVM_PROFILE_FILE=str(work / "unit-%p-%m.profraw"),
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_INCREMENTAL="0",
               RUSTC_WRAPPER=str(wrapper), RUSTC_WORKSPACE_WRAPPER="",
               RUSTFLAGS="")
    env.pop("CARGO_ENCODED_RUSTFLAGS", None)
    runtime = work / "runtime"
    runtime.mkdir(mode=0o700)
    features = [] if "--default-backend" in sys.argv else ["--features", "linux-opengl-probe"]

    def executable(*args, name="pong-piston"):
        records = map(json.loads, output(
            "cargo", TOOLCHAIN, *args, "--locked", "--manifest-path", MANIFEST, *features,
            "--message-format=json", env=env).splitlines())
        paths = {item["executable"] for item in records
                 if item.get("reason") == "compiler-artifact" and item.get("executable")
                 and item["target"]["name"] == name}
        if len(paths) != 1:
            raise SystemExit("Expected one Piston executable for this build mode")
        return paths.pop()

    unit = executable("test", "--bin", "pong-piston", "--no-run")
    live = executable("build", "--bin", "pong-piston")
    variants = executable("build", "--example", "coverage_capture_formats", name="coverage_capture_formats")
    subprocess.run([unit], check=True, timeout=45, cwd=ROOT, env=env)
    with display(work) as (xenv, _):
        xenv = dict(xenv, LLVM_PROFILE_FILE=str(work / "window-%p-%m.profraw"),
                    LIBGL_ALWAYS_SOFTWARE="1", XDG_RUNTIME_DIR=str(runtime))
        live_controls(live, xenv, work)
        frames = work / "frames"
        result = output(live, "--scripted-test", "--scripted-captures", frames,
                        env=xenv, stderr=subprocess.STDOUT, timeout=44)
        if features and not ("backend: Gl" in result and "depth_clip_control=true" in result
                             and "configured=Fifo effective=Fifo" in result):
            raise SystemExit("The expected opt-in OpenGL adapter or FIFO presentation was not verified")
        if features:
            print("Piston opt-in OpenGL and FIFO presentation verified.")
        rows = [json.loads(line) for line in result.splitlines() if line.startswith("{")]
        if len(rows) != 13 or rows[-1]["tick"] != 1440 or not rows[-1]["finished"]:
            raise SystemExit("Incomplete Piston replay")
        captures = sorted(frames.glob("tick-*.png"))
        expected = [f"tick-{tick:04}.png" for tick in (120, 240, 480, 600, 1320, 1440)]
        if [p.name for p in captures] != expected:
            raise SystemExit("Wrong six app-owned replay frames")
        for frame in captures:
            with frame.open("rb") as png:
                header = png.read(24)
            if header[:8] != b"\x89PNG\r\n\x1a\n" or len(header) != 24:
                raise SystemExit(f"Invalid replay PNG: {frame.name}")
            if tuple(int.from_bytes(header[i:i+4], "big") for i in (16, 20)) != (1000, 680):
                raise SystemExit(f"Unexpected replay PNG size: {frame.name}")
        print("Piston replay verified: 13 telemetry states and six app-owned frames.")
        result = output(live, "--benchmark", env=xenv, timeout=40)
        data, = [json.loads(row.removeprefix("PONG_BENCHMARK "))
                 for row in result.splitlines() if row.startswith("PONG_BENCHMARK ")]
        if not data["samples"] or data["metric"] != "frame_callback_interval_ms":
            raise SystemExit("Piston callback timer failed to report")
        print("Piston callback timer contract passed (no performance figures reported).")
        target = work / "format-frames"
        target.mkdir()
        subprocess.run([variants, target], cwd=ROOT, check=True, timeout=25, env=dict(
            xenv, LLVM_PROFILE_FILE=str(work / "formats-%p-%m.profraw")))
        for file in ("bgra.png", "rgba.png"):
            if (target / file).read_bytes()[:8] != b"\x89PNG\r\n\x1a\n":
                raise SystemExit(f"Invalid Piston format capture: {file}")

    host = next(line.split(": ", 1)[1] for line in output("rustc", TOOLCHAIN, "-vV").splitlines()
                if line.startswith("host: "))
    llvm = Path(output("rustc", TOOLCHAIN, "--print", "sysroot").strip()) / "lib" / "rustlib" / host / "bin"

    def export(label, *args):
        result = subprocess.run([llvm / "llvm-cov", "export", *args], cwd=ROOT, text=True,
                                capture_output=True, check=True)
        if result.stderr.strip():
            raise SystemExit(f"Unexpected LLVM diagnostics in {label}: {result.stderr}")
        return result.stdout

    lines, branches, seen_sources = {}, {}, set()
    # Test instantiations of generic graphics functions may not share the
    # executable's profile hash. Export each mapping with only its own data.
    for label, executable, minimum_runs in (("unit", unit, 1), ("window", live, 3), ("formats", variants, 1)):
        profiles = sorted(work.glob(f"{label}-*.profraw"))
        if len(profiles) < minimum_runs:
            raise SystemExit(f"Missing exact profiles for {label}")
        profile = work / f"{label}.profdata"
        output(llvm / "llvm-profdata", "merge", "-sparse", *profiles, "-o", profile)
        args = (executable, f"-instr-profile={profile}", *sorted(SOURCES))
        source = None
        for row in export(label, "-format=lcov", *args).splitlines():
            if row.startswith("SF:"):
                source = Path(row[3:]).resolve()
            if source in SOURCES and row.startswith("DA:"):
                number, hits, *_ = row[3:].split(",")
                number = int(number)
                if number not in excluded[source]:
                    key = source.name, number
                    lines[key] = lines.get(key, False) or int(hits) > 0
        raw = json.loads(export(label, *args))
        for entry in (item for block in raw["data"] for item in block["files"]):
            source = Path(entry["filename"]).resolve()
            if source not in SOURCES:
                continue
            seen_sources.add(source)
            for first, first_col, end, end_col, yes, no, *_ in entry["branches"]:
                if first not in excluded[source]:
                    for outcome, hits in enumerate((yes, no)):
                        key = source.name, first, first_col, end, end_col, outcome
                        branches[key] = branches.get(key, False) or hits > 0
    if seen_sources != SOURCES:
        raise SystemExit("One or more authored sources have no counters")
    for label, counters in (("lines", lines), ("branches", branches)):
        if not counters:
            raise SystemExit(f"Missing authored {label} counters")
        missed = [loc for loc, hit in sorted(counters.items()) if not hit]
        count = len(counters)
        covered = count - len(missed)
        print(f"Pong Piston Linux authored {label}: {covered}/{count} ({covered / count:.2%})")
        if missed:
            print(f"Uncovered authored {label}: {missed}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pong-piston-coverage-") as scratch:
        measure(Path(scratch), authored_test_lines())
