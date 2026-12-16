"""Report distinct authored Leptos lines and production branch outcomes from LLVM LCOV."""
import sys
from pathlib import Path

SOURCE = Path(__file__).resolve().parents[2] / "experiments/leptos/src/main.rs"


def read(path):
    matched = 0
    current = False
    lines, branches = {}, {}
    source_lines = len(SOURCE.read_text().splitlines())
    for row in Path(path).read_text().splitlines():
        if row.startswith("SF:"):
            current = Path(row[3:]).resolve() == SOURCE
            matched += current
        elif current and row.startswith("DA:"):
            number, hits, *_ = row[3:].split(",")
            line = int(number)
            if not 1 <= line <= source_lines or line in lines:
                raise ValueError(f"Invalid or duplicated authored line: {number}")
            lines[line] = int(hits) > 0
        elif current and row.startswith("BRDA:"):
            number, block, branch, hits = row[5:].split(",")
            key = (int(number), block, branch)
            if not 1 <= key[0] <= source_lines or key in branches:
                raise ValueError(f"Invalid or duplicated authored branch: {key}")
            branches[key] = hits != "-" and int(hits) > 0
        elif row == "end_of_record":
            current = False
    if matched != 1 or not lines or not branches:
        raise ValueError(f"Missing or ambiguous coverage for {SOURCE} in {path}")
    return lines, branches


def show(label, counters):
    hits = sum(counters.values())
    count = len(counters)
    print(f"{label}: {hits}/{count} ({hits / count:.2%})")


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit("Usage: report.py NORMAL_ENTRY.lcov COMPONENT_DISPOSAL.lcov")
    main, branches = read(sys.argv[1])
    cleanup, _ = read(sys.argv[2])
    if cleanup.keys() - main.keys():
        sys.exit("The test fixture contains locations outside the production line inventory")
    show("Leptos full-page entry authored lines", main)
    show("Leptos full-page entry authored branch outcomes", branches)
    union = {number: hit or cleanup.get(number, False) for number, hit in main.items()}
    show("Leptos authored lines including component disposal", union)
    print("Uncovered authored lines:", ", ".join(str(i) for i, hit in sorted(union.items()) if not hit) or "none")
