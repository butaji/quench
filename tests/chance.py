#!/usr/bin/env python3
"""Refuses a quench in which mix does more or less for a program because something lies elsewhere.

tests/chance.py HOST: one that has a function more, which nobody calls, and sources with longer paths must take mix the same work.
"""
import struct
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from shutil import copytree
from tempfile import TemporaryDirectory

root = Path(__file__).resolve().parents[1]
WALKED = {2, 3, 4}     # the records that count rows; the others say bytes, and a jump to another place may be longer
SOURCES = "board-search.lua", "digit-shifts.js", "constraint-choice.lua"


def work(quench, source, room, name):
    place = Path(room, name + source.suffix)
    place.write_bytes(source.read_bytes())
    costs = Path(room, name + ".trace")
    subprocess.run([quench, "--costs", costs, "aot", place, Path(room, name)], check=True)
    words = costs.read_bytes()
    return [record[2:] for record in struct.iter_unpack("<5q", words[:len(words) // 40 * 40]) if record[0] in WALKED]


with TemporaryDirectory() as room, ThreadPoolExecutor(4) as pool:
    copytree(root / "qc", Path(room, "qc"))
    with open(Path(room, "qc/lua/facts.qc"), "a") as file:
        file.write("(def (nobody-calls-this k) (+ k 1))\n")
    other, quench = Path(room, "quench"), root / "target/quench"
    subprocess.run([root / "target/qx", f"quench/{sys.argv[1]}.qc", other], check=True, cwd=room)
    other.chmod(0o755)
    for name in SOURCES:
        source = root / "benches/primitives" / name
        runs = [(other, "a")] + [(quench, "a" * n) for n in (1, 17, 33, 49, 65, 81, 97, 113)]
        found = list(pool.map(lambda run: work(run[0], source, room, f"{'q' if run[0] == quench else 'o'}{run[1]}{name.split('.')[0]}"), runs))
        for run, one in zip(runs, found):
            if one != found[1]:
                sys.exit(f"{name}: mix works otherwise with {'a path of other length' if run[0] == quench else 'an unused function more'}")
print(f"Mix takes the same work for {len(SOURCES)} programs wherever things lie")
