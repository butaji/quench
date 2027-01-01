#!/usr/bin/env python3
"""Puts measured numbers into the pages of a language: those of the program from a board, those of its primitives from benches/numbers. Only the part
between the two marks of a page is written.

python3 bench/awfy/board.py ... > board; benches/fill.py SYSTEM board [lua|js]
"""
import csv
import re
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
system, board, language = [*sys.argv[1:], "lua"][:3]
RIVALS, JIT, MEMORY = {
    "lua": ({"no-jit": "Lua 5.5.1, LuaJIT without JIT", "default": "Lua 5.5.1, LuaJIT", "aot": "C++ -O3"}, "LuaJIT", "0.75x"),
    "js": ({"no-jit": "QuickJS, Node and Bun without JIT", "default": "Node, Bun", "aot": "C++ -O3, Bun compiled ahead"}, "Bun", "0.25x, aot 0.75x"),
}[language]
ROW = re.compile(r"(no-jit|default|aot) +(\S+) +(\S+) / +(\S+) +(\S+) ([+-]) +(\S+) / +(\S+) +(\S+) ([+-]) +(\S+) / +(\S+) +(\S+) ([+-])$")
programs = {}
for line in Path(board).read_text().splitlines():
    if found := ROW.match(line):
        mode, program, *rest = found.groups()
        programs.setdefault(program, {})[mode] = rest
with open(here / "numbers" / f"{system}.tsv") as file:
    primitives = {row["name"].split(".")[0]: row for row in csv.DictReader(file, delimiter="\t") if row["name"].endswith("." + language)}

met = 0
for program, modes in programs.items():
    page = here / language / f"{program}.md"
    text = page.read_text()
    lines = [f"System: {system}. A goal that is met has a +.", "",
             f"| Mode | Against | Time, ms | Speed, goal 2.0x | Start, goal 0.75x | Memory, KB | goal {MEMORY} |", "| --- | --- | --- | --- | --- | --- | --- |"]
    for mode in RIVALS:
        if mode in modes:
            _, _, start, s, run, other, speed, r, size, theirs, share, m = modes[mode]
            met += (s + r + m).count("+")
            lines.append(f"| {mode} | {RIVALS[mode]} | {run} / {other} | {speed} {r} | {start} {s} | {size} / {theirs} | {share} {m} |")
    named = [n for n in dict.fromkeys(re.findall(r"`([a-z-]+)`", text.split("## Numbers")[0])) if n in primitives]
    lines += ["", f"| Primitive, ns per step | C | aot | default | no-jit | {JIT} | aot / C |", "| --- | --- | --- | --- | --- | --- | --- |"]
    for name in named:
        p = primitives[name]
        lines.append(f"| `{name}` | {p['C']} | {p['aot']} | {p['default']} | {p['no-jit']} | {p['rival']} | {float(p['aot']) / float(p['C']):.1f} |")
    page.write_text(re.sub(r"(<!-- numbers -->\n).*?(<!-- end -->)", lambda k: k[1] + "\n".join(lines) + "\n" + k[2], text, flags=re.S))
print(f"{met} goals met in {len(programs)} programs")
