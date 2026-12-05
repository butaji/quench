#!/usr/bin/env python3
"""Compile-status gate: every bench of quench-bench/aot-pure.txt compiles as a pure residual image and its image
prints a score with no error. The stock program is the one tools/bench-board.py builds (its SUITE and RUNNER).

Usage: tools/aot-pure.py QUENCH_BINARY"""
import importlib.util, os, subprocess, sys, tempfile

sys.dont_write_bytecode = True  # loading bench-board.py leaves no __pycache__ in the tree

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
spec = importlib.util.spec_from_file_location("bench_board", os.path.join(ROOT, "tools", "bench-board.py"))
board = importlib.util.module_from_spec(spec)
spec.loader.exec_module(board)


def benches():
    with open(os.path.join(ROOT, "quench-bench", "aot-pure.txt")) as f:
        return [line.strip() for line in f if line.strip() and not line.startswith("#")]


def check(quench, bench, work):
    source = os.path.join(work, bench + ".js")
    with open(source, "w") as f:
        f.write(open(os.path.join(board.SUITE, "base.js")).read() + open(os.path.join(board.SUITE, bench + ".js")).read()
                + board.RUNNER + "\n")
    image = os.path.join(work, bench + ".aot")
    env = dict(board.CLEAN_ENV, XDG_CACHE_HOME=tempfile.mkdtemp(dir=work), QUENCH_STARTUP_SNAPSHOT="off")
    built = subprocess.run([quench, "compile", source, "-o", image], env=env, capture_output=True, text=True, timeout=600)
    if built.returncode != 0 or not os.path.exists(image):
        return "refused: " + (built.stdout + built.stderr).strip().splitlines()[0][:300]
    ran = subprocess.run([image], env=env, capture_output=True, text=True, timeout=600)
    if ran.returncode != 0 or "ERR " in ran.stdout or "Score " not in ran.stdout:
        return "image failed: status %d %s" % (ran.returncode, (ran.stdout + ran.stderr)[-300:])
    return None


def main():
    quench = os.path.abspath(sys.argv[1])
    work = tempfile.mkdtemp()
    failed = 0
    for bench in benches():
        problem = check(quench, bench, work)
        print(("FAIL aot-pure %s: %s" % (bench, problem)) if problem else "ok   aot-pure " + bench)
        failed |= problem is not None
    sys.exit(1 if failed else 0)


main()
