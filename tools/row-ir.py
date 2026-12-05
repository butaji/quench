#!/usr/bin/env python3
"""Per-row Ir attribution for the b-jit tier.

Joins a callgrind profile taken with --dump-instr=yes (per-instruction Ir) with the row tables a
`QUENCH_TRACE=jit-dump=DIR` run writes (`code-NNN.rows`, one line per body row: hot code range,
function, frame, bytecode pc, row label), using the dump's `QUENCH_JS_JIT_DUMP code-NNN ... address=0x..`
lines on stderr for each code block's base address. Every instruction whose address falls in a
row's hot range is charged to that (function, frame, pc, label); instructions inside a dumped code
block but outside every row range (cold parts, exit stubs, thunk) are charged to that block as
unmapped; everything else is runtime (helpers, handlers, the interpreter).

Usage:
  tools/row-ir.py --callgrind CG.out --stderr RUN.err --dump DIR [--top 15] [--nojit TSV]

--nojit TSV (optional) gives the no-jit Ir per (function, pc) as lines `function pc ir`; the table
then also shows b-jit minus no-jit per pc, sorted by that difference. No-jit per-pc Ir is not
produced by this tool: it needs per-record execution counts from the lane dispatch (see the commit
message). Without --nojit the table is b-jit only.
"""
import argparse
import bisect
import collections
import os
import re

DUMP_RE = re.compile(r"QUENCH_JS_JIT_DUMP (code-\d+) (\S+) .*address=(0x[0-9a-fA-F]+) bytes=(\d+)")
POS_RE = re.compile(r"^(0x[0-9a-fA-F]+|[+-]\d+|\*|\d+)$")


def decode_pos(token, last):
    if token == "*":
        return last
    if token.startswith("0x"):
        return int(token, 16)
    if token[0] in "+-":
        return last + int(token)
    return int(token)


def parse_callgrind(path):
    """Ir per instruction address. Cost lines are `instr line cost` (positions instr line); the cost
    line after a `calls=` line is the call's inclusive cost, which the callee's own lines already carry, so it is skipped."""
    ir = collections.Counter()
    last_instr = 0
    last_line = 0
    skip_next = False
    with open(path, errors="replace") as handle:
        for raw in handle:
            if raw.startswith("calls="):
                skip_next = True
                continue
            tokens = raw.split()
            if len(tokens) < 3 or not POS_RE.match(tokens[0]):
                continue
            instr = decode_pos(tokens[0], last_instr)
            line = decode_pos(tokens[1], last_line)
            last_instr, last_line = instr, line
            if skip_next:
                skip_next = False
                continue
            ir[instr] += int(tokens[2])
    return ir


def load_dump(stderr_path, directory):
    """Row ranges of every dumped code block, sorted by absolute start address."""
    blocks = []
    with open(stderr_path, errors="replace") as handle:
        for line in handle:
            match = DUMP_RE.search(line)
            if not match:
                continue
            code, site, address, size = match.group(1), match.group(2), int(match.group(3), 16), int(match.group(4))
            rows_path = os.path.join(directory, code + ".rows")
            rows = []
            if os.path.exists(rows_path):
                with open(rows_path) as rows_file:
                    for row in rows_file:
                        start, end, function, frame, pc, label = row.rstrip("\n").split("\t")
                        rows.append((address + int(start), address + int(end), int(function), frame, int(pc), label))
            blocks.append((code, site, address, address + size, rows))
    return blocks


def attribute(ir, blocks):
    spans = sorted((r[0], r[1], r[2:]) for _, _, _, _, rows in blocks for r in rows)
    starts = [s for s, _, _ in spans]
    block_ranges = [(lo, hi, code) for code, _, lo, hi, _ in blocks]
    per_row = collections.Counter()
    per_kind = collections.Counter()
    unmapped = collections.Counter()
    runtime = 0
    for address, count in ir.items():
        at = bisect.bisect_right(starts, address) - 1
        if at >= 0 and spans[at][0] <= address < spans[at][1]:
            key = spans[at][2]
            per_row[tuple(key)] += count
            per_kind[key[-1]] += count
            continue
        for lo, hi, code in block_ranges:
            if lo <= address < hi:
                unmapped[code] += count
                break
        else:
            runtime += count
    return per_row, per_kind, unmapped, runtime


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--callgrind", required=True)
    parser.add_argument("--stderr", required=True)
    parser.add_argument("--dump", required=True)
    parser.add_argument("--top", type=int, default=15)
    parser.add_argument("--base", help="callgrind of a shorter run of the same program (n=2 under --callgrind n=6); subtracted per address")
    parser.add_argument("--runs", type=int, default=1, help="runs the subtracted profiles differ by (Ir/run = difference / runs)")
    parser.add_argument("--nojit")
    args = parser.parse_args()

    ir = parse_callgrind(args.callgrind)
    if args.base:
        for address, count in parse_callgrind(args.base).items():
            ir[address] -= count
        ir = collections.Counter({a: c // args.runs for a, c in ir.items() if c > 0})
    blocks = load_dump(args.stderr, args.dump)
    per_row, per_kind, unmapped, runtime = attribute(ir, blocks)
    total = sum(ir.values())
    mapped = sum(per_row.values())
    print(f"total Ir {total:,}  rows {mapped:,}  unmapped-code {sum(unmapped.values()):,}  runtime {runtime:,}")
    print("\nunmapped code by block (cold parts, stubs, thunk):")
    for code, count in unmapped.most_common():
        print(f"  {code}  {count:,}")

    by_pc = collections.Counter()
    for (function, frame, pc, label), count in per_row.items():
        by_pc[(function, frame, pc)] += count
    nojit = {}
    if args.nojit:
        with open(args.nojit) as handle:
            for line in handle:
                function, pc, value = line.split()
                nojit[(int(function), int(pc))] = int(value)
    # A row's first instruction runs once per entry of the row, so its Ir is the row's execution count (the pc's max over its rows).
    execs = collections.Counter()
    for _, _, _, _, rows in blocks:
        for start_addr, _, function, frame, pc, _ in rows:
            key = (function, frame, pc)
            execs[key] = max(execs[key], ir.get(start_addr, 0))
    print("\nb-jit Ir per (function, frame, pc), top rows" + (" minus no-jit" if nojit else "") + ":")
    rows = sorted(by_pc.items(), key=lambda kv: -(kv[1] - nojit.get((kv[0][0], kv[0][2]), 0)) if nojit else -kv[1])
    print(f"  {'function':>8} {'frame':>5} {'pc':>5} {'b-jit':>12} {'execs':>10}" + (f" {'no-jit':>12} {'diff':>12}" if nojit else ""))
    for (function, frame, pc), count in rows[: args.top]:
        base = f"  {function:>8} {frame:>5} {pc:>5} {count:>12,} {execs[(function, frame, pc)]:>10,}"
        if nojit:
            other = nojit.get((function, pc), 0)
            base += f" {other:>12,} {count - other:>12,}"
        print(base)

    # Per row kind: Ir, the row entries (sum of each row's first-instruction Ir), and Ir per entry.
    kind_execs = collections.Counter()
    for _, _, _, _, rows in blocks:
        for start_addr, _, _, _, _, label in rows:
            kind_execs[label] += ir.get(start_addr, 0)
    print("\nb-jit Ir per row kind (label):   Ir  entries  Ir/entry")
    for label, count in per_kind.most_common():
        entries = kind_execs[label]
        per = f"{count / entries:9.1f}" if entries else "        -"
        print(f"  {count:>12,} {entries:>12,} {per}  {label}")


if __name__ == "__main__":
    main()
