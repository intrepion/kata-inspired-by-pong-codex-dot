"""Select an installed iPhone simulator and report only authored Pong Swift sources."""
import json
from pathlib import Path
import re
import sys


PACKAGE = Path(__file__).resolve().parents[2] / "experiments/native-swift"
EXPECTED = {
    "App/PongApp.swift",
    "App/ScriptedDemo.swift",
    "Sources/PongCore/Game.swift",
    "Sources/PongCore/Scenario.swift",
    "Sources/PongCore/TouchInput.swift",
}


def simulator(data):
    choices = []
    for runtime, devices in data["devices"].items():
        match = re.fullmatch(r"com\.apple\.CoreSimulator\.SimRuntime\.iOS-([0-9-]+)", runtime)
        if not match:
            continue
        version = tuple(map(int, match[1].split("-")))
        for device in devices:
            if device["isAvailable"] and device["name"].startswith("iPhone "):
                choices.append((version, device["state"] == "Booted", device["name"], device["udid"]))
    if not choices:
        raise SystemExit("No available iPhone simulator on the host")
    print(max(choices)[-1])


def authored(filename):
    path = Path(filename).resolve()
    return str(path.relative_to(PACKAGE)) if path.is_relative_to(PACKAGE) else None


def totals(label, rows):
    total = sum(count for _, count, _ in rows)
    covered = sum(hit for hit, _, _ in rows)
    for hit, count, name in sorted(rows, key=lambda row: row[2]):
        print(f"{label} {name}: {hit}/{count}")
    if total:
        print(f"{label} total: {covered}/{total} ({covered / total:.2%})")
    else:
        print(f"{label}: unavailable (no counters)")


def report(data):
    scope = {str(path.relative_to(PACKAGE)) for parent in ("App", "Sources")
             for path in (PACKAGE / parent).rglob("*.swift")}
    if scope != EXPECTED:
        raise SystemExit(f"Review authored Swift scope: {sorted(scope ^ EXPECTED)}")
    rows = {}
    for target in data["targets"]:
        for entry in target["files"]:
            name = authored(entry["path"])
            if name not in EXPECTED or not entry["executableLines"]:
                continue
            count, hit = entry["executableLines"], entry["coveredLines"]
            if name in rows or not 0 <= hit <= count:
                raise SystemExit(f"Ambiguous or invalid authored counters: {name}")
            rows[name] = (hit, count, name)
    totals("Swift iOS lines", rows.values())
    if rows.keys() != EXPECTED:
        raise SystemExit(f"Missing authored line counters: {sorted(EXPECTED - rows.keys())}")


def branches(data):
    rows = {}
    for unit in data["data"]:
        for entry in unit["files"]:
            name = authored(entry["filename"])
            if name not in EXPECTED:
                continue
            stats = entry["summary"].get("branches", {"count": 0, "covered": 0})
            count, hit = stats["count"], stats["covered"]
            if name in rows or not 0 <= hit <= count:
                raise SystemExit(f"Ambiguous or invalid authored counters: {name}")
            rows[name] = (hit, count, name)
    totals("Swift iOS branches", rows.values())
    if rows.keys() != EXPECTED:
        print(f"Missing LLVM files: {sorted(EXPECTED - rows.keys())}")


if __name__ == "__main__":
    command = sys.argv[1]
    input_data = json.load(sys.stdin) if command == "simulator" else json.loads(Path(sys.argv[2]).read_text())
    {"simulator": simulator, "report": report, "branches": branches}[command](input_data)
