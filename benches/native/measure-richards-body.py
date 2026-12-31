#!/usr/bin/env python3
"""Measure repeated full Richards schedules after subtracting zero-run launch."""
import argparse
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "bench"))
from goals import launcher, measure

parser = argparse.ArgumentParser()
parser.add_argument("qx_aot", type=Path)
parser.add_argument("dynamic_c", type=Path)
parser.add_argument("static_c", type=Path)
parser.add_argument("--count", type=int, default=100)
parser.add_argument("--runs", type=int, default=15)
args = parser.parse_args()
if args.count < 1 or args.runs < 1:
    parser.error("count and runs must be positive")
expected = f"Richards {args.count}\n".encode()
with tempfile.TemporaryDirectory(prefix="richards-body-") as directory:
    launch = launcher(Path(directory))
    commands = []
    for app in (args.qx_aot, args.dynamic_c, args.static_c):
        commands.append(([str(app), "0"], b""))
        commands.append(([str(app), str(args.count)], expected))
    rows, startup_bytes = measure(launch, [commands[i:i + 2] for i in (0, 2, 4)],
                                  args.runs, args.runs)
print("median startup-ms full-ms peak-KiB body-us-per-schedule")
for label, (start, full, rss) in zip(("QX AOT", "dynamic C", "static C"), rows):
    body = max(0.0, full - start) * 1000 / args.count
    print(f"{label}\t{start:.6f}\t{full:.6f}\t{rss:.3f}\t{body:.3f}")
print(f"startup-rss-bytes\t{startup_bytes}")
