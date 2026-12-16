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


def report(data, core_data):
    scope = {str(path.relative_to(PACKAGE)) for parent in ("App", "Sources")
             for path in (PACKAGE / parent).rglob("*.swift")}
    if scope != EXPECTED:
        raise SystemExit(f"Review authored Swift scope: {sorted(scope ^ EXPECTED)}")
    app_files = {name for name in EXPECTED if name.startswith("App/")}
    core_files = EXPECTED - app_files
    ui_rows = {}
    for target in data["targets"]:
        for entry in target["files"]:
            name = authored(entry["path"])
            if name not in EXPECTED or not entry["executableLines"]:
                continue
            count, hit = entry["executableLines"], entry["coveredLines"]
            if name in ui_rows or not 0 <= hit <= count:
                raise SystemExit(f"Ambiguous or invalid UI counters: {name}")
            ui_rows[name] = (hit, count, name)
    totals("Swift iOS native UI lines", ui_rows.values())
    if not app_files <= ui_rows.keys():
        raise SystemExit(f"Missing authored app lines: {sorted(app_files - ui_rows.keys())}")

    # SwiftPM is a separate, fresh test of the exact same three authored core
    # files. Never add UI/core denominators for overlapping files or treat
    # missing Xcode rows as success. Use app-only UI plus complete SwiftPM core.
    if core_data.get("type") != "llvm.coverage.json.export" or len(core_data["data"]) != 1:
        raise SystemExit("Unexpected SwiftPM coverage export")
    core_rows = {}
    for entry in core_data["data"][0]["files"]:
        name = authored(entry["filename"])
        if name not in core_files:
            continue
        count, hit = [entry["summary"]["lines"][key] for key in ("count", "covered")]
        if name in core_rows or not 0 <= hit <= count or not count:
            raise SystemExit(f"Ambiguous or invalid SwiftPM core counters: {name}")
        if name in ui_rows and count != ui_rows[name][1]:
            print(f"Different UI/SwiftPM counter layouts for {name}; using SwiftPM core lines only")
        core_rows[name] = (hit, count, name)
    totals("Swift hosted SwiftPM core lines", core_rows.values())
    if core_rows.keys() != core_files:
        raise SystemExit(f"Missing authored core lines: {sorted(core_files - core_rows.keys())}")
    totals("Swift authored lines (iOS app + SwiftPM core)",
           [ui_rows[name] for name in sorted(app_files)] + list(core_rows.values()))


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
    if command == "report":
        report(input_data, json.loads(Path(sys.argv[3]).read_text()))
    else:
        {"simulator": simulator, "branches": branches}[command](input_data)
