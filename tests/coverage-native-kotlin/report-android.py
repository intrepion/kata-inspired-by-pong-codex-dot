"""Validate the full Android Kotlin authored-source JaCoCo report."""
import argparse
import subprocess
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PACKAGE = "com/intrepion/pong/nativekotlin"
AUTHORED = {"AndroidReplay.kt", "Game.kt", "MainActivity.kt", "Scenario.kt", "TouchInput.kt"}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    options = parser.parse_args()
    sources = ROOT / "experiments/native-kotlin/app/src/main/java" / PACKAGE
    if {p.name for p in sources.glob("*.kt")} != AUTHORED:
        raise SystemExit("Authored Android source scope changed")
    root = ET.parse(options.report).getroot()
    package = root.find(f"./package[@name='{PACKAGE}']")
    if package is None:
        raise SystemExit("No authored Android bytecode coverage records")
    files = {f.get("name"): f for f in package.findall("./sourcefile")}
    # Kotlin may emit an empty source-map placeholder for stdlib inline calls.
    stdlib = files.get("Comparisons.kt")
    if stdlib is not None and not list(stdlib):
        del files["Comparisons.kt"]
    if set(files) != AUTHORED:
        raise SystemExit(f"Unexpected Android source inventory: {sorted(files)}")
    suite = ROOT / "experiments/native-kotlin/app/build/test-results/testDebugUnitTest"
    results = suite / "TEST-com.intrepion.pong.nativekotlin.AndroidFrontendCoverageTest.xml"
    frontend = ET.parse(results).getroot()
    if int(frontend.get("tests", "0")) < 8 or any(int(frontend.get(name, "0")) for name in ("failures", "errors", "skipped")):
        raise SystemExit("Android frontend suite did not fully execute")
    print("Android Kotlin frontend lifecycle, pointer input, drawing and replay tests passed.")
    print("Android Kotlin exact source:", subprocess.check_output(
        ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip())
    for kind in ("LINE", "BRANCH"):
        covered = total = 0
        for name, file in sorted(files.items()):
            counts = file.find(f"counter[@type='{kind}']")
            if counts is None:
                raise SystemExit(f"Missing {kind} counters for {name}")
            hits = int(counts.get("covered"))
            missed = int(counts.get("missed"))
            if hits == 0:
                raise SystemExit(f"No {kind} execution recorded for {name}")
            covered += hits
            total += hits + missed
            fields = ("mi", "ci") if kind == "LINE" else ("mb", "cb")
            gap = [(int(row.get("nr")), int(row.get(fields[0]))) for row in file.findall("line")
                   if int(row.get(fields[0])) and (kind == "BRANCH" or not int(row.get(fields[1])))]
            if gap:
                print(f"{name} uncovered {kind}: {gap}")
        print(f"Pong Android Kotlin authored {kind}: {covered}/{total} ({covered / total:.2%})")


if __name__ == "__main__":
    main()
