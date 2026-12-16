"""Exercise the authored scenario library and manifest compiler separately."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
CRATE = ROOT / "crates/pong-scenario"
SOURCE = CRATE / "src/lib.rs"
BUILD = CRATE / "build.rs"
TOOLCHAIN = "+nightly-2026-11-26"
if set(SOURCE.parent.rglob("*.rs")) != {SOURCE}:
    raise SystemExit("Inspect the scenario inventory before claiming whole-crate coverage")
layout = SOURCE.read_text().splitlines()
cutoff = layout.index('#[cfg(all(test, not(target_arch = "wasm32")))]') + 1
if layout[cutoff] != "mod capture_args_tests {" or layout[-1] != "}" or "}" in layout[cutoff + 1:-1]:
    raise SystemExit("Unexpected test layout: audit the measurement boundary")


def run(args, *, cwd=ROOT, env=None, expect=None):
    result = subprocess.run(args, cwd=cwd, env=env, text=True, capture_output=True, timeout=60)
    if expect is None:
        if result.returncode != 0:
            raise RuntimeError(f"Command failed: {args[0]}: {result.stdout[-2000:]} {result.stderr[-4000:]}")
    elif result.returncode == 0 or expect not in result.stderr:
        raise RuntimeError(f"Expected failure containing {expect}: {result.stdout} {result.stderr}")
    return result.stdout


def coverage(llvm, objects, source, profile, last_line):
    flags = [objects[0], *(f"-object={p}" for p in objects[1:]), f"-instr-profile={profile}", source]
    lines = {}
    for row in run([llvm / "llvm-cov", "show", *flags]).splitlines():
        match = re.match(r"^\s*(\d+)\|\s*([\d.]+[A-Za-z]?)\s*\|", row)
        if match and int(match[1]) <= last_line:
            index = int(match[1])
            if index in lines:
                raise RuntimeError("Duplicate canonical source line")
            lines[index] = match[2] != "0"
    raw = json.loads(run([llvm / "llvm-cov", "export", *flags]))
    record, = [f for data in raw["data"] for f in data["files"] if Path(f["filename"]).resolve() == source.resolve()]
    branches = {}
    for b in record["branches"]:
        if b[0] <= last_line:
            key = tuple(b[:4])
            previous = branches.get(key, (False, False))
            branches[key] = (previous[0] or b[4] > 0, previous[1] or b[5] > 0)
    return lines, branches


def report(name, lines, branches):
    for line, covered in lines.items():
        if not covered:
            print(f"Uncovered {name} line: {line}")
    for (line, col, _, _), hits in sorted(branches.items()):
        if not all(hits):
            print(f"Uncovered {name} branch: {line}:{col} {hits}")
    for metric, n, total in (("lines", sum(lines.values()), len(lines)),
                             ("branches", sum(sum(x) for x in branches.values()), 2 * len(branches))):
        if total == 0:
            raise RuntimeError(f"Missing {name} {metric}")
        print(f"Pong scenario {name} {metric}: {n}/{total} ({n / total:.2%})")


with tempfile.TemporaryDirectory(prefix="scenario-coverage-") as scratch:
    w = Path(scratch)
    env = dict(os.environ, CARGO_TARGET_DIR=str(w / "target"), CARGO_BUILD_JOBS="4",
               RUSTFLAGS="-C instrument-coverage -Z coverage-options=branch",
               LLVM_PROFILE_FILE=str(w / "scenario-%p-%m.profraw"))
    cmd = ["cargo", TOOLCHAIN]
    base = ["--locked", "-p", "pong-scenario", "--message-format=json"]
    test_build = run(cmd + ["test", *base, "--lib", "--tests", "--no-run"], env=env)
    records = [json.loads(row) for row in test_build.splitlines()]
    tests = [r["executable"] for r in records if r.get("reason") == "compiler-artifact"
             and r.get("executable") and r["profile"]["test"]]
    assert len(tests) == 3, "Expected library, portable and replay suites"
    for exe in tests:
        print(run([exe], env=env), end="")
    builder, = [r["filenames"][0] for r in records if r.get("reason") == "compiler-artifact"
                and r["target"]["kind"] == ["custom-build"] and Path(r["target"]["src_path"]).resolve() == BUILD]
    example_build = run(cmd + ["build", *base, "--example", "coverage_demo_args"], env=env)
    helper, = [r["executable"] for r in map(json.loads, example_build.splitlines())
               if r.get("reason") == "compiler-artifact" and r.get("executable")
               and r["target"]["name"] == "coverage_demo_args"]
    dest = w / "fresh-frames"
    assert run([helper], cwd=w, env=env).strip() == "ordinary launch"
    assert run([helper, "--scripted-test"], cwd=w, env=env).strip() == "replay without captures"
    assert run([helper, "--scripted-test", "--scripted-captures", dest],
               cwd=w, env=env).strip() == "replay with captures"
    assert dest.is_dir() and not list(dest.iterdir())
    run([helper, "--scripted-test", "--scripted-captures", dest], cwd=w, env=env,
        expect="create NEW capture directory")
    run([helper, "--scripted-captures", w / "unexpected"], cwd=w, env=env,
        expect="requires --scripted-test")
    assert not (w / "unexpected").exists()
    print("Scenario CLI contract passed: ordinary launch, opt-in and fresh-only capture directory")

    actual = (ROOT / "scenarios/smoke-v1.txt").read_text()
    fixture = w / "fixture"
    cwd = fixture / "crates/pong-scenario"
    cwd.mkdir(parents=True)
    manifest = fixture / "scenarios/smoke-v1.txt"
    manifest.parent.mkdir()
    out = w / "generated"
    out.mkdir()
    compiler_env = dict(env, OUT_DIR=str(out))
    cases = [
        (actual + "\nseed 12", "duplicate field"),
        (actual.replace("schema 1", "schema 2"), "assertion"),
        (actual.replace("id smoke-v1", "id smoke_v1"), "assertion"),
        (actual.replace("seed 42", "seed -1"), "unsigned integer"),
        (actual.replace("step_hz 120", "step_hz 0"), "assertion"),
        (actual.replace("end_tick 1440", "end_tick 0"), "assertion"),
        (actual.replace("report_every 120", "report_every 0"), "assertion"),
        (actual.replace("event 0 start", "event 0 unsupported"), "contains(action)"),
        (actual.replace("event 0 start", "event 1440 start"), "assertion"),
        (actual.replace("event 0 start", "event 361 start"), "assertion"),
        (actual.replace("input 0 120 -1", "input 0 120 -2"), "assertion"),
        (actual.replace("input 0 120 -1", "input 0 120 bad"), "signed input"),
        (actual.replace("input 0 120 -1", "input 120 120 -1"), "assertion"),
        (actual.replace("input 120 240 1", "input 119 240 1"), "assertion"),
        (actual.replace("input 120 240 1", "input 120 1441 1"), "assertion"),
        (actual.replace("capture 120", "capture 0"), "assertion"),
        (actual.replace("capture 1440", "capture 1441"), "assertion"),
        (actual.replace("capture 240", "capture 120"), "assertion"),
        (actual + "\nunknown 1", "invalid scenario line"),
    ]
    for text, expected in cases:
        manifest.write_text(text)
        run([builder], cwd=cwd, env=compiler_env, expect=expected)
        assert not (out / "scenario.rs").exists()
    manifest.write_text(actual)
    run([builder], cwd=cwd, env=compiler_env)
    assert (out / "scenario.rs").read_text().startswith('pub const SCENARIO_ID: &str = "smoke-v1";')
    print(f"Scenario manifest compiler contract passed: valid fixture and {len(cases)} malformed manifests")

    host = next(line.split(": ", 1)[1] for line in run(["rustc", TOOLCHAIN, "-vV"]).splitlines()
                if line.startswith("host: "))
    llvm = Path(run(["rustc", TOOLCHAIN, "--print", "sysroot"]).strip()) / "lib" / "rustlib" / host / "bin"
    profile = w / "scenario.profdata"
    run([llvm / "llvm-profdata", "merge", "-sparse", *sorted(w.glob("scenario-*.profraw")), "-o", profile])
    production = coverage(llvm, tests + [helper], SOURCE, profile, cutoff - 1)
    report("shipped manifest runtime", *production)
    report("build compiler", *coverage(llvm, [builder], BUILD, profile,
                                      len(BUILD.read_text().splitlines())))

    # A validated manifest with delayed input covers the earlier comparison's
    # false outcome. This compiles identical library source into a separate
    # instrumented binary; the shipped replay scenario is never modified.
    delayed = actual.replace("input 0 120 -1", "input 10 120 -1")
    assert delayed != actual
    manifest.write_text(delayed)
    runtime_env = dict(compiler_env, LLVM_PROFILE_FILE=str(w / "delayed-%p-%m.profraw"))
    run([builder], cwd=cwd, env=runtime_env)
    generated = (out / "scenario.rs").read_text()
    assert "(10, 120, -1)" in generated
    # Keep the original workspace lock, source, and dependency versions. The
    # scratch workspace copies only its manifests and references the original source.
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copyfile(ROOT / name, fixture / name)
    for name in ("clients", "vendor"):
        (fixture / name).symlink_to(ROOT / name, target_is_directory=True)
    for name in ("pong-benchmark", "pong-core", "pong-wasm"):
        (fixture / "crates" / name).symlink_to(ROOT / "crates" / name,
                                                target_is_directory=True)
    for name in ("Cargo.toml", "build.rs"):
        shutil.copyfile(CRATE / name, cwd / name)
    (cwd / "src").symlink_to(SOURCE.parent, target_is_directory=True)
    examples = cwd / "examples"
    examples.mkdir()
    shutil.copyfile(Path(__file__).with_name("late_input.rs"), examples / "coverage_late_input.rs")
    runtime_env.pop("OUT_DIR")
    late_build = run(cmd + ["build", *base, "--example", "coverage_late_input"],
                     cwd=fixture, env=runtime_env)
    late_test, = [r["executable"] for r in map(json.loads, late_build.splitlines())
                  if r.get("reason") == "compiler-artifact" and r.get("executable")
                  and r["target"]["name"] == "coverage_late_input"]
    print(run([late_test], env=runtime_env), end="")
    late_profile = w / "delayed.profdata"
    run([llvm / "llvm-profdata", "merge", "-sparse", *sorted(w.glob("delayed-*.profraw")),
         "-o", late_profile])
    alternate = coverage(llvm, [late_test], cwd / "src/lib.rs", late_profile, cutoff - 1)
    lines, branches = production
    added_lines, added_branches = alternate
    if added_lines.keys() - lines.keys() or added_branches.keys() - branches.keys():
        raise RuntimeError("Delayed input fixture has a different authored counter inventory")
    merged = ({line: covered or added_lines.get(line, False) for line, covered in lines.items()},
              {key: tuple(a or b for a, b in zip(hits, added_branches.get(key, (False, False)), strict=True))
               for key, hits in branches.items()})
    report("union runtime", *merged)
    uncovered = [n for n, hit in merged[0].items() if not hit]
    if len(uncovered) == 1 and 'unreachable!("build-time validated action")' in layout[uncovered[0] - 1]:
        print("The sole uncovered runtime line rejects unknown actions already rejected by the build-time manifest compiler.")
