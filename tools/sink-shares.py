#!/usr/bin/env python3
"""Sink shares: each bench's callgrind self cost (Ir) bucketed into the runtime's cost families, so a
plan ranks its work by measured share. Usage: sink-shares.py QUENCH PROGRAM... [--mode --no-jit]."""
import argparse, os, sys, tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "tools", "lib"))
import callgrind
import census




def shares(argv):
    with tempfile.NamedTemporaryFile(suffix=".cg") as out:
        total = callgrind.profile(argv, cg_out=out.name, aslr_off=False).ir
        table = callgrind.function_table(callgrind.annotate(out.name))
    buckets = {name: 0 for name in census.names("families")} | {census.OTHER: 0}
    for name, ir in table.items():
        family = census.family_of("families", name)
        buckets[family] += ir
    return total, buckets


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("quench")
    ap.add_argument("programs", nargs="+")
    ap.add_argument("--mode", default="--no-jit")
    a = ap.parse_args()
    names = census.names("families") + [census.OTHER]
    print("| bench | Ir | " + " | ".join(names) + " |")
    print("|---|---:|" + "---:|" * len(names))
    for program in a.programs:
        total, buckets = shares([a.quench, a.mode, program])
        cells = " | ".join(f"{100 * buckets[n] / max(total, 1):.0f}%" for n in names)
        print(f"| {os.path.basename(program)} | {total:,} | {cells} |")


if __name__ == "__main__":
    sys.exit(main())
