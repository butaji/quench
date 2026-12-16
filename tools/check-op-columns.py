#!/usr/bin/env python3
"""Count copies of generated opcode columns and the SIMD kernel table in an unstripped Linux ELF.

An inlined const array leaves anonymous copies that nm cannot count. Use the
named static's bytes as the key, including when inspecting an older binary
built from the same opcode catalog. Only the current binary is gated.
"""

import argparse
import csv
import re
import subprocess
import sys
from pathlib import Path


def rodata(binary):
    listing = subprocess.check_output(["readelf", "-SW", binary], text=True)
    for line in listing.splitlines():
        if re.search(r"\s\.rodata\s+PROGBITS\s", line):
            fields = line.split("PROGBITS")[1].split()
            address, offset, size = (int(x, 16) for x in fields[:3])
            with binary.open("rb") as image:
                image.seek(offset)
                return address, image.read(size)
    raise SystemExit(f"{binary} has no .rodata")


def columns(binary, base, data):
    listing = subprocess.check_output(["nm", "-SC", binary], text=True)
    for line in listing.splitlines():
        fields = line.split(maxsplit=3)
        if len(fields) != 4 or fields[2] not in ("r", "R"):
            continue
        match = re.search(r"quench_runtime::bytecode::opcode_rows::Op>?::(\w+)::COLUMN$", fields[3])
        if match or fields[3].endswith("::wasm_simd_rules::SIMD_KERNELS"):
            start = int(fields[0], 16) - base
            end = start + int(fields[1], 16)
            if not 0 <= start < end <= len(data):
                raise SystemExit(f"{fields[3]} outside .rodata")
            yield match[1] if match else "SIMD_KERNELS", data[start:end]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--before", type=Path)
    args = parser.parse_args()
    base, data = rodata(args.binary)
    before = rodata(args.before)[1] if args.before else None
    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(["binary", "column", "bytes", "copies", "before_copies"])
    seen = set()
    valid = True
    for name, key in sorted(columns(args.binary, base, data)):
        copies = data.count(key)
        previous = before.count(key) if before is not None else ""
        writer.writerow([args.binary.name, name, len(key), copies, previous])
        valid &= copies == 1 and name not in seen
        seen.add(name)
    if "traits" not in seen:
        raise SystemExit("Missing Op::traits::COLUMN. Check the build and symbol table.")
    return 0 if valid else 1


if __name__ == "__main__":
    sys.exit(main())
