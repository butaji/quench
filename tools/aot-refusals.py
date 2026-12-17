#!/usr/bin/env python3
"""Rank the first reported blockers in a quench compile --report JSON file.

Compare two reports of the same input with --before OLD. Function numbers
identify summaries within one solve only. Compare counts by operation and
diagnostic, then inspect the listed locations to confirm a common cause.
--changes pairs function labels as hints only. A disappeared refusal can
also mean the solver stopped reaching a function or renumbered it.
Pass --quench PATH to compile a source instead of reading a saved report.
Save a baseline with --save-report FILE, then rerun with --before FILE
--changes after rebuilding. A compiled image still needs an output oracle.
"""
import argparse
import csv
import json
import re
import subprocess
import sys
import tempfile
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


def by_function(grouped):
    found = defaultdict(list)
    for (op, reason), locations in grouped.items():
        for location in locations:
            row = re.fullmatch(r"(.+)@(\d+)", location)
            label = row[1] if row else location
            prefix = f"pc {row[2]} " if row else ""
            found[label].append(f"{prefix}{op}: {reason}")
    return {label: " | ".join(sorted(rows)) for label, rows in found.items()}


def write_changes(current, before, output):
    now, old = by_function(current), by_function(before)
    writer = csv.writer(output, lineterminator="\n")
    writer.writerow(["change", "function", "before", "after"])

    def order(label):
        match = re.match(r"f(\d+)", label)
        return (int(match[1]) if match else -1, label)

    for label in sorted(now.keys() | old.keys(), key=order):
        if old.get(label) == now.get(label):
            continue
        change = "appeared" if label not in old else "disappeared" if label not in now else "moved"
        writer.writerow([change, label, old.get(label, ""), now.get(label, "")])


def probe(quench, source):
    with tempfile.TemporaryDirectory() as tmp:
        report = Path(tmp) / "report.json"
        result = subprocess.run(
            [quench, "compile", "--static-source", source, "-o", Path(tmp) / "image", "--report", report],
            capture_output=True, text=True,
        )
        if not report.is_file():
            raise ValueError(result.stderr.strip() or f"no report, exit {result.returncode}")
        data = json.loads(report.read_text())
        if result.returncode != (1 if data.get("status") == "refused" else 0):
            raise ValueError(result.stderr.strip() or f"unexpected compiler exit {result.returncode}")
        if data.get("status") == "compiled" and (
            data.get("execution_mode") != "residual" or data.get("engine_linked") is not False
            or data.get("bytecode_interpreter") is not False
        ):
            raise ValueError("expected a residual image without an engine or bytecode interpreter")
        return data


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path, help="report JSON, or source with --quench")
    parser.add_argument("--quench", help="compile input with this quench executable")
    parser.add_argument("--changes", action="store_true", help="only changed function labels (requires --before)")
    parser.add_argument("--before", type=Path)
    parser.add_argument("--save-report", type=Path, help="save a new report without overwriting a baseline")
    args = parser.parse_args()
    if args.save_report and not args.quench:
        parser.error("--save-report requires --quench")
    if args.changes and not args.before:
        parser.error("--changes requires --before")
    try:
        data = probe(args.quench, args.input) if args.quench else json.loads(args.input.read_text())
        current = groups(data)
        before = None
        if args.before:
            previous = json.loads(args.before.read_text())
            if data.get("entry") != previous.get("entry"):
                raise ValueError("reports have different entry paths")
            before = groups(previous)
        if args.save_report:
            with args.save_report.open("x") as output:
                json.dump(data, output, indent=2)
                output.write("\n")
    except (OSError, ValueError) as error:
        parser.error(str(error))
    (write_changes if args.changes else write)(current, before, sys.stdout)


if __name__ == "__main__":
    main()
