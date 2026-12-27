#!/usr/bin/env python3
"""Measure AWFY Sieve's inner strided stores on macOS. Run after qx build-dev aot lua."""
import argparse
import json
import math
import statistics
import sys

from aot import NATIVE_FLAGS, OUT, ROOT, build_launcher, paired_samples, sh

SIZE = 5000
SRC = ROOT / "bench/awfy/primitives"


def workload():
    # Independent of both implementations. Every prime visits its multiples from 2p.
    return {p: SIZE // p - 1 for p in range(2, SIZE + 1)
            if all(p % d for d in range(2, math.isqrt(p) + 1))}


def verify(apps, stride, rounds):
    slots = range(2 * stride - 1, SIZE, stride) if rounds else ()
    expected = [str(len(slots)), str(sum(slots))]
    for key, app in apps.items():
        actual = sh([app, rounds, stride]).split()
        if actual != expected:
            raise RuntimeError(f"{key} stride {stride} at {rounds} rounds returned {actual}, expected {expected}")


def build_primitive(name):
    apps = {"Quench": OUT / f"sieve-{name}", "Clang": OUT / f"c-sieve-{name}"}
    sh([ROOT / "target/quench-aot", "aot", SRC / f"{name}.lua", apps["Quench"]], cwd=ROOT)
    sh(["clang++", *NATIVE_FLAGS, SRC / f"{name}.cpp", "-o", apps["Clang"]])
    return apps


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runs", type=int, default=11)
    parser.add_argument("--stride", type=int, default=2)
    args = parser.parse_args()
    marks = workload()
    stride = args.stride
    if sys.platform != "darwin":
        parser.error("requires macOS and Apple Clang")
    if args.runs < 1 or not marks.get(stride):
        parser.error("use positive runs and a prime stride with at least one store")
    OUT.mkdir(parents=True, exist_ok=True)
    apps = build_primitive("mark")
    build_launcher()
    rounds = min(1_000_000, math.ceil(12_000_000 / marks[stride]))
    for p in {2, 7, 31, 4999, stride}:
        verify(apps, p, 1)
    for n in (0, rounds, 2 * rounds):
        verify(apps, stride, n)
    samples = paired_samples(apps, args.runs, rounds, stride)
    print(f"Per sieve: {SIZE} initial writes, {SIZE-1} flag tests, {len(marks)} primes, "
          f"{sum(marks.values())} marks, {sum(v == 0 for v in marks.values())} empty loops")
    print(f"Stride {stride}: {marks[stride]} marks per loop, {rounds} loops per batch")
    for name, rows in samples.items():
        delta = statistics.median(r[2 * rounds]['cpu_us'] - r[rounds]['cpu_us'] for r in rows)
        if delta <= 0:
            raise RuntimeError(f"{name} has no measurable incremental CPU time")
        print(f"{name}: {delta * 1000 / (rounds * marks[stride]):.3f} ns per logical mark")
    report = dict(size=SIZE, marks=marks, stride=stride, rounds=rounds, samples=samples)
    (OUT / f"sieve-mark-{stride}.json").write_text(json.dumps(report, indent=2) + "\n")


if __name__ == "__main__":
    main()
