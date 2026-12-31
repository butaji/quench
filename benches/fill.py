#!/usr/bin/env python3
"""Puts measured numbers into the pages of benches/lua: those of the program from the output of bench/awfy/board.py, those of its primitives from
benches/numbers. The current no-jit reference is Lua 5.5 plus LuaJIT with JIT off. Only the part between the two marks of a page is written.

python3 bench/awfy/board.py ... > board; benches/fill.py SYSTEM board
"""
import csv
import re
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
system, board = sys.argv[1:]
RIVALS = {"no-jit": "Lua 5.5, LuaJIT without JIT", "default": "LuaJIT", "aot": "C++ -O3"}
ROW = re.compile(r"(no-jit|default|aot) +(\S+) +(\S+) / +(\S+) +(\S+) ([+-]) +(\S+) / +(\S+) +(\S+) ([+-]) +(\S+) / +(\S+) +(\S+) ([+-])$")
programs = {}
for line in Path(board).read_text().splitlines():
    if found := ROW.match(line):
        mode, program, *rest = found.groups()
        programs.setdefault(program, {})[mode] = rest
with open(here / "numbers" / f"{system}.tsv") as file:
    primitives = {row["name"].split(".")[0]: row for row in csv.DictReader(file, delimiter="\t") if row["name"].endswith(".lua")}

met = 0
for program, modes in programs.items():
    page = here / "lua" / f"{program}.md"
    text = page.read_text()
    lines = [f"System: {system}. A goal that is met has a +.", "",
             "| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal 0.75x |", "| --- | --- | --- | --- | --- | --- | --- |"]
    for mode in RIVALS:
        if mode in modes:
            _, _, start, s, run, other, speed, r, size, theirs, share, m = modes[mode]
            met += (s + r + m).count("+")
            lines.append(f"| {mode} | {RIVALS[mode]} | {run} / {other} | {speed} {r} | {start} {s} | {size} / {theirs} | {share} {m} |")
    named = [n for n in dict.fromkeys(re.findall(r"`([a-z-]+)`", text.split("## Numbers")[0])) if n in primitives]
    lines += ["", "| Primitive, ns per step | C | aot | default | no-jit | LuaJIT | aot / C |", "| --- | --- | --- | --- | --- | --- | --- |"]
    for name in named:
        p = primitives[name]
        lines.append(f"| `{name}` | {p['C']} | {p['aot']} | {p['default']} | {p['no-jit']} | {p['rival']} | {float(p['aot']) / float(p['C']):.1f} |")
    page.write_text(re.sub(r"(<!-- numbers -->\n).*?(<!-- end -->)", lambda k: k[1] + "\n".join(lines) + "\n" + k[2], text, flags=re.S))
print(f"{met} goals met in {len(programs)} programs")
