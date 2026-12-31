"""Hold each operation to its budget, in instructions of x86-64 counted by valgrind.

Usage: python3 bench/operations.py QUENCH [--report]
NEED is what the operation may cost: without machine code half of the better of LuaJIT -joff and Lua 5.4, by default
what LuaJIT or a finished program needs, or the best form by hand where both leave the work out or do it badly. SPENT is what it cost when that was last written down. A row above its need is
an open failure and is listed at each run. A row above what it cost before fails the run, so rows only get cheaper:
when one does, write the lower number here.
"""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import subprocess
import sys

OPS = Path(__file__).parent / "primitives/ops.lua"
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
    "library call": (31.6, 62.5, 3, 48.5),
    "closure": (403.8, 104.1, 26.0, 23.8),
    "empty table": (198.1, 132.6, 22.4, 17.2),
    "table 2 fields": (424.9, 330.4, 17.0, 93.9),
    "list of 3": (294.9, 509.4, 53.6, 198.9),
    "text ..": (165.0, 240.8, 40, 194.5),
    "text ==": (12.6, 73.8, 4, 80.0),
}


def count(binary, mode, name, rounds):
    flags = ["--no-jit"] if mode == "no-jit" else []
    result = subprocess.run([*VALGRIND, binary, *flags, OPS, str(rounds), name],
                            capture_output=True, text=True, timeout=50)
    found = re.search(r"Collected : (\d+)", result.stderr)
    if result.returncode or not found:
        raise RuntimeError(f"{name} ({mode}): {result.stderr[-300:]}")
    return int(found[1])


def spent(job):
    binary, mode, name = job
    rounds = ROUNDS[mode]
    return (count(binary, mode, name, 2 * rounds) - count(binary, mode, name, rounds)) / rounds


def main(binary, report):
    names = re.findall(r'^test\("(.*?)", (\d+)', OPS.read_text(), re.M)
    if not report and [n for n, _ in names] != list(BUDGET):
        sys.exit("operations without a budget, or budgets without an operation")
    jobs = [(binary, mode, name) for name, _ in names for mode in ROUNDS]
    with ThreadPoolExecutor(4) as pool:
        each = dict(zip([j[1:] for j in jobs], pool.map(spent, jobs)))
    worse = []
    over = []
    for name, times in names:
        cost = []
        for mode in ROUNDS:
            value = each[mode, name]
            if name not in ("loop", "while"):   # the round around it is a row of its own
                value = (value - each[mode, "loop"]) / int(times)
            cost.append(round(value, 1))
        if report:
            print(f'    "{name}": {cost}')
            continue
        for mode, value, need, before in zip(ROUNDS, cost, BUDGET[name][::2], BUDGET[name][1::2]):
            if value > before * 1.02 + 0.5:   # collections fall a little differently
                worse.append(f"{name} ({mode}) costs {value} instructions, before {before}, need {need}")
            elif value > need + 0.5:
                over.append((value - need, f"OVER BUDGET {name} ({mode}): {value} instructions, need {need}"))
    print(*(line for _, line in sorted(over, reverse=True)), sep="\n")
    print(f"{len(over)} of {2 * len(names)} operations over budget")
    if worse:
        sys.exit("\n".join(worse))


if __name__ == "__main__":
    main(sys.argv[1], "--report" in sys.argv)
