"""Measure the three authored Kotlin/JVM core files, not the Android UI."""
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile
import xml.etree.ElementTree as ET
import zipfile

ROOT = Path(__file__).resolve().parents[2]
SRC = ROOT / "experiments/native-kotlin/app/src"
NAMESPACE = "com.intrepion.pong.nativekotlin"
FILES = ("Game.kt", "Scenario.kt", "TouchInput.kt")
MAVEN = "https://repo.maven.apache.org/maven2/"
TOOLS = {
    "junit": ("junit/junit/4.13.2/junit-4.13.2.jar",
              "8e495b634469d64fb8acfa3495a065cbacc8a0fff55ce1e31007be4c16dc57d3"),
    "hamcrest": ("org/hamcrest/hamcrest-core/1.3/hamcrest-core-1.3.jar",
                 "66fdef91e9739348df7a096aa384a5685f4e875584cce89386a7a47251c4d8e9"),
    "agent": ("org/jacoco/org.jacoco.agent/0.8.13/org.jacoco.agent-0.8.13-runtime.jar",
              "47e700ccb0fdb9e27c5241353f8161938f4e53c3561dd35e063c5fe88dc3349b"),
    "report": ("org/jacoco/org.jacoco.cli/0.8.13/org.jacoco.cli-0.8.13-nodeps.jar",
               "8f748683833d4dc4d72cea5d6b43f49344687b831e0582c97bcb9b984e3de0a3"),
}
KOTLIN = "https://github.com/JetBrains/kotlin/releases/download/v2.5.0/kotlin-compiler-2.5.0.zip"
KOTLIN_SHA = "eed3e0c994d7588d27f74e80c5623a97118006d78ed2c5bb756af97903815a27"


def run(*args, timeout=90, **kwargs):
    return subprocess.run(args, check=True, cwd=ROOT, timeout=timeout, **kwargs)


def checked_file(work, url, sha, existing=None):
    path = work / url.rsplit("/", 1)[-1]
    if existing is not None:
        path = existing / path.name
    else:
        run("curl", "--proto", "=https", "--proto-redir", "=https", "--fail",
            "--silent", "--show-error", "--location", "--max-time", "70",
            "--output", path, url)
    with path.open("rb") as stream:
        if hashlib.file_digest(stream, "sha256").hexdigest() != sha:
            raise SystemExit(f"Unexpected checksum for {path.name}")
    return path


def report(work):
    local_tools = os.environ.get("PONG_KOTLIN_TEST_ARTIFACTS")
    jars = {name: checked_file(work, MAVEN + remote, digest,
                               Path(local_tools) if local_tools else None)
            for name, (remote, digest) in TOOLS.items()}
    local_compiler = os.environ.get("PONG_KOTLINC")
    if local_compiler:
        compiler = Path(local_compiler).resolve(strict=True)
    else:
        archive = checked_file(work, KOTLIN, KOTLIN_SHA)
        with zipfile.ZipFile(archive) as zipped:
            zipped.extractall(work)
        compiler = work / "kotlinc/bin/kotlinc"
        compiler.chmod(0o700)

    version = run(compiler, "-version", text=True, capture_output=True)
    if not re.search(r"\bkotlinc-jvm 2\.5\.0\b", version.stdout + version.stderr):
        raise SystemExit("Expected Kotlin JVM 2.5.0")
    lib = compiler.parent.parent / "lib/kotlin-stdlib.jar"
    package = Path(*NAMESPACE.split("."))
    prod = SRC / "main/java" / package
    test = SRC / "test/java" / package
    sources = [prod / basename for basename in FILES]
    if {p.name for p in prod.glob("*.kt")} != {*FILES, "AndroidReplay.kt", "MainActivity.kt"}:
        raise SystemExit("Review Kotlin source scope")
    cases = sorted(test.glob("*Test.kt"))
    if not cases or set(test.glob("*.kt")) != set(cases):
        raise SystemExit("Unexpected active JVM test fixture set")
    fixtures = SRC / "test/resources"
    before = {p: p.read_bytes() for p in [*sources, *cases, fixtures / "smoke-v1.txt"]}
    main, test_bin = work / "main", work / "tests"
    deps = os.pathsep.join(map(str, [jars["junit"], jars["hamcrest"]]))
    run(compiler, "-jvm-target", "17", "-d", main, *sources)
    run(compiler, "-jvm-target", "17", "-classpath", f"{main}{os.pathsep}{deps}", "-d", test_bin, *cases)
    classpath = os.pathsep.join(map(str, [main, test_bin, fixtures, lib, deps]))
    execution = work / "jvm.exec"
    run("java", f"-javaagent:{jars['agent']}=destfile={execution},append=false,includes={NAMESPACE}.*",
        "-cp", classpath, "org.junit.runner.JUnitCore", *(f"{NAMESPACE}.{p.stem}" for p in cases))
    xml = work / "coverage.xml"
    run("java", "-jar", jars["report"], "report", execution, "--classfiles", main,
        "--sourcefiles", SRC / "main/java", "--xml", xml)
    root = ET.parse(xml).getroot()
    source_files = root.findall("./package/sourcefile")
    if len(source_files) != len(FILES) or {f.get("name") for f in source_files} != set(FILES):
        raise SystemExit("Unexpected authored Kotlin coverage files")
    if any(p.read_bytes() != data for p, data in before.items()):
        raise SystemExit("Source or test changed during report")
    for kind in ("LINE", "BRANCH"):
        counters = [f.find(f"counter[@type='{kind}']") for f in source_files]
        if any(c is None for c in counters):
            raise SystemExit(f"Missing {kind} counters")
        missed = sum(int(c.get("missed")) for c in counters)
        covered = sum(int(c.get("covered")) for c in counters)
        total = missed + covered
        if not total:
            raise SystemExit(f"No measured {kind} counters")
        print(f"Pong Kotlin JVM {kind}: {covered}/{total} ({covered / total:.2%})")
    for f in source_files:
        missed = [(int(row.get("nr")), int(row.get("mb"))) for row in f.findall("line")
                  if int(row.get("mb"))]
        if missed:
            print(f"Missed bytecode branches in {f.get('name')} (line, outcomes): {missed}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="pong-kotlin-jvm-coverage-") as scratch:
        report(Path(scratch))
