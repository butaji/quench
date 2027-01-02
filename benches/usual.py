#!/usr/bin/env python3
"""Writes qc/quench/usual.txt: the functions of quench, those first that the most programs run. qx lays them out in this order, so a run reads few pages.

benches/usual.py [--seed N] [--check]

The programs are made by chance from what Lua and JS have (programs.py, tests/odd.py), with an empty one, one that prints and the tests; each runs with and without machine code. --check writes nothing
and says how many pages of code programs of another seed touch. Linux x86-64 with Callgrind; takes some 60 seconds. What the file says changes no result of any
program, and a file that is old only costs pages."""
import argparse
import bisect
import collections
import re
import struct
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from programs import program

sys.path.append(str(Path(__file__).resolve().parent.parent / "tests"))
import odd

ROOT = Path(__file__).resolve().parent.parent
FILE = ROOT / "qc/quench/usual.txt"
EVENT = struct.Struct("<5Q")
NAME, PLACED = 10, 12
LEAST = 2      # so many runs have to need it
ENDS = {"lua": "do return end ", "js": "throw 0;"}   # in front of a text: then it is only read


def functions(trace):
    """The names of all functions by their number, and where the code of each lies: start, bytes, number."""
    data, at, names, places = trace.read_bytes(), 0, {}, []
    while at < len(data):
        event, number, first, second, _ = EVENT.unpack_from(data, at)
        at += EVENT.size
        if event == NAME:
            names[number] = data[at:at + first].decode()
        elif event == PLACED:
            places.append((first, second, number))
        at += first if event in (5, NAME) else 0
    first = {}
    for number in sorted(names):
        first.setdefault(names[number], number)
    return {number: f"{name} {number - first[name]}" for number, name in names.items()}, sorted(places)


def placed_addresses(run, starts, places):
    """Yield executed addresses that fall inside placed code blocks.

    Gaps between blocks are not code. Keep unnamed blocks because --check
    measures all executed pages, while generation filters to named blocks.
    """
    for at in run:
        i = bisect.bisect_right(starts, at) - 1
        if i < 0:
            continue
        start, size, number = places[i]
        if at < start + size:
            yield at, number


def executed(command, out):
    """How often it ran each instruction, by its address. Code that writes far below the stack can end Valgrind: then those until there."""
    subprocess.run(["valgrind", "--tool=callgrind", "--dump-instr=yes", f"--callgrind-out-file={out}", *command], capture_output=True)
    last, found, called = 0, collections.Counter(), False
    for line in out.open():
        if place := re.match(r"(0x[0-9a-f]+|[+-]\d+|\*) ", line):
            word = place[1]
            last = int(word, 16) if word[0] == "0" else last + (0 if word == "*" else int(word))
            found[last] += 0 if called else int(line.split()[-1])   # behind `calls=` stands what the callee took
        called = line.startswith("calls=")
    return found


def soon_over(quench, file):
    """Callgrind takes some fifty times as long."""
    try:
        return subprocess.run([quench, "--no-jit", file], capture_output=True, timeout=0.04) is not None
    except subprocess.TimeoutExpired:
        return False


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--seed", type=int, default=1)
    options.add_argument("--check", action="store_true")
    options = options.parse_args()
    with tempfile.TemporaryDirectory() as place:
        place = Path(place)
        quench = place / "quench"
        subprocess.run([ROOT / "target/qx", "--blocks", place / "trace", "quench/linux.qc", quench], cwd=ROOT, check=True)
        names, places = functions(place / "trace")
        starts = [start for start, _, _ in places]
        texts = {"lua": [program(number, options.seed) for number in range(24)] + ["-- nothing\n", "print(1)"],
                 "js": ["\n".join(odd.text(odd.Maker(100 * options.seed + number).program())) for number in range(24)] + ["// nothing\n", "print(1)"]}
        for language in texts:
            # What few programs by chance do, methods above all, the tests do.
            texts[language] += [file.read_text() for file in sorted((ROOT / "tests").glob("*." + language)) if soon_over(quench, file)]
            for number, text in enumerate(texts[language]):
                (place / f"{number}.{language}").write_text(text)
                (place / f"read-{number}.{language}").write_text(ENDS[language] + text)
        runs = [(f"{number}.{language}", mode) for language in texts for number in range(len(texts[language])) for mode in (0, 1)]

        def run(job):
            name, mode = job
            return executed([quench, *["--no-jit"][:mode], place / name, "300" if mode else "3000"], place / f"{name}.{mode}")
        with ThreadPoolExecutor(4) as pool:
            found = list(pool.map(run, runs))
            read = [] if options.check else list(pool.map(run, [(f"read-{name}", 1) for name, mode in runs if mode]))
    if options.check:
        for language in texts:
            for mode in (0, 1):
                pages = [len({at >> 12 for at, _ in placed_addresses(run, starts, places)}) for run, job in zip(found, runs) if job[1] == mode and job[0].endswith("." + language)]
                print(f"{language} {'no-jit' if mode else 'default'}: {sum(pages) / len(pages):.0f} pages of code on average, {pages[-1]} to print")
        return
    count, by = collections.Counter(), collections.defaultdict(set)
    for run, job in zip(found, runs):
        for number in {number for _, number in placed_addresses(run, starts, places) if number in names}:
            count[number] += 1
            by[number].add(job[0].split(".")[1])
    # What a text of JavaScript needs until it is read goes back to the system before it runs, so what works more in a run than in reading lies apart from that.
    late = collections.Counter()
    for run, only in zip([run for run, job in zip(found, runs) if job[1]], read):
        whole, before = collections.Counter(), collections.Counter()
        for counts, sums in (run, whole), (only, before):
            for at, number in placed_addresses(counts, starts, places):
                sums[number] += counts[at]
        for number in whole:
            late[number] += 1 if whole[number] > 2 * before[number] else -1
    # Lua has a part of its own in front, then comes what both run, then what JavaScript has (qx/reach.qc): in each part what the most need lies towards what both
    # run, so that either language has one piece. The steps of the interpreter stand at the outer ends: what starts and reads programs is needed first, and all of it.
    # Each program needs a few steps that no other one here did, so those that none of these took stand there as well, behind the rest.
    steps = {language: [number for number in names if names[number].startswith("STEPS ") and by[number] == {language}] for language in texts}
    for number in names:
        if names[number].startswith("STEPS ") and number not in count:
            count[number] = LEAST
            by[number].add("js" if number >= min(steps["js"]) else "lua")
    def rank(item):
        number, runs = item
        steps, side = names[number].startswith("STEPS "), -1 if by[number] == {"lua"} else len(by[number]) % 2
        return side * (1 + steps), side > 0 and late[number] > 0, runs if side < 0 else -runs, number
    FILE.write_text("".join(f"{names[number]}\n" for number, runs in sorted(count.items(), key=rank) if runs >= LEAST))


if __name__ == "__main__":
    main()
