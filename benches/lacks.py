#!/usr/bin/env python3
"""What the open questions of a program lack: each branch that mix could not decide names the fact. Refuses a question that names none.

benches/lacks.py TRACE|PROGRAM ...     a file of --blocks, or a program in Lua or JS that `quench aot` builds first
"""
import struct
import subprocess
import sys
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory

EVENT = struct.Struct("<3QqQ")
FIRST_OWN = 18432   # the first function; what is below is an operation
NONE = 65535        # no operation made the value: then it has one of these, as at fresh-register in qc/mix/mix.qc
WHY = ("", "memory", "another form", "test of a form", "ways met", "system", "loop", "call", "caller", "kept word")
LOADS = {16: "byte", 17: "two bytes", 18: "four bytes", 19: "word", 39: "value", 64: "element", 65: "word"}


def lacks(trace, names=()):
    """What each question lacks, and who ended that fact. NAMES: of the functions, where the trace is one of a program, which doesn't tell them."""
    data, at, names = trace.read_bytes(), 0, dict(names)
    while at < len(data):
        event, op, a, b, ender = EVENT.unpack_from(data, at)
        at += EVENT.size + (a if event in (5, 10) else 0)
        if event == 10:
            names[op] = data[at - a:at].decode()
        if event != 11:
            continue
        if op == NONE and not 0 < b < len(WHY):
            sys.exit(f"{trace}: an open question names no missing fact")
        who = names.get(ender, f"function {ender}") if ender >= FIRST_OWN else "a write" if ender else ""
        yield (WHY[b] if op == NONE else f"{LOADS[op]} " + (f"at {b} of kind {a}" if b < 1 << 32 else "of a room") if op in LOADS else f"operation {op}"), who


if __name__ == "__main__":
    with TemporaryDirectory() as room:
        for name in map(Path, sys.argv[1:]):
            trace = name
            if name.suffix in (".lua", ".js"):
                trace = Path(room, "trace")
                subprocess.run([Path(__file__).parents[1] / "target/quench", "--blocks", trace, "aot", name, Path(room, "program")], check=True)
            facts, enders = zip(*lacks(trace))
            asked, ended = Counter(facts), Counter(who for who in enders if who)
            print(f"{name.name}: {sum(asked.values())} open questions lack " + ", ".join(f"{why} {n}" for why, n in asked.most_common(12))
                  + f"; {sum(ended.values())} facts were there, ended by " + ", ".join(f"{who} {n}" for who, n in ended.most_common(12)))
