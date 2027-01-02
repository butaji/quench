#!/usr/bin/env python3
"""Where a program's instructions go, by the primitives it is made of, and which gap to C weighs most.

benches/parts.py [--quench FILE] [--mode no-jit|default|aot] [program ...]

parts.tsv says (NAME is a program of AWFY, NAME.js one of V8 v7) in which modes a program is still open and how many steps of each primitive a program takes at a size (its calls, counted in a copy of it). A step's price is the slope of the primitive
itself. So SHARE is an estimate: steps x price / the whole program; what is left over is work that no primitive shows yet. OVER is the part of the
program that would fall away at C's price. Counted with Callgrind on Linux x86-64.
"""
import argparse
import csv
import re
import sys
from concurrent.futures import ThreadPoolExecutor

import run
sys.path.insert(0, str(run.root / "bench"))
from callgrind import run_callgrind

ENOUGH = {"no-jit": 3_000_000, "default": 60_000_000, "aot": 2_000_000}
C_ENOUGH = 2_000_000
TIMEOUT = 12


def instructions(command):
    done = run_callgrind(command, "/dev/null", extra=("--main-stacksize=200000000",), timeout=TIMEOUT)
    if done.returncode:
        raise RuntimeError(f"Callgrind exited {done.returncode}: {' '.join(map(str, command))}")
    counts = re.findall(r"(?:^|\n)(?:==\d+==\s*)?Collected : (\d+)\s*$", done.stderr, re.M)
    if len(counts) != 1 or int(counts[0]) <= 0 or not done.stdout:
        raise RuntimeError(f"incomplete Callgrind result: {' '.join(map(str, command))}")
    return int(counts[0]), done.stdout


def slopes(commands, steps):
    rounds = 1
    while rounds <= 10**7:
        low = [instructions([*cmd, str(rounds)]) for cmd, _ in commands]
        if all(low[i][0] >= budget for i, (_, budget) in enumerate(commands)):
            break
        rounds *= 4
    else:
        raise RuntimeError("instruction budget not reached")
    expected = low[0][1]
    if any(output != expected for _, output in low):
        raise RuntimeError(f"outputs differ at {rounds} rounds")
    high = [instructions([*cmd, str(3 * rounds)]) for cmd, _ in commands]
    if any(output != high[0][1] for _, output in high):
        raise RuntimeError(f"outputs differ at {3 * rounds} rounds")
    if any(high[i][0] <= low[i][0] for i in range(len(commands))):
        raise RuntimeError("nonpositive instruction delta")
    return [(high[i][0] - low[i][0]) / 2 / rounds / steps for i in range(len(commands))]


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--quench", default=run.root / "target/quench")
    options.add_argument("--mode", choices=list(ENOUGH), default="aot")
    options.add_argument("programs", nargs="*")
    options = options.parse_args()
    with open(run.here / "parts.tsv") as file:
        rows = [row for row in csv.DictReader(file, delimiter="\t") if options.mode in row["modes"].split() and (not options.programs or row["program"] in options.programs)]
    table = run.inventory([])
    out = run.target("lua") / "parts"
    out.mkdir(exist_ok=True)

    def ways(file, source):
        if options.mode == "aot":
            run.subprocess.run([options.quench, "aot", source, out / file], check=True, timeout=TIMEOUT)
            return [out / file]
        return [options.quench, *(["--no-jit"] if options.mode == "no-jit" else []), source]

    def program(name):
        try:
            size = next(row["size"] for row in rows if row["program"] == name).split()
            if name.endswith(".js"):
                return instructions([*ways(name, run.root / "bench/v8v7" / name), *size])[0], "verified"
            source = run.root / f"target/awfy/{name}.lua"
            count, answer = instructions([*ways(name, source), *size])
            want = source.with_suffix(".expected").read_text().rstrip("\n").rsplit(" ", 1)[0] + " " + size[0]
            if answer.rstrip("\n") != want:
                raise RuntimeError(f"expected {want!r}, got {answer.rstrip(chr(10))!r}")
            return count, "verified"
        except (OSError, RuntimeError, run.subprocess.SubprocessError) as error:
            return None, str(error)

    def part(key):
        name, language = key
        folder, steps = run.FOLDERS[table[name]["folder"]], int(table[name]["steps"])
        commands = [(ways(f"part-{name}-{language}", folder / f"{name}.{language}"), ENOUGH[options.mode])]
        commands += [(c, C_ENOUGH) for c in run.by_hand(name, folder, out)]
        if len(commands) == 1:
            raise RuntimeError("no C compiler available")
        prices = slopes(commands, steps)
        return prices[0], min(prices[1:]), "verified"

    def safe_part(name):
        try:
            return part(name)
        except (OSError, RuntimeError, run.subprocess.SubprocessError) as error:
            return None, None, str(error)

    with ThreadPoolExecutor(4) as pool:
        names = {row["program"]: 0 for row in rows}
        parts = {(row["part"], "js" if row["program"].endswith(".js") else "lua"): 0 for row in rows}
        whole = dict(zip(names, pool.map(program, names)))
        price = dict(zip(parts, pool.map(safe_part, parts)))
    lines = []
    for row in rows:
        ours, c, status = price[row["part"], "js" if row["program"].endswith(".js") else "lua"]
        total, total_status = whole[row["program"]]
        steps = int(row["steps"])
        if ours is not None and total:
            lines.append((steps * (ours - c) / total, steps * ours / total, row["program"], row["part"], ours, c, "verified"))
        else:
            lines.append((None, None, row["program"], row["part"], ours, c, status if status != "verified" else total_status))
    print(f"{options.mode:<18}{'part':<20}{'share':>7}{'over':>7}{'ours':>9}{'C':>8}{'ours / C':>10}")
    for over, share, name, piece, ours, c, status in sorted(lines, key=lambda line: (line[0] is not None, line[0] or 0), reverse=True):
        if status != "verified":
            print(f"{name:<18}{piece:<20}{'--':>7}{'--':>7}{'--':>9}{'--':>8}{'uncredited':>10}  {status}")
            continue
        print(f"{name:<18}{piece:<20}{share:>7.0%}{over:>7.0%}{ours:>9.1f}{c:>8.1f}{ours / c:>10.1f}")
    for name in names:
        total, status = whole[name]
        if total is None:
            print(f"{name}: uncredited whole-program count ({status})")
        else:
            print(f"{name}: {total:,} instructions, {1 - sum(line[1] or 0 for line in lines if line[2] == name):.0%} not shown by a verified part")


if __name__ == "__main__":
    main()
