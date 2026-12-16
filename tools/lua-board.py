#!/usr/bin/env python3
"""lua-board.py QUENCH [--suite lua|awfy|primitives] [--quench-mode no-jit|aot|default] [--iterations 1] [--runs 3] [--benches fib,nbody] [--work DIR] [--extra]

Interpreter and default modes require both Lua 5.4 and LuaJIT (respectively -joff and JIT).
Every run must match the expected output. Quench must meet the speed, peak RSS and startup
targets against each rival. AOT retains the native AWFY comparison and the original Lua suite targets.
"""
import argparse, csv, glob, json, os, shutil, statistics, subprocess, sys, tempfile
from collections import namedtuple

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "tools", "lib"))
from board import CLEAN_ENV, BenchmarkImage
from proc import launcher, run
from tiers import modes, quench_path
LUA_DIR = os.path.join(ROOT, "quench-bench", "lua")
AWFY_DIR = os.path.join(LUA_DIR, "awfy")
AWFY_CPP_DIR = os.path.join(ROOT, "quench-bench", "c-analogues", "awfy")
AWFY_CPP_SOURCES = ["harness.cpp", "deltablue.cpp", "memory/object_tracker.cpp", "richards.cpp"]
# The work multiplier every awfy engine gets as its third (Lua, Quench) or fourth (C++) argument; 1 is the default size.
AWFY_SCALE = "1"
# bench -> (the C++ harness's class name, the inner iterations every engine gets as its second argument)
AWFY_CPP = {
    "bounce": ("Bounce", 1500), "cd": ("CD", 250), "deltablue": ("DeltaBlue", 12000), "havlak": ("Havlak", 1500),
    "json": ("Json", 100), "list": ("List", 1500), "mandelbrot": ("Mandelbrot", 500), "nbody": ("NBody", 250000),
    "permute": ("Permute", 1000), "queens": ("Queens", 1000), "richards": ("Richards", 100), "sieve": ("Sieve", 3000),
    "storage": ("Storage", 1000), "towers": ("Towers", 600),
}
QUENCH, LUA, JIT_OFF, CPP = "quench", "lua5.4", "luajit -joff", "C++ -O2"
JIT, DEFAULT = "luajit (JIT)", "quench default"
QUENCH_MODES = {"no-jit": "quench no-jit", "aot": "quench aot", "default": DEFAULT}
SCORE_TARGET = 1.5
LUA_RSS_TARGET, LUA_STARTUP_TARGET = 0.5, 1.0
AWFY_RSS_TARGET, AWFY_STARTUP_TARGET = 0.05, 0.75
Suite = namedtuple("Suite", "dir rivals columns rss_head rss_target startup_target awfy score_target", defaults=(SCORE_TARGET,))
SUITES = {
    "lua": Suite(LUA_DIR, (LUA, JIT_OFF), (LUA, JIT_OFF), "best rival RSS MB", LUA_RSS_TARGET, LUA_STARTUP_TARGET, False),
    "awfy": Suite(AWFY_DIR, (CPP,), (LUA, JIT_OFF, CPP), "C++ -O2 RSS MB", AWFY_RSS_TARGET, AWFY_STARTUP_TARGET, True),
}
# Diagnostic workloads run separately from the scored suite. Each entry
# supplies the arguments and an independent expected result for all engines.
SIEVE_SIZE, SIEVE_ROUNDS = 5000, 3000
SCAN_N = (SIEVE_SIZE - 1) * SIEVE_ROUNDS
# One false flag per complete triple, restarting at each block.
SCAN_TRUE = SCAN_N - (SCAN_N // 1024) * (1024 // 3) - (SCAN_N % 1024) // 3
# Four comparisons per block, covering both exits and both equal lengths.
LIST_BLOCKS = 1_000_000
PRIMITIVES = {
    "list_plain": ("list/control", [str(LIST_BLOCKS), "plain"], LIST_BLOCKS),
    "list_direct": ("list/control", [str(LIST_BLOCKS), "direct"], LIST_BLOCKS),
    "list_method": ("list/control", [str(LIST_BLOCKS), "method"], LIST_BLOCKS),
}

# Each successive control isolates a cost in the Sieve inner loops.
SIEVE_STEPS = {
    "counted_step": (("counted_step", [str(SIEVE_SIZE), str(SIEVE_ROUNDS)], SCAN_N),
        ("Prove the loop bounds and live counter", "Enter rounds | advance i from 2 | increment count | accumulate")),
    "boolean_fill": (("boolean_fill", ["15000000"], 15_000_000),
        ("Derive the dense write span", "Allocate flags | fill true | verify endpoints")),
    "scan_count": (("scan/control", [str(SCAN_N), "count"], SCAN_N),
        ("Isolate block and tail control", "Enter blocks | clamp final block | increment count")),
    "scan_all": (("scan/control", [str(SCAN_N), "all"], SCAN_N),
        ("Isolate indexed reads", "Load each true flag | branch | increment count")),
    "scan_short": (("scan/control", [str(SCAN_N), "short"], SCAN_N),
        ("Isolate uniform flag construction", "Fill without modulus | repeat the all-true scan")),
    "scan_direct": (("scan/control", [str(SCAN_N), "direct"], SCAN_TRUE),
        ("Isolate conditional increments", "Read mixed flags at i | count true flags")),
    "boolean_scan": (("boolean_scan", [str(SCAN_N)], SCAN_TRUE),
        ("Isolate the shifted subscript", "Read mixed flags at i - 1 | count true flags")),
    "strided_store": (("strided_store", ["15000000"], 276),
        ("Prove the first multiple and stride", "Double the step | clear flag at k - 1 | advance k by step")),
}
PRIMITIVES.update((name, case) for name, (case, _) in SIEVE_STEPS.items())
SUITES["primitives"] = SUITES["lua"]._replace(dir=os.path.join(LUA_DIR, "primitives"))
with open(os.path.join(SUITES["primitives"].dir, "list", "cases.tsv")) as cases:
    next(cases)
    for line in cases:
        primitive, rounds, scale = line.split()
        PRIMITIVES["list_" + primitive] = ("list/kernel", [rounds, primitive], int(rounds) * int(scale))
SPEED_GOAL, STARTUP_GOAL = 2.0, 0.75
NO_JIT_RSS = {"lua": 0.75, "js": 0.25}
RSS_GOALS = {"default": 0.25, "no-jit": NO_JIT_RSS["lua"]}


def next_sieve_step(rows):
    """A missing row or a failed cross-check leaves that primitive open."""
    evidence = {r["name"]: r for r in rows if r["suite"] == "Twins"}
    for name in SIEVE_STEPS:
        row = evidence.get(name, {})
        twins = ("q.lua Ir/iter", "q.js Ir/iter", "q.wasm Ir/iter")
        if (row.get("CLI build") != "quench@" + row.get("twins SHA256 prefix", "")
                or row.get("CLI status") != "PASS" or row.get("twins status") != "PASS"
                or row.get("output") != "OK" or any(row.get(k) in (None, "") for k in twins)):
            return name
    return None


def active_sieve_step():
    with open(os.path.join(ROOT, "quench-bench", "no-jit-board.csv"), newline="") as board:
        return next_sieve_step(csv.DictReader(board))


def comparison(a):
    suite = SUITES[a.suite]
    if a.quench_mode == "aot":
        return suite
    rivals = (LUA, JIT if a.quench_mode == "default" else JIT_OFF)
    return suite._replace(rivals=rivals, columns=rivals, rss_head="best rival RSS MB",
                          score_target=SPEED_GOAL, rss_target=RSS_GOALS[a.quench_mode],
                          startup_target=STARTUP_GOAL)


# How to run one engine on one bench. source is copied alone into a fresh directory per run; argv(copy) builds the
# command; cold gives the run a fresh cache; check(out, status) is None or the FAIL cell; refusal (aot) fails the row.
Engine = namedtuple("Engine", "source argv cold check refusal", defaults=(None,))
STARTUP_FACTOR = 3
STARTUP_SOURCE, STARTUP_EXPECTED = 'print("hi")\n', "hi\n"
HELLO_SOURCE = '#include <stdio.h>\nint main(void) { puts("hi"); return 0; }\n'
ONE_ITERATION = " 1\n"  # the tail of an awfy .expected file: '<Name> ok 1'
REASON_CHARS = 120
KIB_PER_MB, MS_PER_S = 1024, 1000
WORK = None  # the run's work dir, set by main


def cold_env():
    """The clean environment with a new, empty XDG_CACHE_HOME and no startup snapshot: one cold Quench run's."""
    return dict(CLEAN_ENV, XDG_CACHE_HOME=tempfile.mkdtemp(dir=WORK), QUENCH_STARTUP_SNAPSHOT="off")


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
    done = run([quench, "compile", script, "-o", image], env=cold_env())
    if done.status == 0:
        return None
    lines = done.err.strip().splitlines()
    return f"FAIL (refused: {(lines[-1] if lines else '')[:REASON_CHARS]})"


def quench_engine(a, tail, script, expected):
    if a.quench_mode != "aot":
        return Engine(script, lambda p: [a.quench, *a.flags, p] + tail, True, exact(expected))
    image = os.path.join(WORK, os.path.basename(script) + ".aot")
    return Engine(image, lambda p: [p] + tail, True, exact(expected), compile_aot(a.quench, script, image))


def cpp_engine(name, exe, iterations):
    cls, inner = AWFY_CPP[name]
    return Engine(exe, lambda p: [p, cls, str(iterations), str(inner), AWFY_SCALE], False, cpp_check)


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
    return engine.argv(program), cold_env() if engine.cold else CLEAN_ENV


def measure(engine, runs, startup=False):
    """Median wall ms and peak RSS MB over `runs` runs, each on a fresh copy of the source alone in its own directory.
    fail names the first bad run; a refused engine runs nothing."""
    if engine.refusal:
        return failed(engine.refusal)
    walls, sizes = [], []
    for _ in range(runs):
        argv, env = invocation(engine)
        done = run(argv, env=env, merge=True, peak=True)
        if reason := engine.check(done.out, done.status):
            return failed(reason)
        if done.peak <= 0:
            return failed("FAIL (peak RSS unavailable)")
        sizes.append(done.peak / KIB_PER_MB)
        # The RSS launcher and tracer take longer than a small script. Time a
        # separate fresh process directly for startup and validate both runs.
        if startup:
            argv, env = invocation(engine)
            done = run(argv, env=env, merge=True)
            if reason := engine.check(done.out, done.status):
                return failed(reason)
        walls.append(done.seconds)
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
            "quench RSS MB", suite.rss_head, f"RSS x (<={suite.rss_target})", "vs each rival", "pass"]
    align = ["---"] + ["---:"] * (len(suite.columns) + 1) + ["---", "---:", "---:", "---", "---", "---"]
    return ["| " + " | ".join(head) + " |", "|" + "|".join(align) + "|"]


def primitive_startup(a, name, script, tail):
    """Keep the actual fixture and setup, but execute zero rounds of its measured loop."""
    args = [tail[0], "0"] if name == "counted_step" else ["0", *tail[1:]]
    expected = subprocess.check_output(["lua5.4", script, *args], text=True)
    engines = main_engines(a, args, script, expected, None)
    return {label: measure(engine, a.runs * STARTUP_FACTOR, startup=True)
            for label, engine in engines.items()}


def startup_score(suite, res):
    q = res[QUENCH]
    rival_ms, _, _ = compare(suite, res)
    ratio = q["ms"] / rival_ms if q["ok"] and rival_ms is not None else None
    return ratio_cell(ratio, suite.startup_target, False)


def bench_row(suite, name, res, cold=None):
    q = res[QUENCH]
    rival_ms, rival_mb, memory = compare(suite, res)
    speed = rival_ms / q["ms"] if q["ok"] and rival_ms is not None else None
    score_cell, score_ok = ratio_cell(speed, suite.score_target, True)
    rss_cell, rss_ok = ratio_cell(memory, suite.rss_target, False)
    checks = list(ratios(suite, res))
    passed = score_ok and rss_ok
    if cold is not None:
        startup_cell, startup_ok = startup_score(suite, cold)
        checks.append(f"zero-work startup {startup_cell}")
        checks.extend(ratios(suite, cold, startup=True))
        passed &= startup_ok
    cells = [name, *ms_cells(res, suite), score_cell, shown(q, "mb"), rival_mb_cell(rival_mb),
             rss_cell, "<br>".join(checks), verdict(passed)]
    return "| " + " | ".join(cells) + " |", passed, speed


def startup_row(suite, res):
    q = res[QUENCH]
    _, rival_mb, memory = compare(suite, res)
    startup_cell, passed = startup_score(suite, res)
    cells = ["startup (print hi)", *ms_cells(res, suite), startup_cell, shown(q, "mb"), rival_mb_cell(rival_mb),
             "-" if memory is None else f"{memory:.2f}x (no target)", "<br>".join(ratios(suite, res, startup=True)), verdict(passed)]
    return "| " + " | ".join(cells) + " |", passed


def ratios(suite, res, startup=False):
    q = res[QUENCH]
    for label in suite.rivals:
        rival = res[label]
        if not q["ok"] or not rival["ok"]:
            yield f"{label} unavailable ({q['fail'] or rival['fail']})"
        elif startup:
            yield f"{label} startup {q['ms'] / rival['ms']:.3f}x"
        else:
            yield f"{label} speed {rival['ms'] / q['ms']:.3f}x, RSS {q['mb'] / rival['mb']:.3f}x"


def run_benches(a, suite, names, cpp, exported):
    """Measures each bench; returns (rows, extra rows, score ratios, passes)."""
    rows, extra_rows, speeds, passes = [], [], [], 0
    tail = []
    for name in names:
        if suite.awfy:
            # The inner iterations and the scale reach every engine at run time, as they reach the C++ harness: a
            # constant baked into the script would let a closed-world AOT compiler evaluate the whole benchmark body at
            # build time, and the timed loop would compare a constant.
            tail = [str(a.iterations), str(AWFY_CPP[name][1]), AWFY_SCALE]
        if a.suite == "primitives":
            fixture, tail, result = PRIMITIVES[name]
            script = os.path.join(suite.dir, fixture + ".lua")
            expected = f"{result}\n"
        else:
            script = os.path.join(suite.dir, name + ".lua")
            expected = expected_for(suite, script, a.iterations)
        native = cpp_engine(name, cpp, a.iterations) if CPP in suite.columns else None
        engines = main_engines(a, tail, script, expected, native, a.extra)
        res = {label: measure(engine, a.runs) for label, engine in engines.items()}
        cold = primitive_startup(a, name, script, tail) if a.suite == "primitives" else None
        exported[name] = res, cold
        row, passed, speed = bench_row(suite, name, res, cold)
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
    return startup_row(suite, res), res


def export_result(res, cold):
    """Ratios from the same unrounded samples as the table, including cold correctness."""
    result = {}
    for label, key in ((LUA, "Lua"), (JIT_OFF, "LuaJIT")):
        q, rival = res[QUENCH], res[label]
        start, baseline = cold[QUENCH], cold[label]
        ok = q["ok"] and rival["ok"]
        started = start["ok"] and baseline["ok"]
        result[key] = {
            "correct": ok and started,
            "speed": rival["ms"] / q["ms"] if ok and q["ms"] else None,
            "rss": q["mb"] / rival["mb"] if ok and rival["mb"] else None,
            "startup": start["ms"] / baseline["ms"] if started and baseline["ms"] else None,
        }
    return result


def main():
    global WORK
    ap = argparse.ArgumentParser()
    ap.add_argument("quench")
    ap.add_argument("--suite", choices=list(SUITES), default="lua",
                    help="lua: quench-bench/lua; awfy: AWFY scripts; primitives: isolated Sieve operations")
    ap.add_argument("--quench-mode", choices=list(QUENCH_MODES), default="no-jit",
                    help="no-jit (default), aot, or default for normal tiered execution")
    ap.add_argument("--iterations", type=int, default=1, help="awfy only: the iteration count passed to every script")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--benches", default=None, help="comma-separated NAMEs of the suite (default: all)")
    ap.add_argument("--sieve-step", action="store_true",
                    help="run only the first open Sieve primitive in no-jit-board.csv")
    ap.add_argument("--work", default=None)
    ap.add_argument("--extra", action="store_true", help="also luajit with its JIT and Quench default (informational)")
    ap.add_argument("--trace-core", action="store_true",
                    help="trace paired JS/Lua primitives with quench --no-jit, "
                         "use --benches startup for fixed initialization costs")
    ap.add_argument("--with-wasm", action="store_true",
                    help="include Wasm in --trace-core for startup or fixtures with a matching run export")
    ap.add_argument("--before-cli", help="also trace a baseline quench CLI")
    ap.add_argument("--require-shared", metavar="SYMBOL",
                    help="require one matching runtime symbol with positive cost in every current trace "
                         "and every runtime cost to fall when --before-cli is provided")
    a = ap.parse_args()
    if a.sieve_step:
        if a.benches or a.suite not in ("lua", "primitives") or a.quench_mode != "no-jit" or a.extra:
            ap.error("--sieve-step selects one no-JIT primitive and takes no --benches or --extra")
        a.suite = "primitives"
        a.benches = active_sieve_step()
        if not a.benches:
            ap.error("all Sieve primitives passed, run the standard benchmark separately")
    if a.require_shared is not None and (not a.trace_core or not a.require_shared.strip()):
        ap.error("--require-shared needs --trace-core and a nonempty runtime symbol")
    if a.with_wasm and not a.trace_core:
        ap.error("--with-wasm requires --trace-core")
    if a.before_cli and not a.trace_core:
        ap.error("--before-cli requires --trace-core")
    if a.extra and a.quench_mode == "default":
        ap.error("--extra is redundant with --quench-mode default")
    if a.runs < 1 or a.iterations < 1:
        ap.error("--runs and --iterations must be positive")
    if a.suite == "primitives" and a.iterations != 1:
        ap.error("primitive workloads use fixed sizes")
    suite = comparison(a)
    cli = BenchmarkImage(quench_path(a.quench))
    cli.require_combined_cli(no_jit=a.quench_mode == "no-jit")
    a.quench = cli.path
    if a.trace_core:
        if a.suite != "primitives" or a.quench_mode != "no-jit" or a.extra:
            ap.error("--trace-core requires --suite primitives in no-jit mode without --extra")
        import primitive_trace
        if a.benches == "startup":
            return primitive_trace.trace_startup(a.quench, STARTUP_SOURCE, STARTUP_EXPECTED,
                                                 a.before_cli, a.require_shared, a.with_wasm)
        names = a.benches.split(",") if a.benches else list(PRIMITIVES)
        if set(names) - PRIMITIVES.keys():
            ap.error("unknown primitive")
        if a.with_wasm:
            for name in names:
                fixture, args, _ = PRIMITIVES[name]
                if not os.path.isfile(os.path.join(suite.dir, fixture + ".wat")) or not all(arg.isdecimal() for arg in args):
                    ap.error(f"{name} needs a matching numeric Wasm run export")
        return primitive_trace.trace(a.quench, suite.dir, PRIMITIVES, names, a.before_cli, a.require_shared, a.with_wasm)
    if a.quench_mode != "aot":
        a.flags = dict(modes(a.quench))[a.quench_mode].split()
    WORK = os.path.abspath(a.work or tempfile.mkdtemp(prefix="lua-board-"))
    os.makedirs(WORK, exist_ok=True)
    available = list(PRIMITIVES) if a.suite == "primitives" else sorted(
        os.path.splitext(os.path.basename(p))[0] for p in glob.glob(os.path.join(suite.dir, "*.lua"))
    )
    names = a.benches.split(",") if a.benches else available
    unknown = [n for n in names if n not in available]
    if unknown:
        ap.error("no such bench: " + ", ".join(unknown))
    launcher(WORK)
    cpp = build_cpp(WORK) if CPP in suite.columns else None
    hello = build_hello(WORK) if CPP in suite.columns else None
    commit = subprocess.run(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"], capture_output=True, text=True).stdout.strip()
    uname = os.uname()
    header = (f"Quench `{a.quench}` (checkout {commit or 'unknown'}); suite {a.suite}, {QUENCH_MODES[a.quench_mode]}, "
              f"{a.runs} runs per cell; machine {uname.sysname} {uname.release} {uname.machine}, nproc {os.cpu_count()}")
    header += f"\nCLI SHA-256 `{cli.sha256}`"
    print(header, flush=True)
    exported = {}
    rows, extra_rows, speeds, passes = run_benches(a, suite, names, cpp, exported)
    (startup_line, startup_ok), startup_res = run_startup(a, suite, hello)
    cli.check()
    print(startup_line, flush=True)
    table = board_table(a, suite, rows, extra_rows, startup_line, speeds, passes, startup_ok)
    print("\n".join(table), flush=True)
    with open(os.path.join(WORK, "board.md"), "w") as f:
        f.write("\n".join([header, ""] + table) + "\n")
    if a.quench_mode == "no-jit":
        results = {name: export_result(res, cold or startup_res) for name, (res, cold) in exported.items()}
        with open(os.path.join(WORK, "board.json"), "w") as f:
            json.dump({"suite": a.suite, "mode": a.quench_mode, "commit": commit, "runs": a.runs,
                       "binary": a.quench, "sha256": cli.sha256, "results": results}, f, indent=2, allow_nan=False)
            f.write("\n")
    print(f"written: {os.path.join(WORK, 'board.md')}")


def board_table(a, suite, rows, extra_rows, startup_line, speeds, passes, startup_ok):
    total = len(rows)
    geo = f"{statistics.geometric_mean(speeds):.2f}x" if len(speeds) == total and speeds else "-"
    table = table_head(suite, QUENCH_MODES[a.quench_mode]) + rows
    gates = "speed, RSS and zero-work startup" if a.suite == "primitives" else "speed and RSS"
    table += [startup_line, "", f"**{verdict(startup_ok and passes == total)}** {passes}/{total} {gates} checks pass, startup {verdict(startup_ok)}, geomean score ratio {geo}"]
    if a.extra:
        table += ["", "Informational (--extra):", "| bench | luajit (JIT) ms | quench default ms |", "|---|---:|---:|"] + extra_rows
    return table


if __name__ == "__main__":
    main()
