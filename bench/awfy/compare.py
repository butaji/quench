"""Compare independent Quench, Lua 5.4, LuaJIT and C++ processes on the AWFY programs. For C++, build the harness first:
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
parser.add_argument("--lua", default="lua5.4")
parser.add_argument("--luajit", default="luajit")
parser.add_argument("--quench", default="target/quench")
parser.add_argument("--cpp", default="target/harness")
parser.add_argument("--aot-dir", type=Path, default=Path("target/aot"))
parser.add_argument("--source-dir", type=Path, default=Path("target/awfy"))
parser.add_argument("--modes", default="lua,no-jit,default,aot", help="comma-separated lua,luajit,no-jit,default,aot,cpp")
parser.add_argument("--runs", type=int, default=3)
parser.add_argument("programs", nargs="*")
options = parser.parse_args()
modes = options.modes.split(",")
programs = [line.split() for line in Path("bench/awfy/programs.txt").read_text().splitlines()]
unknown = set(options.programs) - {row[0] for row in programs}
if unknown:
    parser.error(f"unknown programs {sorted(unknown)}")
if not set(modes) <= {"lua", "luajit", "no-jit", "default", "aot", "cpp"} or len(modes) != len(set(modes)):
    parser.error("choose unique modes from lua,luajit,no-jit,default,aot,cpp")
if options.runs < 1:
    parser.error("--runs must be positive")
if "lua" in modes:
    version = subprocess.check_output([options.lua, "-v"], stderr=subprocess.STDOUT).decode()
    if not version.startswith("Lua 5.4."):
        sys.exit(f"Expected Lua 5.4, got {version.strip()}")
    print(version.strip(), file=sys.stderr)


if "luajit" in modes:
    version = subprocess.check_output([options.luajit, "-joff", "-e", "assert(not jit.status()); print(jit.version)"])
    print(version.decode().strip(), "JIT off", file=sys.stderr)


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
        "luajit": [options.luajit, "-joff", source],
        "no-jit": [options.quench, "--no-jit", source],
        "default": [options.quench, source],
        "aot": [str(options.aot_dir / name)],
        "cpp": [options.cpp, title],
    }
    for count, trials in [(0, 10), (1, options.runs)]:
        args = [str(count), inner]
        expected = f"{title} ok {count}\n".encode()
        for trial in range(trials):
            first = (trial + position) % len(modes)
            for mode in modes[first:] + modes[:first]:
                if mode == "cpp" and count == 0:
                    continue  # its harness divides by the number of rounds
                ms, rss = run(commands[mode], args, None if mode == "cpp" else expected)  # the C++ harness prints its own report
                writer.writerow([name, count, inner, trial, mode, ms, rss])
                sys.stdout.flush()
