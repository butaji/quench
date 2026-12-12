#!/usr/bin/env python3
"""lua-board.py QUENCH [--runs 3] [--benches fib,nbody] [--work DIR] [--extra]

The Lua no-jit comparison board. Each quench-bench/lua/NAME.lua (and awfy/NAME.lua, the vendored AWFY suite) runs under Quench --no-jit, lua5.4 and
luajit -joff: the median wall time and peak RSS of RUNS runs, each on a fresh copy of the program alone in
its own directory, with stdout required to equal NAME.expected on every run. --extra adds luajit with its
JIT and Quench's default mode (informational only). Startup: `print("hi")`, RUNS * STARTUP_FACTOR runs.
Targets: best rival time / Quench time >= 1.5; Quench RSS / lowest rival RSS <= 0.5;
Quench startup / best rival startup <= 1.0. The launcher and run helpers come from tools/bench-board.py.
"""
import argparse, glob, importlib.util, os, shutil, statistics, subprocess, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
LUA_DIR = os.path.join(ROOT, "quench-bench", "lua")
BENCH_BOARD = os.path.join(ROOT, "tools", "bench-board.py")
QUENCH, LUA, JIT_OFF, JIT, DEFAULT = "quench no-jit", "lua5.4", "luajit -joff", "luajit (JIT)", "quench default"
SCORE_TARGET, RSS_TARGET, STARTUP_TARGET = 1.5, 0.5, 1.0
STARTUP_FACTOR = 3
STARTUP_SOURCE, STARTUP_EXPECTED = 'print("hi")\n', "hi\n"
KIB_PER_MB, MS_PER_S = 1024, 1000
WORK = None  # the run's work dir, set by main


def load_bench_board():
    spec = importlib.util.spec_from_file_location("bench_board", BENCH_BOARD)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def measure(bb, prefix, cold, source, expected, runs):
    """Median wall ms and peak RSS MB over `runs` runs of `source`, each copied alone into a fresh directory.
    cold: each run gets a fresh empty XDG_CACHE_HOME and QUENCH_STARTUP_SNAPSHOT=off. fail names the first bad run."""
    walls, sizes, fail = [], [], None
    for _ in range(runs):
        program = os.path.join(tempfile.mkdtemp(dir=WORK), os.path.basename(source))
        shutil.copy(source, program)
        env = bb.CLEAN_ENV
        if cold:
            env = dict(env, XDG_CACHE_HOME=tempfile.mkdtemp(dir=WORK), QUENCH_STARTUP_SNAPSHOT="off")
        began = time.perf_counter()
        out, status, peak = bb.run(prefix + [program], env)
        walls.append(time.perf_counter() - began)
        sizes.append(peak / KIB_PER_MB)
        if fail is None and (status or out != expected):
            fail = f"FAIL (exit {status})" if status else "FAIL (exit 0, output differs)"
    return {"ok": fail is None, "ms": statistics.median(walls) * MS_PER_S, "mb": statistics.median(sizes), "fail": fail}


def best(results, key):
    """The smallest `key` over the results that ran correctly, or None."""
    values = [r[key] for r in results if r["ok"]]
    return min(values) if values else None


def compare(q, rivals):
    """(best rival ms, lowest rival MB, Quench MB / lowest rival MB); None where Quench or every rival failed."""
    rival_ms, rival_mb = best(rivals, "ms"), best(rivals, "mb")
    memory = q["mb"] / rival_mb if q["ok"] and rival_mb is not None else None
    return rival_ms, rival_mb, memory


def ratio_cell(ratio, target, higher):
    """(cell text, passed) for `ratio` against `target`: at least it when higher, at most it otherwise."""
    if ratio is None:
        return "- FAIL", False
    passed = ratio >= target if higher else ratio <= target
    bound = ">=" if higher else "<="
    return f"{ratio:.2f}x ({bound}{target}) {'PASS' if passed else 'FAIL'}", passed


def shown(result, key):
    return f"{result[key]:,.1f}" if result["ok"] else result["fail"]


def bench_row(name, res):
    q, lua, jit_off = res[QUENCH], res[LUA], res[JIT_OFF]
    rival_ms, rival_mb, memory = compare(q, [lua, jit_off])
    speed = rival_ms / q["ms"] if q["ok"] and rival_ms is not None else None
    score_cell, score_ok = ratio_cell(speed, SCORE_TARGET, True)
    rss_cell, rss_ok = ratio_cell(memory, RSS_TARGET, False)
    passed = score_ok and rss_ok
    cells = [name, shown(q, "ms"), shown(lua, "ms"), shown(jit_off, "ms"), score_cell, shown(q, "mb"),
             "-" if rival_mb is None else f"{rival_mb:,.1f}", rss_cell, "PASS" if passed else "FAIL"]
    return "| " + " | ".join(cells) + " |", passed, speed


def startup_row(res):
    q, lua, jit_off = res[QUENCH], res[LUA], res[JIT_OFF]
    rival_ms, rival_mb, memory = compare(q, [lua, jit_off])
    ratio = q["ms"] / rival_ms if q["ok"] and rival_ms is not None else None
    startup_cell, passed = ratio_cell(ratio, STARTUP_TARGET, False)
    cells = ["startup (print hi)", shown(q, "ms"), shown(lua, "ms"), shown(jit_off, "ms"), startup_cell,
             shown(q, "mb"), "-" if rival_mb is None else f"{rival_mb:,.1f}",
             "-" if memory is None else f"{memory:.2f}x (no target)", "PASS" if passed else "FAIL"]
    return "| " + " | ".join(cells) + " |"


def main():
    global WORK
    ap = argparse.ArgumentParser()
    ap.add_argument("quench")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--benches", default=None, help="comma-separated NAMEs from quench-bench/lua, awfy/NAME for the AWFY suite (default: all)")
    ap.add_argument("--work", default=None)
    ap.add_argument("--extra", action="store_true", help="also luajit with its JIT and Quench default (informational)")
    a = ap.parse_args()
    WORK = os.path.abspath(a.work or tempfile.mkdtemp(prefix="lua-board-"))
    os.makedirs(WORK, exist_ok=True)
    quench = os.path.abspath(a.quench)
    # The board's own programs, then the vendored Are We Fast Yet suite as awfy/NAME.
    available = sorted(os.path.relpath(p, LUA_DIR)[:-len(".lua")]
                       for pattern in ("*.lua", os.path.join("awfy", "*.lua")) for p in glob.glob(os.path.join(LUA_DIR, pattern)))
    names = a.benches.split(",") if a.benches else available
    unknown = [n for n in names if n not in available]
    if unknown:
        ap.error("no such bench: " + ", ".join(unknown))
    bb = load_bench_board()
    bb.launcher(WORK)
    main_engines = [(QUENCH, [quench, "--no-jit"], True), (LUA, ["lua5.4"], False), (JIT_OFF, ["luajit", "-joff"], False)]
    extra_engines = [(JIT, ["luajit"], False), (DEFAULT, [quench], True)] if a.extra else []
    commit = subprocess.run(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"], capture_output=True, text=True).stdout.strip()
    uname = os.uname()
    header = (f"Quench `{quench}` (commit {commit or 'unknown'}); {a.runs} runs per cell; "
              f"machine {uname.sysname} {uname.release} {uname.machine}, nproc {os.cpu_count()}")
    print(header, flush=True)
    rows, extra_rows, speeds, passes = [], [], [], 0
    for name in names:
        source = os.path.join(LUA_DIR, name + ".lua")
        with open(os.path.join(LUA_DIR, name + ".expected")) as f:
            expected = f.read()
        res = {label: measure(bb, prefix, cold, source, expected, a.runs) for label, prefix, cold in main_engines + extra_engines}
        row, passed, speed = bench_row(name, res)
        rows.append(row)
        passes += passed
        if speed is not None:
            speeds.append(speed)
        if a.extra:
            extra_rows.append(f"| {name} | {shown(res[JIT], 'ms')} | {shown(res[DEFAULT], 'ms')} |")
        print(row, flush=True)
    startup = os.path.join(WORK, "startup.lua")
    with open(startup, "w") as f:
        f.write(STARTUP_SOURCE)
    res = {label: measure(bb, prefix, cold, startup, STARTUP_EXPECTED, a.runs * STARTUP_FACTOR) for label, prefix, cold in main_engines}
    startup_line = startup_row(res)
    print(startup_line, flush=True)
    geo = f"{statistics.geometric_mean(speeds):.2f}x" if speeds else "-"
    table = ["| bench | quench no-jit ms | lua5.4 ms | luajit -joff ms | score x (>=1.5) | quench RSS MB | best rival RSS MB | RSS x (<=0.5) | pass |",
             "|---|---:|---:|---:|---|---:|---:|---|---|"]
    table += rows + [startup_line, "", f"**Summary:** {passes}/{len(names)} benches pass, geomean score ratio {geo}"]
    if a.extra:
        table += ["", "Informational (--extra):", "| bench | luajit (JIT) ms | quench default ms |", "|---|---:|---:|"] + extra_rows
    print("\n".join(table), flush=True)
    with open(os.path.join(WORK, "board.md"), "w") as f:
        f.write("\n".join([header, ""] + table) + "\n")
    print(f"written: {os.path.join(WORK, 'board.md')}")


if __name__ == "__main__":
    main()
