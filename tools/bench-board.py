#!/usr/bin/env python3
"""bench-board.py QUENCH [--base LABEL=QUENCH2] [--benches richards,deltablue] [--runs 3] [--work DIR]

--base puts a second Quench build beside the first in every section (each with its own target
row), so a regression and its closing show side by side.

The comparison table every step reports (user, 2026-11-28): score and peak RSS of each V8 v7
bench in Quench no-jit, default and AOT (a compiled image) against Node, Bun and the C analogue
(quench-bench/c-analogues), all on this machine, median of RUNS runs each. Each JS engine runs
the pinned base.js + bench + the stock reporting runner; peak RSS is the engine's ru_maxrss
(wait4) from a small C launcher, so no parent footprint inflates it. The C score is the harness formula, 100 * reference / microseconds per run, over the
analogue's timed iterations. AOT rows also compare compile time: `quench compile` vs `cc -O2` wall, the median of RUNS cold builds each: no warm-up build, fresh empty cache.
Every Quench run starts cold: a fresh empty XDG_CACHE_HOME and, for images, a fresh copy of the image, with QUENCH_STARTUP_SNAPSHOT=off.
AOT must be a pure residual image (typed Jones optimality): each AOT table opens with a pure-residual row,
read from the compile report (`--report`). `quench compile` refuses a program that is not pure: it writes no image and
reports `"status": "refused"` with the reason; such a row FAILS with that reason and has no timed runs.
Prints each bench's table as soon as it is done, and a Markdown table, with the build and run count, and writes it to WORK/board.md.
"""
import argparse, json, os, re, shutil, statistics, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SUITE = os.path.join(ROOT, "quench-bench", "js-engine-benchmark", "v8-v7")
C_DIR = os.path.join(ROOT, "quench-bench", "c-analogues")
RUNNER = ('var r=[];BenchmarkSuite.RunSuites({NotifyResult:function(n,s){r.push(n+": "+s)},'
          'NotifyError:function(n,e){r.push("ERR "+n+" "+e)},NotifyScore:function(s){r.push("Score "+s)}});'
          'console.log(r.join("\\n"))')
CLEAN_ENV = {k: v for k, v in os.environ.items() if k not in ("BUN_OPTIONS", "NODE_OPTIONS", "QUENCH_TRACE")}
sys.path.insert(0, os.path.join(ROOT, "tools", "lib"))
from benches import V8_V7
from tiers import TIERS
REASON_CHARS = 120  # longest refusal reason printed in a note row
WORK = None  # the run's work dir, set by main; fresh caches and image copies are made under it


# Peak RSS is read by a small C launcher that traces the engine to its exit and reads its VmHWM there, while its memory
# is still mapped. Not ru_maxrss: Linux carries the forking process's resident high-water mark across execve (a child
# of this Python process would report Python's ~13 MB, a child of a C launcher its ~260 KB), and on kernels whose RSS
# counters are per CPU it reads a small process's peak as up to hundreds of KB low (a 96 KB image read 0 KB).
# VmHWM belongs to the image execve built, sums the per-CPU counters, and is the same reading for every engine.
LAUNCHER_C = r"""
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
#include <sys/ptrace.h>
#include <sys/wait.h>
static long peak_kb(pid_t pid) {
    char path[64], line[256]; long kb = -1;
    snprintf(path, sizeof path, "/proc/%d/status", pid);
    FILE *f = fopen(path, "r");
    while (f && fgets(line, sizeof line, f)) if (!strncmp(line, "VmHWM:", 6)) sscanf(line + 6, "%ld", &kb);
    if (f) fclose(f);
    return kb;
}
int main(int argc, char **argv) {
    pid_t pid = fork();
    if (pid == 0) { ptrace(PTRACE_TRACEME, 0, 0, 0); execvp(argv[2], argv + 2); _exit(127); }
    int status; long kb = -1;
    waitpid(pid, &status, 0);  /* the stop at execve */
    if (WIFSTOPPED(status)) {
        ptrace(PTRACE_SETOPTIONS, pid, 0, PTRACE_O_TRACEEXIT | PTRACE_O_EXITKILL);
        ptrace(PTRACE_CONT, pid, 0, 0);
        while (waitpid(pid, &status, 0) == pid && WIFSTOPPED(status)) {
            int sig = WSTOPSIG(status);
            if (status >> 8 == (SIGTRAP | (PTRACE_EVENT_EXIT << 8))) { kb = peak_kb(pid); sig = 0; }
            else if (sig == SIGTRAP) sig = 0;
            ptrace(PTRACE_CONT, pid, 0, sig);
        }
    }
    FILE *f = fopen(argv[1], "w"); fprintf(f, "%ld\n", kb); fclose(f);
    return WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status);
}
"""
LAUNCHER = None


def launcher(work):
    global LAUNCHER
    if LAUNCHER is None:
        source, exe = os.path.join(work, "rss-run.c"), os.path.join(work, "rss-run")
        open(source, "w").write(LAUNCHER_C)
        subprocess.run(["cc", "-O2", "-o", exe, source], check=True)
        LAUNCHER = exe
    return LAUNCHER


def run(argv, env=None):
    """(stdout, exit status, peak RSS in KiB) of one run."""
    peak_file = LAUNCHER + ".peak"
    proc = subprocess.run([LAUNCHER, peak_file] + argv, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env or CLEAN_ENV)
    out = proc.stdout.decode(errors="replace")
    return out, proc.returncode, int(open(peak_file).read())


def js_score(out):
    m = re.search(r"^Score ([0-9.]+)$", out, re.M)
    return float(m.group(1)) if m and "ERR " not in out else None


def reference(bench):
    text = open(os.path.join(SUITE, bench + ".js")).read()
    m = re.search(r"new BenchmarkSuite\('[^']+',\s*\[?\s*([0-9]+)", text)
    return int(m.group(1))


def c_engine(bench, work, runs):
    source = os.path.join(C_DIR, bench + ".c")
    if not os.path.exists(source):
        return None
    exe = os.path.join(work, bench + ".c.exe")
    builds = []
    for _ in range(runs):
        began = time.perf_counter()
        if subprocess.run(["cc", "-O2", "-o", exe, source, "-lm"], capture_output=True).returncode != 0:
            return None
        builds.append(time.perf_counter() - began)
    build = statistics.median(builds)
    iterations = int(re.search(r"// iterations: ([0-9]+)", open(source).read()).group(1))
    inner = int(m.group(1)) if (m := re.search(r"for \(int j = 0; j < ([0-9]+); j\+\+\)", open(source).read())) else 1
    ref = reference(bench)

    def score(out):
        m = re.search(r"([0-9.]+) ms", out)
        if not m:
            return None
        usec = float(m.group(1)) * 1000 / (iterations * inner)
        return 100 * ref / usec
    return [exe], score, build


def fresh_env(env):
    """`env` with a new, empty XDG_CACHE_HOME: one Quench run's cache, never shared."""
    return dict(env, XDG_CACHE_HOME=tempfile.mkdtemp(dir=WORK))


def fresh_copy(image, work):
    """A new copy of `image` in its own new directory under `work`, so no earlier run's files sit beside it."""
    copy = os.path.join(tempfile.mkdtemp(dir=work), os.path.basename(image))
    shutil.copy2(image, copy)
    return copy


def compile_image(q, program, image, env):
    """Compiles `program` with `q` into `image`: (compiled, compile seconds, residual instructions, reason).
    reason is None only for a pure image (a residual image: every instruction a staged row or a static fold);
    otherwise it is the refusal's reason, cut to REASON_CHARS. A refused program writes no image."""
    report_path = image + ".report.json"
    command = [q, "compile", program, "-o", image, "--report", report_path]
    began = time.perf_counter()
    proc = subprocess.run(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env)
    seconds = time.perf_counter() - began
    try:
        report = json.load(open(report_path))
    except (OSError, ValueError):
        err = proc.stderr.decode(errors="replace").strip().splitlines()
        return False, None, None, (f"compile exit {proc.returncode}: {err[-1] if err else ''}")[:REASON_CHARS]
    residual = report.get("residual") or {}
    instructions = residual.get("instructions")
    if report.get("status") == "refused":
        return False, None, instructions, report.get("reason", "refused")[:REASON_CHARS]
    compiled = proc.returncode == 0
    if report.get("execution_mode") != "residual" or residual.get("status") != "image":
        return compiled, seconds, instructions, "not a pure residual image"
    return compiled, seconds, instructions, None


def shape_cell(instructions):
    """The pure-residual row's shape: residual row and folded counts of the compile report."""
    if not instructions:
        return "-"
    return f"residual, row {instructions.get('row', '-')} / folded {instructions.get('folded', '-')}"


def measure(argv, score_of, env, runs, fresh_cache=False, fresh_copy_of=None):
    """Median score, median peak RSS (MB), median wall seconds, and the failures, over `runs` runs.
    fresh_cache: each run gets a fresh empty XDG_CACHE_HOME. fresh_copy_of: each run executes a fresh copy of that image as argv[0]."""
    scores, rss, walls, notes = [], [], [], set()
    for _ in range(runs):
        run_argv = [fresh_copy(fresh_copy_of, WORK)] + argv[1:] if fresh_copy_of else argv
        run_env = fresh_env(env) if fresh_cache else env
        began = time.perf_counter()
        out, status, peak = run(run_argv, run_env)
        wall = time.perf_counter() - began
        s = score_of(out) if score_of else (0.0 if status == 0 else None)
        if status != 0 or s is None:
            notes.add(f"exit {status}" if status else "no score")
            continue
        scores.append(s); rss.append(peak / 1024); walls.append(wall)
    med = lambda xs: statistics.median(xs) if xs else None
    return med(scores), med(rss), med(walls), ", ".join(sorted(notes))


def fmt(value, digits=1):
    return "-" if value is None else f"{value:,.{digits}f}"


def ratio_cell(mine, theirs, target, higher):
    """`mine / theirs` against `target` (a ratio): pass when higher (or lower) than the target as `higher` says."""
    if mine is None or theirs is None or theirs == 0:
        return "-", "FAIL"
    r = mine / theirs
    ok = r >= target if higher else r <= target
    return f"{r:.3g}x", "pass" if ok else "FAIL"


def emit(out, block):
    """Adds `block` to the board and prints it now, so a killed run still leaves its finished tables in the log."""
    out.extend(block)
    print("\n".join(block), flush=True)


def main():
    global WORK
    ap = argparse.ArgumentParser()
    ap.add_argument("quench")
    ap.add_argument("--benches", default="richards")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--work", default=None)
    ap.add_argument("--node", default="node")
    ap.add_argument("--bun", default="bun")
    ap.add_argument("--hermes", default="/opt/rivals/hermes/hermes", help="Hermes CLI for the no-jit table (skipped when absent)")
    ap.add_argument("--qjs", default="/opt/rivals/quickjs/qjs", help="QuickJS for the no-jit table (skipped when absent)")
    ap.add_argument("--no-aot", action="store_true", help="skip the AOT vs C rows (no image links)")
    ap.add_argument("--aot-only", action="store_true", help="only the AOT vs C tables (skip no-jit and JIT)")
    ap.add_argument("--base", default=None, help="LABEL=PATH of a second Quench build shown beside the first")
    a = ap.parse_args()
    if a.aot_only and a.no_aot:
        ap.error("--aot-only and --no-aot are exclusive")
    benches = V8_V7 if a.benches == "all" else a.benches.split(",")
    work = os.path.abspath(a.work or tempfile.mkdtemp(prefix="board-"))
    os.makedirs(work, exist_ok=True)
    WORK = work
    launcher(work)
    quench = os.path.abspath(a.quench)
    build = subprocess.run(["git", "-C", ROOT, "log", "-1", "--format=%h"], capture_output=True, text=True).stdout.strip()
    builds = [(f"integ {build}", quench)]
    if a.base:
        label, path = a.base.split("=", 1)
        builds.append((label, os.path.abspath(path)))
    env = dict(CLEAN_ENV, QUENCH_STARTUP_SNAPSHOT="off")
    bun_nojit = dict(CLEAN_ENV, BUN_JSC_useJIT="0")
    out = []
    emit(out, [f"Median of {a.runs} runs per cell; Quench builds: {', '.join(l for l, _ in builds)}; one machine. Targets (user, 2026-11-28): "
               "no-jit and JIT vs the better of Node and Bun in the same mode, score >= 1.5x and peak RSS <= 0.5x; "
               "AOT vs C, parity (score >= 1x; RSS, startup, binary size <= 1x); AOT is a pure residual image.", ""])
    # Startup: an image of an empty program against a C program that prints and exits.
    empty = os.path.join(work, "empty.js")
    open(empty, "w").write("console.log(1)\n")
    hello_c = os.path.join(work, "hello.c")
    open(hello_c, "w").write('#include <stdio.h>\nint main(void) { puts("1"); return 0; }\n')
    hello = os.path.join(work, "hello.exe")
    subprocess.run(["cc", "-O2", "-o", hello, hello_c], capture_output=True)
    start_q = {}
    for i, (label, q) in enumerate(builds if not a.no_aot else []):
        empty_image = os.path.join(work, f"empty{i}.aot")
        compiled, _, _, reason = compile_image(q, empty, empty_image, fresh_env(env))
        timed = compiled and reason is None
        start_q[label] = measure([empty_image], None, env, max(a.runs, 5), fresh_cache=True, fresh_copy_of=empty_image)[2] if timed else None
    start_c = measure([hello], None, None, max(a.runs, 5))[2]
    scores = {}
    for bench in benches:
        program, print_program = os.path.join(work, bench + ".js"), os.path.join(work, bench + ".print.js")
        source = open(os.path.join(SUITE, "base.js")).read() + open(os.path.join(SUITE, bench + ".js")).read() + RUNNER + "\n"
        open(program, "w").write(source)
        # Engines without `console` (Hermes, QuickJS's bare qjs) print through `print`. Only their copy binds it: in a
        # CommonJS module the shim's `var console` hoists and shadows Node's console.
        open(print_program, "w").write('if (typeof console === "undefined") var console = { log: print };\n' + source)
        section = [f"### {bench}", ""]
        modes = [] if a.aot_only else [
            ("no-jit", TIERS["no-jit"], "Quench --no-jit",
             [("Node --jitless", [a.node, "--jitless", program], None), ("Bun (BUN_JSC_useJIT=0)", [a.bun, program], bun_nojit)]
             + [(name, [path, print_program], CLEAN_ENV) for name, path in (("Hermes", a.hermes), ("QuickJS", a.qjs)) if os.path.exists(path)]),
            ("JIT", TIERS["default"], "Quench default",
             [("Node", [a.node, program], None), ("Bun", [a.bun, program], None)]),
        ]
        for mode, flags, quench_name, others in modes:
            rows = [(name, measure(argv, js_score, e, a.runs)) for name, argv, e in others]
            for name, r in rows:
                scores.setdefault((mode, name), []).append(r[0])
            best_score = max((r[0] for _, r in rows if r[0] is not None), default=None)
            best_rss = min((r[1] for _, r in rows if r[1] is not None), default=None)
            mine = [(f"{quench_name} ({label})", measure([q] + flags + [program], js_score, env, a.runs, fresh_cache=True))
                    for label, q in builds]
            section += [f"| {mode} engine | score | peak RSS (MB) | note |", "|---|---:|---:|---|"]
            for name, r in mine + rows:
                section.append(f"| {name} | {fmt(r[0])} | {fmt(r[1])} | {r[3]} |")
            for _, r in mine:
                scores.setdefault((mode, quench_name), []).append(r[0])
            for name, r in mine:
                sr, sv = ratio_cell(r[0], best_score, 1.5, True)
                rr, rv = ratio_cell(r[1], best_rss, 0.5, False)
                section.append(f"| **target**, {name} | {sr} of best (1.5x): **{sv}** | {rr} of best (0.5x): **{rv}** | |")
            section.append("")
        c = c_engine(bench, work, a.runs)
        ca = measure(c[0], c[1], None, a.runs) if c else (None, None, None, "no analogue")
        size_c = os.path.getsize(c[0][0]) if c else None
        build_c = c[2] if c else None
        for i, (label, q) in enumerate(builds if not a.no_aot else []):
            image = os.path.join(work, f"{bench}{i}.aot")
            # Compile time is the median of `runs` cold compiles, as the C analogue's build time is of its builds.
            compiles = [compile_image(q, program, image, fresh_env(env)) for _ in range(a.runs)]
            compiled, _, instructions, reason = compiles[-1]
            compile_q = statistics.median(c[1] for c in compiles) if all(c[0] for c in compiles) else None
            timed = compiled and reason is None
            qa = measure([image], js_score, env, a.runs, fresh_cache=True, fresh_copy_of=image) if timed else (None, None, None, "")
            size_q = os.path.getsize(image) if compiled else None
            sq = start_q[label]
            cells = [("score", qa[0], ca[0], 1.0, True, 1), ("peak RSS (MB)", qa[1], ca[1], 1.0, False, 1),
                     ("startup (ms)", sq and sq * 1000, start_c and start_c * 1000, 1.0, False, 2),
                     ("binary size (KB)", size_q and size_q / 1024, size_c and size_c / 1024, 1.0, False, 1),
                     ("compile time (s)", compile_q, build_c, 1.0, False, 2)]
            section += [f"| AOT vs C ({label}) | Quench AOT | C (cc -O2) | ratio | parity |", "|---|---:|---:|---:|---|",
                        f"| pure residual (Jones) | {shape_cell(instructions)} | - | - | **{'pass' if reason is None else 'FAIL'}** |"]
            if reason:
                section.append(f"| note | {reason} | | | |")
            for name, mine_v, c_v, target, higher, digits in cells:
                r, v = ratio_cell(mine_v, c_v, target, higher)
                section.append(f"| {name} | {fmt(mine_v, digits)} | {fmt(c_v, digits)} | {r} | **{v}** |")
            if qa[3] or ca[3]:
                section.append(f"| note | {qa[3]} | {ca[3]} | | |")
            section.append("")
        emit(out, section)
    emit(out, composite(scores, len(benches)))
    emit(out, ["Startup is an image of `console.log(1)` against a C program that prints and exits; binary size is the bench's image against its C analogue; compile time is `quench compile` vs `cc -O2` wall, the median of the runs, each cold: no warm-up build, fresh empty cache. Every Quench run starts cold: a fresh empty XDG_CACHE_HOME and, for images, a fresh copy of the image, with QUENCH_STARTUP_SNAPSHOT=off."])
    table = "\n".join(out)
    open(os.path.join(work, "board.md"), "w").write(table + "\n")


def composite(scores, benches):
    """The suite's composite per engine and mode: the geometric mean of its bench scores (as bench-v8
    reports it), over engines that scored every bench; each against the best other engine of its mode."""
    lines = ["### composite (geometric mean of bench scores)", "", "| mode | engine | composite | vs best rival |", "|---|---|---:|---:|"]
    for mode in sorted({m for m, _ in scores}):
        rows = {name: statistics.geometric_mean(v) for (m, name), v in scores.items()
                if m == mode and len(v) == benches and all(x for x in v)}
        for name, value in sorted(rows.items(), key=lambda kv: -kv[1]):
            rivals = [v for n, v in rows.items() if not n.startswith("Quench") and n != name]
            best = max(rivals, default=None)
            lines.append(f"| {mode} | {name} | {fmt(value)} | {f'{value / best:.2f}x' if best else '-'} |")
    return lines + [""]


if __name__ == "__main__":
    main()
