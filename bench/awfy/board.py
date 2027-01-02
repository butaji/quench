"""Each program: at least 2x the speed of each reference, startup and peak RSS at most 0.75x of it.
no-jit against Lua 5.5.1 and LuaJIT with JIT off, default against Lua 5.5.1 and LuaJIT with JIT on, aot against C++ -O3. For C++, build the harness first:
cd bench/are-we-fast-yet/benchmarks/C++ && clang++ -O3 -ffp-contract=off -std=c++17 src/*.cpp src/memory/*.cpp -o ../../../../target/harness"""
import argparse
import hashlib
import math
import os
from pathlib import Path
import shlex
import statistics
import subprocess
import sys

root = Path(__file__).resolve().parents[2]
os.chdir(root)
sys.path.insert(0, str(root / "bench"))
from goals import Gap, choices, compare, launcher, measure
MODES = "no-jit,default,aot"
parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
parser.add_argument("--lua55", default="lua5.5", help="Lua 5.5.1 reference for no-jit and default")
parser.add_argument("--luajit", default="luajit")
parser.add_argument("--lua", help="optional legacy Lua reference commands for no-jit, comma-separated")
parser.add_argument("--quench", default="target/quench")
parser.add_argument("--candidate", action="append", default=[], help="additional Quench build for --gaps, in preference order")
parser.add_argument("--cpp", default="target/harness")
parser.add_argument("--cpp-dir", type=Path, help="per-program C++ executables with the same arguments and output as the Lua scripts")
parser.add_argument("--static-cpp-dir", type=Path, help="also require each AOT file to be smaller than its static C++ executable")
parser.add_argument("--modes", default=MODES)
parser.add_argument("--gaps", type=Path, help="write QC definitions of remaining ns or bytes given a signed saving")
parser.add_argument("--strict", action="store_true", help="exit nonzero on any missed goal")
parser.add_argument("--runs", type=int, default=3)
parser.add_argument("--starts", type=int, default=15)
parser.add_argument("programs", nargs="*")
options = parser.parse_args()
if options.candidate and (not options.gaps or ("aot" in options.modes and not options.cpp_dir)):
    parser.error("candidates require --gaps and individual --cpp-dir references for aot")
builds = [options.quench, *options.candidate]
search = []
out = root / "target/board"
out.mkdir(parents=True, exist_ok=True)
launch = launcher(out)
programs = [line.split()[:3] for line in Path("bench/awfy/programs.txt").read_text().splitlines()]
if set(options.programs) - {row[0] for row in programs}:
    parser.error("unknown AWFY program")
programs = [row for row in programs if not options.programs or row[0] in options.programs]


gaps = []


def trials(command, cpp, title, inner):
    if cpp:
        return [(command + ["Bounce", "1", "0"], None), (command + [title, "1", inner], None)]
    return [(command + [str(n), inner], f"{title} ok {n}\n".encode()) for n in (0, 1)]


if "aot" in options.modes and not options.cpp_dir:
    print("C++ startup uses the shared harness with Bounce as a proxy. Use --cpp-dir to measure each program.", file=sys.stderr)
table = {}
sizes = options.static_cpp_dir and "aot" in options.modes
print("mode     program      start ms            x      run ms                x      peak KiB             x", "  size bytes" if sizes else "")
for name, title, inner in programs:
    source = f"target/awfy/{name}.lua"
    source_hash = hashlib.sha256(Path(source).read_bytes()).hexdigest()
    print(f"input-sha256 {name} {source_hash}", flush=True)
    images = [out / (f"{name}-{i}" if i else name) for i in range(len(builds))]
    if "aot" in options.modes:
        for binary, image in zip(builds, images):
            subprocess.run([binary, "aot", source, image], check=True, timeout=55)
    cpp = ([str(options.cpp_dir / name)], False) if options.cpp_dir else ([options.cpp], True)
    no_jit_rivals = [([options.lua55, source], False), ([options.luajit, "-joff", source], False)]
    no_jit_rivals.extend(
        ([*shlex.split(lua), source], False)
        for lua in (options.lua or "").split(",")
        if lua.strip()
    )
    modes = {
        "no-jit": ([[q, "--no-jit", source] for q in builds], no_jit_rivals),
        "default": ([[q, source] for q in builds], [([options.lua55, source], False), ([options.luajit, source], False)]),
        "aot": ([[str(image)] for image in images], [cpp]),
    }
    for mode in options.modes.split(","):
        ours, rivals = modes[mode]
        commands = [trials(cmd, False, title, inner) for cmd in ours]
        commands.extend(trials(cmd, shared, title, inner) for cmd, shared in rivals)
        results, startup_bytes = measure(launch, commands, options.starts, options.runs)
        mine, *others = results[:len(builds)]
        theirs = results[len(builds):]
        best = [min(column) for column in zip(*theirs)]
        ratios = [mine[0] / best[0], best[1] / mine[1], mine[2] / best[2]]
        met = compare("lua", name, mode, [" ".join(cmd) for cmd, _ in rivals], mine, theirs, gaps, others, search, startup_bytes=startup_bytes)
        table[mode, name] = ratios, met
        cells = [f"{a:8.{d}f} /{b:8.{d}f} {x:5.2f}{' +' if ok else ' -'}" for a, b, x, ok, d in zip(mine, best, ratios, met, (2, 1, 0))]
        if mode == "aot" and sizes:
            b = (options.static_cpp_dir / name).stat().st_size
            bounds = [Gap("file-bytes", image.stat().st_size, b - 1) for image in images]
            search.append((f"{name}-{mode}", bounds))
            met.append(bounds[0].define(gaps, f"{name}-{mode}"))
            cells.append(f"{bounds[0].actual} / {b} {'+' if met[-1] else '-'}")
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
if options.candidate:
    choices(gaps, "lua", builds, search)
if options.gaps:
    options.gaps.write_text("\n".join(gaps) + "\n")
if options.strict and any(not all(met) for _, met in table.values()):
    raise SystemExit(1)
