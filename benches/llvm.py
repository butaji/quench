#!/usr/bin/env python3
"""The finished program against the same rows through LLVM: what does it make better than the printer?

benches/llvm.py [--programs N] [--seed S] [--part I/K] [--show M]    N programs by chance (programs.py), or part I of K of them
benches/llvm.py --show 1 FILE.lua ...                                these programs; the first argument of each says how many rounds it runs

For each the instructions of a round and the time of it, finished / LLVM, and for the M worst both machine codes of what runs most, side by side.
TIME DECIDES: LLVM lays loops out several times and uses wide registers, which may be more instructions in less time. Where both take the same time within
NOISE, which is what a busy machine adds, the instructions tell. LLVM sees only the rows that mix has left: where both are slow, this can't say so.
Both programs are the same image but for their code, so start and memory can be compared, too.
With ALONE=1 in the environment LLVM gets each function mixed by itself: the rows from before mix proves anything of the whole program. It needs clang-20 and lld-20.
"""
import argparse
import bisect
import os
import re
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
ALONE = bool(os.environ.get("ALONE"))        # each function by itself: LLVM gets the rows from before mix proves anything of the whole program
kit = root / ("target/llvm-alone" if ALONE else "target/llvm")
CLANG = ["clang-20", "-O3", "-w", "-fPIE", "-nostdlib", "-static", "-fuse-ld=lld", "-Wl,-z,noseparate-code", "-Wl,--no-rosegment", "-Wl,--build-id=none", "-Wl,-z,norelro"]
CODE_BELOW = 1 << 28       # the table: an instruction reaches both


def run(command, **how):
    done = subprocess.run(list(map(str, command)), **how)
    if done.returncode:
        raise subprocess.SubprocessError(f"{command[0]} gave {done.returncode}: {(done.stderr or b'')[:2000]}")
    return done


# The sources with the LLVM printer in them. It prints what mix leaves for a machine that lays no loop out more than once and has no wide registers:
# both are made of the same rows later.
CHANGES = [("on/x86-64.qc", "(def LANES 4)", "(def LANES 1)"), ("print/x86.qc", "(def LOOP-COPIES 4)", "(def LOOP-COPIES 1)"),
           ("print/print.qc", "(def (print-from ", "(def (printed-from "),
           ("qx/image.qc", "(def (image name rooms main gap after start end)", "(def (image name rooms main gap after start end) "
            "(let (r (imaged name rooms main gap after start end)) (do (c-told main gap after end) r)))\n(def (imaged name rooms main gap after start end)")]

if ALONE:
    CHANGES += [("lua/facts.qc", "(if (telling?) (store8 GIVEN-UP 0 1))", "(store8 GIVEN-UP 0 1)")]


def build():
    """target/llvm/quench, which writes the rows of each program that it finishes, and those of its own functions."""
    sources = [p for p in (root / "qc").rglob("*") if p.is_file()] + [root / "target/qx", Path(__file__)]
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
    """The functions of Quench itself, read once."""
    read = None

    def get(self):
        self.read = self.read or Rows((kit / "quench.rows").read_text())
        return self.read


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
    """One text of all functions that the finished program reaches, where its names lie, and the function of each record of the image."""
    shipped = {final: now for now, final in system.code.values()}
    done = {n: now if now in program.body else shipped[now] for n, (now, final) in program.code.items()}
    bodies = {name: program.body.get(name) or system.body[name] for name in set(done.values())}
    text = [(root / "qc/kit/rows.ll").read_text()]
    items = sorted({a for t in bodies.values() for a in re.findall(r"@A([0-9a-f]+)\b", t)})
    text += [f"@A{a} = external hidden global i8" for a in items]
    text += [re.sub(r"@F(\d+)\(", lambda m: f"@c_{done[int(m[1])]}(", body).removesuffix("\nEND") for body in bodies.values()]
    data = image.read_bytes()
    table = min(s[3] for s in segments(data))
    places = {}
    for n, (now, final) in program.code.items():
        for kind, rights, lies, to, _, inside, size, _ in segments(data):
            at = lies + table + 64 * n + 24 - to
            if lies <= at < lies + inside and struct.unpack_from("<Q", data, at)[0] == int(final, 16):
                places[at] = done[n]
    # Who is only reached through the table stands in a list, so LLVM keeps it, and the image gets its address.
    named = list(dict.fromkeys(places.values()))
    text += [f'@entries = hidden constant [{len(named)} x ptr] [{", ".join(f"ptr @c_{name}" for name in named)}], section "records"',
             "define hidden preserve_nonecc i64 @begun(ptr %v, i64 %sp) #0 {", f"  %r = call preserve_nonecc i64 @c_{done[program.main]}(ptr %v, i64 %sp{', i64 undef' * 7})", "  ret i64 %r", "}"]
    return "\n".join(text), {"T": table, **{f"A{a}": table + went(int(a, 16), program.moved) for a in items}}, {at: named.index(name) for at, name in places.items()}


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
    aot, image, text, code, other = (here / f"{file.stem}.{end}" for end in ("aot", "image", "ll", "code", "llvm"))
    run([root / "target/quench", "aot", file, aot])
    ir, names, places = in_ir(Rows(rows([kit / "quench", "aot", file, image])), SYSTEM.get(), image)
    if not (other.exists() and text.exists() and text.read_text() == ir):        # LLVM takes minutes for a large program
        other.unlink(missing_ok=True)
        text.write_text(ir)
        run([*CLANG, text, "-o", code, f"-Wl,--image-base={names['T'] - CODE_BELOW}", *(f"-Wl,--defsym={name}={at}" for name, at in names.items())], stderr=subprocess.PIPE)
    joined(image, code, places, other)
    return aot, other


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
