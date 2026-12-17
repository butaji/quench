#!/usr/bin/env python3
"""Rank the first reported blockers in a quench compile --report JSON file.

Compare two reports of the same input with --before OLD. Function numbers
identify summaries within one solve only. Compare counts by operation and
diagnostic, then inspect the listed locations to confirm a common cause.
"""
import argparse
import csv
import json
import re
import sys
from collections import defaultdict
from pathlib import Path

FUNCTION = re.compile(r"function (\d+)(?: \((.*?)\))?: (.*)", re.S)
ROW = re.compile(r"pc (\d+) (\w+): (.*)", re.S)


def groups(report):
    residual = report.get("residual") or {}
    if report.get("status") == "compiled" and residual.get("status") == "image":
        return {}
    reason = residual.get("reason") or report.get("reason")
    if report.get("status") != "refused" or not reason:
        raise ValueError("expected a refused compilation or a compiled image")
    reason = reason.removeprefix("residual declined: ")
    if not FUNCTION.fullmatch(reason):
        return {("program", reason): ["entry"]}
    found = defaultdict(list)
    for item in re.split(r"; (?=function \d+(?: \(|: ))", reason):
        match = FUNCTION.fullmatch(item)
        if not match:
            raise ValueError(f"unrecognized function refusal {item!r}")
        index, name, detail = match.groups()
        location = f"f{index}" + (f" ({name})" if name else "")
        row = ROW.fullmatch(detail)
        if row:
            pc, op, detail = row.groups()
            location += f"@{pc}"
        else:
            op = "function"
        found[op, detail].append(location)
    return found


def write(current, before, output):
    writer = csv.writer(output, lineterminator="\n")
    writer.writerow(["count", "delta", "operation", "reason", "locations", "previous_locations"])
    keys = current.keys() | (before or {}).keys()
    for key in sorted(keys, key=lambda k: (-len(current.get(k, ())), k)):
        now = current.get(key, ())
        old = (before or {}).get(key, ())
        delta = len(now) - len(old) if before is not None else ""
        writer.writerow([len(now), delta, *key, " | ".join(now), " | ".join(old)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("report", type=Path)
    parser.add_argument("--before", type=Path)
    args = parser.parse_args()
    try:
        current = groups(json.loads(args.report.read_text()))
        before = groups(json.loads(args.before.read_text())) if args.before else None
    except (OSError, ValueError) as error:
        parser.error(str(error))
    write(current, before, sys.stdout)


if __name__ == "__main__":
    main()
