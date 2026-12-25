#!/usr/bin/env python3
"""prims.py [NAME ...]: one primitive at a time, a compiled Lua program against C++ (bench/prims).
Instructions and nanoseconds for each operation: what 2N operations take less what N take, over N, so the start is not in it.
Valgrind knows no AVX-512: the C++ instructions are those of x86-64-v3, its time is that of -march=native."""
import re, resource, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "target/prims"
SRC = ROOT / "bench/prims"
N = 199800  # a multiple of 100, 200, 999 and 1000 less one round


def run(cmd):
    r = subprocess.run([str(c) for c in cmd], capture_output=True, text=True, timeout=50)
    if r.returncode:
        raise SystemExit(f"{' '.join(map(str, cmd))}: {r.stderr[-300:]}")
    return r


def refs(cmd):
    return int(re.search(r"refs:\s*([\d,]+)", run(["valgrind", "--tool=callgrind", "--callgrind-out-file=/dev/null", *cmd]).stderr)[1].replace(",", ""))


def spent(cmd):
    """The least processor time of seven runs, in ns."""
    best = 1e18
    for _ in range(7):
        a = resource.getrusage(resource.RUSAGE_CHILDREN)
        subprocess.run([str(c) for c in cmd], stdout=subprocess.DEVNULL, timeout=20)
        b = resource.getrusage(resource.RUSAGE_CHILDREN)
        best = min(best, b.ru_utime + b.ru_stime - a.ru_utime - a.ru_stime)
    return best * 1e9


def row(name):
    ours, theirs = OUT / name, [OUT / "c", name]
    run([ROOT / "target/quench", "aot", SRC / f"{name}.lua", ours])
    said = [float({"true": 1, "false": 0}.get(w, w)) if re.match(r"[-\d.tf]", w) else 0 for w in run([ours, N]).stdout.split()[:1]]
    want = float(run([*theirs, N]).stdout)
    a, b = ((refs([*c, 2 * N]) - refs([*c, N])) / N for c in ([ours], [OUT / "c3", name]))
    return name, a, b, said[0] == want


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    for arch, to in (("native", "c"), ("x86-64-v3", "c3")):
        run(["clang++", "-O3", f"-march={arch}", "-flto", SRC / "prims.cpp", "-o", OUT / to])
    names = sys.argv[1:] or re.findall(r'strcmp\(v\[1\],"([^"]+)"', (SRC / "prims.cpp").read_text())
    print(f"{'primitive':12} {'quench':>8} {'C++':>8} {'ratio':>7}   {'ns':>7} {'C++ ns':>7} {'ratio':>7}")
    with ThreadPoolExecutor(3) as pool:
        rows = list(pool.map(row, names))
    for name, a, b, same in rows:
        big = 100 * N
        x, y = ((spent([*c, 2 * big]) - spent([*c, big])) / big for c in ([OUT / name], [OUT / "c", name]))
        print(f"{name:12} {a:8.2f} {b:8.2f} {a / max(b, 0.01):6.1f}x   {x:7.2f} {y:7.2f} {x / max(y, 0.01):6.1f}x{'' if same else '  OTHER RESULT'}", flush=True)


main()
