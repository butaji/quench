#!/usr/bin/env python3
"""Paired randomized measurement of two binaries on the same arguments.

Usage: paired.py [--runs N] [--metric ir|time] [--seed S] A_BIN B_BIN -- ARGS...

Each pair runs A and B once each, in an order shuffled per pair. The metric is callgrind
instruction count (ir) or wall time (time). Reports the per-pair log ratio ln(B/A), its mean,
a 95% bootstrap confidence interval, the geometric-mean ratio B/A, and a verdict.
"""
import argparse
import math
import random
import re
import subprocess
import sys
import time

RESAMPLES = 10000
COLLECTED = re.compile(r"Collected\s*:\s*(\d+)")


def parse_args(argv):
    split = argv.index("--") if "--" in argv else len(argv)
    own, command = argv[:split], argv[split + 1:]
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("--runs", type=int, required=True)
    parser.add_argument("--metric", choices=["ir", "time"], required=True)
    parser.add_argument("--seed", type=int, default=0)
    parser.add_argument("a_bin")
    parser.add_argument("b_bin")
    options = parser.parse_args(own)
    if options.runs < 1:
        parser.error("--runs must be at least 1")
    return options, command


def measure_time(binary, args):
    start = time.perf_counter()
    subprocess.run([binary, *args], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=False)
    return time.perf_counter() - start


def measure_ir(binary, args):
    command = ["valgrind", "--tool=callgrind", "--callgrind-out-file=/dev/null", "--smc-check=all", binary, *args]
    result = subprocess.run(command, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, check=False)
    match = COLLECTED.search(result.stderr)
    if match is None:
        raise RuntimeError(f"no callgrind 'Collected' line for {binary}:\n{result.stderr}")
    return float(match.group(1))


def measure(metric, binary, args):
    return measure_ir(binary, args) if metric == "ir" else measure_time(binary, args)


def run_pairs(rng, runs, metric, a_bin, b_bin, args):
    pairs = []
    for index in range(runs):
        order = ["A", "B"]
        rng.shuffle(order)
        values = {}
        for label in order:
            values[label] = measure(metric, a_bin if label == "A" else b_bin, args)
        pairs.append((index + 1, order, values["A"], values["B"], math.log(values["B"] / values["A"])))
    return pairs


def bootstrap_interval(rng, logs):
    n = len(logs)
    means = sorted(sum(rng.choice(logs) for _ in range(n)) / n for _ in range(RESAMPLES))
    low = means[int(0.025 * RESAMPLES)]
    high = means[min(RESAMPLES - 1, int(0.975 * RESAMPLES))]
    return low, high


def verdict(low, high):
    if high < 0:
        return "B faster"
    if low > 0:
        return "B slower"
    return "no difference"


def report(pairs, seed, runs):
    logs = [pair[4] for pair in pairs]
    mean = sum(logs) / len(logs)
    low, high = bootstrap_interval(random.Random(seed), logs)
    print(f"{'pair':>4} {'order':<6} {'A':>14} {'B':>14} {'ln(B/A)':>10}")
    for index, order, a_value, b_value, log_ratio in pairs:
        print(f"{index:>4} {''.join(order):<6} {a_value:>14.6g} {b_value:>14.6g} {log_ratio:>10.5f}")
    print(f"mean ln(B/A): {mean:.5f}")
    print(f"95% bootstrap CI of mean ln(B/A): [{low:.5f}, {high:.5f}] ({RESAMPLES} resamples, seed {seed})")
    print(f"geometric-mean ratio B/A: {math.exp(mean):.5f}")
    print(f"verdict: {verdict(low, high)}")
    if runs < 5:
        print("screening only (n<5)")


def main(argv):
    options, command = parse_args(argv)
    rng = random.Random(options.seed)
    pairs = run_pairs(rng, options.runs, options.metric, options.a_bin, options.b_bin, command)
    report(pairs, options.seed, options.runs)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
