#!/usr/bin/env python3
"""What TypeScript types buy in Quench: the same program with and without them.

python3 bench/ts_gain.py [--engine target/quench] [--runs 9] [--mode default|no-jit] [NAME...]

bench/ts/NAME.ts is the only source. Node erases its types for the two twins:
  js      the erased program as .js
  erased  the same erased text as .ts, so only the annotations differ from ts
Runs alternate, outputs must be equal, and each cell is a median.
gain is js / ts, above 1 when the types help. cpu counts every process, the compiler included.
"""
import argparse
import ctypes
import math
import os
from pathlib import Path
from statistics import median
import subprocess
import tempfile
import time

from compare import quench_engines

HERE = Path(__file__).resolve().parent
SOURCES = {p.stem: p for p in sorted((HERE / "ts").glob("*.ts"))}
ERASE = """const {stripTypeScriptTypes} = require("module"), {readFileSync} = require("fs");
process.stdout.write(stripTypeScriptTypes(readFileSync(process.argv[1], "utf8"), {mode: "transform"}))"""


def erased(source):
    return subprocess.run(["node", "--no-warnings", "-e", ERASE, source], capture_output=True, text=True, check=True).stdout


def adopt_orphans():
    """The compiler outlives the program that started it: become its parent to count it."""
    PR_SET_CHILD_SUBREAPER = 36
    if ctypes.CDLL(None).prctl(PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0):
        raise SystemExit("cannot adopt the compiler process")


def sample(command):
    with tempfile.TemporaryFile() as out:
        start = time.monotonic()
        child = subprocess.Popen(command, stdout=out, stderr=subprocess.STDOUT)
        _, status, used = os.wait4(child.pid, 0)
        wall = time.monotonic() - start
        cpu = used.ru_utime + used.ru_stime
        child.returncode = os.waitstatus_to_exitcode(status)
        try:
            while True:
                left = os.wait4(-1, 0)[2]
                cpu += left.ru_utime + left.ru_stime
        except ChildProcessError:
            pass
        out.seek(0)
        text = out.read().decode()
    if child.returncode:
        raise SystemExit(f"{command}: {text}")
    return text, (wall * 1e3, cpu * 1e3)


def measured(engine, files, runs):
    taken = {kind: [] for kind in files}
    outputs = set()
    for _ in range(runs):
        for kind, file in files.items():
            text, numbers = sample([*engine, file])
            outputs.add(text)
            taken[kind].append(numbers)
    if len(outputs) != 1:
        raise SystemExit(f"outputs differ: {outputs}")
    return {kind: [median(column) for column in zip(*rows)] for kind, rows in taken.items()}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("names", nargs="*", metavar="NAME", help=" ".join(SOURCES))
    parser.add_argument("--engine", type=Path, default=HERE.parent / "target/quench")
    parser.add_argument("--runs", type=int, default=9)
    parser.add_argument("--mode", choices=("default", "no-jit"), default="default")
    args = parser.parse_args()
    engine = next(iter(quench_engines(args.engine.resolve(), args.engine.resolve(), args.mode).values()))
    adopt_orphans()
    gains = []
    print("| Program | js ms | erased ms | ts ms | gain | cpu gain |\n| --- | --- | --- | --- | --- | --- |")
    with tempfile.TemporaryDirectory() as folder:
        for name in args.names or SOURCES:
            text = erased(SOURCES[name])
            files = {"js": Path(folder, name + ".js"), "erased": Path(folder, name + ".ts"), "ts": SOURCES[name]}
            files["js"].write_text(text)
            files["erased"].write_text(text)
            got = measured(engine, files, args.runs)
            js, ts = got["js"], got["ts"]
            gains.append((js[0] / ts[0], js[1] / ts[1]))
            print(f"| {name} | {js[0]:.0f} | {got['erased'][0]:.0f} | {ts[0]:.0f} | {gains[-1][0]:.2f} | {gains[-1][1]:.2f} |", flush=True)
    wall, cpu = (math.exp(sum(map(math.log, column)) / len(column)) for column in zip(*gains))
    print(f"| geometric mean | | | | {wall:.2f} | {cpu:.2f} |")


if __name__ == "__main__":
    main()
