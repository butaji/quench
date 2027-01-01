#!/usr/bin/env python3
"""Lets mix improve itself. Nothing but the definition of the interpreter and programs whose results are known is needed.

benches/improve.py [--seconds N] [--forget]      (again and again, until it says that nothing is left)

What mix knows is data: the lines of IDENTITIES (mix/rules.qc), and the numbers that say how far it goes (PLACES). A change is one more line or another number.
Lines come from kit/find.qc: it mixes the interpreter, and searches for all that is left of it whether there is a cheaper way to write it.
Each change is tried alone on top of those kept: qx is built with it, by that qx quench, and by that quench the programs. It stays if
- tests/check-proofs.qc finds no number against it, and each program prints what it must,
- the COSTS together get less: bytes, building, start, memory, the interpreter, and finished programs count the same, whatever they consist of,
- none of them gets worse by more than MOST_LOST,
- and no goal is lost that was met (benches/kept.py), nor does a finished program get too large: a number that helps short runs can spoil long ones.
With what was kept there are new things left, so all begins anew. Where a round keeps nothing, no change of this kind helps any more: that is the limit of what
these rules and numbers can do on this machine, and what still lies above C (benches/work.py) needs another definition.
What was tried stands in target/improve/tried.txt, what was kept in qc itself. Then run tests/run.sh, which knows much more programs, and commit.
Instructions are counted (Callgrind), so what else runs doesn't matter.
"""
import argparse
import hashlib
import json
import math
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

root = Path(__file__).resolve().parent.parent
sys.path[:0] = [str(root / "bench"), str(root / "benches")]
import kept
import run
from operations import run_callgrind

WORK = root / "target/improve"
TESTS = ["chains", "globals"]   # of the correctness tests those that come to the same under Valgrind
MOST_LOST = 1.01
LEAST_WON = 20          # millionths
PAGES = 0.05            # memory comes in pages, and which of them a start touches changes with the place of everything: what is nearer is the same
RULES = "qc/mix/rules.qc"
END = '")\n;; The text in front of `=>`'
PLACES = ["qc/qx/blocks.qc", "qc/on/x86-64.qc", "qc/mix/mix.qc", "qc/print/print.qc", "qc/lua/ahead.qc"]
NUMBER = re.compile(r"\(def ((?:MOST|FEW|WORTH|LONG|LEAST)[A-Z-]*) (\d+)\)")
STEPS = [0.5, 0.8, 1.25, 2]


def call(command, folder, seconds=30):
    done = subprocess.run(list(map(str, command)), cwd=folder, capture_output=True, text=True, errors="replace", timeout=seconds)
    if done.returncode:
        raise ValueError((done.stderr or done.stdout)[-200:].strip())
    return done


def bytes_in(file):
    """What of a program is code and data, without what only fills its pages."""
    data = file.read_bytes()
    at, n = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    return sum(struct.unpack_from("<Q", data, at + 56 * i + 32)[0] for i in range(n))


def counted(command, expected=None):
    done = run_callgrind([str(c) for c in command], "/dev/null")
    found = re.search(r"Collected : (\d+)", done.stderr)
    if done.returncode or not found or (expected is not None and done.stdout.strip() != expected):
        raise ValueError(f"{command[-1]} goes wrong")
    return int(found[1])


def memory(command):
    """The most that it held, in KB."""
    return min(int(call([WORK / "peak", *command], root).stdout.split()[-1]) for _ in range(3))


def applied(tree, change):
    kind, what = change.split(" ", 1)
    if kind == "rule":
        file, old, new = RULES, END, what + "\n" + END
    else:
        file, name, value = what.split()
        text = (tree / file).read_text()
        old = re.search(rf"\(def {name} \d+\)", text)[0]
        new = f"(def {name} {value})"
    text = (tree / file).read_text()
    (tree / file).write_text(text.replace(old, new, 1))


def built(tree, change=None):
    """A tree of its own with the change, its qx, and the quench made by that."""
    (tree / "target").mkdir()
    shutil.copytree(root / "qc", tree / "qc")
    shutil.copytree(root / "tests", tree / "tests")
    if change:
        applied(tree, change)
    call([root / "target/qx", "qx/main.qc", "target/qx"], tree)
    call(["target/qx", "quench/linux.qc", "target/quench"], tree)
    (tree / "qc/proofs.qc").write_text('(use "print/linux-live.qc") (use "../tests/check-proofs.qc")\n')
    call(["target/qx", "proofs.qc", "target/check-proofs"], tree)
    call(["target/check-proofs", "../tests/proofs.qc"], tree)
    (tree / "target/start.lua").write_text("print(1)\n")
    return tree


def costs(tree, known):
    """Group -> name -> number. KNOWN holds what each program printed first, before anything was changed."""
    quench, start = tree / "target/quench", tree / "target/start.lua"
    call([quench, "aot", start, tree / "target/start"], tree)
    result = {
        "bytes": {"qx": bytes_in(tree / "target/qx"), "quench": bytes_in(quench), "program": bytes_in(tree / "target/start")},
        "building": {"start": counted([quench, "aot", start, tree / "target/start"])},
        "start": {"no-jit": counted([quench, "--no-jit", start], "1"), "aot": counted([tree / "target/start"], "1")},
        "memory": {"no-jit": memory([quench, "--no-jit", start]), "aot": memory([tree / "target/start"])},
        "interpreter": {}, "programs": {}}
    for test in TESTS:
        file, expected = tree / f"tests/{test}.lua", (tree / f"tests/{test}.txt").read_text().strip()
        result["interpreter"][test] = counted([quench, "--no-jit", file, "x"], expected)
        result["programs"][test + " default"] = counted([quench, file, "x"], expected)
    for line in (root / "benches/work.txt").read_text().splitlines():
        file, rounds = line.split()[:2]
        name, language = file.split(".")
        first, end, rest = (run.FOLDERS["here"] / file).read_text().partition("\nend\n")
        late = "load(" in first     # who loads texts late is interpreted
        source, out = tree / f"target/{file}", tree / f"target/{name}"
        source.write_text(first + end + run.START[language] + rest if late else run.START[language] + first + end + rest)
        call([quench, "aot", source, out], tree)
        rounds = max(1, int(rounds) // 5)
        if file not in known:
            known[file] = call([out, rounds], tree).stdout.strip()
        result["programs"][file] = counted([out, rounds], known[file])
    return result


def compared(new, old):
    """In millionths, below 0 is better: the mean of the groups' means of the logarithms. And the worst one."""
    ratios = {g: {k: new[g][k] / old[g][k] for k in old[g]} for g in old}
    ratios["memory"] = {k: 1 if abs(r - 1) < PAGES else r for k, r in ratios["memory"].items()}
    ratio, worst = max((r, f"{g} {k}") for g, of in ratios.items() for k, r in of.items())
    means = [sum(map(math.log, of.values())) / len(of) for of in ratios.values()]
    return sum(means) / len(means) * 1e6, worst, ratio


def folder(name):
    """A new one. All names are equally long, for a program reads its own."""
    return tempfile.TemporaryDirectory(prefix=name, dir=WORK, ignore_cleanup_errors=True)


def tried(change, best, known):
    try:
        with folder("try-") as tree:
            now = costs(built(Path(tree), change), known)
        return *compared(now, best), now
    except (ValueError, subprocess.TimeoutExpired) as why:
        return math.inf, str(why).replace("\n", " ")[:100], math.inf, None


def refused(change):
    """Which goal it loses."""
    try:
        with folder("try-") as tree:
            quench, images = built(Path(tree), change) / "target/quench", []
            call([sys.executable, root / "benches/kept.py", "--quench", quench], root, 60)
            for name in kept.LUA:
                images += kept.command(quench, "lua", name, "aot")
            call([sys.executable, root / "bench/budgets.py", "--gaps", Path(tree) / "gaps.qc", "--binary", *images], root)
    except (ValueError, subprocess.TimeoutExpired) as why:
        return str(why).replace("\n", " ")[-150:]


def candidates(tree):
    for file in PLACES:
        for name, value in NUMBER.findall((tree / file).read_text()):
            for step in STEPS:
                if (new := round(int(value) * step)) != int(value):
                    yield f"number {file} {name} {new}"
    call([root / "target/qx", "kit/find.qc", tree / "target/find"], tree)
    lines = call([tree / "target/find", "quench/linux.qc", "3"], tree).stderr.splitlines()
    worth = {}
    for line in lines:
        if found := re.fullmatch(r"(\d+) (.* => .*?) +; .*", line):
            worth[found[2]] = worth.get(found[2], 0) + int(found[1])
    yield from (f"rule {line}" for line in sorted(worth, key=worth.get, reverse=True))


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--seconds", type=int, default=50, help="begin nothing new after so long")
    options.add_argument("--forget", action="store_true", help="what was tried: the definition has changed")
    options = options.parse_args()
    begun = time.monotonic()
    WORK.mkdir(parents=True, exist_ok=True)
    notes = WORK / "tried.txt"
    if options.forget:
        notes.unlink(missing_ok=True)
    seen = {line.split("    ; ")[0] for line in notes.read_text().splitlines()} if notes.exists() else set()
    subprocess.run(["cc", "-O1", "-o", WORK / "peak", root / "benches/peak.c"], check=True)
    # Short jobs, one after the other: the base stays as long as its definition does.
    base, held = WORK / "base-as-kept", WORK / "base.json"
    known, best, text = json.loads(held.read_text()) if held.exists() else ({}, None, None)
    now = {str(f.relative_to(root)): hashlib.sha1(f.read_bytes()).hexdigest() for f in sorted((root / "qc").rglob("*.qc"))}
    if text != now:
        shutil.rmtree(base, ignore_errors=True)
        base.mkdir()
        best = costs(built(base), known)
        held.write_text(json.dumps([known, best, now]))
    new = [c for c in candidates(base) if c not in seen]
    places = os.cpu_count()
    with ThreadPoolExecutor(places) as pool, open(notes, "a") as log:
        while new and time.monotonic() - begun < options.seconds - 15:
            some, new = new[:places], new[places:]
            results = list(pool.map(lambda c: tried(c, best, known), some))
            good = []
            for change, (score, worst, ratio, now) in zip(some, results):
                if score < -LEAST_WON and ratio < MOST_LOST:
                    good.append((score, change, now))
                else:
                    print(f"{change}    ; {score:+.0f}, worst {worst} {ratio:.4f}", file=log, flush=True)
            if good:     # one at a time: two may be worth less together, so the others come again
                score, change, now = min(good, key=lambda g: g[0])
                why = refused(change)
                new = [c for _, c, _ in good if c != change] + new
                print(f"{change}    ; {score:+.0f}, {why or 'kept'}", file=log, flush=True)
                if not why:
                    best = now       # the next job measures it again as its base
                    applied(root, change)
                    print(f"kept: {change}    ; {score:+.0f}", flush=True)
    print(f"{len(new)} changes left to be tried" if new else "nothing is left to be tried. If something was kept since --forget, begin anew with that.")


if __name__ == "__main__":
    main()
