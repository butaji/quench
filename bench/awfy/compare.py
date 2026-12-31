"""Compare independent Quench, Lua 5.5, optional Lua 5.4, LuaJIT and C++ processes on the AWFY programs. For C++, build the harness first:
cd bench/are-we-fast-yet/benchmarks/C++ && clang++ -O3 -ffp-contract=off -std=c++17 src/*.cpp src/memory/*.cpp -o ../../../../target/harness"""
import argparse
import csv
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

root = Path(__file__).resolve().parents[2]
os.chdir(root)
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--lua", default="lua5.4", help="legacy Lua 5.4 reference, selected with mode lua")
parser.add_argument("--lua55", default="lua5.5", help="Lua 5.5 reference")
parser.add_argument("--luajit", default="luajit")
parser.add_argument("--quench", default="target/quench")
parser.add_argument("--cpp", default="target/harness")
parser.add_argument("--cpp-dir", type=Path, help="per-program C++ executables with the same arguments and output as the Lua scripts")
parser.add_argument("--aot-dir", type=Path, default=Path("target/aot"))
parser.add_argument("--source-dir", type=Path, default=Path("target/awfy"))
available = "lua,lua55,luajit,luajit-on,no-jit,default,aot,cpp"
parser.add_argument("--modes", default="lua55,no-jit,default,aot", help=f"comma-separated {available} (lua is optional legacy 5.4, luajit runs with -joff)")
parser.add_argument("--launches", type=int, default=10)
parser.add_argument("--runs", type=int, default=3)
parser.add_argument("programs", nargs="*")
options = parser.parse_args()
modes = options.modes.split(",")
programs = [line.split() for line in Path("bench/awfy/programs.txt").read_text().splitlines()]
unknown = set(options.programs) - {row[0] for row in programs}
if unknown:
    parser.error(f"unknown programs {sorted(unknown)}")
if not set(modes) <= set(available.split(",")) or len(modes) != len(set(modes)):
    parser.error(f"choose unique modes from {available}")
if min(options.runs, options.launches) < 1:
    parser.error("trial counts must be positive")
for mode, exe, release in [("lua", options.lua, "5.4"), ("lua55", options.lua55, "5.5")]:
    if mode in modes:
        version = subprocess.check_output([exe, "-v"], stderr=subprocess.STDOUT).decode()
        if not version.startswith(f"Lua {release}."):
            sys.exit(f"Expected Lua {release}, got {version.strip()}")
        print(version.strip(), file=sys.stderr)

jit = {"luajit": [options.luajit, "-joff"], "luajit-on": [options.luajit]}
for mode, command in jit.items():
    if mode in modes:
        state = "true" if mode == "luajit-on" else "false"
        version = subprocess.check_output(command + ["-e", f"assert(jit.status() == {state}); print(jit.version)"])
        print(version.decode().strip(), "JIT", state, file=sys.stderr)


def expired(*_):
    raise TimeoutError("benchmark exceeded 50 seconds")


def run(command, args, expected):
    with tempfile.TemporaryFile() as output:
        actions = [(os.POSIX_SPAWN_DUP2, output.fileno(), 1)]
        start = time.perf_counter_ns()
        pid = os.posix_spawnp(command[0], command + args, os.environ, file_actions=actions)
        signal.alarm(50)
        try:
            _, status, usage = os.wait4(pid, 0)
        except TimeoutError:
            os.kill(pid, signal.SIGKILL)
            os.waitpid(pid, 0)
            raise
        finally:
            signal.alarm(0)
        elapsed = (time.perf_counter_ns() - start) / 1e6
        output.seek(0)
        actual = output.read()
        if status or (expected is not None and actual != expected):
            raise RuntimeError((command, args, status, actual, expected))
        return elapsed, usage.ru_maxrss / (1048576 if sys.platform == "darwin" else 1024)


signal.signal(signal.SIGALRM, expired)
writer = csv.writer(sys.stdout)
writer.writerow(["program", "outer", "inner", "trial", "runtime", "wall_ms", "peak_MiB"])
for position, (name, title, inner, *_) in enumerate(programs):
    if options.programs and name not in options.programs:
        continue
    source = str(options.source_dir / f"{name}.lua")
    commands = {
        "lua": [options.lua, source],
        "lua55": [options.lua55, source],
        **{mode: command + [source] for mode, command in jit.items()},
        "no-jit": [options.quench, "--no-jit", source],
        "default": [options.quench, source],
        "aot": [str(options.aot_dir / name)],
        "cpp": [str(options.cpp_dir / name)] if options.cpp_dir else [options.cpp, title],
    }
    for count, trials in [(0, options.launches), (1, options.runs)]:
        args = [str(count), inner]
        expected = f"{title} ok {count}\n".encode()
        for trial in range(trials):
            first = (trial + position) % len(modes)
            for mode in modes[first:] + modes[:first]:
                harness = mode == "cpp" and not options.cpp_dir
                if harness and count == 0:
                    continue  # its harness divides by the number of rounds
                ms, rss = run(commands[mode], args, None if harness else expected)  # the C++ harness prints its own report
                writer.writerow([name, count, inner, trial, mode, ms, rss])
                sys.stdout.flush()
