#!/usr/bin/env python3
"""Refuses a build whose finished programs do more work than they did: the instructions of each algorithm that the benchmarks consist of.

benches/work.py [--quench FILE] [--write] [name ...]

work.txt holds per algorithm its rounds, the instructions of the finished program, those of the C program beside it, and what both print.
An algorithm above its number by more than ALLOWED fails. One below it by as much asks to be written down: --write does that, and adds new ones.
The gaps to C are printed, the largest first: that is where work can still go. Counted on Linux x86-64 with Callgrind, so nothing else that runs matters.
"""
import argparse
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import run
sys.path.insert(0, str(run.root / "bench"))
from operations import instructions

TABLE = run.here / "work.txt"
ALLOWED = 1.02
ENOUGH = 2_000_000      # instructions of a finished program: the start is little of that


def finished(quench, file):
    name, language = file.split(".")
    return run.finished(name, run.FOLDERS["here"], language, quench)


def spent(job):
    quench, file, rounds = job
    return instructions([finished(quench, file), str(rounds)])


def first(quench, file):
    program, name = finished(quench, file), file.split(".")[0]
    rounds = 1
    while (work := instructions([program, str(rounds)])[0]) < ENOUGH and rounds < 10**7:
        rounds *= 10
    need = min(instructions([*c, str(rounds)])[0] for c in run.by_hand(name, run.FOLDERS["here"], run.target(file.split(".")[1])))
    return rounds, need


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--quench", default=run.root / "target/quench", type=Path)
    options.add_argument("--write", action="store_true")
    options.add_argument("names", nargs="*", help="as in carry.js")
    options = options.parse_args()
    table = {}
    for line in TABLE.read_text().splitlines() if TABLE.exists() else []:
        file, rounds, work, need, result = line.split(maxsplit=4)
        table[file] = [int(rounds), int(work), int(need), result]
    with ThreadPoolExecutor(4) as pool:
        if options.write:
            new = [f for f in options.names if f not in table]
            for file, (rounds, need) in zip(new, pool.map(lambda f: first(options.quench, f), new)):
                table[file] = [rounds, None, need, None]
        names = options.names or list(table)
        now = dict(zip(names, pool.map(spent, [(options.quench, f, table[f][0]) for f in names])))
    wrong = []
    for file, (work, result) in now.items():
        rounds, before, need, expected = table[file]
        if expected is not None and result != expected:
            wrong.append(f"{file} {rounds}: prints {result}, not {expected}")
        elif options.write:
            table[file] = [rounds, work, need, result]
        elif work > before * ALLOWED:
            wrong.append(f"{file} {rounds}: {work} instructions, {work / before:.2f} times the {before} written down")
        elif work * ALLOWED < before:
            print(f"{file}: {work / before:.2f} of what is written down. Keep it: benches/work.py --write {file}")
    if options.write:
        TABLE.write_text("".join(" ".join(map(str, [f, *row])) + "\n" for f, row in sorted(table.items())))
    gaps = sorted(((table[f][1] / table[f][2], f) for f in names), reverse=True)
    print("instructions against C: " + ", ".join(f"{f} {g:.1f}" for g, f in gaps[:8]) + f"; {sum(g <= 1 for g, _ in gaps)} of {len(gaps)} need no more than C")
    if wrong:
        sys.exit("\n".join(wrong))


if __name__ == "__main__":
    main()
