#!/usr/bin/env python3
"""The finished program against the same rows in C: what does clang make better than mix and the printer?

benches/c.py [--programs N] [--seed S] [--part I/K] [--show M]    N programs by chance (programs.py), or part I of K of them
benches/c.py --show 1 FILE.lua ...                                these programs; the first argument of each says how many rounds it runs
benches/c.py --same [FILE.lua ...]                                only whether both print the same
Needs a clang that knows `preserve_none` (19 or later), lld, valgrind and objdump.

For each the instructions of a round and the time of it, finished / C, and for the M worst both machine codes of what runs most, side by side.
TIME DECIDES: clang lays loops out several times and uses wide registers, which may be more instructions in less time. Where both take the same time within
NOISE, which is what a busy machine adds, the instructions tell. C sees only the rows that mix has left: where both are slow, this can't say so.
"""
import argparse
import bisect
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from programs import program

root = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(root / "bench"))
from callgrind import run_callgrind
kit = root / "target/c"
KNOWS = "#if !__has_attribute(preserve_none)\n#error too old\n#endif"
CLANG = next((c for c in ["clang", *(f"clang-{n}" for n in range(30, 18, -1))] if shutil.which(c) and not subprocess.run([c, "-fsyntax-only", "-xc", "-"], input=KNOWS, text=True, stderr=subprocess.DEVNULL).returncode), None)
OPTIONS = ["-O3", "-march=x86-64-v3", "-ffp-contract=off", "-fno-math-errno", "-fwrapv", "-fno-strict-aliasing", "-fno-builtin", "-fPIE",
         "-fno-stack-protector", "-fno-asynchronous-unwind-tables", "-w", "-Xclang", "-no-enable-noundef-analysis", "-nostdlib", "-static", "-fuse-ld=lld"]
CODE_BELOW = 1 << 28       # the table: an instruction reaches both


def run(command, **how):
    return subprocess.run(list(map(str, command)), check=True, **how)


# The sources with the C printer in them. It prints what mix leaves for a machine that lays no loop out more than once and has no wide registers:
# both are made of the same rows later.
CHANGES = [("on/x86-64.qc", "(def LANES 4)", "(def LANES 1)"), ("print/x86.qc", "(def LOOP-COPIES 4)", "(def LOOP-COPIES 1)"),
           ("print/print.qc", "(def (print-from ", "(def (printed-from "),
           ("qx/image.qc", "(def (image name rooms main gap after start end)", "(def (image name rooms main gap after start end) "
            "(let (r (imaged name rooms main gap after start end)) (do (c-told main gap after end) r)))\n(def (imaged name rooms main gap after start end)")]


def build():
    """target/c/quench, which writes the rows of each program that it finishes, and those of its own functions."""
    sources = [p for p in (root / "qc").rglob("*") if p.is_file()] + [root / "target/qx", Path(__file__)]
    if (kit / "quench.rows").exists() and (kit / "quench.rows").stat().st_mtime > max(p.stat().st_mtime for p in sources):
        return
    run(["rm", "-rf", kit])
    kit.mkdir(parents=True)
    run(["cp", "-R", root / "qc", kit / "qc"])
    for file, old, new in CHANGES:
        text = (kit / "qc" / file).read_text()
        assert text.count(old) == 1, f"{file}: {old}"
        (kit / "qc" / file).write_text(text.replace(old, new) + ((root / "qc/kit/c.qc").read_text() if file == "qx/image.qc" else ""))
    run([root / "target/qx", "qx/main.qc", kit / "qx"], cwd=kit)
    (kit / "quench.rows").write_text(rows([kit / "qx", "quench/linux.qc", kit / "quench"], kit))


def rows(command, where=root):
    out = Path(f"{command[-1]}.3")
    with open(out, "wb") as file:
        run(["sh", "-c", 'exec "$@" 3>&1 >&2', "sh", *command], cwd=where, stdout=file)
    text = out.read_text()
    out.unlink()
    return text


class Rows:
    """The functions of one program: their C by the place of their code when it was printed; that place and the one in the image by number; what moved."""

    def __init__(self, text):
        parts = text.split("\n@")
        head, _, tail = parts[-1].partition("\nEND\n")
        parts[-1] = head + "\nEND"
        parts[0] = parts[0].removeprefix("@")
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


def segments(image):
    data = image.read_bytes()
    at, count = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    heads = [struct.unpack_from("<IIQQQQQQ", data, at + 56 * i) for i in range(count)]
    return data, [(to, size, lies, size_in) for kind, rights, lies, to, _, size_in, size, _ in heads if not rights & 1]


def in_c(program, system, image):
    """One C program of all functions that the finished program reaches."""
    shipped = {final: body for body, final in system.code.values()}
    body, todo, done = {}, [], {}
    for n, (now, final) in program.code.items():
        done[n] = now if now in program.body else shipped[now]
    bodies = {name: program.body.get(name) or system.body[name] for name in set(done.values())}
    numbers = {int(n) for text in bodies.values() for n in re.findall(r"\bF(\d+)\(", text)}
    text = ['#include "%s"' % (root / "qc/kit/rows.h")]
    text += [f"DECLARE({name})" for name in bodies] + [f"#define F{n} c_{done[n]}" for n in numbers]
    items = sorted({a for t in bodies.values() for a in re.findall(r"ADDRESS\(A([0-9a-f]+)\)", t)})
    text += [f'extern __attribute__((visibility("hidden"))) char A{a}[];' for a in items]
    text += bodies.values()
    data, lies = segments(image)
    table = min(s[0] for s in lies)
    places = []
    for n, (now, final) in program.code.items():
        at = table + 64 * n + 24
        for to, size, start, bytes_ in lies:
            if to <= at < to + bytes_ and struct.unpack_from("<Q", data, start + at - to)[0] == int(final, 16):
                places.append(f"{{{n}, c_{done[n]}}},")
    first = struct.unpack_from("<Q", data, 24)[0]
    text += ["static const struct segment lies[] = {", *("{%d, %d, %d, %d}," % s for s in lies), "{0}};", "static const struct record records[] = {", *places, "{0}};",
             'void begun(u64 *sp) { started(sp, "%s", lies, records, c_%s); }' % (image, done[program.main])]
    return "\n".join(text), {"T": table, **{f"A{a}": table + went(int(a, 16), program.moved) for a in items}}


def went(a, moved):
    k = bisect.bisect(moved, (a, 1 << 64)) - 1
    return a - moved[k][0] + moved[k][1]


def made(file):
    """Finishes FILE both ways. Gives the two programs."""
    here = kit / "programs"
    here.mkdir(exist_ok=True)
    aot, image, both = here / f"{file.stem}.aot", here / f"{file.stem}.image", here / f"{file.stem}.c"
    run([root / "target/quench", "aot", file, aot])
    text, places = in_c(Rows(rows([kit / "quench", "aot", file, image])), Rows((kit / "quench.rows").read_text()), image)
    both.write_text(text)
    c = here / file.stem
    run([CLANG, *OPTIONS, both, "-o", c, f"-Wl,--image-base={places['T'] - CODE_BELOW}", *(f"-Wl,--defsym={name}={at}" for name, at in places.items())])
    return aot, c


ROUNDS = 20000          # that are counted
TIMED = 0.02            # seconds that a program runs at least when it is timed
NOISE = 1.04


def counted(program, rounds):
    """What ROUNDS of it print, and how often each instruction runs."""
    with tempfile.NamedTemporaryFile() as out:
        done = run_callgrind([program, str(rounds)], out.name, extra=["--dump-instr=yes"])
        done.check_returncode()
        often, at = {}, 0
        text = Path(out.name).read_text()
    skip = 0
    for line in text.splitlines():
        if line.startswith("calls="):
            skip = 1            # the line behind says what the called one costs
        elif m := re.match(r"(0x[0-9a-f]+|\+[0-9]+|-[0-9]+|\*) \S+ (\d+)$", line):
            at = int(m[1], 16) if m[1][0] == "0" else at if m[1] == "*" else at + int(m[1])
            if not skip:
                often[at] = often.get(at, 0) + int(m[2])
            skip = 0
    return done.stdout, often


def same(file):
    """What differs between what both print, or nothing."""
    said = [subprocess.run([p, "100"], capture_output=True, text=True, timeout=50) for p in made(file)]
    return [] if said[0].stdout == said[1].stdout and said[0].returncode == said[1].returncode else [f"{file}: in C it ends with {said[1].returncode} and prints {said[1].stdout[-200:]!r}"]


def compared(file, rounds=ROUNDS):
    """One program: both files, how often their instructions run."""
    try:
        both = made(file)
        (said, aot), (told, c) = (counted(p, rounds) for p in both)
    except subprocess.SubprocessError as wrong:
        return file, None, f"{type(wrong).__name__}: {str(getattr(wrong, 'stderr', '') or wrong).strip().splitlines()[-1][:200]}"
    if said != told:
        return file, None, f"prints {told!r}, not {said!r}"
    return file, both, (aot, c)


def seconds(program, rounds):
    start = time.perf_counter()
    run([program, rounds], stdout=subprocess.DEVNULL)
    return time.perf_counter() - start


def timed(both):
    """The time of a round of each: the least of several runs, in turn."""
    rounds = ROUNDS
    while seconds(both[0], rounds) < TIMED and rounds < 1 << 30:
        rounds *= 2
    runs = [[seconds(p, rounds) for p in both] for _ in range(7)]
    idle = min(seconds(both[0], 1) for _ in range(5))
    return [max(min(r[k] for r in runs) - idle, 1e-6) / rounds for k in (0, 1)]


def hottest(program, often):
    """The code that runs at least a third as often as what runs most, each instruction with how often a round comes to it."""
    data, parts = program.read_bytes(), []
    most = max(max(often.values()), ROUNDS // 8)        # less is no loop any more
    hot = sorted(a for a, n in often.items() if n * 3 >= most)
    head, count = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    for i in range(count):
        kind, rights, lies, to, _, size, _, _ = struct.unpack_from("<IIQQQQQQ", data, head + 56 * i)
        if rights & 1 and kind == 1 and (here := [a for a in hot if to <= a < to + size]):
            text = run(["objdump", "-D", "-b", "binary", "-m", "i386:x86-64", "--no-show-raw-insn", f"--adjust-vma={to - lies}", f"--start-address={here[0]}", f"--stop-address={here[-1] + 15}", program], capture_output=True, text=True).stdout
            parts += [(int(m[1], 16), m[2]) for m in re.finditer(r"^\s*([0-9a-f]+):\s+(.*?)\s*$", text, re.M)]
    lines = []
    for at, code in parts:
        if at in often and often[at] * 3 >= most:
            lines.append(f"{often[at] / ROUNDS:7.2f} {at & 0xffffff:6x} {re.sub(r'0x[0-9a-f]{9,}', lambda m: hex(int(m[0], 16) & 0xffffff), code)}")
    return lines


def shown(row):
    file, both, (aot, c), work, spent = row
    left, right = hottest(both[0], aot), hottest(both[1], c)
    print(f"\n{file}: {work[0]:.1f} instructions and {spent[0] * 1e9:.2f} ns a round, in C {work[1]:.1f} and {spent[1] * 1e9:.2f}")
    for k in range(max(len(left), len(right))):
        print(f"{(left[k] if k < len(left) else ''):<72.71}{right[k] if k < len(right) else ''}".rstrip())


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--programs", type=int, default=24)
    options.add_argument("--seed", type=int, default=1)
    options.add_argument("--part", default="1/1", help="I/K")
    options.add_argument("--show", type=int, default=3)
    options.add_argument("--same", action="store_true")
    options.add_argument("files", nargs="*", type=Path)
    options = options.parse_args()
    if not CLANG:
        print("C printer: not checked, there is no clang from 19 on")
        return 0
    build()
    part, parts = map(int, options.part.split("/"))
    files = options.files
    if not files:
        (kit / "lua").mkdir(exist_ok=True)
        for k in range(part - 1, options.programs, parts):
            files.append(kit / "lua" / f"p{options.seed}-{k}.lua")
            files[-1].write_text(program(k, options.seed))
    if options.same:
        wrong = [line for file in files for line in same(file)]
        print("\n".join(wrong) or f"C printer: {len(files)} programs print the same")
        return bool(wrong)
    with ThreadPoolExecutor(4) as pool:
        done = list(pool.map(compared, files))
    wrong = [(file, why) for file, both, why in done if not both]
    rows_ = [(file, both, often, [sum(o.values()) / ROUNDS for o in often], timed(both)) for file, both, often in done if both]

    def loss(row):
        by_time, by_work = row[4][0] / row[4][1], row[3][0] / row[3][1]
        return by_time if by_time > NOISE or by_time * NOISE < 1 else min(max(by_work, 1 / NOISE), NOISE)
    rows_.sort(key=loss, reverse=True)
    for row in rows_:
        file, _, _, work, spent = row
        print(f"{file.stem:<14} time {spent[0] / spent[1]:5.2f}   instructions {work[0] / work[1]:5.2f}   ({work[0]:.1f} / {work[1]:.1f}, {spent[0] * 1e9:.1f} / {spent[1] * 1e9:.1f} ns)")
    for row in rows_[:options.show]:
        shown(row)
    for file, why in wrong:
        print(f"{file}: {why}")
    return bool(wrong)


if __name__ == "__main__":
    sys.exit(main())
