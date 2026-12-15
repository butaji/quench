#!/usr/bin/env python3
"""Compile-status and Ir gate: every bench of quench-bench/aot-pure.txt compiles as a pure residual image, its image
prints a score with no error, and its Ir per run does not rise above the number its line records.

The stock program is the one tools/bench-board.py builds (its SUITE and RUNNER). Ir per run is measured as
tools/aot-c-breakdown.py measures it: the image of base.js + bench + that tool's K runner, under callgrind with ASLR off,
(Ir(K=6) - Ir(K=2)) / 4, so startup and setup cancel. The recorded numbers only shrink: a lower measurement prints the
line to write.

Usage: tools/aot-pure.py QUENCH_BINARY"""
import importlib.util, os, subprocess, sys, tempfile

sys.dont_write_bytecode = True  # loading bench-board.py leaves no __pycache__ in the tree

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "tools", "lib"))
from board import CLEAN_ENV, fresh_copy
import callgrind
spec = importlib.util.spec_from_file_location("bench_board", os.path.join(ROOT, "tools", "bench-board.py"))
board = importlib.util.module_from_spec(spec)
spec.loader.exec_module(board)
spec = importlib.util.spec_from_file_location("aot_c_breakdown", os.path.join(ROOT, "tools", "aot-c-breakdown.py"))
breakdown = importlib.util.module_from_spec(spec)
spec.loader.exec_module(breakdown)
LO, HI = 2, 6


def benches():
    """(bench, recorded Ir per run) for each line of aot-pure.txt."""
    with open(os.path.join(ROOT, "quench-bench", "aot-pure.txt")) as f:
        rows = [line.split() for line in f if line.strip() and not line.startswith("#")]
    return [(row[0], int(row[1])) for row in rows]


def first_line(done):
    """The first line of a refused or failed compile's output, or a note that it printed none."""
    lines = (done.stdout + done.stderr).strip().splitlines()
    return (lines[0] if lines else "no output")[:300]


def ir_per_run(quench, bench, work):
    """The image's Ir per run (module docstring), or a problem string."""
    source = os.path.join(work, bench + "-k.js")
    with open(source, "w") as f:
        f.write(breakdown.js_program(bench))
    image = os.path.join(work, bench + "-k.aot")
    env = dict(CLEAN_ENV, XDG_CACHE_HOME=tempfile.mkdtemp(dir=work), QUENCH_STARTUP_SNAPSHOT="off")
    built = subprocess.run([quench, "compile", source, "-o", image], env=env, capture_output=True, text=True, timeout=600)
    if built.returncode != 0 or not os.path.exists(image):
        return "K runner refused: " + first_line(built)
    runs = {}
    for k in (LO, HI):
        job = (f"{bench}-{k}", [fresh_copy(image, work), str(k)], os.path.join(work, f"{bench}-{k}.cg"),
               f"done {k}")
        runs[k] = breakdown.profile_one(work, job)[1].collected
    return int(callgrind.per_iter(runs[HI], runs[LO], HI - LO))


def check(quench, bench, work):
    source = os.path.join(work, bench + ".js")
    with open(source, "w") as f:
        f.write(open(os.path.join(board.SUITE, "base.js")).read() + open(os.path.join(board.SUITE, bench + ".js")).read()
                + board.RUNNER + "\n")
    image = os.path.join(work, bench + ".aot")
    env = dict(CLEAN_ENV, XDG_CACHE_HOME=tempfile.mkdtemp(dir=work), QUENCH_STARTUP_SNAPSHOT="off")
    built = subprocess.run([quench, "compile", source, "-o", image], env=env, capture_output=True, text=True, timeout=600)
    if built.returncode != 0 or not os.path.exists(image):
        return "refused: " + first_line(built)
    ran = subprocess.run([image], env=env, capture_output=True, text=True, timeout=600)
    if ran.returncode != 0 or "ERR " in ran.stdout or "Score " not in ran.stdout:
        return "image failed: status %d %s" % (ran.returncode, (ran.stdout + ran.stderr)[-300:])
    return None


def main():
    quench = os.path.abspath(sys.argv[1])
    work = tempfile.mkdtemp()
    failed = 0
    for bench, recorded in benches():
        problem = check(quench, bench, work)
        ir = None if problem else ir_per_run(quench, bench, work)
        if isinstance(ir, str):
            problem = ir
        elif ir is not None and ir > recorded:
            problem = "Ir per run %d above the recorded %d" % (ir, recorded)
        if problem:
            print("FAIL aot-pure %s: %s" % (bench, problem))
        else:
            lower = "; lower its line to `%s %d`" % (bench, ir) if ir < recorded else ""
            print("ok   aot-pure %s Ir/run %d (recorded %d%s)" % (bench, ir, recorded, lower))
        failed |= problem is not None
    sys.exit(1 if failed else 0)


main()
