#!/usr/bin/env python3
"""THE LOOP: programs by chance, each finished by `quench aot` and, from the same rows, by clang (as_c.py). Where C is faster there is waste to find.

benches/c.py                 a round: its numbers, what changed since the state that was accepted, and the causes of the losses, the heaviest first, each
                             with the smallest program that shows it and both machine codes of what runs most there
benches/c.py --accept        the same, and then this quench is the one to compare with, and the next round has other programs (--seed N takes those of N)
benches/c.py FILE.lua ...    these programs; the first argument of each says how many rounds it runs

TIME DECIDES: clang lays loops out several times and uses wide registers, which may be more instructions in less time. Where both take the same time within
NOISE, the instructions tell. Time is that of the processor, and counts only if it comes again: a busy machine gives no loss, but a `?`.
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
from time import monotonic
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from as_c import CORES, OBJECTS, build, finished, kit, reason, root, run
from programs import CELLS, ROW, program

sys.path.insert(0, str(root / "bench"))
from callgrind import run_callgrind

ACCEPTED = root / "target/c-accepted"        # the quench of that state, and the seed of the round behind it
ROUNDS = 5000           # that are counted
START = ROUNDS // 50    # what runs less often belongs to no round
OFTEN = ROUNDS // 8     # less is no loop any more
TIMED, PACE = 0.01, 7e9     # seconds that a program runs when it is timed, or longer: no processor has more instructions in one
CLOSE, TRIES = 1.03, 40     # its three best times are that near to each other, or it runs again, up to so many times
NOISE = 1.05            # what counts as a loss


def known(facts, make):
    """What was found out is kept by all that it depends on."""
    place = OBJECTS / (hashlib.sha1(repr(facts).encode()).hexdigest() + ".json")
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
    said, often = known(("count", ROUNDS, file.read_bytes()), count)
    return said, {at: n for at, n in often if n > START}


def often_run(image):
    return [a for a, n in counted(image)[1].items() if n >= OFTEN]


def seconds(file, rounds):
    """What the processor worked for it, whoever else it worked for meanwhile."""
    child = os.posix_spawn(file, [str(file), str(rounds)], {}, file_actions=[(os.POSIX_SPAWN_OPEN, 1, "/dev/null", os.O_WRONLY, 0)])
    _, status, used = os.wait4(child, 0)
    if status:
        raise subprocess.CalledProcessError(status, [file])
    return used.ru_utime + used.ru_stime


def alone():
    """Does nobody else work at the moment? Who shares a core takes away what wide code needs most: then another one wins."""
    return Path("/proc/loadavg").read_text().split()[3].startswith("1/")


def best(files, rounds):
    """Of each file the least time of several runs, in turn; None as long as the best ones are not near to each other. Only what runs alone counts."""
    runs = [[] for _ in files]
    for _ in range(TRIES):
        pair = [alone() and seconds(file, rounds) for file in files]
        if all(pair) and alone():
            for times, time in zip(runs, pair):
                times.append(time)
            if len(runs[0]) >= 4 and all(sorted(r)[2] < min(r) * CLOSE for r in runs):
                return [min(r) for r in runs]
    return None


def timed(files, work, hot):
    """Nanoseconds of a round of each, or None. HOT: what they do all the time, which is measured once, wherever it lies."""
    def measure():
        rounds = max(ROUNDS, int(TIMED * PACE / work))
        long, idle = best(files, rounds), [min(seconds(f, 1) for _ in range(3)) for f in files]
        return long and [max(a - b, 1e-9) / rounds * 1e9 for a, b in zip(long, idle)]
    return known(("time", *map(placeless, hot)), measure)


def placeless(lines):
    return [(often, re.sub(r"0x[0-9a-f]{5,}.*", "", code)) for often, _, code in lines]


# WHAT DIFFERS. An instruction is of the first kind that it fits. The number is about what one more of it costs.
KINDS = [("divide whole numbers", 10, r"i?div"), ("divide floats", 6, r"vdiv|vsqrt"), ("call", 3, r"call|ret|push|pop"), ("spill", 1.5, r"\S+ .*\((%rsp|%r15|%r12)\)"), ("branch", 1, r"j"),
         ("convert", 2, r"vcvt|vround|vmov[qd] "), ("multiply", 2, r"v?i?mul"), ("constant", 0.5, r"mov(abs)? +\$|lea +0x\w+\(%rip|lea +0x\w+\(%rip"), ("move", 0.3, r"v?mov\w* +%\w+,%\w+$"),
         ("load or store", 1.5, r"v?mov.*\("), ("compare", 0.5, r"cmp|test|v?u?comis|set|cmov|bt"), ("float", 2, r"v?(add|sub|min|max|and|or|xor)[ps]?[sd]? .*mm"), ("whole number", 0.5, r"")]
APART = 512             # bytes between two stretches of code
LEAST = 0.3             # more of a kind is a cause
WIDE = re.compile(r"v(add|sub|mul|div|sqrt|cmp|round|cvt\w*|min|max)p[sd] |vp(add|sub|mul|and|or|xor|s[lr]l|cmp|min|max)\w* ")


def hottest(file, often):
    """The code that runs at least a third as often as what runs most: how often a round comes to it, where it stands, what it is."""
    data = file.read_bytes()
    most = max(max(often.values()), OFTEN)
    hot = {a for a, n in often.items() if n * 3 >= most}
    head, count = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    lines = []
    for i in range(count):
        kind, rights, lies, to, _, size, _, _ = struct.unpack_from("<IIQQQQQQ", data, head + 56 * i)
        here = sorted(a for a in hot if to <= a < to + size) if rights & 1 and kind == 1 else []
        starts = [a for a, before in zip(here, [-APART, *here]) if a - before >= APART]           # each stretch by itself: to read all code takes longer than all the rest
        for start, end in zip(starts, [*starts[1:], 1 << 63]):
            stop = max(a for a in here if a < end) + 15
            text = run(["objdump", "-D", "-b", "binary", "-m", "i386:x86-64", "--no-show-raw-insn", f"--adjust-vma={to - lies}", f"--start-address={start}", f"--stop-address={stop}", file], capture_output=True, text=True).stdout
            lines += [(often[int(m[1], 16)] / ROUNDS, int(m[1], 16), m[2]) for m in re.finditer(r"^\s*([0-9a-f]+):\s+(.*?)\s*$", text, re.M) if start <= int(m[1], 16) < end and int(m[1], 16) in hot]
    return lines


def shapes(lines, kind):
    """The instructions of one kind without their registers and numbers."""
    found = Counter()
    for often, _, code in lines:
        if kind == next(kind for kind, _, looks in KINDS if re.match(looks, code)):
            found[re.sub(r"%[xy]mm\d+", "%f", re.sub(r"%(?![xy]mm)\w+", "%r", re.sub(r"(?<![\w%])-?(0x)?[0-9a-f]+(?=[(,]|$)", "n", code)))] += often
    return found


def work(lines):
    """How much of each kind a round does."""
    kinds = Counter()
    for often, _, code in lines:
        kinds[next(kind for kind, _, looks in KINDS if re.match(looks, code))] += often
    return kinds


def accepted(file):
    """What the accepted quench makes of it, or None."""
    old = ACCEPTED / hashlib.sha1(file.read_bytes()).hexdigest()
    if (ACCEPTED / "quench").exists() and not old.exists():
        run([ACCEPTED / "quench", "aot", file, old], stderr=subprocess.PIPE)
    return old if old.exists() else None


class Measured:
    """One program, finished both ways and by the accepted quench. WHERE it runs most, and how much MORE of each kind it does than C, by what that costs."""

    def __init__(self, file, system, before=lambda file: None):
        self.file, self.wrong, self.time, self.before = file, None, None, None
        try:
            self.old = before(file)
            self.aot, self.c, image, names = finished(file, system, often_run)
            (said, ours), (told, theirs) = counted(self.aot), counted(self.c)
            if said != told:
                raise subprocess.SubprocessError(f"prints {told!r}, not {said!r}")
            self.work = [sum(often.values()) / ROUNDS for often in (ours, theirs)]
            self.hot = hottest(self.aot, ours), hottest(self.c, theirs)
            self.where, self.more = self.why(counted(image)[1], names)
            if self.old:
                often = counted(self.old)[1]
                self.old_work, self.old_hot = sum(often.values()) / ROUNDS, hottest(self.old, often)
        except (subprocess.SubprocessError, OSError) as wrong:
            self.wrong = reason(wrong)

    def why(self, often, names):
        ours, theirs = map(work, self.hot)
        more = {kind: (ours[kind] - theirs[kind]) * price for kind, price, _ in KINDS if (ours[kind] - theirs[kind]) * price > LEAST}
        if any(WIDE.match(code) for _, _, code in self.hot[1]) and not any(WIDE.match(code) for _, _, code in self.hot[0]):
            more = {"wide registers": sum(more.values())}         # the rest follows from that
        starts, where = sorted(names), Counter()
        for at, n in often.items():
            where[names[starts[max(bisect.bisect(starts, at) - 1, 0)]]] += n
        return where.most_common(1)[0][0], more or {"order": 1}

    def causes(self):
        """What is lost, as a logarithm, by kind."""
        return {(self.where, kind): math.log(self.loss()) * more / sum(self.more.values()) for kind, more in self.more.items()}

    def measure(self):
        self.time = timed([self.aot, self.c], self.work[0], self.hot)
        if self.old and placeless(self.hot[0]) != placeless(self.old_hot):
            self.before = timed([self.aot, self.old], self.work[0], [self.hot[0], self.old_hot])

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
SAID = 10               # causes


def smaller(text):
    """What may be tried, the largest cuts first."""
    lines = text.splitlines(True)
    for k, line in enumerate(lines):
        if not line.startswith(("local rounds", "for i", "end", "return", "print", "local function hot")):
            yield "".join(lines[:k] + lines[k + 1:])
    loop, end = text.find("for i ="), text.find("return total")
    for m in sorted(re.finditer(r"\((?:[^()]|\((?:[^()]|\([^()]*\))*\))*\)", text), key=lambda m: m.start() - m.end()):
        if loop < m.start() < end and m[0] not in {f"({a})" for a in SMALL}:
            for atom in SMALL:
                yield f"{text[:m.start()]}({atom}){text[m.end():]}"
    for m in re.finditer(r"(?<!\w)\((\w+|[\w.]+\[[^][]*\])\)", text):
        yield text[:m.start()] + m[1] + text[m.end():]


def shrunk(row, kind, system):
    """A smaller text than that of ROW."""
    place = kit / "small"

    def shows(text):
        file = place / f"{row.file.stem}-{hashlib.sha1(text.encode()).hexdigest()[:8]}.lua"
        file.write_text(text)
        new = Measured(file, system)
        for made in (kit / "programs").glob(f"*{file.name}*"):
            made.unlink()
        return new if not new.wrong and new.where == row.where and new.more.get(kind, 0) >= row.more[kind] * KEEPS else None
    best_, tried = row, {row.file.read_text()}
    with ThreadPoolExecutor(CORES) as pool:
        while True:
            jobs = [t for t in dict.fromkeys(smaller(best_.file.read_text())) if t not in tried]
            for k in range(0, len(jobs), CORES):
                tried |= set(jobs[k: k + CORES])
                if found := [new for new in pool.map(shows, jobs[k: k + CORES]) if new]:
                    best_ = min(found, key=lambda new: new.file.stat().st_size)
                    break
            else:
                return best_.file.read_text()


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
    options.add_argument("--programs", type=int, default=16)
    options.add_argument("--seed", type=int)
    options.add_argument("--accept", action="store_true")
    options.add_argument("--show", type=int, default=1, help="how many causes are shown with their smallest program")
    options.add_argument("files", nargs="*", type=Path)
    options = options.parse_args()
    clock = [("start", monotonic())]

    def done(what):
        clock.append((what, monotonic()))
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
        all_ = list(pool.map(lambda file: Measured(file, system, accepted), files))
    rows = [row for row in all_ if not row.wrong]
    done("finishing and counting")
    for row in rows:
        row.measure()
    done("timing")
    rows.sort(key=Measured.loss, reverse=True)
    for row in rows:
        took = f"{row.time[0] / row.time[1]:5.2f}   ({row.time[0]:.1f} / {row.time[1]:.1f} ns)" if row.time else "    ?"
        print(f"{row.file.stem:<12} instructions {row.work[0] / row.work[1]:5.2f}   ({row.work[0]:.1f} / {row.work[1]:.1f})   time {took}   {max(row.more, key=row.more.get)} in {row.where}")
    sure = [row for row in rows if row.time]
    lost = [row for row in rows if row.loss() >= NOISE]
    print(f"ours / C, geometric mean: time {mean([row.time[0] / row.time[1] for row in sure]):.3f} of {len(sure)}, instructions {mean([row.work[0] / row.work[1] for row in rows]):.3f}; "
          f"{sum(row.loss() > NOISE for row in rows)} of {len(rows)} take more than {NOISE} of the time, {sum(row.loss() == NOISE for row in rows)} only of the instructions")
    if changed := [row for row in rows if row.old and abs(math.log(row.change())) > 0.005]:
        print("since the accepted state, time and instructions, now / then: " + ", ".join(f"{row.file.stem} {row.before[0] / row.before[1] if row.before else 1:.2f} {row.work[0] / row.old_work:.2f}" for row in sorted(changed, key=Measured.change, reverse=True)))
    causes = defaultdict(dict)
    for row in lost:
        for cause, share in row.causes().items():
            causes[cause][row] = share
    whole = sum(math.log(row.loss()) for row in lost)
    for k, ((where, kind), those) in enumerate(sorted(causes.items(), key=lambda c: -sum(c[1].values()))[:SAID]):
        print(f"{k + 1}. {kind} in {where}: {sum(those.values()) / whole:.0%} of what is lost, in {len(those)} programs: {', '.join(row.file.stem for row in sorted(those, key=those.get, reverse=True))}")
        differs = sum((shapes(row.hot[0], kind) - shapes(row.hot[1], kind) for row in those), Counter())
        print("     " + ", ".join(f"{' '.join(shape.split())} +{often:.1f}" for shape, often in differs.most_common(4)))
        if k < options.show:
            row = max(those, key=those.get)
            file = kit / "small" / f"{row.file.stem} {kind}.lua".replace(" ", "-")
            file.write_text(known(("small", kind, KEEPS, row.file.read_text(), row.aot.read_bytes(), row.c.read_bytes()), lambda: shrunk(row, kind, system)))
            shown(Measured(file, system))
    done("the smallest program")
    print("seconds: " + ", ".join(f"{what} {b - a:.1f}" for (_, a), (what, b) in zip(clock, clock[1:])))
    for row in all_:
        if row.wrong:
            print(f"{row.file}: {row.wrong}")
    if options.accept:
        run(["rm", "-rf", ACCEPTED])
        ACCEPTED.mkdir()
        run(["cp", root / "target/quench", ACCEPTED / "quench"])
        last.write_text(str(seed))
    return any(row.wrong for row in all_)


if __name__ == "__main__":
    sys.exit(main())
