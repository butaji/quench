"""Hold each operation to its budget. On Apple silicon use --mac for native
retired instructions and peak RSS in bytes. The default uses x86-64 Callgrind.

Usage: python3 bench/operations.py QUENCH [--report | --gaps FILE] [--strict | --mac]
NEED is what the operation may cost: without machine code half of the better of LuaJIT -joff and Lua 5.4, by default
what LuaJIT or a finished program needs, or the best form by hand where both leave the work out or do it badly. SPENT is what it cost when that was last written down. A row above its need is
an open failure. Regression, gross launch and previously met targets are hard limits. --strict also fails open targets.
--gaps writes QC bounds in whole instructions for the measured batches.
"""
import argparse
import os
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import subprocess
import sys

from budgets import ceiling, native_cost
from goals import Gap

OPS = Path(__file__).resolve().parents[1] / "benches/primitives/ops.lua"
VALGRIND = ("valgrind --tool=callgrind --callgrind-out-file=/dev/null --smc-check=all "
            "--main-stacksize=200000000").split()
ROUNDS = {"no-jit": 4000, "default": 200000}
#    operation: need and spent without machine code, need and spent by default
BUDGET = {
    "loop": (12.8, 39.0, 4.0, 18.0),
    "while": (24.4, 25.0, 3.0, 5.0),
    "move": (3.0, 4.2, 1, -0.5),
    "int +": (8.6, 16.8, 1.3, 0.5),
    "int + const": (6.5, 15.2, 1, 0.0),
    "int *": (8.6, 20.8, 1, 0.5),
    "int %": (21.1, 31.8, 4, 11.8),
    "float +": (8.5, 20.8, 1, 1.5),
    "float *": (8.5, 20.8, 1, -0.2),
    "float /": (8.6, 23.8, 1, -0.2),
    "if <": (10.5, 13.8, 1, 0.5),
    "if == const": (8.1, 13.8, 1.8, 0.8),
    "if truth": (9.1, 17.8, 1, 2.2),
    "if not": (5.5, 9.8, 1, 1.2),
    "field read": (12.9, 18.2, 1, -0.2),
    "field write": (15.7, 25.8, 1.5, 2.8),
    "field update": (38.5, 61.0, 1.5, 5.0),
    "array read": (15.5, 27.8, 1, 1.8),
    "array read const": (10.6, 27.8, 1, 4.5),
    "array write": (16.6, 26.5, 2, 4.5),
    "length": (18.6, 20.8, 1, 0.8),
    "upvalue read": (5.5, 10.8, 1, -0.8),
    "upvalue write": (6.5, 19.8, 1.2, 0.2),
    "call 0": (29.6, 64.5, 3, -3.0),
    "call 1": (39.1, 55.5, 3, 0.0),
    "call 3": (67.0, 126.0, 3, 1.5),
    "method get": (165.7, 97.5, 1, 5.0),
    "method set": (153.1, 103.5, 2, 8.5),
    "library call": (31.6, 62.5, 3, 4.5),
    "closure": (403.8, 104.1, 26.0, 23.8),
    "empty table": (198.1, 132.6, 22.4, -6.0),
    "table 2 fields": (424.9, 330.4, 17.0, 93.9),
    "list of 3": (294.9, 509.4, 53.6, 41.9),
    "text ..": (165.0, 163.8, 40, 119.5),
    "text ==": (12.6, 49.8, 4, 46.8),
}


def instructions(command):
    """What it takes, and what it prints."""
    # Code that calls nothing may write further below the stack pointer than valgrind lets the stack grow by itself.
    # Only a fresh page shows that, so another start of the stack counts the same program.
    for start in range(0, 4096, 512):
        result = subprocess.run([*VALGRIND, *command], env={**os.environ, "START": "x" * start}, capture_output=True, text=True, timeout=50)
        if "stack overflow" not in result.stderr:
            break
    found = re.search(r"Collected : (\d+)", result.stderr)
    if result.returncode or not found:
        raise RuntimeError(f"{' '.join(map(str, command))}: {result.stderr[-300:]}")
    return int(found[1]), result.stdout.strip()


def count(binary, mode, name, rounds):
    return instructions([binary, *(["--no-jit"] if mode == "no-jit" else []), OPS, str(rounds), name])[0]


# Both launches pay for loading the suite and, by default, compiling the hot code.
# The slope alone hides a fixed burst of arbitrary size.
SETUP = {"no-jit": 1 << 22, "default": 1 << 26}


def spent(job):
    binary, mode, name = job
    return tuple(count(binary, mode, name, n * ROUNDS[mode]) for n in (1, 2))


def allowance(before, rounds):
    # Keep the historical 2% + half an instruction tolerance. Round the
    # allowance down to tenths before comparing whole instruction counts.
    tenths = (round(before * 10) * 102 + 500) // 100
    return tenths * rounds // 10


def limits(mode, name, times, counts, loop, report=False):
    """Keep gross costs positive even when subtracting a loop would yield a credit."""
    i = 2 * list(ROUNDS).index(mode)
    rounds = ROUNDS[mode]
    first, second = counts
    if first <= 0 or second < first or times <= 0:
        raise ValueError(f"invalid instruction samples for {name} ({mode}): {counts}")
    wrapped = name not in ("loop", "while")
    overhead = loop[1] - loop[0] if wrapped else 0
    value = round((second - first - overhead) / (rounds * times), 1)
    if report:
        return value, []
    need, before = BUDGET[name][i:i + 2]
    # Price the whole repeated body against the measured loop plus its operations.
    goal = round(need * rounds * times)
    target = overhead + goal
    # Neither a slower loop nor a large common setup may raise the launch ceilings.
    work = allowance(before, rounds * times)
    # Regression tolerance cannot reopen an operation that already met its target.
    if before <= need:
        work = min(work, goal)
    gross = work + (allowance(BUDGET["loop"][i + 1], rounds) if wrapped else 0)
    return value, [
        Gap("repeat-instructions", second - first, target),
        Gap("regression-instructions", second - first, overhead + work),
        Gap("short-instructions", first, SETUP[mode] + gross),
        Gap("long-instructions", second, SETUP[mode] + 2 * gross),
        # The intercept of setup + n * work. Cheap iterations cannot pay for setup.
        Gap("setup-instructions", max(0, first - (second - first)), SETUP[mode]),
    ]


# Apple M4 maxima of three runs, no-jit and default from 5af87a329a,
# AOT after preserving live ARM64 loop indices. Charge the whole loop.
# Ratchet down counters improved by at least 10% at b39a308843 (three runs).
MAC_MODES = (*ROUNDS, "aot")


def mac_costs(first, second):
    a, b = first[0], second[0]
    if min(*first, *second) <= 0 or b <= a:
        raise ValueError(f"invalid native counters {first} {second}")
    # 100k and 1M rounds. The difference pays for 900k additional iterations.
    return b - a, max(0, a - (b - a) // 9), max(first[1], second[1])


def mac_spent(job):
    binary, mode, name = job
    args = {"no-jit": ["--no-jit", OPS], "default": [OPS], "aot": []}[mode]
    samples = [native_cost([binary, *args, str(n), name], 10)
               for n in (100_000, 1_000_000)]
    return mac_costs(*samples)


def mac_check(output, jobs):
    rows = {}
    for line in Path(__file__).with_name("operations-mac.txt").read_text().splitlines():
        *values, name = line.split(maxsplit=3 * len(MAC_MODES))
        if len(values) != 3 * len(MAC_MODES) or name in rows:
            raise ValueError(f"invalid native budget {line}")
        rows[name] = tuple(map(int, values))
    if rows.keys() != BUDGET.keys():
        sys.exit("native operation budgets do not match the suite")
    metrics = ("repeat-instructions", "setup-instructions", "peak-rss-bytes")
    errors, definitions = [], []
    with ThreadPoolExecutor(4) as pool:
        for (_, mode, name), costs in zip(jobs, pool.map(mac_spent, jobs)):
            start = 3 * MAC_MODES.index(mode)
            for metric, actual, old in zip(metrics, costs, rows[name][start:start + 3]):
                gap = Gap(metric, actual, ceiling(old))
                if output:
                    gap.define(definitions, f"op-{mode}-{name.replace(' ', '-')}")
                if gap.excess:
                    errors.append(f"{name} ({mode}) {gap.describe()}")
    if output:
        output.write_text("\n".join(definitions) + "\n")
    print(f"{len(errors)} of {len(jobs) * len(metrics)} native operation limits exceeded")
    if errors:
        sys.exit("\n".join(errors))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    parser.add_argument("--mac", action="store_true", help="check Apple silicon instructions and RSS")
    parser.add_argument("--aot", type=Path, help="also measure the compiled ops.lua image on Apple silicon")
    parser.add_argument("--report", action="store_true")
    parser.add_argument("--strict", action="store_true", help="fail every unmet instruction target")
    parser.add_argument("--gaps", type=Path)
    parser.add_argument("--operation", action="append", choices=BUDGET, help="also measures the loop")
    parser.add_argument("--mode", choices=ROUNDS)
    args = parser.parse_args()
    if args.report and (args.gaps or args.strict):
        parser.error("--report is for calibration only")
    names = re.findall(r'^test\("(.*?)", (\d+)', OPS.read_text(), re.M)
    if not args.report and [n for n, _ in names] != list(BUDGET):
        sys.exit("operations without a budget, or budgets without an operation")
    if args.operation:
        names = [(n, t) for n, t in names if n == "loop" or n in args.operation]
    modes = [args.mode] if args.mode else list(ROUNDS)
    jobs = [(args.binary, mode, name) for name, _ in names for mode in modes]
    if args.aot:
        if not args.mac or args.mode:
            parser.error("--aot requires --mac without --mode")
        jobs.extend((args.aot, "aot", name) for name, _ in names)
    if args.mac:
        if args.report or args.strict:
            parser.error("--mac uses hard native limits only")
        return mac_check(args.gaps, jobs)
    with ThreadPoolExecutor(4) as pool:
        each = dict(zip([j[1:] for j in jobs], pool.map(spent, jobs)))
    worse, over, definitions = [], [], []
    for name, times in names:
        cost = []
        for mode in modes:
            counts, loop = each[mode, name], each[mode, "loop"]
            value, gaps = limits(mode, name, int(times), counts, loop, args.report)
            cost.append(value)
            if args.report:
                continue
            prefix = f"op-{mode}-{name.replace(' ', '-')}"
            target, *hard = gaps
            if args.gaps:
                for gap in gaps:
                    gap.define(definitions, prefix)
            for gap in gaps if args.strict else hard:
                if gap.excess:
                    worse.append(f"{name} ({mode}) {gap.describe()}")
            if target.excess:
                over.append((target.excess, f"OVER BUDGET {name} ({mode}): {value} per operation, {target.describe()}"))
        if args.report:
            print(f'    "{name}": {cost}')
    if args.report:
        return
    if args.gaps:
        args.gaps.write_text("\n".join(definitions) + "\n")
    print(*(line for _, line in sorted(over, reverse=True)), sep="\n")
    print(f"{len(over)} of {len(jobs)} operations over budget")
    if worse:
        sys.exit("\n".join(worse))


if __name__ == "__main__":
    main()
