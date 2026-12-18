#!/usr/bin/env python3
"""Callgrind measurements shared by the tools: a run's total Ir, Ir per iteration by differencing two runs,
and the self-cost function table of a profile. Also a small CLI for the shell tools:

    callgrind.py total FILE                   Ir total of a valgrind stderr file (`Collected : N`)
    callgrind.py per-iter [--miss] HI LO N    per-iteration Ir (or mispredicted branches, Bcm + Bim)
                                              from two stderr files of runs at HI and LO iterations
    callgrind.py self [-n N] FILE...          self Ir per function over raw dump files, top N (default 30)
    callgrind.py calls [-n N] FILE...         incoming call counts by callee from raw dump files
"""
import argparse
import collections
import os
import re
import subprocess
import sys
from collections import namedtuple

COLLECTED = re.compile(r"Collected\s*:\s*(\d+)")
MISSES = re.compile(r"Collected\s*:\s*\d+\s+\d+\s+(\d+)\s+\d+\s+(\d+)")  # Ir Bc Bcm Bi Bim: Bcm and Bim
ANNOTATE_ROW = re.compile(r"^\s*([0-9][0-9,]*)\s+(?:\([^)]*\)\s+)?(\S.*?)\s*$")
NAME_FILE = re.compile(r"^[^\s:]*:(?!:)")  # the "file:" before a function name, not a C++ "::"
NAME_BINARY = re.compile(r"\s+\[[^\]]*\]$")
PROGRAM_TOTALS = "PROGRAM TOTALS"

Run = namedtuple("Run", "ir returncode stdout stderr")


class CallgrindError(RuntimeError):
    pass


def parse_total(text):
    """Ir total from valgrind's stderr: its `Collected : N` line."""
    match = COLLECTED.search(text)
    if match is None:
        raise CallgrindError(f"no callgrind 'Collected' line:\n{text}")
    return int(match.group(1))


def parse_misses(text):
    """Mispredicted branches (Bcm + Bim) from a `--branch-sim=yes` stderr's `Collected` line."""
    match = MISSES.search(text)
    if match is None:
        raise CallgrindError(f"no callgrind branch-sim 'Collected' line:\n{text}")
    return int(match.group(1)) + int(match.group(2))


def per_iter(hi, lo, iterations):
    """The cost of one iteration: the difference of two runs over their iteration count (startup cancels)."""
    return (hi - lo) / iterations


def two_size(total_at, lo, hi, iterations=1):
    """The cost of one iteration of a program run at two sizes: total_at(n) is its Ir total at size n, and the
    difference over (hi - lo) * iterations, so startup and setup cancel."""
    return per_iter(total_at(hi), total_at(lo), (hi - lo) * iterations)


def profile(argv, env=None, cg_out=None, extra=(), aslr_off=True, check=False):
    """Run argv under callgrind and return its Run. The profile goes to cg_out (discarded when None).
    aslr_off runs under `setarch -R` (address-keyed hashing otherwise moves Ir). check=True refuses a nonzero exit."""
    prefix = ["setarch", "-R"] if aslr_off else []
    command = prefix + ["valgrind", "--tool=callgrind", "--dump-instr=no",
                        f"--callgrind-out-file={cg_out or os.devnull}", *extra, *argv]
    done = subprocess.run(command, env=env, capture_output=True, text=True)
    if check and done.returncode:
        raise CallgrindError(f"{argv[0]} exited {done.returncode}:\n{done.stderr}")
    if COLLECTED.search(done.stderr) is None:
        raise CallgrindError(f"no callgrind 'Collected' line for {argv[0]}:\n{done.stderr}")
    return Run(parse_total(done.stderr), done.returncode, done.stdout, done.stderr)


def run(argv, env=None, cg_out=None, extra=(), aslr_off=True):
    """Total Ir of one run of argv under callgrind (see profile)."""
    return profile(argv, env=env, cg_out=cg_out, extra=extra, aslr_off=aslr_off).ir


def profile_total(path):
    """Ir total of a saved callgrind profile: the Ir column of its `totals:` (or `summary:`) line."""
    events, total = None, None
    with open(path, encoding="utf-8", errors="replace") as out:
        for line in out:
            if line.startswith("events:"):
                events = line.split()[1:]
            elif line.startswith(("totals:", "summary:")):
                total = line.split()[1:]
    if events is None or total is None or "Ir" not in events:
        raise CallgrindError(f"{path}: not a callgrind output with Ir")
    return int(total[events.index("Ir")])


def annotate(cg_path):
    """callgrind_annotate's text for one profile: self cost per function, no source annotation."""
    return subprocess.run(["callgrind_annotate", "--auto=no", "--inclusive=no", "--threshold=100", cg_path],
                          capture_output=True, text=True).stdout


def raw_self_costs(paths):
    """Self Ir per function (a Counter) summed over raw callgrind dump files. The cost line after a `calls=`
    line is the callee's inclusive cost, so it is skipped."""
    cost = collections.Counter()
    for path in paths:
        fn, skip = None, False
        names = {}
        with open(path, errors="replace") as dump:
            for line in dump:
                if line.startswith("fn="):
                    fn = _decode_name(line[3:].strip(), names, path)
                elif line.startswith("cfn="):
                    _decode_name(line[4:].strip(), names, path)
                elif line.startswith("calls="):
                    skip = True
                elif line[:1].isdigit() or line[:1] in "+-*":
                    parts = line.split()
                    if len(parts) >= 2:
                        if skip:
                            skip = False
                        else:
                            if fn is None:
                                raise CallgrindError(f"{path}: cost line without function")
                            cost[fn] += int(parts[1])
    return cost


def _decode_name(value, names, path):
    """Decode a Callgrind name, remembering optional numeric IDs local to one file."""
    match = re.match(r"^\((\d+)\)(?:\s+(.*))?$", value)
    if not match:
        return value
    ident, name = match.groups()
    if name:
        names[ident] = name
        return name
    if ident not in names:
        raise CallgrindError(f"{path}: unresolved compressed function ID ({ident})")
    return names[ident]


def raw_call_counts(paths):
    """Incoming call counts by callee, summed from raw Callgrind cfn=/calls= records."""
    counts = collections.Counter()
    for path in paths:
        names, callee = {}, None
        with open(path, errors="replace") as dump:
            for line in dump:
                if line.startswith("fn="):
                    _decode_name(line[3:].strip(), names, path)
                    callee = None
                elif line.startswith("cfn="):
                    callee = _decode_name(line[4:].strip(), names, path)
                elif line.startswith("calls="):
                    if callee is None:
                        raise CallgrindError(f"{path}: calls= without callee")
                    try:
                        value = int(line.split("=", 1)[1].split()[0])
                    except (IndexError, ValueError):
                        raise CallgrindError(f"{path}: malformed calls= count") from None
                    if value < 0:
                        raise CallgrindError(f"{path}: negative calls count")
                    counts[callee] += value
    return counts


def function_table(text):
    """Self Ir per function name, from callgrind_annotate text; rows with one name are summed."""
    counts = {}
    table = text.split("file:function", 1)[-1].splitlines()[1:]  # after the header and its rule
    for line in table:
        match = ANNOTATE_ROW.match(line)
        if not match:
            if counts:
                break
            continue
        name = NAME_FILE.sub("", NAME_BINARY.sub("", match.group(2)))
        if name == PROGRAM_TOTALS:
            continue
        counts[name] = counts.get(name, 0) + int(match.group(1).replace(",", ""))
    return counts


def _read(path):
    with open(path, errors="replace") as f:
        return f.read()


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = ap.add_subparsers(dest="command", required=True)
    total = commands.add_parser("total", help="Ir total of a stderr file")
    total.add_argument("file")
    rate = commands.add_parser("per-iter", help="per-iteration Ir of two stderr files")
    rate.add_argument("--miss", action="store_true", help="mispredicted branches instead of Ir")
    rate.add_argument("hi")
    rate.add_argument("lo")
    rate.add_argument("iterations", type=int)
    for name, help_text in (("self", "self Ir per function of raw dump files"),
                            ("calls", "incoming calls by callee from raw dump files")):
        command = commands.add_parser(name, help=help_text)
        command.add_argument("-n", type=int, default=30, dest="count", help="how many functions to print")
        command.add_argument("files", nargs="+")
    a = ap.parse_args(argv)
    try:
        if a.command == "total":
            print(parse_total(_read(a.file)))
        elif a.command == "self":
            cost = raw_self_costs(a.files)
            total = sum(cost.values())
            for fn, c in cost.most_common(a.count):
                print(f"{c:>14,} {100 * c / total:5.1f}%  {fn[:150]}")
            print(f"{total:>14,} total")
        elif a.command == "calls":
            counts = raw_call_counts(a.files)
            total = sum(counts.values())
            for fn, c in counts.most_common(a.count):
                print(f"{c:>14,}  {fn[:150]}")
            print(f"{total:>14,} total")
        else:
            measure = parse_misses if a.miss else parse_total
            print(int(per_iter(measure(_read(a.hi)), measure(_read(a.lo)), a.iterations)))
    except (CallgrindError, OSError) as error:
        sys.exit(f"callgrind: {error}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
