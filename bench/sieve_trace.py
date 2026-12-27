#!/usr/bin/env python3
"""Trace Sieve, strided stores and fresh fill plus scan. Run after aot.py and sieve_mark.py."""
import argparse
import json
import math
import platform
import re
import statistics
import subprocess
import sys

from aot import OUT
from sieve_mark import SIZE, build_primitive, workload

FIELDS = {"instructions": "instructions retired", "cycles": "cycles elapsed",
          "rss_bytes": "maximum resident set size", "footprint_bytes": "peak memory footprint",
          "reclaims": "page reclaims", "faults": "page faults"}


def counters(app, n, arg, expected):
    p = subprocess.run(["/usr/bin/time", "-l", app, str(n), str(arg)], text=True,
                       capture_output=True, check=True, timeout=30)
    if p.stdout.split() != expected:
        raise RuntimeError(f"{app} {n} {arg} returned {p.stdout!r}, expected {expected}")
    return parse_counters(p.stderr)


def parse_counters(stderr):
    values = {label: int(v) for v, label in re.findall(r"^\s*(\d+) +(.+)$", stderr, re.M)}
    if any(label not in values for label in FIELDS.values()) or not values["instructions retired"]:
        raise RuntimeError(f"Missing process counters: {stderr}")
    return {k: values[label] for k, label in FIELDS.items()}


def trace(name, batch, arg, units, expected, runs):
    apps = {"Quench": OUT / name, "Clang": OUT / ("c-" + name)}
    raw = {k: [] for k in apps}
    for i in range(runs):
        for k in (reversed(apps) if i % 2 else apps):
            order = (2, 1, 0) if i % 2 else (0, 1, 2)
            raw[k].append({m: counters(apps[k], m * batch, arg, expected(m * batch)) for m in order})
    print(f"{name} arg={arg}  batch={batch}  logical operations per batch={units}")
    for k, rows in raw.items():
        print(f"{k}  {apps[k].stat().st_size} bytes")
        for m in range(3):
            summary = {f: statistics.median(r[m][f] for r in rows) for f in FIELDS}
            print(f"  {m}x", *[f"{f}={v}" for f, v in summary.items()])
        for f in ("instructions", "cycles"):
            deltas = [(r[2][f] - r[1][f]) / units for r in rows]
            print(f"  {f}/op {statistics.median(deltas):.3f} [{min(deltas):.3f}, {max(deltas):.3f}]")
    return dict(program=name, batch=batch, argument=arg, units=units, samples=raw,
                binary_bytes={k: app.stat().st_size for k, app in apps.items()})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("--stride", type=int, default=2)
    args = parser.parse_args()
    marks = workload()
    p = args.stride
    if sys.platform != "darwin" or args.runs < 1 or not marks.get(p):
        parser.error("requires macOS, positive runs and a prime stride with at least one mark")
    batch = min(1_000_000, math.ceil(12_000_000 / marks[p]))
    slots = range(2 * p - 1, SIZE, p)
    # Both allocate and fill. Fresh samples one rotating slot, fill scans every slot.
    fills = {}
    for name in ("fresh", "fill"):
        build_primitive(name)
        fills[name] = trace(f"sieve-{name}", 3000, SIZE, 3000 * SIZE,
                            lambda n: [str(n * SIZE)], args.runs)
    mark = trace("sieve-mark", batch, p, batch * marks[p],
                 lambda n: [str(len(slots)), str(sum(slots))] if n else ["0", "0"], args.runs)
    full = trace("sieve", 1, 3000, 3000, lambda n: ["Sieve", "ok", str(n)], args.runs)
    scan_batch = math.ceil(12_000_000 / SIZE)

    def scan_expected(rounds):
        # Each sweep clears a prefix, then the next sweep restores it.
        count = total = 0
        for r in range(rounds):
            sweep, slot = divmod(r, SIZE)
            prefix = slot + 1
            subtotal = prefix * (prefix + 1) // 2
            count += prefix if sweep % 2 else SIZE - prefix
            total += subtotal if sweep % 2 else SIZE * (SIZE + 1) // 2 - subtotal
        return [str(count), str(total)]

    build_primitive("scan")
    scan = trace("sieve-scan", scan_batch, SIZE, scan_batch * SIZE,
                 scan_expected, args.runs)
    report = dict(host=platform.platform(), marks_by_prime=marks, **fills, mark=mark,
                  sieve=full, scan=scan)
    (OUT / f"sieve-trace-{p}.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
