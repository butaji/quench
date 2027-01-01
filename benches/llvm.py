#!/usr/bin/env python3
"""The finished program against the same rows through LLVM: what does it make better than the printer?

benches/llvm.py [--programs N] [--seed S] [--part I/K] [--show M]    N programs by chance (programs.py), or part I of K of them
benches/llvm.py --show 1 FILE.lua ...                                these programs; the first argument of each says how many rounds it runs

For each the instructions of a round and the time of it, finished / LLVM, and for the M worst both machine codes of what runs most, side by side.
TIME DECIDES: LLVM lays loops out several times and uses wide registers, which may be more instructions in less time. Where both take the same time within
NOISE, which is what a busy machine adds, the instructions tell. LLVM sees only the rows that mix has left: where both are slow, this can't say so.
Both programs are the same image but for their code, so start and memory can be compared, too.
It needs clang-20 and lld-20.
"""
import argparse
import bisect
import hashlib
import json
import re
import struct
import subprocess
import sys
import tempfile
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from programs import program

root = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(root / "bench"))
from callgrind import run_callgrind
kit = root / "target/llvm"
CLANG = ["clang-20", "-O3", "-w", "-fPIE", "-ffunction-sections", "-c"]
LINK = ["ld.lld-20", "-static", "--gc-sections", "--undefined=entries", "-znoseparate-code", "--no-rosegment", "--build-id=none", "-znorelro"]
CODE_BELOW = 1 << 28       # the table: an instruction reaches both


def run(command, **how):
    done = subprocess.run(list(map(str, command)), **how)
    if done.returncode:
        raise subprocess.SubprocessError(f"{command[0]} gave {done.returncode}: {(done.stderr or b'')[:2000]}")
    return done


# The sources with the LLVM printer in them. It prints what mix leaves for a machine that lays no loop out more than once and has no wide registers:
# both are made of the same rows later. And it finishes programs only, so the JavaScript that comes from elsewhere, 9 of 12 MB, stays out.
CHANGES = [("quench/main.qc", '(use "js/import/entry.qc")', "(def (import-js args at pre module) 0)"),
           ("on/x86-64.qc", "(def LANES 4)", "(def LANES 1)"), ("print/x86.qc", "(def LOOP-COPIES 4)", "(def LOOP-COPIES 1)"),
           ("print/print.qc", "(def (print-from ", "(def (printed-from "),
           ("qx/image.qc", "(def (image name rooms main gap after start end)", "(def (image name rooms main gap after start end) "
            "(let (r (imaged name rooms main gap after start end)) (do (c-told main gap after end) r)))\n(def (imaged name rooms main gap after start end)")]


def build():
    """target/llvm/quench, which writes the rows of each program that it finishes, and those of its own functions."""
    # The printer comes behind the rows: while only that changes, what LLVM made stays.
    sources = [p for p in (root / "qc").rglob("*") if p.is_file() and p.parent.name not in ("print", "on")] + [Path(__file__)]
    if (kit / "quench.rows").exists() and (kit / "quench.rows").stat().st_mtime > max(p.stat().st_mtime for p in sources):
        return
    run(["rm", "-rf", kit])
    kit.mkdir(parents=True)
    run(["cp", "-R", root / "qc", kit / "qc"])
    for file, old, new in CHANGES:
        text = (kit / "qc" / file).read_text()
        assert text.count(old) == 1, f"{file}: {old}"
        (kit / "qc" / file).write_text(text.replace(old, new) + ((root / "qc/kit/llvm.qc").read_text() if file == "qx/image.qc" else ""))
    run([root / "target/qx", "qx/main.qc", kit / "qx"], cwd=kit)
    (kit / "quench.rows").write_text(rows([kit / "qx", "quench/linux.qc", kit / "quench"], kit))


class System:
    """The functions of Quench itself, read once, and their objects: programs share them, so LLVM makes each once."""
    read = None

    def get(self):
        if not self.read:
            self.read = Rows((kit / "quench.rows").read_text())
            # Which version of a function one calls is for each program to say.
            self.read.ir = lambda name: re.sub(r"@F(\d+)\(", r"@n_\1(", self.read.body[name]).removesuffix("\nEND")
            self.list = kit / "objects.json"
            self.objects = json.loads(self.list.read_text()) if self.list.exists() else {}
        return self.read

    def made(self, bodies):
        with SHARED:
            missing = {n: b for n, b in bodies.items() if n not in self.objects}
            if missing:
                shares = parts(missing)
                for share, made in zip(shares, compiled([module(s) for s in shares])):
                    self.objects.update({n: str(made) for n in share})
                self.list.write_text(json.dumps(self.objects))
        return sorted({self.objects[n] for n in bodies})


SYSTEM = System()


def rows(command, where=root):
    out = Path(f"{command[-1]}.3")
    with open(out, "wb") as file:
        run(["sh", "-c", 'exec "$@" 3>&1 >&2', "sh", *command], cwd=where, stdout=file)
    text = out.read_text()
    out.unlink()
    return text


class Rows:
    """The functions of one program: their IR by the place of their code when it was printed; that place and the one in the image by number; what moved."""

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


def segments(data):
    at, count = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    return [struct.unpack_from("<IIQQQQQQ", data, at + 56 * i) for i in range(count)]


def in_ir(program, system, image):
    """The functions that the finished program reaches, those of Quench itself and its own; where their names lie, and the function of each record of the image."""
    shipped = {final: now for now, final in system.code.values()}
    done = {n: now if now in program.body else shipped[now] for n, (now, final) in program.code.items()}
    named = {name: re.sub(r"@F(\d+)\(", lambda m: f"@c_{done[int(m[1])]}(", program.body[name]).removesuffix("\nEND") for name in set(done.values()) if name in program.body}
    shared = {name: system.ir(name) for name in set(done.values()) if name not in program.body}
    data = image.read_bytes()
    table = min(s[3] for s in segments(data))
    places = {}
    for n, (now, final) in program.code.items():
        for kind, rights, lies, to, _, inside, size, _ in segments(data):
            at = lies + table + 64 * n + 24 - to
            if lies <= at < lies + inside and struct.unpack_from("<Q", data, at)[0] == int(final, 16):
                places[at] = done[n]
    # Who is only reached through the table stands in a list, so LLVM keeps it, and the image gets its address.
    listed = list(dict.fromkeys(places.values()))
    start = "\n".join([f'@entries = hidden constant [{len(listed)} x ptr] [{", ".join(f"ptr @c_{name}" for name in listed)}], section "records"',
                       "define hidden preserve_nonecc i64 @begun(ptr %v, i64 %sp) #0 {", f"  %r = call preserve_nonecc i64 @c_{done[program.main]}(ptr %v, i64 %sp{', i64 undef' * 7})", "  ret i64 %r", "}"])
    items = {a for t in (*named.values(), *shared.values()) for a in re.findall(r"@A([0-9a-f]+)\b", t)}
    called = {n for t in shared.values() for n in re.findall(r"@n_(\d+)\(", t)}
    return named, shared, start, {"T": table, **{f"A{a}": table + went(int(a, 16), program.moved) for a in items}, **{f"n_{n}": f"c_{done[int(n)]}" for n in called}}, {at: listed.index(name) for at, name in places.items()}


HEAD = (root / "qc/kit/rows.ll").read_text()
ONCE = re.compile(r"^(module asm .*|@handler = .*)$", re.M)     # only the start of a program defines these
PART = 300_000          # bytes of IR: LLVM makes so much in half a second


def module(bodies, start=""):
    """One text for LLVM. Who is called and isn't there is in another one."""
    text = "\n".join([*(b.replace("define internal ", "define hidden ", 1) for b in bodies.values()), start])
    there = re.findall(r"@[cn]_\w+", text)
    head = HEAD + 'module asm ".globl catcher, on_signal"\n' if start else ONCE.sub("", HEAD).replace("declare void @llvm.assume", "@handler = external hidden global i64\ndeclare void @llvm.assume", 1)
    outside = sorted({n for n in there if n[1] == "n" or n[3:] not in bodies})
    return "\n".join([head, *(f"@{a} = external hidden global i8" for a in sorted(set(re.findall(r"@(A[0-9a-f]+)\b", text)))),
                      *(f"declare hidden preserve_nonecc i64 {n}(ptr, {', '.join(['i64'] * 8)}) #0" for n in outside), text])


def compiled(texts):
    """An object of each text. What was made once is kept under what it was made of: LLVM needs half a second for 300 KB."""
    def one(text):
        out = kit / "objects" / f"{hashlib.sha256((' '.join(CLANG) + text).encode()).hexdigest()[:24]}.o"
        if not out.exists():
            out.with_suffix(".ll").write_text(text)
            run([*CLANG, out.with_suffix(".ll"), "-o", out.with_suffix(f".{threading.get_ident()}")], stderr=subprocess.PIPE)
            out.with_suffix(f".{threading.get_ident()}").rename(out)
            out.with_suffix(".ll").unlink()
        return out
    (kit / "objects").mkdir(exist_ok=True)
    return list(PARTS.map(one, texts))


PARTS = ThreadPoolExecutor(4)
BESIDE = ThreadPoolExecutor(4)
SHARED = threading.Lock()


def parts(bodies):
    """Shares BODIES out, the largest first, each to the part that has least."""
    shares = [{} for _ in range(max(1, min(4, sum(map(len, bodies.values())) // PART + 1)))]
    for name in sorted(bodies, key=lambda n: (-len(bodies[n]), n)):
        min(shares, key=lambda s: sum(map(len, s.values())))[name] = bodies[name]
    return shares


def joined(image, code, places, out):
    """The image with the code that LLVM made in place of its own: one file, as the finished program is one."""
    data, made = bytearray(image.read_bytes()), code.read_bytes()
    sections, count, names = struct.unpack_from("<Q", made, 40)[0], *struct.unpack_from("<HH", made, 60)
    heads = [struct.unpack_from("<IIQQQQIIQQ", made, sections + 64 * i) for i in range(count)]
    records = next(h[4] for h in heads if made[heads[names][4] + h[0]:].startswith(b"records\0"))
    for at, k in places.items():
        struct.pack_into("<Q", data, at, struct.unpack_from("<Q", made, records + 8 * k)[0])
    kept = [s for s in segments(data) if not s[1] & 1]
    file = bytearray(data[: max(s[2] + s[5] for s in kept)])
    file += bytes(-len(file) % 4096)
    lies = len(file)
    kept += [(kind, rights, lies + start, *rest) for kind, rights, start, *rest in segments(made) if kind == 1]
    file += made[: max(s[2] + s[5] for s in segments(made) if s[0] == 1)]
    file += bytes(-len(file) % 8)
    struct.pack_into("<QQ", file, 24, struct.unpack_from("<Q", made, 24)[0], len(file))
    struct.pack_into("<Q", file, 40, 0)
    struct.pack_into("<H", file, 56, len(kept))
    for s in sorted(kept, key=lambda s: s[3]):
        file += struct.pack("<IIQQQQQQ", *s)
    out.write_bytes(file)
    out.chmod(0o755)


def went(a, moved):
    k = bisect.bisect(moved, (a, 1 << 64)) - 1
    return a - moved[k][0] + moved[k][1]


def made(file, here=kit / "programs"):
    """Finishes FILE both ways. Gives the two programs."""
    here.mkdir(exist_ok=True)
    aot, image, code, other = (here / f"{file.stem}.{end}" for end in ("aot", "image", "code", "llvm"))
    ours = BESIDE.submit(run, [root / "target/quench", "aot", file, aot], stderr=subprocess.PIPE)
    stamp = here / f"{file.stem}.of"
    of = hashlib.sha256(file.read_bytes() + str((kit / "quench").stat().st_mtime_ns).encode()).hexdigest()
    if not (other.exists() and stamp.exists() and stamp.read_text() == of):
        through_llvm(file, image, code, other)
        stamp.write_text(of)
    ours.result()
    return aot, other


def through_llvm(file, image, code, other):
    own, shared, start, names, places = in_ir(Rows(rows([kit / "quench", "aot", file, image])), SYSTEM.get(), image)
    shares = parts(own)
    objects = [*compiled([module(s, "" if k else start) for k, s in enumerate(shares)]), *SYSTEM.made(shared)]
    run([*LINK, *objects, "-o", code, f"--image-base={names['T'] - CODE_BELOW}", *(f"--defsym={name}={at}" for name, at in names.items())], stderr=subprocess.PIPE)
    joined(image, code, places, other)


ROUNDS = 20000          # that are counted
TIMED = 0.02            # seconds that a program runs at least when it is timed
NOISE = 1.04


def with_stack(program):
    """A copy that first touches 1 MB of its stack, page by page: Valgrind only lets it grow with the stack pointer, and a function that calls nothing
    writes below that without moving it."""
    data = bytearray(program.read_bytes())
    entry, heads = struct.unpack_from("<QQ", data, 24)
    every = segments(data)
    at = max(s[3] + s[6] for s in every) + 0xffff & -0x10000
    touch = bytes.fromhex("4889e0b9000100004881ec0010000048830c2400ffc975f04889c449bb") + struct.pack("<Q", entry) + bytes.fromhex("41ffe3")
    data += bytes(-len(data) % 4096)
    lies = len(data)
    data += touch + bytes(-len(touch) % 8)
    struct.pack_into("<QQ", data, 24, at, len(data))
    struct.pack_into("<Q", data, 40, 0)
    struct.pack_into("<H", data, 56, len(every) + 1)
    for s in sorted([*every, (1, 5, lies, at, at, len(touch), len(touch), 4096)], key=lambda s: s[3]):
        data += struct.pack("<IIQQQQQQ", *s)
    out = program.with_name(program.name + ".counted")
    out.write_bytes(data)
    out.chmod(0o755)
    return out


def counted(program, rounds):
    """What ROUNDS of it print, and how often each instruction runs."""
    with tempfile.NamedTemporaryFile() as out:
        done = run_callgrind([with_stack(program), str(rounds)], out.name, extra=["--dump-instr=yes"])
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


def compared(file, rounds=ROUNDS):
    """One program: both files, how often their instructions run."""
    try:
        both = made(file)
        (said, aot), (told, llvm) = (counted(p, rounds) for p in both)
    except subprocess.SubprocessError as wrong:
        return file, None, f"{type(wrong).__name__}: {str(getattr(wrong, 'stderr', '') or wrong).strip().splitlines()[-1][:200]}"
    if said != told:
        return file, None, f"prints {told!r}, not {said!r}"
    return file, both, (aot, llvm)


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
    file, both, (aot, llvm), work, spent = row
    left, right = hottest(both[0], aot), hottest(both[1], llvm)
    print(f"\n{file}: {work[0]:.1f} instructions and {spent[0] * 1e9:.2f} ns a round, through LLVM {work[1]:.1f} and {spent[1] * 1e9:.2f}")
    for k in range(max(len(left), len(right))):
        print(f"{(left[k] if k < len(left) else ''):<72.71}{right[k] if k < len(right) else ''}".rstrip())


def main():
    options = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    options.add_argument("--programs", type=int, default=24)
    options.add_argument("--seed", type=int, default=1)
    options.add_argument("--part", default="1/1", help="I/K")
    options.add_argument("--show", type=int, default=3)
    options.add_argument("files", nargs="*", type=Path)
    options = options.parse_args()
    build()
    part, parts = map(int, options.part.split("/"))
    files = options.files
    if not files:
        (kit / "lua").mkdir(exist_ok=True)
        for k in range(part - 1, options.programs, parts):
            files.append(kit / "lua" / f"p{options.seed}-{k}.lua")
            files[-1].write_text(program(k, options.seed))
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
