#!/usr/bin/env python3
"""The rows that mix leaves of a program, as C that clang finishes. benches/c.py compares the two; this checks that they do the same.

benches/as_c.py [--suite FOLDER] [GROUP or FILE ...]      groups: tests js awfy v8v7 primitives, all without any; quick, a part of tests

First the table: each kind of row in qc/core/rows.qc needs its C in qc/kit. Then each program is finished both ways, runs, and has to print the same and end
with the same status. A program of quench is finished from two sources of rows: those of the program, and those of our own functions that it reaches.
An object is made once for each text of C and kept: here one for each function, for what is measured one for all that runs often. So only what changed is made.
"""
import argparse
import bisect
import functools
import hashlib
import os
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

root = Path(__file__).resolve().parent.parent
kit = root / "target/c"
OBJECTS = root / "target/c-objects"
DAY = 86400
HEADER = root / "qc/kit/rows.h"
FLAGS = ["-O3", "-march=x86-64-v3", "-ffp-contract=off", "-fno-math-errno", "-fwrapv", "-fno-strict-aliasing", "-fno-builtin", "-fPIE", "-fvisibility=hidden",
         "-fno-stack-protector", "-fno-asynchronous-unwind-tables", "-w", "-Xclang", "-no-enable-noundef-analysis"]
CODE_BELOW = 1 << 28       # the table: an instruction reaches both
CORES = os.cpu_count()


def run(command, **how):
    return subprocess.run(list(map(str, command)), check=True, **how)


@functools.cache
def newest_clang():
    """`preserve_none`, which our calls need, is in clang since 19."""
    for version in range(40, 18, -1):
        if (clang := shutil.which(f"clang-{version}")) and (Path(clang).resolve().parent / "ld.lld").exists():
            return clang


def needed():
    if not newest_clang() or not shutil.which("valgrind"):
        sys.exit("needed: apt-get install valgrind clang-20 lld-20 (19 is the oldest that will do, https://apt.llvm.org has the newest)")


# THE TABLE OF ROWS. What stands only in a step of the interpreter never gets into a finished program: the place of a site, a number at hand, a counted round.
IN_STEPS = {"O-SITE", "O-NUMBER", "O-ROUND"}


def rows_in_c():
    """Each kind of row by number, and the numbers that have their C."""
    text, printer = (root / "qc/core/rows.qc").read_text(), (root / "qc/kit/c.qc").read_text()
    kinds = {int(n): name for name, n in re.findall(r"(\S+) (\d+) \d+", re.search(r"\(def NAMES \"(.*?)\"", text, re.S)[1]) if int(n) < 64}
    core = text[text.index(";; CORE."): text.index(";; How QC text names them")]
    kinds |= {int(n): name for line in core.splitlines() for n, name in re.findall(r"(?:^;; +|  )(\d+) ([^\s,:(]+)", line)}
    kinds |= {int(n): name for name, n in re.findall(r"\(def (O-\w+|GONE) (\d+)\)", text) if int(n) not in kinds or name in IN_STEPS}
    printed = {int(n) for n in re.findall(r"^#define O(\d+)[( ]", HEADER.read_text(), re.M)} | {int(n) for n in re.findall(r"\(= op (\d+)\)", printer)}
    return kinds, printed | {n for n, name in kinds.items() if f"(= op {name})" in printer or name == "call"}        # `callee` knows that one


def table_checked():
    kinds, printed = rows_in_c()
    wanted = {n: name for n, name in kinds.items() if name not in IN_STEPS}
    if missing := {n: name for n, name in wanted.items() if n not in printed}:
        sys.exit("no C in qc/kit for " + ", ".join(f"row {n} `{name}`" for n, name in sorted(missing.items())))
    return len(wanted)


# THE KIT. It prints what mix leaves for a machine that lays no loop out more than once and has no wide registers: both are made of the same rows later.
CHANGES = [("on/x86-64.qc", "(def LANES 4)", "(def LANES 1)"), ("print/x86.qc", "(def LOOP-COPIES 4)", "(def LOOP-COPIES 1)"),
           ("print/print.qc", "(def (print-from ", "(def (printed-from "),
           ("core/read.qc", "(if (load8 WITH-BLOCKS 0)\n          (do (record-cost 10 n (load8 w 16) 0 0) (trace-bytes (load8 w 8) (load8 w 16))))",       # first all names, in order
            '(sys 1 3 (load8 w 8) (load8 w 16)) (sys 1 3 (+ "\\n" 8) 1)'),
           ("qx/image.qc", "(def (image name rooms main gap after start end)", "(def (image name rooms main gap after start end) "
            "(let (r (imaged name rooms main gap after start end)) (do (c-told main gap after end) r)))\n(def (imaged name rooms main gap after start end)")]


def build():
    """Promises target/c/quench, which writes the rows of each program that it finishes, and those of its own functions: these."""
    needed()
    table_checked()
    OBJECTS.mkdir(parents=True, exist_ok=True)
    for folder in ("programs", "small"):
        run(["rm", "-rf", kit / folder])
        (kit / folder).mkdir(parents=True)
    return ThreadPoolExecutor(1).submit(kit_built)


def kit_built():
    for old in OBJECTS.iterdir():
        if old.stat().st_mtime < time.time() - DAY:
            old.unlink()
    sources = [p for p in (root / "qc").rglob("*") if p.is_file() and p != HEADER] + [root / "target/qx", Path(__file__)]
    if not (kit / "quench.rows").exists() or (kit / "quench.rows").stat().st_mtime < max(p.stat().st_mtime for p in sources):
        run(["rm", "-rf", kit / "qc"])
        run(["cp", "-R", root / "qc", kit / "qc"])
        for file, old, new in CHANGES:
            text = (kit / "qc" / file).read_text()
            assert text.count(old) == 1, f"{file}: {old}"
            (kit / "qc" / file).write_text(text.replace(old, new) + ((root / "qc/kit/c.qc").read_text() if file == "qx/image.qc" else ""))
        run([root / "target/qx", "qx/main.qc", kit / "qx"], cwd=kit)
        (kit / "quench.rows").write_text(rows([kit / "qx", "quench/linux.qc", kit / "quench"], kit))
    return Rows((kit / "quench.rows").read_text())


def rows(command, where=root):
    out = Path(f"{command[-1]}.3")
    with open(out, "wb") as file:
        subprocess.run(["sh", "-c", 'exec "$@" 3>&1 >&2', "sh", *map(str, command)], cwd=where, check=True, stdout=file, stderr=subprocess.PIPE)
    text = out.read_text()
    out.unlink()
    return text


FIRST_OWN = 18432          # qc/core/rows.qc
ITEM = re.compile(r"ADDRESS\(A([0-9a-f]+)\)")
CALLED = re.compile(r"\bF(\d+)\(")


class Rows:
    """The functions of one program: their C by the place of their code when it was printed; that place and the one in the image by number; what moved."""

    def __init__(self, text):
        names, _, text = text.partition("@")
        self.names = dict(enumerate(names.split("\n"), FIRST_OWN))
        parts = text.split("\n@")
        head, _, tail = parts[-1].partition("\nEND\n")
        parts[-1] = head + "\nEND"
        self.body = {p[: p.index(" ")]: p[p.index("\n") + 1:] for p in parts}
        self.code, self.moved = {}, []
        for line in tail.splitlines():
            a, *b = line[1:].split()
            if line[0] == "!":
                self.main = int(a)
            elif line[0] == "=":
                self.code[int(a)] = b
            else:
                self.moved.append((int(a, 16), int(b[0], 16)))
        # Texts and objects have numbers in place of addresses: those change whenever something in front of them does.
        self.items = {a: f"A{k}" for k, a in enumerate(sorted(set(ITEM.findall(text)), key=lambda a: int(a, 16)))}

    def went(self, a):
        k = bisect.bisect(self.moved, (a, 1 << 64)) - 1
        return a - self.moved[k][0] + self.moved[k][1]


def segments(image):
    data = image.read_bytes()
    at, count = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    heads = [struct.unpack_from("<IIQQQQQQ", data, at + 56 * i) for i in range(count)]
    return data, [(to, size, lies, size_in) for kind, rights, lies, to, _, size_in, size, _ in heads if not rights & 1]


def in_c(program, system, image, warm):
    """C of all functions that the finished program reaches: what belongs to it and what has an instruction in WARM as one text, each other function as its
    own, and where the image is laid in memory. And the names that the linker gives to addresses."""
    shipped = {final: now for now, final in system.code.values()}
    starts = sorted(int(final, 16) for _, final in program.code.values())
    warm = {starts[bisect.bisect(starts, a) - 1] for a in warm}
    name, body, other = {}, {}, {}        # the function of each number, its rows, and if it seldom runs
    first = {}
    for n, (now, final) in sorted(program.code.items()):
        ours = now not in program.body
        key = (ours, shipped[now] if ours else now)
        name[n] = first.setdefault(key, n)
        if name[n] == n:
            body[n] = (system if ours else program).body[key[1]]
            other[n] = int(final, 16) not in warm
    items, places = {**program.items, **{a: f"B{i[1:]}" for a, i in system.items.items()}}, {}
    data, lies = segments(image)
    table = min(s[0] for s in lies)

    def named(m):
        places[items[m[1]]] = table + program.went(int(m[1], 16))
        return f"ADDRESS({items[m[1]]})"
    body = {n: ITEM.sub(named, text) for n, text in body.items()}
    calls = {n: set(map(int, CALLED.findall(text))) for n, text in body.items()}

    def text_of(these, seen):
        """SEEN: those of them that others call."""
        named = sorted(set().union(these, *(calls[n] for n in these)))
        text = ["#include <rows.h>"] + [f"#define F{n} F{name[n]}" for n in named if name[n] != n]
        text += [("static " if n in these and n not in seen else "") + f"DECLARE(F{n})" for n in sorted({name[n] for n in named})]
        text += [f"extern char {a}[];" for a in sorted({a for n in these for a in re.findall(r"ADDRESS\(([AB]\d+)\)", body[n])})]
        return text + [f"#define NAME F{n}\n{body[n]}\n#undef NAME" for n in these]

    here = [n for n in body if not other[n]]
    lone = [n for n in body if other[n]]
    main = text_of(here, {name[m] for n in lone for m in calls[n]})
    main += [f"DECLARE(F{n})" for n in lone] + ["const struct record records[] = {"]
    for n, (_, final) in program.code.items():
        at = table + 64 * n + 24
        main += [f"{{{n}, F{name[n]}}}," for to, size, start, bytes_ in lies if to <= at < to + bytes_ and struct.unpack_from("<Q", data, start + at - to)[0] == int(final, 16)]
    main += ["{0}};", f"code *const first = F{name[program.main]};"]
    start = [f'#define IMAGE "{image}"', "#include <rows.h>", "const struct segment lies[] = {", *("{%d, %d, %d, %d}," % s for s in lies), "{0}};"]
    return ["\n".join(t) for t in (main, start, *(text_of([n], [n]) for n in lone))], {"T": table, **places}


compilers, finishing, LOCK = ThreadPoolExecutor(CORES), {}, threading.Lock()


@functools.cache
def compiler():
    return [newest_clang(), *FLAGS, HEADER.read_text()]


SELDOM = ["-fno-slp-vectorize"]        # which takes minutes for the joins of our largest functions


def compiled(text, *flags):
    """The object of a text of C, or its promise. Each is made once."""
    name = OBJECTS / hashlib.sha1("\0".join([*compiler(), *flags, text]).encode()).hexdigest()

    def make():
        object_ = name.with_suffix(".o")
        if object_.exists():
            os.utime(object_)
        else:
            new = name.with_suffix(f".{os.getpid()}")
            run([*compiler()[:-1], *flags, f"-I{HEADER.parent}", "-xc", "-", "-c", "-o", new], input=text, text=True, stderr=subprocess.PIPE)
            new.rename(object_)
        return object_
    with LOCK:
        if name not in finishing:
            finishing[name] = compilers.submit(make)
        return finishing[name]


def finished(file, system, warm=lambda image: ()):
    """FILE finished both ways, and its image by the kit with what stands where in it. WARM gives those instructions of an image that run often: clang sees all their functions at once."""
    out = kit / "programs" / str(file.resolve()).replace("/", "_")[-200:]
    aot, image = Path(f"{out}.aot"), Path(f"{out}.image")
    run([root / "target/quench", "aot", file, aot], stderr=subprocess.PIPE)
    system = system.result()
    program = Rows(rows([kit / "quench", "aot", file, image]))
    texts, places = in_c(program, system, image, warm(image))
    Path(f"{out}.c").write_text(texts[0])
    objects = [o.result() for o in [compiled(texts[0]), *(compiled(t, *SELDOM) for t in texts[1:])]]
    run([newest_clang(), "-nostdlib", "-static", "-fuse-ld=lld", *objects, "-o", out, f"-Wl,--image-base={places['T'] - CODE_BELOW}",
         *(f"-Wl,--defsym={name}={at}" for name, at in places.items())], stderr=subprocess.PIPE)
    return aot, out, image, {int(final, 16): system.names.get(n, "the program") for n, (_, final) in program.code.items()}


def reason(wrong):
    if isinstance(wrong, subprocess.CalledProcessError):
        said = (wrong.stderr or "").strip() if isinstance(wrong.stderr or "", str) else wrong.stderr.decode(errors="replace").strip()
        return f"{Path(wrong.cmd[0]).name} ended with {wrong.returncode}: {' '.join(said.splitlines()[:3])[:300]}"
    return f"{type(wrong).__name__}: {wrong}"[:300]


# THE SAME. What a program is given, and where it runs.
LONGEST = 50


def said(program, args, where):
    done = subprocess.run([program, *args], cwd=where, capture_output=True, stdin=subprocess.DEVNULL, timeout=LONGEST)
    return done.returncode, done.stdout, done.stderr.replace(str(program).encode(), b"PROGRAM")


def same(job):
    """What is wrong with one program, or nothing."""
    file, args, where, system = job
    try:
        ways = finished(file, system)[:2]
        places = [tempfile.TemporaryDirectory() for _ in ways]
        for place in places if where else []:
            run(["cp", "-R", f"{where}/.", place.name])
        ours, theirs = (said(way, args, place.name) for way, place in zip(ways, places))
        if where:           # the suite checks itself, and says how long it took and how deep its stack was
            ours, theirs = (re.sub(rb"[0-9.]+", b"", b"%d;%s;%s" % found) for found in (ours, theirs))
        return None if ours == theirs else f"status, output, errors: {theirs!r:.300}, not {ours!r:.300}"
    except (subprocess.SubprocessError, OSError) as wrong:
        return reason(wrong)


SUITE = "attrib big bitwise bwcoercion calls closure code constructs coroutine cstack db errors events files gc gengc goto literals locals math nextvar pm sort strings tpack utf8 vararg verybig"


ARGUMENTS = {"guards": ["no-overflow"], "moved": ["7"], "early": ["q"], "ahead": [], "late": [], "embedded": []}
QUICK = ("threads", "rounds", "ahead", "moved", "cells")
TELLS_TIME = ("ops",)       # what it prints is never the same


def files_of(folder, pattern, *args):
    return [(f, ARGUMENTS.get(f.stem, list(args)), None) for f in sorted((root / folder).glob(pattern)) if f.stem not in TELLS_TIME]


def awfy():
    run([root / "bench/awfy/bundle"], stdout=subprocess.DEVNULL)
    names = [line.split()[0] for line in (root / "bench/awfy/programs.txt").read_text().splitlines()]
    return [(root / f"target/awfy/{name}.lua", ["2", "10" if name == "cd" else "1"], None) for name in names]


def suite(folder):
    place = kit / "suite"
    place.mkdir(exist_ok=True)
    for name in SUITE.split():          # as tests/suite.sh runs it
        text = re.sub(r"\A#.*", "", (folder / f"{name}.lua").read_text(encoding="latin-1"))
        (place / f"run_{name}.lua").write_text("_port=true _soft=true _nomsg=true " + text, encoding="latin-1")
    return [(place / f"run_{name}.lua", [], folder) for name in SUITE.split()]


# Of each group its programs: file, arguments, and the folder that it needs a copy of.
GROUPS = {
    "quick": lambda: [job for job in files_of("tests", "*.lua", "x") if job[0].stem in QUICK],
    "tests": lambda: files_of("tests", "*.lua", "x"),
    "js": lambda: files_of("tests", "*.js", "one"),
    "awfy": awfy,
    "v8v7": lambda: files_of("bench/v8v7", "*.js", "1"),
    "primitives": lambda: files_of("benches/primitives", "*.lua", "3") + files_of("benches/primitives", "*.js", "3"),
}


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--suite", type=Path, metavar="FOLDER", help="the group suite: lua-5.4.6-tests of https://www.lua.org/tests")
    options.add_argument("--if-clang", action="store_true", help="only say so where there is no clang")
    options.add_argument("what", nargs="*")
    options = options.parse_args()
    if options.if_clang and not newest_clang():
        return print("C: skipped, no clang")
    print(f"rows: {table_checked()} kinds, each has its C")
    system = build()
    names = options.what if options.suite or options.what else [name for name in GROUPS if name != "quick"]
    chosen = {name: GROUPS[name]() for name in names if name in GROUPS}
    if options.suite:
        chosen["suite"] = suite(options.suite)
    if files := [Path(f) for f in options.what if f not in GROUPS]:
        chosen["files"] = [(f, ARGUMENTS.get(f.stem, ["3"]), None) for f in files]
    bad = 0
    with ThreadPoolExecutor(CORES) as pool:
        for name, jobs in chosen.items():
            wrong = list(pool.map(same, [(*job, system) for job in jobs]))
            print(f"{name}: {wrong.count(None)} of {len(jobs)} do the same")
            for (file, *_), why in zip(jobs, wrong):
                if why:
                    print(f"  {file.name}: {why}")
            bad += len(jobs) - wrong.count(None)
    return bool(bad)


if __name__ == "__main__":
    sys.exit(main())
