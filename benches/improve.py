#!/usr/bin/env python3
"""Lets mix improve itself. Nothing but the definition of the language and of its interpreter is needed: no program that somebody wrote, and nobody's goal.

benches/improve.py [--seconds N] [--forget] [--judge CHANGE]      (again and again, until it says that nothing is left)

What mix knows is data: the lines of IDENTITIES (mix/rules.qc), and the numbers that say how far it goes (PLACES). A change is one more line or another number.
Lines come from kit/find.qc: it mixes the interpreter, and searches for all that is left of it whether there is a cheaper way to write it.
The judge is the definition as well: benches/probes.py makes programs of it, and what they print without machine code is what they have to print with it.
Each change is tried alone on top of those kept: qx is built with it, by that qx quench, and by that quench the programs. It stays if
- tests/check-proofs.qc finds no number against it, and each program prints what it must in each mode,
- the COSTS together get less: bytes, building, start, memory, the interpreter, and the work of the programs, finished and by default, count the same,
- none of these gets worse by more than MOST_LOST, and no single program by more than MOST_ONE.
With what was kept there are new things left, so all begins anew. Where a round keeps nothing, no change of this kind helps any more. What remains then is told
by benches/limit.py: how much of what the programs do is needless, and the list of the facts that are missing for it. These need work on a definition.
What was tried stands in target/improve/tried.txt, what was kept in qc itself. Then run tests/run.sh, which guards the goals, and commit.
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
import probes
from callgrind import run_callgrind

WORK = root / "target/improve"
PROGRAMS = 96
RUNS = {"interpreter": (20, 1000), "work": (100, 6000), "default": (5000, 6000), "start": (0, 0), "start no-jit": (0, 0)}      # rounds, and how deep the stack goes first (benches/probes.py)
SOME = 8                # where a run compiles, or is a compiler: each so many-th program stands for the others
MOST_LOST = 1.005       # of a whole group
MOST_ONE = 1.1          # of one program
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
        raise ValueError((done.stderr or done.stdout)[-200:].strip() or f"{command[-2]} ends with {done.returncode}")
    return done


def bytes_in(file):
    """What of a program is code and data, without what only fills its pages."""
    data = file.read_bytes()
    at, n = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    return sum(struct.unpack_from("<Q", data, at + 56 * i + 32)[0] for i in range(n))


def printed(text):
    return re.sub(r"0x\w+", "", text)       # where something lies is nobody's business


def counted(command, expected=None, seconds=50):
    done = run_callgrind([str(c) for c in command], "/dev/null", timeout=seconds)
    found = re.search(r"Collected : (\d+)", done.stderr)
    if done.returncode or not found or expected not in (None, printed(done.stdout)):
        raise ValueError(f"{' '.join(Path(c).name for c in map(str, command))} goes wrong")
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
        old = re.search(rf"\(def {name} \d+\)", (tree / file).read_text())[0]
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
    return tree


def cost(tree, file, known, some):
    """What one program costs: (group, name) -> number. KNOWN holds what it prints in each mode, and is filled where it is empty: what is wrong before any change is None."""
    quench, name, place, result = tree / "target/quench", file.stem, tree / "target" / file.stem, {}
    place.mkdir()                                      # all names are equally long, for a program reads its own
    source, out = shutil.copy(file, place), place / "out"
    modes = {"interpreter": [quench, "--no-jit", source], "work": [out], "start": [out]} | ({"default": [quench, source], "start no-jit": [quench, "--no-jit", source]} if some else {})
    try:
        call([quench, "aot", source, out], tree)
    except ValueError:
        if known.get("work"):
            raise
        known.update({"work": None, "start": None})
    for mode, command in modes.items():
        command = [*command, *RUNS[mode]]
        if mode not in known:
            right, now = (subprocess.run([str(c) for c in run], capture_output=True, text=True, errors="replace", timeout=30) for run in ([*modes["interpreter"], *RUNS[mode]], command))
            known[mode] = printed(right.stdout) if (printed(now.stdout), now.returncode) == (printed(right.stdout), 0) else None
            try:
                known[mode] = known[mode] and counted(command, known[mode]) and known[mode]
            except ValueError:
                known[mode] = ""        # right, but Valgrind can't run it
        if known[mode]:
            result[mode, name] = counted(command, known[mode])
    if known["work"]:
        result |= {("memory", name): memory([out, *RUNS["work"]]), ("bytes", name): bytes_in(out)}
    if some:
        try:
            if known.get("building", True):
                result["building", name] = counted([quench, "aot", source, out], seconds=20)
        except (ValueError, subprocess.TimeoutExpired):     # Valgrind can't run each, and one that takes so long tells nothing else than the others
            known.setdefault("building", False)
    return result


def costs(tree, known, places=1):
    """Group -> name -> number, for all programs."""
    result = {"bytes": {"qx": bytes_in(tree / "target/qx"), "quench": bytes_in(tree / "target/quench")}}
    files = sorted((WORK / "programs").glob("p*.lua"))
    with ThreadPoolExecutor(places) as pool:
        for of in pool.map(lambda k: cost(tree, files[k], known.setdefault(files[k].stem, {}), k % SOME == 0), range(len(files))):
            for (group, name), number in of.items():
                result.setdefault(group, {})[name] = number
    return result


def compared(new, old):
    """In millionths, below 0 is better: the mean of the groups' means of the logarithms. What got worst, beyond what is allowed or not. And each group."""
    ratios = {g: {k: new[g][k] / old[g][k] for k in old[g] if k in new[g]} for g in old}
    ratios["memory"] = {k: 1 if abs(r - 1) < PAGES else r for k, r in ratios["memory"].items()}
    means = {g: math.exp(sum(map(math.log, of.values())) / len(of)) for g, of in ratios.items()}
    worst, name = max((r, f"{k} {g}") for g, of in ratios.items() for k, r in of.items())
    group = max(means, key=means.get)
    return sum(map(math.log, means.values())) / len(means) * 1e6, worst < MOST_ONE and means[group] < MOST_LOST, \
        " ".join(f"{g} {100 * m - 100:+.3f}%" for g, m in means.items()) + f", worst {name} {worst:.3f}"


def tried(change, best, known):
    try:
        with tempfile.TemporaryDirectory(prefix="try-", dir=WORK, ignore_cleanup_errors=True) as tree:
            now = costs(built(Path(tree), change), known)
        return *compared(now, best), now
    except (ValueError, subprocess.TimeoutExpired) as why:
        return math.inf, False, str(why).replace("\n", " ")[:150], None


def candidates(tree):
    for file in PLACES:
        for name, value in NUMBER.findall((tree / file).read_text()):
            for step in STEPS:
                if (new := round(int(value) * step)) != int(value):
                    yield f"number {file} {name} {new}"
    call([root / "target/qx", "kit/find.qc", tree / "target/find"], tree)
    lines = call([tree / "target/find", "quench/linux.qc", "3"], tree, 60).stderr.splitlines()
    worth = {}
    for line in lines:
        if found := re.fullmatch(r"(\d+) (.* => .*?) +; .*", line):
            worth[found[2]] = worth.get(found[2], 0) + int(found[1])
    yield from (f"rule {line}" for line in sorted(worth, key=worth.get, reverse=True))


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--seconds", type=int, default=50, help="begin nothing new after so long")
    options.add_argument("--forget", action="store_true", help="what was tried: the definition has changed")
    options.add_argument("--judge", action="append", help="only says what it thinks of this change, as it stands in tried.txt")
    options = options.parse_args()
    begun = time.monotonic()
    WORK.mkdir(parents=True, exist_ok=True)
    notes = WORK / "tried.txt"
    if options.forget:
        shutil.rmtree(WORK)
        WORK.mkdir()
    seen = {line.split("    ; ")[0] for line in notes.read_text().splitlines()} if notes.exists() else set()
    subprocess.run(["cc", "-O1", "-o", WORK / "peak", root / "benches/peak.c"], check=True)
    # Short jobs, one after the other: the base stays as long as its definition does, and the programs until all is forgotten.
    base, held = WORK / "try-as-kept", WORK / "base.json"
    known, best, text = json.loads(held.read_text()) if held.exists() else ({}, None, None)
    now = {str(f.relative_to(root)): hashlib.sha1(f.read_bytes()).hexdigest() for f in sorted((root / "qc").rglob("*.qc"))}
    if text != now:
        shutil.rmtree(base, ignore_errors=True)
        base.mkdir()
        built(base)
        if not (WORK / "programs").exists():
            (WORK / "programs").mkdir()
            probes.made(base / "target/quench", WORK / "programs", PROGRAMS)
        best = costs(base, known, os.cpu_count())
        held.write_text(json.dumps([known, best, now]))
        print("wrong before any change:", ", ".join(f"{p} {mode}" for p, modes in known.items() for mode, said in modes.items() if said is None) or "nothing", flush=True)
    new = options.judge or [c for c in candidates(base) if c not in seen]
    places = os.cpu_count()
    with ThreadPoolExecutor(places) as pool, open(notes, "a") as log:
        while new and time.monotonic() - begun < options.seconds - 15:
            some, new = new[:places], new[places:]
            results = list(pool.map(lambda c: tried(c, best, known), some))
            good = []
            for change, (score, allowed, told, now) in zip(some, results):
                if options.judge:
                    print(f"{change}    ; {score:+.0f} {told}", flush=True)
                elif score < -LEAST_WON and allowed:
                    good.append((score, change, told, now))
                else:
                    print(f"{change}    ; {score:+.0f} {told}", file=log, flush=True)
            if good:     # one at a time: two may be worth less together, so the others come again
                score, change, told, best = min(good, key=lambda g: g[0])       # the next job measures it again as its base
                new = [c for _, c, _, _ in good if c != change] + new
                applied(root, change)
                for where in (log, sys.stdout):
                    print(f"{change}    ; {score:+.0f} kept: {told}", file=where, flush=True)
    if not options.judge:
        print(f"{len(new)} changes left to be tried" if new else "nothing is left to be tried. If something was kept since --forget, begin anew with that. What remains: benches/limit.py")


if __name__ == "__main__":
    main()
