#!/usr/bin/env python3
"""lua-board.py QUENCH [--suite lua|awfy] [--quench-mode no-jit|aot|default] [--iterations 1] [--runs 3] [--benches fib,nbody] [--work DIR] [--extra]

In --quench-mode default the rivals are Lua and JIT-enabled LuaJIT for both suites. Both must
validate. Targets are 2x speed, 0.25x peak RSS and 0.75x startup against the best rival per metric.

The original Lua comparison board. Each bench of the suite runs under Quench (--quench-mode no-jit, or aot: an image that
`quench compile` made of the bench once, cold), lua5.4 and luajit -joff: the median wall time and peak RSS of RUNS runs,
each on a fresh copy of the program alone in its own directory, with stdout required to equal the bench's expected text
on every run. --suite lua (default): quench-bench/lua/NAME.lua against NAME.expected. --suite awfy: quench-bench/lua/awfy/
NAME.lua run with ITERATIONS as its argument, and the AWFY C++ port (quench-bench/c-analogues/awfy, built once with
c++ -O2) as a native column: it must exit 0 and print "iterations=". --extra adds luajit with its JIT and Quench's default
mode (informational only). Startup: `print("hi")`, RUNS * STARTUP_FACTOR runs (awfy: against a C program printing "hi").
Targets: best rival time / Quench time >= 1.5 (awfy: the C++ port); Quench RSS / lowest rival RSS <= the suite's RSS target
(lua 0.5, awfy 0.05, both against the C++ port for awfy); Quench startup / best rival startup <= the startup target
(lua 1.0, awfy 0.75 against the C program). The launcher and run helpers come from tools/bench-board.py.
"""
import argparse, glob, importlib.util, os, shutil, statistics, subprocess, sys, tempfile, time
from collections import namedtuple

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "tools", "lib"))
from tiers import TIERS
BENCH_BOARD = os.path.join(ROOT, "tools", "bench-board.py")
LUA_DIR = os.path.join(ROOT, "quench-bench", "lua")
AWFY_DIR = os.path.join(LUA_DIR, "awfy")
AWFY_CPP_DIR = os.path.join(ROOT, "quench-bench", "c-analogues", "awfy")
AWFY_CPP_SOURCES = ["harness.cpp", "deltablue.cpp", "memory/object_tracker.cpp", "richards.cpp"]
# bench -> (the C++ harness's class name, the inner iterations the Lua script bakes in)
AWFY_CPP = {
    "bounce": ("Bounce", 1500), "cd": ("CD", 250), "deltablue": ("DeltaBlue", 12000), "havlak": ("Havlak", 1500),
    "json": ("Json", 100), "list": ("List", 1500), "mandelbrot": ("Mandelbrot", 500), "nbody": ("NBody", 250000),
    "permute": ("Permute", 1000), "queens": ("Queens", 1000), "richards": ("Richards", 100), "sieve": ("Sieve", 3000),
    "storage": ("Storage", 1000), "towers": ("Towers", 600),
}
QUENCH, LUA, JIT_OFF, CPP = "quench", "lua5.4", "luajit -joff", "C++ -O2"
JIT, DEFAULT = "luajit (JIT)", "quench default"
# A --quench-mode: its table label, the flags it runs with, and whether it runs a compiled image of the script.
QuenchMode = namedtuple("QuenchMode", "label flags aot")
QUENCH_MODES = {"no-jit": QuenchMode("quench no-jit", TIERS["no-jit"], False),
                "aot": QuenchMode("quench aot", [], True),
                "default": QuenchMode(DEFAULT, TIERS["default"], False)}
SCORE_TARGET = 1.5
LUA_RSS_TARGET, LUA_STARTUP_TARGET = 0.5, 1.0
AWFY_RSS_TARGET, AWFY_STARTUP_TARGET = 0.05, 0.75
Suite = namedtuple("Suite", "dir rivals columns rss_head rss_target startup_target awfy score_target", defaults=(SCORE_TARGET,))
SUITES = {
    "lua": Suite(LUA_DIR, (LUA, JIT_OFF), (LUA, JIT_OFF), "best rival RSS MB", LUA_RSS_TARGET, LUA_STARTUP_TARGET, False),
    "awfy": Suite(AWFY_DIR, (CPP,), (LUA, JIT_OFF, CPP), "C++ -O2 RSS MB", AWFY_RSS_TARGET, AWFY_STARTUP_TARGET, True),
}
DEFAULT_RIVALS = (LUA, JIT)
DEFAULT_SCORE_TARGET, DEFAULT_RSS_TARGET, DEFAULT_STARTUP_TARGET = 2.0, 0.25, 0.75


def comparison(a):
    suite = SUITES[a.suite]
    if a.quench_mode != "default":
        return suite
    return suite._replace(rivals=DEFAULT_RIVALS, columns=DEFAULT_RIVALS, rss_head="best rival RSS MB",
                          score_target=DEFAULT_SCORE_TARGET, rss_target=DEFAULT_RSS_TARGET,
                          startup_target=DEFAULT_STARTUP_TARGET)


# How to run one engine on one bench. source is copied alone into a fresh directory per run; argv(copy) builds the
# command; cold gives the run a fresh cache; check(out, status) is None or the FAIL cell; refusal (aot) fails the row.
Engine = namedtuple("Engine", "source argv cold check refusal", defaults=(None,))
STARTUP_FACTOR = 3
STARTUP_SOURCE, STARTUP_EXPECTED = 'print("hi")\n', "hi\n"
HELLO_SOURCE = '#include <stdio.h>\nint main(void) { puts("hi"); return 0; }\n'
ONE_ITERATION = " 1\n"  # the tail of an awfy .expected file: '<Name> ok 1'
REASON_CHARS = 120
KIB_PER_MB, MS_PER_S = 1024, 1000
WORK = BB = None  # the run's work dir and bench-board module, set by main


def load_bench_board():
    spec = importlib.util.spec_from_file_location("bench_board", BENCH_BOARD)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def cold_env():
    """The clean environment with a new, empty XDG_CACHE_HOME and no startup snapshot: one cold Quench run's."""
    return dict(BB.CLEAN_ENV, XDG_CACHE_HOME=tempfile.mkdtemp(dir=WORK), QUENCH_STARTUP_SNAPSHOT="off")


def exact(expected):
    """A check: exit 0 and stdout equal to `expected`."""
    def check(out, status):
        if status:
            return f"FAIL (exit {status})"
        return None if out == expected else "FAIL (exit 0, output differs)"
    return check


def cpp_check(out, status):
    if status:
        return f"FAIL (exit {status})"
    return None if "iterations=" in out else "FAIL (exit 0, no iterations= line)"


def expected_for(suite, script, iterations):
    """The script's expected stdout for `iterations`. The awfy files hold the 1-iteration line, so only its count changes."""
    path = os.path.splitext(script)[0] + ".expected"
    with open(path) as f:
        text = f.read()
    if not suite.awfy:
        return text
    if not text.endswith(ONE_ITERATION):
        raise SystemExit(f"{path}: expected output must end with {ONE_ITERATION!r}")
    return text[:-len(ONE_ITERATION)] + f" {iterations}\n"


def compile_aot(quench, script, image):
    """Compiles `script` into `image` with `quench`, cold, once. None, or the row's FAIL cell naming the refusal."""
    proc = subprocess.run([quench, "compile", script, "-o", image], capture_output=True, env=cold_env())
    if proc.returncode == 0:
        return None
    lines = proc.stderr.decode(errors="replace").strip().splitlines()
    return f"FAIL (refused: {(lines[-1] if lines else '')[:REASON_CHARS]})"


def quench_engine(a, tail, script, expected):
    mode = QUENCH_MODES[a.quench_mode]
    if not mode.aot:
        return Engine(script, lambda p: [a.quench, *mode.flags, p] + tail, True, exact(expected))
    image = os.path.join(WORK, os.path.basename(script) + ".aot")
    return Engine(image, lambda p: [p] + tail, True, exact(expected), compile_aot(a.quench, script, image))


def cpp_engine(name, exe, iterations):
    cls, inner = AWFY_CPP[name]
    return Engine(exe, lambda p: [p, cls, str(iterations), str(inner)], False, cpp_check)


def build_cpp(work):
    exe = os.path.join(work, "awfy-cpp")
    subprocess.run(["c++", "-O2", "-ffp-contract=off", "-std=c++17", *AWFY_CPP_SOURCES, "-o", exe], cwd=AWFY_CPP_DIR, check=True)
    return exe


def build_hello(work):
    source, exe = os.path.join(work, "hello.c"), os.path.join(work, "hello")
    with open(source, "w") as f:
        f.write(HELLO_SOURCE)
    subprocess.run(["cc", "-O2", "-o", exe, source], check=True)
    return exe


def main_engines(a, tail, script, expected, native, extra=False):
    """Select the comparison engines before launching any processes."""
    engines = {
        QUENCH: quench_engine(a, tail, script, expected),
        LUA: Engine(script, lambda p: ["lua5.4", p] + tail, False, exact(expected)),
    }
    if a.quench_mode == "default" or extra:
        engines[JIT] = Engine(script, lambda p: ["luajit", p] + tail, False, exact(expected))
    if a.quench_mode != "default":
        engines[JIT_OFF] = Engine(script, lambda p: ["luajit", "-joff", p] + tail, False, exact(expected))
    if extra:
        engines[DEFAULT] = Engine(script, lambda p: [a.quench, p] + tail, True, exact(expected))
    if native is not None:
        engines[CPP] = native
    return engines


def failed(reason):
    return {"ok": False, "ms": None, "mb": None, "fail": reason}


def invocation(engine):
    program = os.path.join(tempfile.mkdtemp(dir=WORK), os.path.basename(engine.source))
    shutil.copy(engine.source, program)
    return engine.argv(program), cold_env() if engine.cold else BB.CLEAN_ENV


def measure(engine, runs, startup=False):
    """Median wall ms and peak RSS MB over `runs` runs, each on a fresh copy of the source alone in its own directory.
    fail names the first bad run; a refused engine runs nothing."""
    if engine.refusal:
        return failed(engine.refusal)
    walls, sizes = [], []
    for _ in range(runs):
        argv, env = invocation(engine)
        began = time.perf_counter()
        out, status, peak = BB.run(argv, env)
        wall = time.perf_counter() - began
        if reason := engine.check(out, status):
            return failed(reason)
        if peak <= 0:
            return failed("FAIL (peak RSS unavailable)")
        # The RSS launcher and tracer take longer than a small script. Time a
        # separate fresh process directly for startup and validate both runs.
        if startup:
            argv, env = invocation(engine)
            began = time.perf_counter()
            proc = subprocess.run(argv, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            wall = time.perf_counter() - began
            if reason := engine.check(proc.stdout.decode(errors="replace"), proc.returncode):
                return failed(reason)
        walls.append(wall)
        sizes.append(peak / KIB_PER_MB)
    return {"ok": True, "ms": statistics.median(walls) * MS_PER_S, "mb": statistics.median(sizes), "fail": None}


def compare(suite, res):
    """Compare against the best time and lowest RSS only when all required engines validated."""
    q = res[QUENCH]
    rivals = [res[label] for label in suite.rivals]
    if not all(r["ok"] for r in rivals):
        return None, None, None
    rival_mb = min(r["mb"] for r in rivals)
    return min(r["ms"] for r in rivals), rival_mb, q["mb"] / rival_mb if q["ok"] else None


def ratio_cell(ratio, target, higher):
    """(cell text, passed) for `ratio` against `target`: at least it when higher, at most it otherwise."""
    if ratio is None:
        return "- FAIL", False
    passed = ratio >= target if higher else ratio <= target
    bound = ">=" if higher else "<="
    return f"{ratio:.2f}x ({bound}{target}) {'PASS' if passed else 'FAIL'}", passed


def shown(result, key):
    return f"{result[key]:,.1f}" if result["ok"] else result["fail"]


def verdict(passed):
    return "PASS" if passed else "FAIL"


def rival_mb_cell(rival_mb):
    return "-" if rival_mb is None else f"{rival_mb:,.1f}"


def ms_cells(res, suite):
    return [shown(res[QUENCH], "ms")] + [shown(res[label], "ms") for label in suite.columns]


def table_head(suite, quench_label):
    head = ["bench", f"{quench_label} ms", *(f"{label} ms" for label in suite.columns), f"score x (>={suite.score_target})",
            "quench RSS MB", suite.rss_head, f"RSS x (<={suite.rss_target})", "pass"]
    align = ["---"] + ["---:"] * (len(suite.columns) + 1) + ["---", "---:", "---:", "---", "---"]
    return ["| " + " | ".join(head) + " |", "|" + "|".join(align) + "|"]


def bench_row(suite, name, res):
    q = res[QUENCH]
    rival_ms, rival_mb, memory = compare(suite, res)
    speed = rival_ms / q["ms"] if q["ok"] and rival_ms is not None else None
    score_cell, score_ok = ratio_cell(speed, suite.score_target, True)
    rss_cell, rss_ok = ratio_cell(memory, suite.rss_target, False)
    cells = [name, *ms_cells(res, suite), score_cell, shown(q, "mb"), rival_mb_cell(rival_mb), rss_cell,
             verdict(score_ok and rss_ok)]
    return "| " + " | ".join(cells) + " |", score_ok and rss_ok, speed


def startup_row(suite, res):
    q = res[QUENCH]
    rival_ms, rival_mb, memory = compare(suite, res)
    ratio = q["ms"] / rival_ms if q["ok"] and rival_ms is not None else None
    startup_cell, passed = ratio_cell(ratio, suite.startup_target, False)
    cells = ["startup (print hi)", *ms_cells(res, suite), startup_cell, shown(q, "mb"), rival_mb_cell(rival_mb),
             "-" if memory is None else f"{memory:.2f}x (no target)", verdict(passed)]
    return "| " + " | ".join(cells) + " |"


def run_benches(a, suite, names, cpp):
    """Measures each bench; returns (rows, extra rows, score ratios, passes)."""
    rows, extra_rows, speeds, passes = [], [], [], 0
    tail = [str(a.iterations)] if suite.awfy else []
    for name in names:
        script = os.path.join(suite.dir, name + ".lua")
        expected = expected_for(suite, script, a.iterations)
        native = cpp_engine(name, cpp, a.iterations) if CPP in suite.columns else None
        engines = main_engines(a, tail, script, expected, native, a.extra)
        res = {label: measure(engine, a.runs) for label, engine in engines.items()}
        row, passed, speed = bench_row(suite, name, res)
        rows.append(row)
        passes += passed
        if speed is not None:
            speeds.append(speed)
        if a.extra:
            extra_rows.append(f"| {name} | {shown(res[JIT], 'ms')} | {shown(res[DEFAULT], 'ms')} |")
        print(row, flush=True)
    return rows, extra_rows, speeds, passes


def run_startup(a, suite, hello):
    startup = os.path.join(WORK, "startup.lua")
    with open(startup, "w") as f:
        f.write(STARTUP_SOURCE)
    native = Engine(hello, lambda p: [p], False, exact(STARTUP_EXPECTED)) if CPP in suite.columns else None
    engines = main_engines(a, [], startup, STARTUP_EXPECTED, native)
    res = {label: measure(engine, a.runs * STARTUP_FACTOR, startup=True) for label, engine in engines.items()}
    return startup_row(suite, res)


def main():
    global WORK, BB
    ap = argparse.ArgumentParser()
    ap.add_argument("quench")
    ap.add_argument("--suite", choices=list(SUITES), default="lua",
                    help="lua: quench-bench/lua; awfy: quench-bench/lua/awfy, with the C++ AWFY port")
    ap.add_argument("--quench-mode", choices=list(QUENCH_MODES), default="no-jit",
                    help="no-jit (default), aot, or default for normal tiered execution")
    ap.add_argument("--iterations", type=int, default=1, help="awfy only: the iteration count passed to every script")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--benches", default=None, help="comma-separated NAMEs of the suite (default: all)")
    ap.add_argument("--work", default=None)
    ap.add_argument("--extra", action="store_true", help="also luajit with its JIT and Quench default (informational)")
    a = ap.parse_args()
    if a.extra and a.quench_mode == "default":
        ap.error("--extra is redundant with --quench-mode default")
    if a.runs < 1 or a.iterations < 1:
        ap.error("--runs and --iterations must be positive")
    suite = comparison(a)
    a.quench = os.path.abspath(a.quench)
    WORK = os.path.abspath(a.work or tempfile.mkdtemp(prefix="lua-board-"))
    os.makedirs(WORK, exist_ok=True)
    available = sorted(os.path.splitext(os.path.basename(p))[0] for p in glob.glob(os.path.join(suite.dir, "*.lua")))
    names = a.benches.split(",") if a.benches else available
    unknown = [n for n in names if n not in available]
    if unknown:
        ap.error("no such bench: " + ", ".join(unknown))
    BB = load_bench_board()
    BB.launcher(WORK)
    cpp = build_cpp(WORK) if CPP in suite.columns else None
    hello = build_hello(WORK) if CPP in suite.columns else None
    commit = subprocess.run(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"], capture_output=True, text=True).stdout.strip()
    uname = os.uname()
    header = (f"Quench `{a.quench}` (commit {commit or 'unknown'}); suite {a.suite}, {QUENCH_MODES[a.quench_mode].label}, "
              f"{a.runs} runs per cell; machine {uname.sysname} {uname.release} {uname.machine}, nproc {os.cpu_count()}")
    print(header, flush=True)
    rows, extra_rows, speeds, passes = run_benches(a, suite, names, cpp)
    startup_line = run_startup(a, suite, hello)
    print(startup_line, flush=True)
    table = board_table(a, suite, len(names), rows, extra_rows, startup_line, speeds, passes)
    print("\n".join(table), flush=True)
    with open(os.path.join(WORK, "board.md"), "w") as f:
        f.write("\n".join([header, ""] + table) + "\n")
    print(f"written: {os.path.join(WORK, 'board.md')}")


def board_table(a, suite, total, rows, extra_rows, startup_line, speeds, passes):
    geo = f"{statistics.geometric_mean(speeds):.2f}x" if len(speeds) == total and speeds else "-"
    table = table_head(suite, QUENCH_MODES[a.quench_mode].label) + rows
    table += [startup_line, "", f"**Summary:** {passes}/{total} benches pass, geomean score ratio {geo}"]
    if a.extra:
        table += ["", "Informational (--extra):", "| bench | luajit (JIT) ms | quench default ms |", "|---|---:|---:|"] + extra_rows
    return table


if __name__ == "__main__":
    main()
