#!/usr/bin/env python3
"""The finished program against the same rows in C: what does clang make better than mix and the printer?

benches/c.py FILE.lua [ROUNDS]     one program: both machine codes of its hottest block side by side
"""
import bisect
import re
import struct
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parent.parent
kit = root / "target/c"
CLANG = ["clang-20", "-O3", "-march=x86-64-v3", "-ffp-contract=off", "-fno-math-errno", "-fwrapv", "-fno-strict-aliasing", "-fno-builtin", "-fPIE",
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
    run([*CLANG, both, "-o", c, f"-Wl,--image-base={places['T'] - CODE_BELOW}", *(f"-Wl,--defsym={name}={at}" for name, at in places.items())])
    return aot, c


def main():
    build()
    aot, c = made(Path(sys.argv[1]))
    for program in (aot, c):
        print(subprocess.run([program, *sys.argv[2:]], capture_output=True, text=True).stdout, end="")


if __name__ == "__main__":
    main()
