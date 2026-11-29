#!/usr/bin/env python3
"""Per-row stencil size gate, shrink-only (TOD-2492, Nov 29).

Every b-jit stencil row (number, heap, typed element, IC, call, wasm, regexp, fixed) is checked against
tools/stencil-rows.baseline: a row whose hot path (the bytes the row runs before its first cold block)
or whose whole code grew is a FAIL, whatever the benchmark Ir says, since most rows (typed array stores,
for one) never run in the Ir gate's fixtures. A row that shrank passes and is reported; --update writes
the new sizes into the baseline (run it after a merge that shrank rows). A row new to the library or gone
from it is reported, not failed.

Usage: tools/stencil-size-gate.py [OUT_DIR] [--update]
OUT_DIR is the quench-stencils build output holding stencils_BASELINE_{index,names}.bin; by default the
newest one under target/*/build/.
"""
import glob
import os
import struct
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BASELINE = os.path.join(REPO, "tools", "stencil-rows.baseline")
# The table index (build.rs): per row 7 u32, name offset, name length, code start, code length, hot length,
# reloc start / 8, reloc count.
ENTRY = struct.Struct("<7I")


def table(out):
    index = open(os.path.join(out, "stencils_BASELINE_index.bin"), "rb").read()
    names = open(os.path.join(out, "stencils_BASELINE_names.bin"), "rb").read()
    rows = {}
    for at in range(0, len(index), ENTRY.size):
        name_at, name_len, _, code_len, hot_len, _, _ = ENTRY.unpack_from(index, at)
        rows[names[name_at:name_at + name_len].decode()] = (hot_len, code_len)
    return rows


def newest_out():
    found = glob.glob(os.path.join(REPO, "target", "*", "build", "quench-stencils-*", "out", "stencils_BASELINE_index.bin"))
    if not found:
        sys.exit("no stencil table under target/*/build/quench-stencils-*/out: build quench-stencils first")
    return os.path.dirname(max(found, key=os.path.getmtime))


def load_baseline():
    rows = {}
    for line in open(BASELINE):
        if line.startswith("#") or not line.strip():
            continue
        name, hot, code = line.split()
        rows[name] = (int(hot), int(code))
    return rows


def write_baseline(rows):
    with open(BASELINE, "w") as f:
        f.write("# Per-row stencil sizes, shrink-only (tools/stencil-size-gate.py): row, hot bytes, code bytes.\n")
        for name in sorted(rows):
            f.write("%s %d %d\n" % (name, *rows[name]))


def main():
    args = [a for a in sys.argv[1:] if a != "--update"]
    out = args[0] if args else newest_out()
    now = table(out)
    if not now:
        print("FAIL stencil sizes: %s holds an empty table (a QUENCH_NO_STENCILS build?)" % out)
        return 1
    if "--update" in sys.argv[1:] or not os.path.exists(BASELINE):
        write_baseline(now)
        print("PASS stencil sizes: baseline written, %d rows (%s)" % (len(now), out))
        return 0
    base = load_baseline()
    grew = [(n, base[n], now[n]) for n in sorted(now) if n in base and (now[n][0] > base[n][0] or now[n][1] > base[n][1])]
    shrank = [n for n in now if n in base and now[n] != base[n] and n not in {g[0] for g in grew}]
    added = [n for n in now if n not in base]
    gone = [n for n in base if n not in now]
    for name, (bh, bc), (nh, nc) in grew[:40]:
        print("  grew %s: hot %d -> %d, code %d -> %d" % (name, bh, nh, bc, nc))
    summary = "%d rows: %d grew, %d shrank, %d new, %d gone (hot bytes %+d over the changed rows)" % (
        len(now), len(grew), len(shrank), len(added), len(gone),
        sum(now[n][0] - base[n][0] for n in now if n in base))
    if grew:
        print("FAIL stencil sizes: " + summary)
        return 1
    print("PASS stencil sizes: " + summary)
    return 0


if __name__ == "__main__":
    sys.exit(main())
