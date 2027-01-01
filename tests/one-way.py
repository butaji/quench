"""All that runs or compiles a program goes through what qx mixed from the interpreter for each kind of row (ROW-READERS) and each step (STEPS).
What they were mixed from is then asked by nobody: whoever goes around them makes it reached, and a reached function has code in quench."""
import struct
import sys

EVENT = struct.Struct("<5Q")
DEFINITION = {"run-row", "run-step", "run-part", "row-read", "go-on-with", "lua-step"}
MIXED = {"ROW-READERS", "STEPS"}

data, at, names, coded = open(sys.argv[1], "rb").read(), 0, {}, set()
while at < len(data):
    event, number, size, _, _ = EVENT.unpack_from(data, at)
    at += EVENT.size
    if event == 10:
        names[number] = data[at:at + size].decode()
    elif event == 5:
        coded.add(number)
    at += size if event in (5, 10) else 0
missing = (DEFINITION | MIXED) - set(names.values())
around = DEFINITION & {names.get(n) for n in coded}
if missing or around:
    sys.exit(f"one way: not found {sorted(missing)}, reached beside the mixed ones {sorted(around)}")
