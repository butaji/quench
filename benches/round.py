#!/usr/bin/env python3
"""One round on an algorithm, from an edit in qc/ to the answer, in seconds: builds what the edit touched and counts instructions beside C.

benches/round.py [--code] [--keep] [--build-work] [--language js] [--rounds N] name ...

Counts are exact and don't disturb each other, so several trees can do their rounds at the same time. Times are taken alone, with run.py. `before` is the
state that --keep noted last. --code adds the machine code of the hottest straight runs, C's and ours: how often each is run per step, and what it costs.
Needs Linux with valgrind. A number is instructions per step: the slope between a run and one three times as long.
"""
import argparse
import fcntl
import collections
import json
import os
from pathlib import Path
import struct
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor

from run import FOLDERS, commands, inventory, quench_path, root, timed
sys.path.insert(0, str(root / "bench"))
from qc_sources import qc_sources
from callgrind import run_callgrind
from operations import instructions

out = root / "target/round"
MODES = ["C", "aot", "default", "no-jit"]
STEPS = {"C": 100000, "aot": 100000, "default": 300000, "no-jit": 20000}      # of the shorter run; the default has to be warm
SHOWN = 0.9         # of all instructions


def build():
    """Build one shared runtime, serializing concurrent Lua and JS round runs."""
    shared = root / "target/round/shared"
    shared.mkdir(parents=True, exist_ok=True)
    qx_roots = ("core", "mix", "print", "qx", "rt", "on")
    sources = qc_sources(root)
    qx_sources = qc_sources(root, qx_roots)
    qx, runtime = shared / "qx", shared / "quench"
    with (shared / "build.lock").open("w") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        qx_source_mtimes = [file.stat().st_mtime for file in qx_sources if file.exists()]
        qx_source_mtimes.append((root / "qc/quench").stat().st_mtime)
        if not qx.exists() or qx.stat().st_mtime < max(qx_source_mtimes):
            subprocess.run([root / "target/qx", "qx/main.qc", qx], cwd=root, check=True)
        source_mtimes = [file.stat().st_mtime for file in sources if file.exists()]
        source_mtimes.append((root / "qc/quench").stat().st_mtime)
        if not runtime.exists() or runtime.stat().st_mtime < max(qx.stat().st_mtime, *source_mtimes):
            temporary = shared / f"quench.{os.getpid()}.new"
            try:
                subprocess.run([qx, "quench/linux.qc", temporary], cwd=root, check=True)
                os.replace(temporary, runtime)
            finally:
                temporary.unlink(missing_ok=True)
    return runtime


def counted(command, rounds, file, deadline=None):
    timeout = 50 if deadline is None else deadline - time.monotonic()
    done = run_callgrind([*command, str(rounds)], file, timeout=timeout, extra=("--dump-instr=yes", "--compress-pos=no"))
    if done.returncode:
        sys.exit(f"{command[0]}: {done.stderr[-300:]}")
    at, called = collections.Counter(), False
    for line in open(file):
        if line.startswith("0x") and not called:
            words = line.split()
            at[int(words[0], 16)] += int(words[-1])
        called = line.startswith("calls=")
    return at, done.stdout.strip()


def sample_rounds(mode, steps, rounds=None):
    return max(1, STEPS[mode] // steps) if rounds is None else rounds


def verify_answers(name, jobs, measured, modes):
    grouped = {}
    for turns in (1, 3):
        for mode in modes:
            count = jobs[mode, turns]
            grouped.setdefault(count, set()).add(measured[mode, turns][1])
    for count, answers in grouped.items():
        if len(answers) != 1:
            raise SystemExit(f"{name}: the answers differ at {count} rounds")


def per_step(ways, name, steps, rounds=None, *, deadline=None):
    """What each way costs at each address, per step."""
    jobs = {(mode, turns): sample_rounds(mode, steps, rounds) * turns
            for mode in ways for turns in (3, 1)}
    with ThreadPoolExecutor(4) as pool:
        measured = dict(zip(jobs, pool.map(lambda job: counted(ways[job[0]], jobs[job], out / f"{name}.{job[0]}.{job[1]}.callgrind", deadline), jobs)))
    verify_answers(name, jobs, measured, ways)
    counts = {job: measured[job][0] for job in jobs}
    return {mode: {at: (n - counts[mode, 1][at]) / 2 / jobs[mode, 1] / steps for at, n in counts[mode, 3].items()} for mode in ways}


def show(title, binary, counts):
    """The straight runs that make up most of what is executed, in the order of the code."""
    runs = []
    for at in sorted(at for at, n in counts.items() if n > 0):
        if runs and at - runs[-1][-1] < 16 and abs(counts[at] - counts[runs[-1][-1]]) < 1e-9:
            runs[-1].append(at)
        else:
            runs.append([at])
    runs.sort(key=lambda run: -sum(map(counts.get, run)))
    rest, chosen = SHOWN * sum(map(max, counts.values(), [0] * len(counts))), []
    while runs and rest > 0:
        chosen.append(runs.pop(0))
        rest -= sum(map(counts.get, chosen[-1]))
    data = binary.read_bytes()
    first, number = struct.unpack_from("<Q", data, 32)[0], struct.unpack_from("<H", data, 56)[0]
    parts = [struct.unpack_from("<IIQQQQQQ", data, first + 56 * i) for i in range(number)]
    print(f"\n== {title}")
    for run in sorted(chosen):
        print(f"-- {counts[run[0]]:.2f} times per step, {len(run)} instructions, {sum(map(counts.get, run)):.2f}")
        for kind, _, offset, start, _, size, *_ in parts:
            if kind == 1 and start <= run[0] < start + size:
                text = subprocess.run(["objdump", "-D", "-b", "binary", "-mi386:x86-64", "-Mintel", "--no-show-raw-insn", f"--adjust-vma={start - offset}",
                                       f"--start-address={run[0]}", f"--stop-address={run[-1] + 1}", binary], capture_output=True, text=True, check=True).stdout
                print("\n".join(line for line in text.split("\n")[7:] if line.strip()))


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--code", action="store_true")
    parser.add_argument("--quench", type=Path,
                        help="use this Quench executable or target directory instead of building a shared runtime")
    parser.add_argument("--keep", action="store_true")
    parser.add_argument("--build-work", action="store_true", help="count the AOT compiler's Callgrind instructions")
    parser.add_argument("--language", choices=["lua", "js", "wasm"], default="lua")
    parser.add_argument("--rounds", type=int, help="use exactly N and 3N program rounds for low/high Callgrind samples")
    parser.add_argument("names", nargs="+")
    options = parser.parse_args()
    if options.rounds is not None and options.rounds < 1:
        parser.error("--rounds must be positive")
    global out
    out = root / "target/round" / options.language
    table, start = inventory(options.names), time.time()
    out.mkdir(parents=True, exist_ok=True)
    runtime = build() if options.quench is None else quench_path(options.quench)
    if not runtime.is_file():
        parser.error(f"Quench executable not found: {runtime}")
    built = time.time()
    kept = out / "kept.json"
    before = json.loads(kept.read_text()) if kept.exists() else {}
    print(f"{'instructions per step':<22}" + "".join(f"{mode:>18}" for mode in MODES))
    for name in options.names:
        measured = {}
        def count_build(command):
            measured["build-work"] = instructions(command)[0]
        ways = {mode: ways[0] for mode, ways in commands(name, FOLDERS[table[name]["folder"]], options.language, runtime,
                                                           count_build if options.build_work else None).items() if mode in MODES}
        answers = {mode: timed(command, 7)[1] for mode, command in ways.items()}
        if len(set(answers.values())) > 1:
            sys.exit(f"{name}.{options.language}: the answers differ across round.py modes: {answers}")
        counts = per_step(ways, name, int(table[name]["steps"]), options.rounds)
        totals = {mode: sum(count.values()) for mode, count in counts.items()}
        old = before.get(name, {})
        print(f"{name:<22}" + "".join(f"{f'{old[m]:.2f} -> ' if m in old and m != 'C' else '':>11}{totals[m]:>7.2f}" for m in MODES), flush=True)
        if options.build_work:
            previous = old.get("build-work")
            delta = "" if previous is None else f" ({measured['build-work'] - previous:+d})"
            print(f"  AOT build: {measured['build-work']} Callgrind instructions{delta}", flush=True)
        if options.code:
            for mode in ("C", "aot"):
                show(f"{name}, {mode}", ways[mode][0], counts[mode])
        if options.keep:
            before[name] = old | totals | measured
    if options.keep:
        kept.write_text(json.dumps(before))
    print(f"built in {built - start:.1f} s, answered in {time.time() - start:.1f} s", file=sys.stderr)


if __name__ == "__main__":
    main()
