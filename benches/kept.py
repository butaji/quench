#!/usr/bin/env python3
"""Refuses a build that loses a goal it had met: memory, start and work of the 22 benchmark programs without compiling, in default mode and finished.

benches/kept.py [--write BOARD.tsv ...] [--built 0|1]

kept.txt holds per program and mode, as value/limit: the peak memory of a full run in KB, the instructions of a start with nothing to do, and those of a
short run. A goal that is open has no limit. Memory may grow up to the goal: so much of what the best rival takes. Instructions may grow by what the board
measured beyond the goal: 2.5 times the speed where 2 is asked leaves room for a quarter more. Under 2 % nothing is said, nor for memory under 5 %, as
another machine opens other pages of the file. The modes have an order: default is no worse than no-jit, aot no worse than default. Lines "order MODE"
say how many programs still break it, which only goes down. --write takes the goals that are met from boards: columns program, mode, and what times of the best rival speed,
memory and start are. Counted on Linux x86-64 with Callgrind.
"""
import argparse
import csv
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

root = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(root / "bench"))
from goals import performance_shares
from operations import instructions

TABLE = root / "benches/kept.txt"
OUT = root / "target/kept"
MODES = ("no-jit", "default", "aot")
# Rounds of a short run: as few as still compile what gets hot, and enough that it counts how: below 100 points Mandelbrot counts the same with and without lanes. Havlak has none, one round takes a minute there: its algorithms stand in work.txt.
SHORT = dict(bounce=20, cd=2, deltablue=50, json=1, list=100, mandelbrot=220, nbody=1000, permute=5, queens=50, richards=1, sieve=30, storage=20, towers=10)
LUA = {line.split()[0]: line.split()[2] for line in (root / "bench/awfy/programs.txt").read_text().splitlines()}
JS = "richards deltablue crypto raytrace earley-boyer regexp splay navier-stokes".split()
# Finishing these takes 3 to 4 seconds each: the tests leave them out, a run without --built counts them.
SLOW = {("js", name, "aot") for name in ("crypto", "deltablue", "navier-stokes", "raytrace")}
ROOM = {"memory": 1.05, "start": 1.02, "work": 1.02}


def command(quench, language, name, mode):
    source = root / (f"target/awfy/{name}.lua" if language == "lua" else f"bench/v8v7/{name}.js")
    if mode != "aot":
        return [quench, *(["--no-jit"] if mode == "no-jit" else []), source]
    image = OUT / f"{name}.{language}"
    if quench is None:
        return [root / "target/aot" / name]
    subprocess.run([quench, "aot", source, image], check=True, capture_output=True)
    return [image]


def peak(run, limit=0):
    """Its largest resident memory in KB, read when it ends: what wait4 says holds the memory of the process that started it too.
    Linux adds up what each processor counted only now and then, so one reading on a busy machine is up to 150 KB off: above the limit, the least of three counts."""
    def read():
        child = subprocess.Popen([OUT / "peak", *run], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        return int(child.communicate()[0].split()[-1])
    first = read()
    return min(first, read(), read()) if limit and first > limit else first


def count(run):
    try:
        return instructions(run)[0]
    except RuntimeError as error:
        # Code that calls nothing may write so far below the stack that Valgrind ends the program.
        if "stack overflow" in str(error):
            return None
        raise


def measure(job):
    quench, language, name, mode, wanted = job
    run = command(quench, language, name, mode)
    full, none, short = (["1", LUA[name]], ["0", LUA[name]], ["1", str(SHORT.get(name))]) if language == "lua" else (["1"], ["0"], ["1"])
    how = {"memory": lambda: peak([*run, *full], None if isinstance(wanted["memory"], float) else wanted["memory"][1]), "start": lambda: count([*run, *none]), "work": lambda: count([*run, *short])}
    return {what: how[what]() for what in wanted}


def met(boards):
    """What the boards say is met: for each goal by how many times it may be missed until it is open."""
    room = {}
    for path in boards:
        with path.open() as file:
            for row in csv.DictReader(file, delimiter="\t"):
                ratio = {what: float(row[what + "_x" if what + "_x" in row else what]) for what in ("speed", "memory", "startup")}
                language = "lua" if "speed_x" in row else "js"
                shares = performance_shares(language, row["mode"])
                far = {"memory": shares["rss"] / ratio["memory"], "start": shares["startup"] / ratio["startup"], "work": ratio["speed"] * shares["runtime"]}
                goals = {what: x for what, x in far.items() if x >= 1 and (what, row["program"]) != ("work", "havlak")}
                # All finished programs start with the same code: for that alone none is built.
                if row["mode"] != "aot" or len(goals) > 1:
                    room[language, row["program"], row["mode"]] = goals
    return room


def unordered(now, written):
    """Who is worse than the mode before it, as counted now or else as written down: {(mode, what): [program and by how much]}."""
    worse = {}
    for (language, name, mode), values in now.items():
        mode_before = language, name, dict(zip(MODES[1:], MODES)).get(mode)
        before = {**{what: pair[0] for what, pair in written.get(mode_before, {}).items()}, **now.get(mode_before, {})}
        for what in values.keys() & before.keys():
            if values[what] and before[what]:
                found = worse.setdefault((mode, what), [])
                if values[what] > before[what] * ROOM[what]:
                    found.append(f"{language} {name} {values[what] / before[what]:.2f}")
    return worse


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--quench", default=root / "target/quench", type=Path)
    options.add_argument("--write", nargs="+", type=Path, metavar="BOARD.tsv")
    options.add_argument("--built", type=int, choices=(0, 1), help="1: only the finished Lua programs, which the tests have built; 0: all others but the slow ones")
    options = options.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    subprocess.run(["cc", "-O1", "-o", OUT / "peak", root / "benches/peak.c"], check=True)
    table, orders = {}, {}
    if options.write:
        room = met(options.write)
    else:
        for line in TABLE.read_text().splitlines():
            language, name, mode, *goals = line.split()
            if language == "order":
                orders[name, mode.split("=")[0]] = int(mode.split("=")[1])
                continue
            table[language, name, mode] = {what: [int(x) for x in pair.split("/")] for what, pair in (word.split("=") for word in goals)}
    built = lambda row: int(row[0] == "lua" and row[2] == "aot")
    rows = {row: goals for row, goals in (room if options.write else table).items() if options.built is None or (options.built == built(row) and row not in SLOW)}
    jobs = [(None if options.built else options.quench, *row, goals) for row, goals in rows.items()]
    with ThreadPoolExecutor(4) as pool:
        now = dict(zip((job[1:4] for job in jobs), pool.map(measure, jobs)))
    if options.write:
        lines = []
        for row, values in sorted(now.items()):
            words = [f"{what}={value}/{int(value * max(room[row][what], ROOM[what]))}" for what, value in values.items() if value]
            lines.append(" ".join([*row, *words]) + "\n")
        lines += [f"order {mode} {what}={len(found)}\n" for (mode, what), found in sorted(unordered(now, {}).items())]
        TABLE.write_text("".join(lines))
        return
    lost, silent = [], []
    for row, values in now.items():
        for what, value in values.items():
            before, limit = table[row][what]
            if value is None:
                silent.append(" ".join([*row, what]))
            elif value > limit:
                lost.append(f"{' '.join(row)}: {what} {value}, {value / before:.2f} times the {before} written down; above {limit} the goal is lost")
    for (mode, what), found in sorted(unordered(now, table).items()):
        if found:
            print(f"order: {mode} is worse than {MODES[MODES.index(mode) - 1]} in {what}: {', '.join(sorted(found))}")
        if len(found) > orders[mode, what]:
            lost.append(f"order {mode} {what}: {len(found)} programs break it, {orders[mode, what]} did")
    goals = sum(map(len, now.values()))
    print(f"{goals - len(lost) - len(silent)} of {goals} goals kept" + (f"; Valgrind could not count {', '.join(silent)}" if silent else ""))
    if lost:
        sys.exit("\n".join(lost))


if __name__ == "__main__":
    main()
