"""Combine authored Linux and native Windows coverage for the exact same Bevy source."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess

from report import ROOT, SOURCES, authored_test_lines


def read_receipt(path, label, head, source_hash, excluded):
    data = json.loads(path.read_text())
    if data["head"] != head or data["source_sha256"] != source_hash or label not in data["scope"]:
        raise SystemExit(f"Incorrect {label} source or revision")
    for name, width in (("lines", 2), ("branches", 6)):
        lookup = {}
        for row in data[name]:
            if len(row) != width or any(type(value) is not int for value in row[:-1]) or type(row[-1]) is not bool:
                raise SystemExit(f"Invalid {label} {name} row")
            if row[0] not in excluded:
                key = tuple(row[:-1])
                if key in lookup:
                    raise SystemExit(f"Duplicate {label} {name} row: {key}")
                lookup[key] = row[-1]
        data[name] = lookup
    if not data["lines"] or not data["branches"]:
        raise SystemExit(f"Missing authored {label} counters")
    return data


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("linux", type=Path)
    parser.add_argument("windows", type=Path)
    args = parser.parse_args()
    src, = SOURCES
    excluded = authored_test_lines()[src]
    head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    canonical = subprocess.check_output(
        ["git", "show", f"HEAD:{src.relative_to(ROOT).as_posix()}"], cwd=ROOT)
    if src.read_bytes() != canonical:
        raise SystemExit("Coverage comparison requires the exact committed authored source")
    source_hash = hashlib.sha256(canonical).hexdigest()
    linux = read_receipt(args.linux, "Linux", head, source_hash, excluded)
    windows = read_receipt(args.windows, "Windows startup configuration", head, source_hash, excluded)
    for label in ("lines", "branches"):
        a, b = linux[label], windows[label]
        keys = set(a) | set(b)
        missing = sorted(key for key in keys if not a.get(key, False) and not b.get(key, False))
        covered = len(keys) - len(missing)
        print(f"Pong Bevy Linux + Windows authored {label}: {covered}/{len(keys)} ({covered / len(keys):.2%})")
        if missing:
            print(f"Uncovered authored {label}: {missing}")


if __name__ == "__main__":
    main()
