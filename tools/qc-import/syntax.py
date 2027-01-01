"""Syntax-only Test262 comparison with the imported native parser.

tools/qc-import/test.sh prepare /tmp/upstream
SYNTAX_CLI=/tmp/parser tools/qc-import/test.sh cli /tmp/upstream
python3 -B tools/qc-import/syntax.py /tmp/parser --shard 1/20 > shard.csv
The script and module goals include early errors. No JavaScript is evaluated.
Resolution and runtime negatives must parse. Modules are not linked.
"""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import csv
import os
from pathlib import Path
import subprocess
import sys
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tests"))
from test262 import ROOT, files, metadata, modes


def run(engine, goal, data, timeout):
    try:
        p = subprocess.run([engine, goal], input=data, capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return "timeout", str(timeout)
    if p.stdout == b"":
        if p.returncode == 0 and not p.stderr:
            return "accept", ""
        if p.returncode == 2 and p.stderr:
            return "reject", p.stderr[:200].decode(errors="replace")
    return ("crash" if p.returncode < 0 else "error"), str(p.returncode)


def variants(path, root, engine, timeout):
    data = path.read_bytes()
    meta = metadata(data)
    flags = meta.get("flags", [])
    neg = meta.get("negative", {})
    phase = neg.get("phase", "")
    expect = "reject" if phase == "parse" else "accept"
    for mode in modes(flags):
        goal = "module" if mode == "module" else "script"
        source = b'"use strict";\n' + data if mode == "strict" else data
        start = time.monotonic_ns()
        actual, detail = run(engine, goal, source, timeout)
        elapsed = (time.monotonic_ns() - start) // 1000
        yield (path.relative_to(root), "raw" if "raw" in flags else mode,
               phase, neg.get("type", ""), expect, actual, detail, len(source), elapsed)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("engine", type=Path)
    p.add_argument("paths", nargs="*")
    p.add_argument("--shard", default="1/1", metavar="I/N")
    p.add_argument("-j", type=int, default=4)
    p.add_argument("--timeout", type=float, default=2)
    args = p.parse_args()
    root = Path(os.getenv("TEST262", ROOT / "tests/test262")) / "test"
    try:
        i, n = map(int, args.shard.split("/"))
        if not 1 <= i <= n or args.j < 1 or not 0 < args.timeout < 60:
            p.error("Invalid shard, job count or timeout")
        paths = files(root, args.paths)[i - 1::n]
        if not paths:
            p.error("Empty shard")
    except ValueError as e:
        p.error(str(e))
    engine = args.engine.resolve()
    for goal, src, expected in [("script", b"var x;", "accept"), ("script", b"return 0;", "reject"),
                                ("script", b"let x; let x;", "reject"), ("script", b'import "x";', "reject"),
                                ("module", b'import "x";', "accept"),
                                ("script", b"with ({}) {}", "accept"),
                                ("script", b'"use strict"; with ({}) {}', "reject"),
                                ("invalid", b"return 0;", "error")]:
        if run(engine, goal, src, args.timeout)[0] != expected:
            p.error(f"Failed {goal} parser control for {src!r}")
    out = csv.writer(sys.stdout)
    out.writerow(("test", "mode", "negative_phase", "negative_type", "expected", "observed",
                  "detail", "source_bytes", "wall_us"))
    counts = Counter()
    with ThreadPoolExecutor(args.j) as pool:
        def check(path):
            return list(variants(path, root, engine, args.timeout))
        for results in pool.map(check, paths):
            for row in results:
                out.writerow(row)
                counts["match" if row[4] == row[5] else row[5]] += 1
    print(args.shard, len(paths), "files,", sum(counts.values()), "syntax checks", dict(counts), file=sys.stderr)
    return int(len(counts) != 1 or not counts["match"])


if __name__ == "__main__":
    raise SystemExit(main())
