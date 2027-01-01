#!/usr/bin/env python3
"""THE LOOP: programs by chance, each finished by `quench aot` and, from the same rows, by clang (as_c.py). Where C is faster there is waste to find.

benches/c.py                 a round: its numbers, what changed since the state that was accepted, and the causes of the losses, the heaviest first, each
                             with the smallest program that shows it and both machine codes of what runs most there
benches/c.py --accept        the same, and then this quench is the one to compare with, and the next round has other programs (--seed N takes those of N)
benches/c.py FILE.lua ...    these programs; the first argument of each says how many rounds it runs

TIME DECIDES: clang lays loops out several times and uses wide registers, which may be more instructions in less time. Where both take the same time within
NOISE, the instructions tell. Time is that of the processor, and counts only once its best is met twice: a busy machine gives no loss, but a `?`.
C sees only the rows that mix has left: where both are slow, this can't say so.
"""
import argparse
import bisect
import hashlib
import json
import math
import os
import re
import struct
import subprocess
import sys
import tempfile
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from as_c import CORES, OBJECTS, build, finished, kit, reason, root, run
from programs import CELLS, ROW, program

sys.path.insert(0, str(root / "bench"))
from callgrind import run_callgrind

ACCEPTED = root / "target/c-accepted"        # the quench of that state, and the seed of the round behind it
ROUNDS = 20000          # that are counted
OFTEN = ROUNDS // 8     # less is no loop any more
TIMED = 0.008           # seconds that a program runs at least when it is timed
CLOSE, TRIES = 1.01, 24 # its two best times are that near to each other, or it runs again, up to so many times
NOISE = 1.05            # what counts as a loss


def known(what, files, make):
    """What was found out about programs is kept by what is in them."""
    place = OBJECTS / (hashlib.sha1("\0".join([what, *(hashlib.sha1(f.read_bytes()).hexdigest() for f in files)]).encode()).hexdigest() + ".json")
    if place.exists():
        os.utime(place)
        return json.loads(place.read_text())
    found = make()
    if found is not None:
        place.write_text(json.dumps(found))
    return found


def counted(file):
    """What ROUNDS of it print, and how often each instruction runs."""
    def count():
        with tempfile.NamedTemporaryFile() as out:
            done = run_callgrind([file, str(ROUNDS)], out.name, extra=["--dump-instr=yes"])
            done.check_returncode()
            text = Path(out.name).read_text()
        often, at, skip = Counter(), 0, False
        for line in text.splitlines():
            if line.startswith("calls="):
                skip = True             # the line behind says what the called one costs
            elif m := re.match(r"(0x[0-9a-f]+|\+[0-9]+|-[0-9]+|\*) \S+ (\d+)$", line):
                at = int(m[1], 16) if m[1][0] == "0" else at if m[1] == "*" else at + int(m[1])
                if not skip:
                    often[at] += int(m[2])
                skip = False
        return done.stdout, list(often.items())
    said, often = known("count", [file], count)
    return said, dict(often)


def often_run(image):
    return [a for a, n in counted(image)[1].items() if n >= OFTEN]


def seconds(file, rounds):
    """What the processor worked for it, whoever else it worked for meanwhile."""
    child = os.posix_spawn(file, [str(file), str(rounds)], {}, file_actions=[(os.POSIX_SPAWN_OPEN, 1, "/dev/null", os.O_WRONLY, 0)])
    _, status, used = os.wait4(child, 0)
    if status:
        raise subprocess.CalledProcessError(status, [file])
    return used.ru_utime + used.ru_stime


def best(files, rounds):
    """Of each file the least time of several runs, in turn; None if the least is not met twice."""
    runs = [[] for _ in files]
    while len(runs[0]) < 3 or any(sorted(r)[1] > min(r) * CLOSE for r in runs):
        if len(runs[0]) == TRIES:
            return None
        for file, times in zip(files, runs):
            times.append(seconds(file, rounds))
    return [min(r) for r in runs]


def timed(files):
    """Nanoseconds of a round of each, or None."""
    def measure():
        rounds = ROUNDS
        while seconds(files[0], rounds) < TIMED and rounds < 1 << 30:
            rounds *= 2
        long, idle = best(files, rounds), [min(seconds(f, 1) for _ in range(4)) for f in files]
        return long and [max(a - b, 1e-9) / rounds * 1e9 for a, b in zip(long, idle)]
    return known("time", files, measure)


# WHAT DIFFERS. An instruction is of the first kind that it fits. The number is about what one more of it costs.
KINDS = [("divide", 10, r"v?i?div|v?sqrt"), ("call", 3, r"call|ret|push|pop"), ("spill", 1.5, r"\S+ .*\((%rsp|%r15|%r12)\)"), ("branch", 1, r"j"),
         ("convert", 2, r"vcvt|vround|vmov[qd] "), ("multiply", 2, r"v?i?mul"), ("constant", 0.5, r"mov(abs)? +\$|lea +0x\w+\(%rip|lea +0x\w+\(%rip"), ("move", 0.3, r"v?mov\w* +%\w+,%\w+$"),
         ("load or store", 1.5, r"v?mov.*\("), ("compare", 0.5, r"cmp|test|v?u?comis|set|cmov|bt"), ("float", 2, r"v?(add|sub|min|max|and|or|xor)[ps]?[sd]? .*mm"), ("whole number", 0.5, r"")]
LEAST = 0.3             # more of a kind is a cause
WIDE = re.compile(r"%ymm|^v\w+p[sd] |^vp")


def hottest(file, often):
    """The code that runs at least a third as often as what runs most: how often a round comes to it, where it stands, what it is."""
    data = file.read_bytes()
    most = max(max(often.values()), OFTEN)
    hot = sorted(a for a, n in often.items() if n * 3 >= most)
    head, count = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    lines = []
    for i in range(count):
        kind, rights, lies, to, _, size, _, _ = struct.unpack_from("<IIQQQQQQ", data, head + 56 * i)
        if rights & 1 and kind == 1 and (here := [a for a in hot if to <= a < to + size]):
            text = run(["objdump", "-D", "-b", "binary", "-m", "i386:x86-64", "--no-show-raw-insn", f"--adjust-vma={to - lies}", f"--start-address={here[0]}", f"--stop-address={here[-1] + 15}", file], capture_output=True, text=True).stdout
            lines += [(often[int(m[1], 16)] / ROUNDS, int(m[1], 16), m[2]) for m in re.finditer(r"^\s*([0-9a-f]+):\s+(.*?)\s*$", text, re.M) if int(m[1], 16) in set(hot)]
    return lines


def work(lines):
    """How much of each kind a round does."""
    kinds = Counter()
    for often, _, code in lines:
        kinds[next(kind for kind, _, looks in KINDS if re.match(looks, code))] += often
    return kinds


class Measured:
    """One program, finished both ways and by the accepted quench. CAUSE: where it runs most, and of what it does most more than C."""

    def __init__(self, file, system):
        self.file, self.wrong, self.time, self.before = file, None, None, None
        try:
            self.aot, self.c, image, names = finished(file, system, often_run)
            (said, ours), (told, theirs) = counted(self.aot), counted(self.c)
            if said != told:
                raise subprocess.SubprocessError(f"prints {told!r}, not {said!r}")
            self.work = [sum(often.values()) / ROUNDS for often in (ours, theirs)]
            self.hot = hottest(self.aot, ours), hottest(self.c, theirs)
            self.cause, self.more = self.why(counted(image)[1], names)
            self.old = Path(f"{self.aot}.before")
            if (ACCEPTED / "quench").exists():
                run([ACCEPTED / "quench", "aot", file, self.old], stderr=subprocess.PIPE)
            if not self.old.exists() or self.old.read_bytes() == self.aot.read_bytes():
                self.old = None
            else:
                self.old_work = sum(counted(self.old)[1].values()) / ROUNDS
        except (subprocess.SubprocessError, OSError) as wrong:
            self.wrong = reason(wrong)

    def why(self, often, names):
        ours, theirs = map(work, self.hot)
        more = {kind: (ours[kind] - theirs[kind]) * price for kind, price, _ in KINDS}
        kind = max(more, key=more.get)
        if any(WIDE.search(code) for _, _, code in self.hot[1]) and not any(WIDE.search(code) for _, _, code in self.hot[0]):
            kind, more["wide registers"] = "wide registers", sum(more.values())
        elif more[kind] < LEAST:
            kind = "order"
        starts, where = sorted(names), Counter()
        for at, n in often.items():
            where[names[starts[max(bisect.bisect(starts, at) - 1, 0)]]] += n
        return (where.most_common(1)[0][0], kind), more.get(kind, 0)

    def measure(self):
        self.time = timed([self.aot, self.c])
        if self.old:
            self.before = timed([self.aot, self.old])

    def loss(self):
        return judged(self.time, *self.work)

    def change(self):
        return judged(self.before, self.work[0], self.old_work)


def judged(time, *work):
    by_time, by_work = time[0] / time[1] if time else 1, work[0] / work[1]
    return by_time if max(by_time, 1 / by_time) > NOISE else min(max(by_work, 1 / NOISE), NOISE)


# THE SMALLEST PROGRAM that shows a cause: lines go, and what stands in brackets becomes a name, as long as the same is lost at the same place.
SMALL = ("i", "x", "s")
KEEPS = 0.6             # of what it lost


def smaller(text):
    """What may be tried, the largest cuts first."""
    lines = text.splitlines(True)
    for k, line in enumerate(lines):
        if not line.startswith(("local rounds", "for i", "end", "return", "print", "local function hot")):
            yield "".join(lines[:k] + lines[k + 1:])
    for m in sorted(re.finditer(r"\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)", text), key=lambda m: m.start() - m.end()):
        if m.start() > text.index("for i =") and m[0] not in {f"({a})" for a in SMALL}:
            for atom in SMALL:
                yield f"{text[:m.start()]}({atom}){text[m.end():]}"
    for m in re.finditer(r"\((\w+|[\w.]+\[[^][]*\])\)", text):
        yield text[:m.start()] + m[1] + text[m.end():]


def shrunk(row, system):
    """ROW with a smaller text."""
    place = kit / "small"
    place.mkdir(exist_ok=True)

    def shows(job):
        k, text = job
        file = place / f"{row.file.stem}-{k}.lua"
        file.write_text(text)
        new = Measured(file, system)
        return new if not new.wrong and new.cause == row.cause and new.more >= row.more * KEEPS else None
    best_, tried = row, {row.file.read_text()}
    with ThreadPoolExecutor(CORES) as pool:
        while True:
            jobs = [(len(tried) + k, t) for k, t in enumerate(dict.fromkeys(smaller(best_.file.read_text()))) if t not in tried]
            for k in range(0, len(jobs), CORES):
                tried |= {t for _, t in jobs[k: k + CORES]}
                if found := [new for new in pool.map(shows, jobs[k: k + CORES]) if new]:
                    best_ = min(found, key=lambda new: new.file.stat().st_size)
                    break
            else:
                return best_


def shown(row):
    left, right = ([f"{often:7.2f} {at & 0xffffff:6x} " + re.sub(r"0x[0-9a-f]{9,}", lambda m: hex(int(m[0], 16) & 0xffffff), code) for often, at, code in side] for side in row.hot)
    print(f"     {row.file}: {row.work[0]:.1f} instructions a round, in C {row.work[1]:.1f}")
    print("".join(f"     | {line}\n" for line in row.file.read_text().splitlines()), end="")
    for k in range(max(len(left), len(right))):
        print(f"{(left[k] if k < len(left) else ''):<72.71}{right[k] if k < len(right) else ''}".rstrip())


def mean(numbers):
    return math.exp(sum(map(math.log, numbers)) / max(len(numbers), 1))


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--programs", type=int, default=24)
    options.add_argument("--seed", type=int)
    options.add_argument("--accept", action="store_true")
    options.add_argument("--show", type=int, default=1, help="how many causes are shown with their smallest program")
    options.add_argument("files", nargs="*", type=Path)
    options = options.parse_args()
    system = build()
    last = ACCEPTED / "seed"
    seed = options.seed or (int(last.read_text()) + 1 if last.exists() else 1)
    files = options.files
    if not files:
        (kit / "lua").mkdir(exist_ok=True)
        files = [kit / "lua" / f"p{seed}-{k}.lua" for k in range(options.programs)]
        for k, file in enumerate(files):
            file.write_text(program(k, seed, options.programs))
        print(f"seed {seed}: {min(seed * options.programs * CELLS, len(ROW))} of {len(ROW)} cells (operation on a kind of value x way of the value) had their turn")
    with ThreadPoolExecutor(CORES) as pool:
        all_ = list(pool.map(lambda file: Measured(file, system), files))
    rows = [row for row in all_ if not row.wrong]
    for row in rows:
        row.measure()
    rows.sort(key=Measured.loss, reverse=True)
    for row in rows:
        time = f"{row.time[0] / row.time[1]:5.2f}   ({row.time[0]:.1f} / {row.time[1]:.1f} ns)" if row.time else "    ?"
        print(f"{row.file.stem:<12} instructions {row.work[0] / row.work[1]:5.2f}   ({row.work[0]:.1f} / {row.work[1]:.1f})   time {time}   {row.cause[1]} in {row.cause[0]}")
    sure = [row for row in rows if row.time]
    lost = [row for row in rows if row.loss() >= NOISE]
    print(f"ours / C, geometric mean: time {mean([row.time[0] / row.time[1] for row in sure]):.3f} of {len(sure)}, instructions {mean([row.work[0] / row.work[1] for row in rows]):.3f}; "
          f"{len(lost)} of {len(rows)} lose more than {NOISE}")
    if changed := [row for row in rows if row.old]:
        print(f"since the accepted state {len(changed)} have other code: " + ", ".join(f"{row.file.stem} {row.change():.2f}" for row in sorted(changed, key=Measured.change, reverse=True)))
    causes = defaultdict(list)
    for row in lost:
        causes[row.cause].append(row)
    ranked = sorted(causes.items(), key=lambda c: -sum(math.log(row.loss()) for row in c[1]))
    for k, ((where, kind), those) in enumerate(ranked):
        print(f"{k + 1}. {kind} in {where}: {len(those)} programs, x {mean([row.loss() for row in those]):.2f}: {', '.join(row.file.stem for row in those)}")
        if k < options.show:
            shown(shrunk(min(those, key=lambda row: len(row.file.read_text())), system))
    for row in all_:
        if row.wrong:
            print(f"{row.file}: {row.wrong}")
    if options.accept:
        ACCEPTED.mkdir(exist_ok=True)
        run(["cp", root / "target/quench", ACCEPTED / "quench"])
        last.write_text(str(seed))
    return any(row.wrong for row in all_)


if __name__ == "__main__":
    sys.exit(main())
