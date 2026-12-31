"""Each program: at least 2x the speed of the reference, startup and peak RSS at most 0.75x of it.
no-jit against the better of Lua 5.4 and LuaJIT without its JIT, default against LuaJIT, aot against C++ -O3. For C++, build the harness first:
cd bench/are-we-fast-yet/benchmarks/C++ && clang++ -O3 -ffp-contract=off -std=c++17 src/*.cpp src/memory/*.cpp -o ../../../../target/harness"""
import argparse
from goals import goal
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys

root = Path(__file__).resolve().parents[2]
os.chdir(root)
MODES = "no-jit,default,aot"
parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
parser.add_argument("--lua", default="lua5.4,luajit -joff", help="the rivals of no-jit, with commas")
parser.add_argument("--luajit", default="luajit")
parser.add_argument("--quench", default="target/quench")
parser.add_argument("--cpp", default="target/harness")
parser.add_argument("--cpp-dir", type=Path, help="per-program C++ executables with the same arguments and output as the Lua scripts")
parser.add_argument("--static-cpp-dir", type=Path, help="also require each AOT file to be smaller than its static C++ executable")
parser.add_argument("--modes", default=MODES)
parser.add_argument("--gaps", type=Path, help="write QC definitions of remaining ns or bytes given a signed saving")
parser.add_argument("--runs", type=int, default=3)
parser.add_argument("--starts", type=int, default=15)
parser.add_argument("programs", nargs="*")
options = parser.parse_args()
out = root / "target/board"
out.mkdir(parents=True, exist_ok=True)
subprocess.run(["cc", "-O2", "bench/awfy/launch.c", "-o", out / "launch"], check=True)
programs = [line.split()[:3] for line in Path("bench/awfy/programs.txt").read_text().splitlines()]
if set(options.programs) - {row[0] for row in programs}:
    parser.error("unknown AWFY program")
programs = [row for row in programs if not options.programs or row[0] in options.programs]


gaps = []


def launched(command, expected):
    """Milliseconds and KiB. The right answer is part of it; the C++ harness checks its own and says so in its status."""
    with open(out / "output", "wb+") as output:
        os.dup2(output.fileno(), 3)
        status, ns, kb = map(int, subprocess.run([out / "launch", *command], capture_output=True, pass_fds=(3,), timeout=60).stdout.split())
        output.seek(0)
        actual = output.read().decode()
    if expected is not None and (status or (expected and actual != expected)):
        sys.exit(f"{command}: status {status}, {actual!r}")
    return ns / 1e6, kb / (1024 if sys.platform == "darwin" else 1)


def measured(name, title, inner, commands):
    """For each command the median start, median run and maximum peak; all commands take turns."""
    starts, runs = [[] for _ in commands], [[] for _ in commands]
    for i in range(options.starts):
        for (command, cpp), times in zip(commands, starts):
            times.append(launched(command + (["Bounce", "1", "0"] if cpp else ["0", inner]), "" if cpp else f"{title} ok 0\n")[0])
    for i in range(options.runs):
        for (command, cpp), results in zip(commands, runs):
            results.append(launched(command + ([title] if cpp else []) + ["1", inner], "" if cpp else f"{title} ok 1\n"))
    return [(statistics.median(s), statistics.median(t for t, _ in r), max(m for _, m in r)) for s, r in zip(starts, runs)]


if "aot" in options.modes and not options.cpp_dir:
    print("C++ startup uses the shared harness with Bounce as a proxy. Use --cpp-dir to measure each program.", file=sys.stderr)
table = {}
sizes = options.static_cpp_dir and "aot" in options.modes
print("mode     program      start ms            x      run ms                x      peak KiB             x", "  size bytes" if sizes else "")
for name, title, inner in programs:
    source = f"target/awfy/{name}.lua"
    if "aot" in options.modes:
        subprocess.run([options.quench, "aot", source, out / name], check=True)
    cpp = ([str(options.cpp_dir / name)], False) if options.cpp_dir else ([options.cpp], True)
    modes = {
        "no-jit": ([options.quench, "--no-jit", source], [([*lua.split(), source], False) for lua in options.lua.split(",")]),
        "default": ([options.quench, source], [([options.luajit, source], False)]),
        "aot": ([str(out / name)], [cpp]),
    }
    for mode in options.modes.split(","):
        ours, rivals = modes[mode]
        mine, *theirs = measured(name, title, inner, [(ours, False), *rivals])
        best = [min(column) for column in zip(*theirs)]
        ratios = [mine[0] / best[0], best[1] / mine[1], mine[2] / best[2]]
        met = [goal(gaps, name, mode, metric, a, b)
               for metric, a, b in zip(("start-ns", "run-ns", "rss-bytes"), mine, best)]
        table[mode, name] = ratios, met
        cells = [f"{a:8.{d}f} /{b:8.{d}f} {x:5.2f}{' +' if ok else ' -'}" for a, b, x, ok, d in zip(mine, best, ratios, met, (2, 1, 0))]
        if mode == "aot" and sizes:
            a, b = (out / name).stat().st_size, (options.static_cpp_dir / name).stat().st_size
            met.append(goal(gaps, name, mode, "file-bytes", a, b))
            cells.append(f"{a} / {b} {'+' if met[-1] else '-'}")
        print(f"{mode:8} {name:11}", "   ".join(cells), flush=True)
for mode in options.modes.split(","):
    rows = [value for (m, _), value in table.items() if m == mode]
    line = []
    for i, what in enumerate(("start", "speed", "memory")):
        mean = math.exp(statistics.fmean(math.log(ratios[i]) for ratios, _ in rows))
        line.append(f"{what} {mean:.2f}x, {sum(met[i] for _, met in rows)} of {len(rows)}")
    if mode == "aot" and sizes:
        line.append(f"smaller {sum(met[3] for _, met in rows)} of {len(rows)}")
    print(f"{mode:8} {'; '.join(line)}")
print(sum(sum(met) for _, met in table.values()), "of", sum(len(met) for _, met in table.values()), "met")
if options.gaps:
    options.gaps.write_text("\n".join(gaps) + "\n")
