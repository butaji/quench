#!/usr/bin/env python3
"""Lets mix improve itself. Nothing but the definition of the language and of its interpreter is needed: no program that somebody wrote, and nobody's goal.

benches/improve.py [--seconds N] [--keep] [--forget] [--judge CHANGE] [--part I/N] [--from FOLDER]      (again and again, until it says that nothing is left)

What mix knows is data: the lines of IDENTITIES (qc/mix/rules.qc), and the numbers that say how far it goes (PLACES). A change is one more line or another number.
Lines come from qc/kit/find.qc: it mixes the interpreter, and searches for all that is left of it whether there is a cheaper way to write it.
The judge is the definition as well: benches/probes.py makes programs of it, and what they print without machine code is what they have to print with it.
Each change is tried alone in a tree of its own: qx is built with it, by that qx quench, and by that quench the programs. It is good if
- tests/check-proofs.qc finds no number against it, nothing of the interpreter is left (tests/jones.qc), and each program prints what it must in each mode,
- the COSTS together get less: bytes, building, start, memory, the interpreter, and the work of the programs, finished and by default, count the same,
- none of these gets worse by more than MOST_LOST, and no single program by more than MOST_ONE or MOST_ONCE.
Each good one is a patch in target/improve/proposals, with its numbers. With --keep the best is put into qc, and the others are tried again on top of it; then there are
new things left, so all begins anew. Where a round keeps nothing, no change of this kind helps any more. What remains then is told by benches/limit.py: how much of what
the programs do is needless, and the list of the facts that are missing for it. These need work on a definition.
What was tried stands in target/improve/tried.txt, as long as no source changes but by --keep. Then run tests/run.sh, which guards the goals, and commit.
Instructions are counted (Callgrind), so what else runs doesn't matter. What the time cuts off stays untried.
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
from qc_sources import qc_sources, stage_js

WORK = root / "target/improve"
PROGRAMS = 320
RUNS = {"interpreter": (20, 1000), "work": (100, 6000), "default": (1500, 6000), "start": (0, 0), "start no-jit": (0, 0)}      # rounds, and how deep the stack goes first
SOME = 16               # where a run compiles: each so many-th program stands for the others
SAMPLE = 8              # a change that is worse with each so many-th program isn't asked what it does to the others
SHORT = 5               # and a program in its first run: what takes longer isn't asked at all
JOB = 50                # seconds that one process may take
MOST_LOST = 1.005       # of a whole group
MOST_ONE = 1.02         # of one program: what it does when it runs
MOST_ONCE = 1.1         # of one program: what is done once for it, and the pages that it happens to touch
ONCE = ("building", "memory")
LEAST_WON = 20          # millionths
PAGES = 0.08            # memory comes in pages, and which of them a start touches changes with the place of everything: what is nearer is the same
RULES = "qc/mix/rules.qc"
END = '")\n;; The text in front of `=>`'
PLACES = ["qc/qx/blocks.qc", "qc/on/x86-64.qc", "qc/mix/mix.qc", "qc/print/print.qc", "qc/lua/ahead.qc"]
NUMBER = re.compile(r"\(def ((?:MOST|FEW|WORTH|LONG|LEAST)[A-Z-]*) (\d+)\)")
STEPS = [0.5, 0.8, 1.25, 2]
DEADLINE = math.inf


class Late(Exception):
    """The time of the whole run is over: that says nothing about the change."""


def within(seconds, job):
    """Runs job with so many seconds, or as many as are left."""
    left = DEADLINE - time.monotonic()
    try:
        if left > 0:
            return job(min(seconds, left))
    except subprocess.TimeoutExpired:
        if left >= seconds:
            raise ValueError(f"takes more than {seconds} seconds") from None
    raise Late


def call(command, folder, seconds=JOB):
    done = within(seconds, lambda left: subprocess.run(list(map(str, command)), cwd=folder, capture_output=True, text=True, errors="replace", timeout=left))
    if done.returncode:
        raise ValueError(f"{Path(command[0]).name} {Path(command[-1]).name} ends with {done.returncode}: {(done.stderr or done.stdout)[-200:].strip()}")
    return done


def bytes_in(file):
    """What of a program is code and data, without what only fills its pages."""
    data = file.read_bytes()
    at, n = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    return sum(struct.unpack_from("<Q", data, at + 56 * i + 32)[0] for i in range(n))


def printed(command, seconds=JOB):
    """All that it prints, but for where something lies, which is nobody's business. None: it ends with an error."""
    done = within(seconds, lambda left: subprocess.run(list(map(str, command)), capture_output=True, timeout=left))
    return None if done.returncode else re.sub(r"0x\w+", "", done.stdout.decode("latin1"))


def counted(command, expected):
    """Its instructions, or None where only Valgrind can't run it."""
    done = within(JOB, lambda left: run_callgrind([str(c) for c in command], "/dev/null", timeout=left))
    found = re.search(r"Collected : (\d+)", done.stderr)
    if done.returncode == 0 and found and re.sub(r"0x\w+", "", done.stdout).encode() == expected.encode("latin1").decode("utf8", "replace").encode():
        return int(found[1])
    if printed(command) != expected:
        raise ValueError(f"{' '.join(Path(c).name for c in map(str, command))} goes wrong")


def memory(command):
    """The most that it held, in KB."""
    return min(int(call([WORK / "peak", *command], root).stdout.split()[-1]) for _ in range(3))


def applied(tree, change):
    kind, what = change.split(" ", 1)
    if kind == "patch":
        return call(["patch", "-p1", "-i", Path(what).resolve()], tree)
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
    stage_js(root, tree)
    shutil.copytree(root / "qc", tree / "qc")
    shutil.copytree(root / "tests", tree / "tests")
    if change:
        applied(tree, change)
    call([root / "target/qx", "qx/main.qc", "target/qx"], tree)
    call(["target/qx", "quench/linux.qc", "target/quench"], tree)
    for name, flags in ("check-proofs", ""), ("jones", "(def JS 0) (def HEARS 0) "):
        (tree / f"qc/{name}.qc").write_text(f'{flags}({"own" if flags else "use"} "print/linux-live.qc") (use "../tests/{name}.qc")\n')
        call(["target/qx", f"{name}.qc", f"target/{name}"], tree)
        call([f"target/{name}", *([] if flags else ["../tests/proofs.qc"])], tree)
    return tree


def cost(tree, file, known, some):
    """What one program costs: (group, name) -> number. KNOWN holds what it prints in each mode, and is filled where it is empty: what is wrong before any change is None."""
    quench, name, place = tree / "target/quench", file.stem, tree / "target" / file.stem
    place.mkdir()                                      # all names are equally long, for a program reads its own
    source, out = shutil.copy(file, place), place / "out"
    interpreter = [quench, "--no-jit", source]
    modes = {"interpreter": interpreter, "work": [out], "start": [out]} | ({"default": [quench, source], "start no-jit": interpreter} if some else {})
    try:
        call([quench, "--costs", place / "costs", "aot", source, out], tree)
    except ValueError:
        if known.get("work"):
            raise
        known.update({"work": None, "start": None})
    result = {}
    for mode, command in modes.items():
        command = [*command, *RUNS[mode]]
        if mode not in known:
            try:
                said = printed([*interpreter, *RUNS[mode]], SHORT)
                known[mode] = said if printed(command, SHORT) == said else None
                number = known[mode] and counted(command, known[mode])
            except ValueError:                         # it takes too long to be asked each time
                known[mode] = number = ""
        else:
            number = known[mode] and counted(command, known[mode])
        if number:
            result[mode, name] = number
    if known["work"] is not None:
        visits = sum(event[2] for event in struct.iter_unpack("<5Q", (place / "costs").read_bytes()) if event[0] < 5)
        result |= {("memory", name): memory([out, *RUNS["work"]]), ("bytes", name): bytes_in(out), ("building", name): visits}
    shutil.rmtree(place)
    return result


def costs(tree, known, places=1, best=None):
    """Group -> name -> number, for all programs. BEST: what is worse than that with each SAMPLE-th of them isn't asked further."""
    result = {"bytes": {"qx": bytes_in(tree / "target/qx"), "quench": bytes_in(tree / "target/quench")}}
    files = sorted((WORK / "programs").glob("p*.lua"))
    with ThreadPoolExecutor(places) as pool:
        for part in range(0, len(files), SAMPLE), [k for k in range(len(files)) if k % SAMPLE]:
            for of in pool.map(lambda k: cost(tree, files[k], known.setdefault(files[k].stem, {}), k % SOME == 0), part):
                for (group, name), number in of.items():
                    result.setdefault(group, {})[name] = number
            if best and compared(result, best)[0] > 0:
                break
    return result


def compared(new, old):
    """In millionths, below 0 is better: the mean of the groups' means of the logarithms. Whether nothing is lost that may not be. And what there is to say."""
    ratios = {g: {k: new[g][k] / old[g][k] for k in old[g] if k in new[g]} for g in old}
    ratios["memory"] = {k: 1 if abs(r - 1) < PAGES else r for k, r in ratios["memory"].items()}
    means = {g: math.exp(sum(map(math.log, of.values())) / len(of)) for g, of in ratios.items()}
    of = sorted((r, f"{k} {g}") for g, of in ratios.items() for k, r in of.items())
    return sum(map(math.log, means.values())) / len(means) * 1e6, all(r < (MOST_ONCE if g in ONCE else MOST_ONE) for g, of in ratios.items() for r in of.values()) and max(means.values()) < MOST_LOST, \
        " ".join(f"{g} {100 * m - 100:+.3f}%" for g, m in means.items()) + f", from {of[0][1]} {of[0][0]:.3f} to {of[-1][1]} {of[-1][0]:.3f}"


def tried(change, best, known, judged=False):
    """Its score, whether it is good, what there is to say, and what all costs with it. None: the time was over."""
    try:
        with tempfile.TemporaryDirectory(prefix="try-", dir=WORK, ignore_cleanup_errors=True) as tree:
            now = costs(built(Path(tree), change), known, best=None if judged else best)
        score, allowed, told = compared(now, best)
        return score, allowed and score < -LEAST_WON, told, now
    except Late:
        return None
    except ValueError as why:
        return math.inf, False, str(why).replace("\n", " "), None


def proposed(change, told):
    """A patch for who wants to look at it first."""
    place = WORK / "proposals" / hashlib.sha1(change.encode()).hexdigest()[:12]
    for side in "ab":
        shutil.copytree(root / "qc", place / side / "qc")
    applied(place / "b", change)
    patch = subprocess.run(["diff", "-ru", "a", "b"], cwd=place, capture_output=True, text=True).stdout
    shutil.rmtree(place)
    place.with_suffix(".patch").write_text(f"{change}\n{told}\n{patch}")
    return place.with_suffix(".patch")


def state():
    """What the numbers hold for: all sources, the kit, and the qx that builds the first."""
    files = [*qc_sources(root), *(root / "benches").glob("*.py"), *(root / "tests").glob("*.qc"), root / "bench/callgrind.py", root / "bench/qc_sources.py", root / "benches/peak.c", root / "target/qx"]
    return {
        str(f.relative_to(root)): hashlib.sha1((b"\x01" + f.read_bytes()) if f.is_file() else b"\x00").hexdigest()
        for f in sorted(files)
    }


def candidates(tree):
    call([root / "target/qx", "kit/find.qc", tree / "target/find"], tree)
    worth = {}
    for line in call([tree / "target/find", "quench/linux.qc", "3"], tree, 60).stderr.splitlines():
        if found := re.fullmatch(r"(\d+) (.* => .*?) +; .*", line):
            worth[found[2]] = worth.get(found[2], 0) + int(found[1])
    yield from (f"rule {line}" for line in sorted(worth, key=worth.get, reverse=True))
    for file in PLACES:
        for name, value in NUMBER.findall((tree / file).read_text()):
            yield from (f"number {file} {name} {new}" for step in STEPS if (new := round(int(value) * step)) != int(value))


def found(base):
    """The candidates: searched once for what is there now."""
    if not (held := base / "candidates.txt").exists():
        held.write_text("\n".join(candidates(base)))
    return held.read_text().splitlines()


def based(held):
    """What is measured before any change, or was by an earlier run if nothing has changed since: what the programs print, and what they cost."""
    base, now = WORK / "try-the-kept", state()       # as long a name as those of the others: a program reads its own
    if held.exists() and (said := json.loads(held.read_text()))[2] == now:
        return base, *said[:2]
    shutil.rmtree(WORK)
    base.mkdir(parents=True)
    subprocess.run(["cc", "-O1", "-o", WORK / "peak", root / "benches/peak.c"], check=True)
    built(base)
    (WORK / "programs").mkdir()
    probes.made(base / "target/quench", WORK / "programs", PROGRAMS)
    known = {}
    best = costs(base, known, os.cpu_count())
    held.write_text(json.dumps([known, best, now]))
    print("wrong before any change:", ", ".join(f"{p} {mode}" for p, modes in known.items() for mode, said in modes.items() if said is None) or "nothing", flush=True)
    return base, known, best


def main():
    global DEADLINE
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--seconds", type=int, default=900)
    options.add_argument("--keep", action="store_true", help="put what is good into qc")
    options.add_argument("--forget", action="store_true", help="what was tried and measured")
    options.add_argument("--judge", action="append", help="only says what it thinks of this change, written as in tried.txt, or `patch FILE`")
    options.add_argument("--part", default="1/1", metavar="I/N", help="only each N-th candidate, where N machines share the work; their proposals come together by --from")
    options.add_argument("--from", type=Path, dest="folder", metavar="FOLDER", help="the candidates are the proposals that lie there")
    options = options.parse_args()
    DEADLINE = time.monotonic() + options.seconds
    WORK.mkdir(parents=True, exist_ok=True)
    notes, held = WORK / "tried.txt", WORK / "base.json"
    if options.forget:
        held.unlink(missing_ok=True)
    try:
        base, known, best = based(held)
        seen = notes.read_text() if notes.exists() else ""
        part, parts = map(int, options.part.split("/"))
        new = [p.read_text().splitlines()[0] for p in sorted(options.folder.glob("*.patch"))] if options.folder else found(base)[part - 1::parts]
        new = options.judge or [c for c in new if f"{c}    ; " not in seen]
    except Late:
        sys.exit("there was not even time to measure what is there: more --seconds")
    places = os.cpu_count()
    with ThreadPoolExecutor(places) as pool:
        while new and time.monotonic() < DEADLINE:
            some, new = new[:places], new[places:]
            results, good = list(pool.map(lambda c: tried(c, best, known, options.judge), some)), []
            new = [c for c, r in zip(some, results) if r is None] + new
            for change, (score, fine, told, now) in ((c, r) for c, r in zip(some, results) if r):
                line = f"{change}    ; {score:+.0f} {told}"
                if options.judge:
                    print(line, flush=True)
                elif fine:
                    print(f"{line}    {proposed(change, line)}", flush=True)
                    good.append((score, change, line, now))
                if not options.judge and not (fine and options.keep):
                    print(line, file=notes.open("a"), flush=True)
            if good and options.keep:     # one at a time: two may be worth less together, so the others come again
                score, change, line, best = min(good, key=lambda g: g[0])
                new = [c for _, c, _, _ in good if c != change] + new
                applied(root, change)
                print(f"{line}, kept", file=notes.open("a"), flush=True)
                print(f"kept: {change}", flush=True)
                shutil.rmtree(base)
                base.mkdir()
                DEADLINE = max(DEADLINE, time.monotonic() + JOB)
                built(base)
                held.write_text(json.dumps([known, best, state()]))
    if not options.judge:
        if not new and ", kept\n" in notes.read_text():
            notes.unlink()
            print("all begins anew with what was kept")
        else:
            print(f"{len(new)} changes left to be tried" if new else "nothing is left to be tried. What remains: benches/limit.py")


if __name__ == "__main__":
    main()
