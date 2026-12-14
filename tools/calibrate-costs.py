#!/usr/bin/env python3
"""Recalibrate crates/quench-rows/src/cost_table.txt from callgrind outputs (exact Ir).

Each kind below is measured by one micro program run under callgrind at two sizes, LO and HI
(the same program, so start-up and per-run costs cancel):

    Ir per unit = (Ir(HI) - Ir(LO)) / (units per n x (HI - LO)) - deductions

A unit is one bytecode (per-bytecode kinds), one lane-body entry (BodyEntry). Every run is
named `KIND@N=PATH`, the callgrind output of that kind's program at size N.

usage: calibrate-costs.py [--table PATH] [--plan] [--dry-run] [KIND@N=PATH ...]
  --plan     print the command lines to run (this script runs nothing), then exit
  --dry-run  print the new values without rewriting the table

A kind whose program, unit count or run is missing keeps its current value and is reported.
The table's seeds stay in its header comment: they record where the numbers started.
Speculation kinds, RegionEntry, CompilePerIr and PlanPerIr have no micro program wired here yet;
CompileWallShare is a per-mille share, not Ir, and is never rewritten. The per-depth promotion kinds
(CompilePerOpStencil, CompilePerOpFull: a compile's Ir per op; BytesPerOpStencil, BytesPerOpFull: resident
bytes per op) have no micro program either: their seeds derive from ir_per_bytecode, PlanPerIr,
CompilePerIr and the lane body's code bytes per instruction (cost_table.txt's header).
"""
import argparse
import os
import re
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TABLE = os.path.join(ROOT, "crates", "quench-rows", "src", "cost_table.txt")
QUENCH = "target/experiment/quench"

LO, HI = 2, 6  # the sizes each program runs at under callgrind (tier-ir.sh's pair)

# Micro programs (quench-bench/primitives). Each count is filled from the program's own trace:
# QUENCH_TRACE=bytecode=lanes gives the records one loop iteration runs (the bytecode count).
P1 = "quench-bench/primitives/p1_int_loop.js"
P14 = "quench-bench/primitives/p14_closure_call.js"
P1_LOOPS_PER_N = 1_000_000  # p1_int_loop.js: runIter(n) runs this many loop iterations
P1_BYTECODES_PER_LOOP = None  # fill: bytecodes one p1 loop iteration runs
P14_ENTRIES_PER_N = None  # fill: lane-body entries p14_closure_call.js makes per n
P14_BYTECODES_PER_ENTRY = None  # fill: bytecodes of the body one entry runs (deducted at BasePerBytecode)

SYNC = {"QUENCH_DEV": "sync-compile"}  # exact counts: synchronous codegen (tier-ir.sh)


def product(*factors):
    """The product of the factors, or None when one is still unknown."""
    if any(f is None for f in factors):
        return None
    result = 1
    for f in factors:
        result *= f
    return result


class Micro:
    """One kind's measurement: program, quench mode and env, units per n, and deductions."""

    def __init__(self, program, flags, env, units_per_n, deduct=()):
        self.program = program
        self.flags = flags
        self.env = env
        self.units_per_n = units_per_n  # kind-units one n adds, None until the trace is known
        self.deduct = deduct  # (kind, units of that kind per unit of this kind)


MICROS = {
    "InterpPerBytecode": Micro(P1, ["--no-jit"], SYNC, product(P1_LOOPS_PER_N, P1_BYTECODES_PER_LOOP)),
    "BasePerBytecode": Micro(P1, ["--b-jit"], SYNC, product(P1_LOOPS_PER_N, P1_BYTECODES_PER_LOOP)),
    "AheadPerBytecode": Micro(P1, ["--u-jit"], SYNC, product(P1_LOOPS_PER_N, P1_BYTECODES_PER_LOOP)),
    # A u-jit body compiled without the mid-end: the wasm root-only mode (wasm_jit_modes.rs). Confirm the
    # root selection before trusting this row.
    "QuickPerBytecode": Micro(P1, ["--u-jit"], dict(SYNC, QUENCH_DEV="wasm-root-only"),
                              product(P1_LOOPS_PER_N, P1_BYTECODES_PER_LOOP)),
    "BodyEntry": Micro(P14, ["--b-jit"], SYNC, P14_ENTRIES_PER_N,
                       deduct=(("BasePerBytecode", P14_BYTECODES_PER_ENTRY),)),
}
# Kinds with no micro program wired yet: RegionEntry, CompilePerIr, PlanPerIr, GuardRead, ProbeRead,
# ExitReplay (speculation's costs need a guard/exit micro), and CompileWallShare (not Ir).


def callgrind_ir(path):
    """The Ir total of a callgrind output: the last `totals:` (or `summary:`) line, Ir's column."""
    events, total = None, None
    with open(path, encoding="utf-8", errors="replace") as out:
        for line in out:
            if line.startswith("events:"):
                events = line.split()[1:]
            elif line.startswith(("totals:", "summary:")):
                total = line.split()[1:]
    if events is None or total is None or "Ir" not in events:
        raise ValueError(f"{path}: not a callgrind output with Ir")
    return int(total[events.index("Ir")])


def parse_runs(args):
    """`KIND@N=PATH` arguments to {(kind, n): ir}."""
    runs = {}
    for arg in args:
        label, _, path = arg.partition("=")
        kind, _, n = label.partition("@")
        if not (kind and n.isdigit() and path):
            sys.exit(f"bad run '{arg}': expected KIND@N=PATH")
        runs[(kind, int(n))] = callgrind_ir(path)
    return runs


def plan(out=sys.stdout):
    """The command lines that produce each run, for the user to execute."""
    for kind, micro in MICROS.items():
        env = " ".join(f"{k}={v}" for k, v in micro.env.items())
        for n in (LO, HI):
            cmd = f"{env} setarch -R valgrind --tool=callgrind --smc-check=all " \
                  f"--callgrind-out-file={kind}.{n}.cg {QUENCH} {' '.join(micro.flags)} {micro.program} {n}"
            print(f"{kind}@{n}=... # {cmd.strip()}", file=out)


def read_table(path):
    """The table's current values by kind."""
    values = {}
    with open(path, encoding="utf-8") as table:
        for line in table:
            match = re.match(r"^([A-Za-z]+)\s+(\d+)\s*$", line)
            if match:
                values[match.group(1)] = int(match.group(2))
    return values


def value_of(kind, micro, runs, current):
    """The new Ir of `kind`, or a string saying why it is not measured."""
    if micro.units_per_n is None:
        return "units per n unknown (fill the trace count at the top of this script)"
    lo, hi = runs.get((kind, LO)), runs.get((kind, HI))
    if lo is None or hi is None:
        return f"missing {kind}@{LO} or {kind}@{HI}"
    delta_units = micro.units_per_n * (HI - LO)
    value = (hi - lo) / delta_units
    for other, per_unit in micro.deduct:
        if per_unit is None:
            return f"deduction {other} per unit unknown"
        value -= current[other] * per_unit
    return round(value)


def calibrate(runs, current):
    """{kind: new value} for the kinds measured, and {kind: reason} for the rest."""
    values, skipped = {}, {}
    for kind, micro in MICROS.items():
        result = value_of(kind, micro, runs, current)
        if isinstance(result, str):
            skipped[kind] = result
        elif result < 0:
            skipped[kind] = f"measured {result} is negative; the run is not comparable"
        else:
            values[kind] = result
    return values, skipped


def rewrite(path, values):
    """The table with each measured kind's value replaced; comments and other rows unchanged."""
    with open(path, encoding="utf-8") as table:
        lines = table.readlines()
    out = []
    for line in lines:
        match = re.match(r"^([A-Za-z]+)(\s+)(\d+)(\s*)$", line)
        if match and match.group(1) in values:
            line = f"{match.group(1)}{match.group(2)}{values[match.group(1)]}{match.group(4)}\n"
        out.append(line)
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as table:
        table.writelines(out)
    os.replace(tmp, path)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("runs", nargs="*", help="KIND@N=PATH callgrind outputs")
    ap.add_argument("--table", default=TABLE)
    ap.add_argument("--plan", action="store_true")
    ap.add_argument("--dry-run", action="store_true")
    a = ap.parse_args()
    if a.plan:
        plan()
        return 0
    current = read_table(a.table)
    values, skipped = calibrate(parse_runs(a.runs), current)
    for kind, reason in skipped.items():
        print(f"keep {kind} = {current[kind]}: {reason}", file=sys.stderr)
    for kind, value in values.items():
        print(f"{kind} {current[kind]} -> {value}")
    if values and not a.dry_run:
        rewrite(a.table, values)
    return 0


if __name__ == "__main__":
    sys.exit(main())
