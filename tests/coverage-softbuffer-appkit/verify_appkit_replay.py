"""Test hosted AppKit replay through the shipped binary, with app-owned frames only."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

EXPECTED = (120, 240, 480, 600, 1320, 1440)


def verify_replay(binary, label, *, env=None, cwd=None):
    with tempfile.TemporaryDirectory(prefix="pong-appkit-replay-") as temp:
        frames = Path(temp) / "frames"
        run = subprocess.run(
            [Path(binary).resolve(), "--scripted-test", "--scripted-captures", frames],
            stdout=subprocess.PIPE, text=True, timeout=35, check=True, env=env, cwd=cwd,
        )
        events = [json.loads(line) for line in run.stdout.splitlines() if line.startswith("{")]
        if len(events) != 13 or events[-1]["tick"] != 1440 or not events[-1]["finished"]:
            raise AssertionError(f"{label} did not finish the 13-state scripted replay")
        candidates = sorted(frames.glob("tick-*.png"))
        if [p.name for p in candidates] != [f"tick-{tick:04}.png" for tick in EXPECTED]:
            raise AssertionError(f"{label} did not export the six expected game frames")
        hashes, sizes = set(), set()
        for file in candidates:
            data = file.read_bytes()
            header = data[:24]
            hashes.add(hashlib.sha256(data).digest())
            if header[:16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR":
                raise AssertionError(f"Invalid replay PNG: {file.name}")
            dimensions = tuple(int.from_bytes(header[i:i+4], "big") for i in (16, 20))
            if not all(0 < size <= 8192 for size in dimensions):
                raise AssertionError(f"Unexpected AppKit raster size: {dimensions}")
            sizes.add(dimensions)
        if len(hashes) != len(EXPECTED) or len(sizes) != 1:
            raise AssertionError("Replay did not render six distinct, consistently sized frames")
        print(f"{label} native replay verified: 13 telemetry states and six app-owned frames.")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: verify_appkit_replay.py COMPILED_APP")
    verify_replay(sys.argv[1], "AppKit")
