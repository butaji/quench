#!/usr/bin/env python3
"""Where a program's instructions go, by the primitives it is made of, and which gap to C weighs most.

benches/parts.py [--quench FILE] [--mode no-jit|default|aot] [program ...]

parts.tsv says in which modes a program is still open and how many steps of each primitive a program takes at a size (its calls, counted in Lua). A step's price is the slope of the primitive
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


def instructions(command):
    """What it takes. A program at a size that it has no answer for says so at its end, which is no harm here."""
    text = run_callgrind(command, "/dev/null", extra=("--main-stacksize=200000000",)).stderr
    return [int(re.search(r"Collected : (\d+)", text)[1])]


def slope(command, steps, enough):
    rounds = 1
    while instructions([*command, str(rounds)])[0] < enough and rounds < 10**7:
        rounds *= 4
    few, many = (instructions([*command, str(n * rounds)])[0] for n in (1, 3))
    return (many - few) / 2 / rounds / steps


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
            run.subprocess.run([options.quench, "aot", source, out / file], check=True)
            return [out / file]
        return [options.quench, *(["--no-jit"] if options.mode == "no-jit" else []), source]

    def program(name):
        size = next(row["size"] for row in rows if row["program"] == name)
        return instructions([*ways(name, run.root / f"target/awfy/{name}.lua"), *size.split()])[0]

    def part(name):
        folder, steps = run.FOLDERS[table[name]["folder"]], int(table[name]["steps"])
        ours = slope(ways("part-" + name, folder / f"{name}.lua"), steps, ENOUGH[options.mode])
        return ours, min(slope(c, steps, 2_000_000) for c in run.by_hand(name, folder, out))

    with ThreadPoolExecutor(4) as pool:
        names, parts = ({row[key]: 0 for row in rows} for key in ("program", "part"))
        whole = dict(zip(names, pool.map(program, names)))
        price = dict(zip(parts, pool.map(part, parts)))
    lines = []
    for row in rows:
        (ours, c), steps = price[row["part"]], int(row["steps"])
        lines.append((steps * (ours - c) / whole[row["program"]], steps * ours / whole[row["program"]], row["program"], row["part"], ours, c))
    print(f"{options.mode:<11}{'part':<20}{'share':>7}{'over':>7}{'ours':>9}{'C':>8}{'ours / C':>10}")
    for over, share, name, piece, ours, c in sorted(lines, reverse=True):
        print(f"{name:<11}{piece:<20}{share:>7.0%}{over:>7.0%}{ours:>9.1f}{c:>8.1f}{ours / c:>10.1f}")
    for name in names:
        print(f"{name}: {whole[name]:,} instructions, {1 - sum(line[1] for line in lines if line[2] == name):.0%} not shown by a part")


main()
