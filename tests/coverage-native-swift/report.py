"""Report compiler-measured SwiftPM PongCore coverage, not iOS UI coverage."""
import json
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PACKAGE = ROOT / "experiments/native-swift"
SOURCE_DIR = PACKAGE / "Sources/PongCore"


def main():
    expected = {SOURCE_DIR / name for name in ("Game.swift", "Scenario.swift", "TouchInput.swift")}
    if {path.resolve() for path in SOURCE_DIR.rglob("*.swift")} != expected:
        raise SystemExit("Review authored Swift PongCore source scope")
    inputs = expected | set((PACKAGE / "Tests").rglob("*.swift")) | {PACKAGE / "Package.swift"}
    before = {path: path.read_bytes() for path in inputs}
    with tempfile.TemporaryDirectory(prefix="pong-swift-coverage-") as build:
        command = ["swift", "test", "--package-path", str(PACKAGE),
                   "--scratch-path", build, "--jobs", "3"]
        subprocess.run([*command, "--enable-code-coverage"], check=True, timeout=180)
        result = subprocess.check_output([*command, "--show-codecov-path"], text=True, timeout=30)
        coverage_path = Path(result.strip()).resolve(strict=True)
        if not coverage_path.is_relative_to(Path(build).resolve()):
            raise SystemExit("Expected a fresh coverage export from this run")
        data = json.loads(coverage_path.read_text())
        if data.get("type") != "llvm.coverage.json.export" or len(data["data"]) != 1:
            raise SystemExit("Unexpected Swift LLVM export format")
        relevant = [entry for entry in data["data"][0]["files"]
                    if Path(entry["filename"]).resolve() in expected]
        if len(relevant) != len(expected) or {Path(e["filename"]).resolve() for e in relevant} != expected:
            raise SystemExit("Missing or duplicated authored coverage files")
        if any(path.read_bytes() != original for path, original in before.items()):
            raise SystemExit("Swift inputs changed during measurement")
        for metric in ("lines", "regions", "branches"):
            counts = [entry["summary"].get(metric, {"count": 0, "covered": 0})
                      for entry in relevant]
            total = sum(item["count"] for item in counts)
            covered = sum(item["covered"] for item in counts)
            if not total:
                if metric == "lines":
                    raise SystemExit("No reported authored lines")
                print("Pong SwiftPM PongCore branches: unavailable (no Swift branch counters)")
                continue
            if not 0 <= covered <= total:
                raise SystemExit("Invalid Swift coverage totals")
            print(f"Pong SwiftPM PongCore {metric}: {covered}/{total} ({covered / total:.2%})")


if __name__ == "__main__":
    main()
