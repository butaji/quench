#!/usr/bin/env python3
"""benches/modes.py DIR.. --lua55 L --luajit J: the apps that `bench/against --suite apps --matrix` left in DIR.., in the two modes that it doesn't measure: --no-jit against Lua 5.5, and the
usual one against LuaJIT, which gets the same program in its own words (older.py). One line for each: seed, size, complexity, mode, how many times faster, and memory and start as ours / theirs.
Where LuaJIT prints something else, for want of 64-bit integers, it says so and measures nothing."""
import argparse
import json
import statistics
import subprocess
from pathlib import Path

import apps
from older import older

ROOT = Path(__file__).resolve().parent.parent
SPAN = 120e6     # ns that the slower of both works at least


def launched(program, rounds):
    status, took, _ = map(int, subprocess.run([apps.HERE / "launch", str(apps.NOWHERE), *program, str(rounds)], capture_output=True, text=True, pass_fds=[apps.NOWHERE]).stdout.split())
    if status:
        raise subprocess.SubprocessError(f"{program} {rounds} gave {status}")
    return took


def peak(program, rounds):
    return int(subprocess.run([apps.HERE / "peak", *program, str(rounds)], capture_output=True, text=True, check=True).stdout)


def said(program, rounds):
    return subprocess.run([*program, str(rounds)], capture_output=True, timeout=30).stdout


def measured(both):
    empty = [statistics.median(launched(p, 0) for _ in range(5)) for p in both]
    rounds = 16
    while (took := max(launched(p, rounds) - e for p, e in zip(both, empty))) < SPAN and rounds < 1 << 30:
        rounds = max(rounds * 2, min(int(rounds * SPAN * 1.1 / max(took, 1)), rounds * 20))
    runs = [[launched(p, rounds) for p in both] for _ in range(5)]
    starts = [[launched(p, 0) for p in both] for _ in range(15)]
    start = [statistics.median(s[k] for s in starts) for k in (0, 1)]
    work = [min(r[k] for r in runs) - start[k] for k in (0, 1)]
    memory = [peak(p, rounds) for p in both]
    return rounds, work[1] / work[0], memory[0] / memory[1], start[0] / start[1]


def main():
    take = argparse.ArgumentParser(description=__doc__)
    take.add_argument("dirs", nargs="+", type=Path)
    take.add_argument("--quench", default=ROOT / "target/quench")
    take.add_argument("--lua55", required=True)
    take.add_argument("--luajit", required=True)
    take.add_argument("--modes", default="no-jit,default")
    of = take.parse_args()
    for place in of.dirs:
        case = json.loads((place / "case.json").read_text())
        program = place / "program.lua"
        words = place / "older.lua"
        words.write_text(older(program.read_text()))
        for mode in of.modes.split(","):
            both = ([of.quench, "--no-jit", program], [of.lua55, program]) if mode == "no-jit" else ([of.quench, program], [of.luajit, words])
            name = f"{case['seed']}\t{case['size']}\t{case['complexity']}\t{mode}"
            try:
                got = measured(both) if said(both[0], 1000) == said(both[1], 1000) else None
                print(name, *(f"{x:.3f}" if k else x for k, x in enumerate(got)) if got and said(both[0], got[0]) == said(both[1], got[0]) else ["other answer"], sep="\t", flush=True)
            except (subprocess.SubprocessError, OSError) as wrong:
                print(name, str(wrong)[:200], sep="\t", flush=True)


if __name__ == "__main__":
    main()
