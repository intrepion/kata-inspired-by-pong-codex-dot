"""Report what the isolated trace actually observed, not Swift branch coverage."""
import json
from pathlib import Path
import sys

source = json.loads(Path(sys.argv[1]).read_text())
manifest = source["decisions"]
expected = {(name, value) for name in manifest for value in ("true", "false")}
raw = Path(sys.argv[2]).read_text().splitlines()
records = {tuple(row.split("\t")) for row in raw}
if not records or not records <= expected:
    raise SystemExit("Missing trace or unexpected decision identifiers")
for name, value in sorted(expected - records):
    place = manifest[name]
    print(f"Not observed: {place['file']}:{place['line']} {name}={value}")
print(f"Swift iOS private source-probe outcomes: {len(records)}/{len(expected)} (selected sites only)")
