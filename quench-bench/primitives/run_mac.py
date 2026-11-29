#!/usr/bin/env python3
"""The primitive gate: may this bench be called won, on this host?

The user's rule (`BARS`, printed in every report): every primitive wins in every mode. It is a
diagnostic, not a precondition — a bench win does not need it.

macOS counterpart of `run.sh`, minus callgrind (no Ir/op, no Jones column here): a mode is
decided on wall, peak RSS, startup, image size and build time. A C launcher (fork, exec, wait4;
`ru_maxrss` is bytes on Darwin) reports each run's wall and peak RSS, so no Python high-water
mark crosses execve. Engines interleave inside a round (median of `--rounds`); startup is the
p50 of `--startup-runs` N=0 runs beside the launcher's fork/exec floor; build time is the
median of `--build-rounds` interleaved builds of each side.

usage: run_mac.py [--quench BIN] [--out FILE] [--rounds N] [--startup-runs N] [--profile NAME] [FIXTURE...]
"""

import argparse
import hashlib
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

DIR = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(DIR))
FIXTURES = ("p0_hello", "p1_int_loop", "p2_struct_fields", "p3_mono_call", "p4_poly_dispatch", "p5_fixed_array", "p6_harness_io", "p7_readline")
N = 6  # outer iterations of the wall/RSS axis (p0 ignores N), as `run.sh`
TIMEOUT = 600  # a hung run must fail its cell, not stall the gate
QUENCH_MODES = (("no-jit", "--no-jit"), ("b-jit", "--b-jit"), ("u-jit", "--u-jit"), ("default", None))
RIVALS = {"node": ("node", [], {}), "node-jitless": ("node", ["--jitless"], {}),
          "bun": ("bun", [], {}), "bun-nojit": ("bun", [], {"BUN_JSC_useJIT": "0"})}
NOJIT_RIVALS, JIT_RIVALS, AOT_ENGINES = ("node-jitless", "bun-nojit"), ("node", "bun"), ("C", "aot")
SCORE_MIN, RSS_MAX, PARITY_MAX = 1.5, 0.5, 1.0
BARS = (
    "`no-jit` vs the best of Node `--jitless` / Bun `BUN_JSC_useJIT=0`: score >= 1.5x, peak RSS <= 0.5x",
    "**each** of `b-jit`, `u-jit`, `default` vs the best of Node / Bun (JIT on): score >= 1.5x, peak RSS <= 0.5x",
    "`aot` vs the C -O2 twin: score, peak RSS, startup (N=0), binary size and build time each <= 1.0x",
)
BUILD_COMMANDS = {
    "cc": (lambda ctx, f: ["cc", "-O2", "-o", ctx["paths"][f]["cbin"], os.path.join(DIR, f + ".c"), "-lm"], lambda ctx: {}),
    # The image is built in the profile the engine binary under test was built in (`--profile`),
    # so the aot cells measure one build, not the default profile's support.
    "quench": (lambda ctx, f: [ctx["quench"], "compile", os.path.join(DIR, f + ".js"), "-o", ctx["paths"][f]["aot"],
                               "--profile", ctx["profile"]],
               lambda ctx: {"XDG_CACHE_HOME": os.path.join(ctx["work"], "cache", "compile")}),
}
LAUNCHER_C = r"""
#include <stdio.h>
#include <time.h>
#include <unistd.h>
#include <sys/wait.h>
#include <sys/resource.h>
int main(int argc, char **argv) {
    if (argc < 3) return 2;
    struct timespec a, b; clock_gettime(CLOCK_MONOTONIC, &a);
    pid_t pid = fork();
    if (pid == 0) { execvp(argv[2], argv + 2); _exit(127); }
    int status; struct rusage usage; wait4(pid, &status, 0, &usage);
    clock_gettime(CLOCK_MONOTONIC, &b);
    double wall = (b.tv_sec - a.tv_sec) + (b.tv_nsec - a.tv_nsec) / 1e9;
    long rss = usage.ru_maxrss;
#ifndef __APPLE__
    rss *= 1024; /* kilobytes on Linux, bytes on Darwin */
#endif
    FILE *f = fopen(argv[1], "w");
    if (!f) return 2;
    fprintf(f, "%.6f %ld %d\n", wall, rss, WIFEXITED(status) ? WEXITSTATUS(status) : 128 + WTERMSIG(status));
    fclose(f);
    return 0;
}
"""


def engine_names(ctx):
    """The engines this host can run, in the order a row prints them."""
    names = ["C", "no-jit", "b-jit", "u-jit", "default", "aot"]
    return names + [e for e in RIVALS if ctx[RIVALS[e][0]]]


def invocation(engine, fixture, n, ctx):
    """(argv, extra environment) for one run of `engine` on `fixture` at N=`n`."""
    if engine in ("C", "aot"):
        return ([ctx["paths"][fixture]["cbin" if engine == "C" else "aot"], str(n)], {})
    script = ctx["js"][fixture]
    if engine in RIVALS:
        program, flags, extra = RIVALS[engine]
        return ([ctx[program], *flags, script, str(n)], extra)
    flag = dict(QUENCH_MODES)[engine]
    # Each mode keeps its own compile cache, warmed before the measurement and reused after, so
    # the run measures the mode as shipped and not a cache miss.
    return ([ctx["quench"]] + ([flag] if flag else []) + [script, str(n)],
            {"XDG_CACHE_HOME": os.path.join(ctx["work"], "cache", engine, fixture)})


def child_env(ctx, extra):
    base = {name: os.environ[name] for name in ("PATH", "HOME", "TMPDIR", "LANG") if name in os.environ}
    base.setdefault("XDG_CACHE_HOME", os.path.join(ctx["work"], "cache", "other"))
    base.update(extra)  # never inherit a development or runner switch from the caller's shell
    return base


def tail(path):
    """The last lines a failed child printed."""
    if not os.path.exists(path):
        return ""
    with open(path, errors="replace") as text:
        return " / ".join(text.read().splitlines()[-2:])[:200]


def fixture_stdin(fixture):
    """A fixture's scripted stdin, where it has one (`p7_readline.stdin`); else none."""
    path = os.path.join(DIR, fixture + ".stdin")
    return path if os.path.exists(path) else None


def run_measured(ctx, argv, extra_env, label, stdin_fixture=None):
    """One child run: {wall, rss, status, digest, error}; status -1 where no run happened."""
    result, stdout = os.path.join(ctx["work"], label + ".result"), os.path.join(ctx["work"], label + ".stdout")
    stderr = os.path.join(ctx["work"], label + ".stderr")
    started = time.perf_counter()
    stdin_path = fixture_stdin(stdin_fixture) if stdin_fixture else None
    with open(stdout, "wb") as out, open(stderr, "wb") as err, \
            (open(stdin_path, "rb") if stdin_path else open(os.devnull, "rb")) as feed:
        try:
            completed = subprocess.run([ctx["launcher"], result] + argv, stdin=feed, stdout=out,
                                       stderr=err, env=child_env(ctx, extra_env), timeout=TIMEOUT)
        except subprocess.TimeoutExpired:
            return {"wall": TIMEOUT, "rss": 0, "status": -1, "digest": "", "error": "timed out after %ds" % TIMEOUT}
    with open(stdout, "rb") as out:
        digest = hashlib.sha256(out.read()).hexdigest()
    record = {"wall": time.perf_counter() - started, "rss": 0, "status": -1, "digest": digest, "error": ""}
    if completed.returncode == 0 and os.path.exists(result):
        with open(result) as written:
            wall, rss, status = written.read().split()[:3]
        record.update(wall=float(wall), rss=int(rss), status=int(status))
    else:
        record["error"] = tail(stderr)
    return record


def build_launcher(work):
    source, binary = os.path.join(work, "rss-run.c"), os.path.join(work, "rss-run")
    open(source, "w").write(LAUNCHER_C)
    subprocess.run(["cc", "-O2", "-o", binary, source], check=True)
    return binary


def ops_per_iter(fixture):
    with open(os.path.join(DIR, fixture + ".js")) as text:
        found = re.search(r"OPS_PER_ITER=(\d+)", text.read())
    return int(found.group(1)) if found else -1


def build_once(ctx, fixture, side):
    """One timed build of a fixture's C twin (`cc`) or AOT image (`quench`)."""
    argv, environment = BUILD_COMMANDS[side]
    record = run_measured(ctx, argv(ctx, fixture), environment(ctx), fixture + "." + side)
    if side == "quench":
        ctx["paths"][fixture]["aot_error"] = "" if record["status"] == 0 else record["error"] or "exit %d" % record["status"]
    return record["wall"]


def build_artifacts(ctx, fixtures, rounds):
    """The C twin and the AOT image of each fixture, each side's build time the median of `rounds`."""
    ctx["build"] = {f: {side: [] for side in BUILD_COMMANDS} for f in fixtures}
    for f in fixtures:
        ctx["paths"][f] = {side: os.path.join(ctx["work"], f + suffix) for side, suffix in (("cbin", ".cbin"), ("aot", ".aot"))}
        ctx["paths"][f]["aot_error"] = ""
    for side in BUILD_COMMANDS:  # one untimed build each warms both toolchains
        for f in fixtures:
            build_once(ctx, f, side)
    for _ in range(rounds):
        for f in fixtures:
            for side in BUILD_COMMANDS:
                ctx["build"][f][side].append(build_once(ctx, f, side))
    for f in fixtures:
        ctx["build"][f] = {side: statistics.median(times) for side, times in ctx["build"][f].items()}
        ctx["paths"][f]["cbin_size"] = os.path.getsize(ctx["paths"][f]["cbin"])
        image = ctx["paths"][f]["aot"]
        ctx["paths"][f]["aot_size"] = os.path.getsize(image) if os.path.exists(image) else 0


def wait_for_startup_image(ctx):
    """Waits (bounded) for the image a mode's first run schedules beside the binary."""
    beside = os.path.join(os.path.dirname(ctx["quench"]), ".quench-startup")
    for _ in range(120):
        if any(name.endswith(".qsi") for _, _, names in os.walk(beside) for name in names):
            return
        time.sleep(0.5)


def warm(ctx, fixtures, engines):
    """Warms each mode's compile cache and, for a startup fixture, its startup image.

    A fresh binary's first exec pays the loader's verification and a mode's first run schedules
    the image's builder, which would otherwise run beside the measurement: an untimed run (two
    for a mode) and the wait for the image keep both out of the rounds."""
    for f in fixtures:
        for e in engines:
            argv, env = invocation(e, f, N, ctx)
            for _ in range(2 if e in dict(QUENCH_MODES) else 1):
                run_measured(ctx, argv, env, f + "." + e + ".warm", f)
        if ctx["ops"][f] == 0:
            wait_for_startup_image(ctx)


def measure(ctx, fixtures, engines, rounds):
    """Rounds of interleaved single runs: a noisy stretch inside a round hits every engine alike."""
    ctx["runs"] = {f: {e: [] for e in engines} for f in fixtures}
    for _ in range(rounds):
        for f in fixtures:
            for e in engines:
                argv, env = invocation(e, f, N, ctx)
                ctx["runs"][f][e].append(run_measured(ctx, argv, env, f + "." + e, f))


def median_of(records, key):
    return statistics.median(record[key] for record in records)


def startup(ctx, fixtures, runs):
    """Interleaved N=0 runs of C and the image, and the launcher's own fork/exec floor."""
    ctx["startup"] = {f: {e: [] for e in AOT_ENGINES} for f in fixtures}
    floor = os.path.join(ctx["work"], "floor")
    with open(floor + ".c", "w") as text:
        text.write("int main(void) { return 0; }\n")
    subprocess.run(["cc", "-O2", "-o", floor, floor + ".c"], check=True)
    ctx["floor"] = []
    for _ in range(runs):
        ctx["floor"].append(run_measured(ctx, [floor], {}, "floor")["wall"])
        for f in fixtures:
            for e in AOT_ENGINES:
                if e == "aot" and not ctx["paths"][f]["aot_size"]:
                    continue
                argv, env = invocation(e, f, 0, ctx)
                ctx["startup"][f][e].append(run_measured(ctx, argv, env, f + "." + e + ".start", f)["wall"])


def run_state(ctx, f, e):
    """`ok`, `exit` (a run failed), or `stdout` (a run printed something else than the C twin)."""
    records = ctx["runs"][f].get(e) or []
    if not records or any(record["status"] != 0 for record in records):
        return "exit"
    reference = {record["digest"] for record in ctx["runs"][f]["C"]}
    if len(reference) != 1 or any(record["digest"] not in reference for record in records):
        return "stdout"
    return "ok"


def axis(name, value, bar, at_least, text):
    """One bar of a cell: `at_least` bars are minima (score), the others maxima (RSS, size...)."""
    passed = value >= bar if at_least else value <= bar
    if passed:
        distance = 0.0
    elif at_least:
        distance = bar / value if value > 0 else float("inf")
    else:
        distance = value / bar
    return {"name": name, "value": value, "bar": bar, "at_least": at_least, "pass": passed,
            "text": text, "distance": distance}


def best_rival(ctx, f, names, key):
    """The rival with the least `key` ("wall" or "rss"), or None where no rival ran."""
    rivals = [(median_of(ctx["runs"][f][e], key), e) for e in names if ctx["runs"][f].get(e)]
    return min(rivals) if rivals else None


def group_cell(ctx, f, mode, rivals):
    """A no-jit/JIT cell: score and peak RSS against the best rival on each axis."""
    score_rival, rss_rival = best_rival(ctx, f, rivals, "wall"), best_rival(ctx, f, rivals, "rss")
    if not ctx["runs"][f].get(mode) or not score_rival or not rss_rival:
        return {"fixture": f, "mode": mode, "axes": [], "pass": False, "missing": True, "state": "exit"}
    wall, rss = median_of(ctx["runs"][f][mode], "wall"), median_of(ctx["runs"][f][mode], "rss")
    score = score_rival[0] / wall
    axes = [axis("score", score, SCORE_MIN, True, "%.2fx (best %s)" % (score, score_rival[1])),
            axis("rss", rss / rss_rival[0], RSS_MAX, False, "%.2fx of %s" % (rss / rss_rival[0], rss_rival[1]))]
    state = run_state(ctx, f, mode)
    return {"fixture": f, "mode": mode, "axes": axes, "state": state,
            "pass": state == "ok" and all(a["pass"] for a in axes)}


def aot_cell(ctx, f):
    """AOT parity: score, peak RSS, startup, size and build time each <= 1.0x the C twin."""
    paths = ctx["paths"][f]
    if not paths["aot_size"] or run_state(ctx, f, "aot") == "exit":
        return {"fixture": f, "mode": "aot", "axes": [], "pass": False, "missing": True, "state": "exit"}
    wall, rss = median_of(ctx["runs"][f]["aot"], "wall"), median_of(ctx["runs"][f]["aot"], "rss")
    c_wall, c_rss = median_of(ctx["runs"][f]["C"], "wall"), median_of(ctx["runs"][f]["C"], "rss")
    start, c_start = statistics.median(ctx["startup"][f]["aot"]), statistics.median(ctx["startup"][f]["C"])
    axes = [
        axis("score", c_wall / wall, PARITY_MAX, True, "%.2fx of C" % (c_wall / wall)),
        axis("rss", rss / c_rss, PARITY_MAX, False, "%.2fx of C" % (rss / c_rss)),
        axis("startup", start / c_start, PARITY_MAX, False, "%.2fx of C" % (start / c_start)),
        axis("size", paths["aot_size"] / paths["cbin_size"], PARITY_MAX, False,
             "%.2fx of C (%d B)" % (paths["aot_size"] / paths["cbin_size"], paths["aot_size"])),
        axis("build", ctx["build"][f]["quench"] / ctx["build"][f]["cc"], PARITY_MAX, False,
             "%.2fx of cc -O2" % (ctx["build"][f]["quench"] / ctx["build"][f]["cc"])),
    ]
    state = run_state(ctx, f, "aot")
    return {"fixture": f, "mode": "aot", "axes": axes, "state": state,
            "pass": state == "ok" and all(a["pass"] for a in axes)}


def cells(ctx, fixtures, engines):
    """Every (fixture, mode) the user's rule names, in group order."""
    out = []
    for f in fixtures:
        if "no-jit" in engines:
            out.append(group_cell(ctx, f, "no-jit", [e for e in NOJIT_RIVALS if e in engines]))
        for mode in ("b-jit", "u-jit", "default"):
            if mode in engines:
                out.append(group_cell(ctx, f, mode, [e for e in JIT_RIVALS if e in engines]))
        out.append(aot_cell(ctx, f))
    return out


def ms(seconds):
    return "%.2fms" % (seconds * 1e3) if seconds < 0.1 else "%.3fs" % seconds


def mib(rss):
    return "%.1fM" % (rss / (1024.0 * 1024.0))


def cell_verdict(cell):
    if cell.get("missing"):
        return "FAIL(build)" if cell["mode"] == "aot" else "FAIL(no-run)"
    if cell["state"] != "ok":
        return "FAIL(%s)" % cell["state"]
    return "PASS" if cell["pass"] else "FAIL"


def failing_axes(cell):
    return [a for a in cell["axes"] if not a["pass"]]


def worst_distance(cell):
    if cell.get("missing") or cell["state"] != "ok":
        return float("inf")
    return max([a["distance"] for a in failing_axes(cell)] or [0.0])


def axis_text(cell, name):
    found = [a for a in cell["axes"] if a["name"] == name]
    return found[0]["text"] + ("" if found[0]["pass"] else " **FAIL**") if found else "n/a"


def header(ctx, engines):
    lines = ["# The primitive gate, on this host (%s, %s)" % (ctx["machine"], time.strftime("%Y-%m-%d %H:%M %Z")), "",
             "**Bars (the user's rule).** A bench may be called won only when every primitive wins in every mode:", ""]
    lines += ["* " + bar for bar in BARS] + [
        "",
        "* \"Best\" is per axis: the least wall for a score, the least peak RSS for RSS.",
        "* score = rival wall / Quench wall; peak-RSS ratio = Quench / rival.",
        "* Every engine's stdout must equal the C twin's (sha256); else the cell fails whatever its numbers.",
        "",
        "Host: %s; load average at start %.2f %.2f %.2f, at end %.2f %.2f %.2f; wall/RSS = median of %d interleaved"
        " rounds, startup = p50 of %d interleaved runs, build = median of %d interleaved builds."
        % ((ctx["machine"],) + ctx["load"][0] + ctx["load"][1] + (ctx["rounds"], ctx["startup_runs"], ctx["build_rounds"])),
        "",
        "Quench: `%s`; engines: %s." % (ctx["quench"], ", ".join(engines)),
        "No callgrind on macOS: no Ir/op, no Jones column; the axes are wall, peak RSS, startup, size and build time.", "",
    ]
    return lines


def table(headers, rows):
    return ["| " + " | ".join(headers) + " |", "|" + "---|" * len(headers)] + ["| " + " | ".join(row) + " |" for row in rows]


def engine_table(ctx, fixtures, engines):
    lines = ["## 1. Every engine, every primitive (N=%d)" % N, ""]
    rows = []
    for f in fixtures:
        row = []
        for e in engines:
            records = ctx["runs"][f].get(e) or []
            if not records:
                row.append("n/a")
                continue
            state = run_state(ctx, f, e)
            row.append("%s / %s%s" % (ms(median_of(records, "wall")), mib(median_of(records, "rss")),
                                     "" if state == "ok" else " **%s**" % state))
        rows.append([f] + row)
    note = "wall / peak RSS. `exit` or `stdout`: that engine's runs failed or printed what the C twin did not."
    return lines + table(["fixture"] + engines, rows) + ["", note, ""]


def group_tables(ctx, fixtures, by_mode):
    modes = ("no-jit", "b-jit", "u-jit", "default")
    lines = ["## 2. The gate, group by group", ""]
    rows = [[f] + [cell_summary(by_mode.get((f, mode))) for mode in modes] for f in fixtures]
    lines += table(["fixture"] + ["%s vs best node/bun" % mode for mode in modes], rows)
    lines += ["", "score / RSS, then the verdict.", ""]
    axes = ("score", "rss", "startup", "size", "build")
    rows = [[f] + [axis_text(by_mode[(f, "aot")], name) for name in axes] + [cell_verdict(by_mode[(f, "aot")])]
            for f in fixtures]
    lines += table(["fixture"] + ["aot " + name for name in axes] + ["verdict"], rows)
    starts = "; ".join("%s C %s / image %s" % (
        f, ms(statistics.median(ctx["startup"][f]["C"])),
        ms(statistics.median(ctx["startup"][f]["aot"])) if ctx["startup"][f]["aot"] else "n/a") for f in fixtures)
    lines += ["", "AOT startup (p50 of the N=0 runs; launcher fork/exec floor %.2f ms): %s"
              % (statistics.median(ctx["floor"]) * 1e3, starts), ""]
    return lines


def cell_summary(cell):
    if cell is None:
        return "n/a"
    if cell.get("missing"):
        return "FAIL(no-run)" if cell["mode"] != "aot" else "FAIL(build)"
    return "%s / %s %s" % (cell["axes"][0]["text"], cell["axes"][1]["text"], cell_verdict(cell))


def fail_line(rank, cell):
    if cell.get("missing") or cell["state"] != "ok":
        return "| %d | %s | %s | %s | | | | inf |" % (rank, cell["fixture"], cell["mode"],
                                                      "build" if cell.get("missing") else cell["state"])
    axes = failing_axes(cell)
    worst = max(axes, key=lambda a: a["distance"])
    return "| %d | %s | %s | %s | %s | %s | %s | %.2f |" % (
        rank, cell["fixture"], cell["mode"], ", ".join(a["name"] for a in axes),
        "; ".join("%s %s" % (a["name"], a["text"]) for a in axes),
        "; ".join(("%s >= %.1f" if a["at_least"] else "%s <= %.2f") % (a["name"], a["bar"]) for a in axes),
        "; ".join("%.2fx" % a["value"] for a in axes), worst["distance"])


def fail_table(cells):
    failed = sorted([c for c in cells if not c["pass"]], key=worst_distance, reverse=True)
    lines = ["## 3. What fails today, furthest from the bar first", ""]
    if not failed:
        return lines + ["Nothing: every primitive wins in every mode.", ""]
    lines += ["| # | fixture | mode | fails | measured | bar | ratio | distance |", "|---|---|---|---|---|---|---|---|"]
    lines += [fail_line(rank, cell) for rank, cell in enumerate(failed, 1)]
    return lines + ["", "`distance` is how far the worst failing axis is from its bar (bar / ratio for minima, ratio / bar"
                    " for maxima); `inf` is a stdout or exit failure, which no ratio rescues.", ""]


def raw_runs(ctx, fixtures, engines):
    lines = ["## 4. Raw runs", ""]
    for f in fixtures:
        lines += ["### %s (OPS_PER_ITER=%d)" % (f, ctx["ops"][f]), ""]
        for e in engines:
            records = ctx["runs"][f].get(e) or []
            if not records:
                lines.append("* `%s`: did not run — %s" % (e, ctx["paths"][f]["aot_error"] or "no records"))
                continue
            state = run_state(ctx, f, e)
            text = "; ".join("%s %s %s" % (ms(r["wall"]), mib(r["rss"]), "ok" if r["status"] == 0 else "exit %d" % r["status"])
                             for r in records)
            lines.append("* `%s`: %s%s" % (e, text, "" if state == "ok" else "  → %s" % state))
        lines.append("")
    return lines


def render(ctx, fixtures, engines, cells_):
    lines = header(ctx, engines) + engine_table(ctx, fixtures, engines)
    by_mode = {(c["fixture"], c["mode"]): c for c in cells_}
    return "\n".join(lines + group_tables(ctx, fixtures, by_mode) + fail_table(cells_) + raw_runs(ctx, fixtures, engines)) + "\n"


def machine_name():
    ask = lambda *argv: subprocess.run(argv, capture_output=True, text=True).stdout.strip()
    return "%s macOS %s" % (ask("uname", "-sm"), ask("sw_vers", "-productVersion"))


def main(argv):
    parser = argparse.ArgumentParser(description="The primitive gate on macOS.")
    parser.add_argument("--quench", default=os.path.join(REPO, "target", "experiment", "quench"))
    parser.add_argument("--out", default="/tmp/quench-plan/primitives-gate.md")
    parser.add_argument("--rounds", type=int, default=3)
    parser.add_argument("--startup-runs", type=int, default=15)
    parser.add_argument("--build-rounds", type=int, default=3)
    parser.add_argument("--profile", default="experiment", help="the cargo profile the images link")
    parser.add_argument("fixtures", nargs="*", default=list(FIXTURES))
    options = parser.parse_args(argv)
    if not os.access(options.quench, os.X_OK):
        parser.error("no quench binary at %s (cargo build -p quench --profile experiment)" % options.quench)
    fixtures = [f for f in FIXTURES if f in options.fixtures]
    ctx = {"work": tempfile.mkdtemp(prefix="quench-primitive-gate-"), "quench": os.path.abspath(options.quench),
           "fixtures": fixtures, "machine": machine_name(), "js": {f: os.path.join(DIR, f + ".js") for f in fixtures},
           "ops": {f: ops_per_iter(f) for f in fixtures}, "paths": {}, "rounds": options.rounds,
           "startup_runs": options.startup_runs, "build_rounds": options.build_rounds,
           "profile": options.profile,
           "node": shutil.which("node"), "bun": shutil.which("bun")}
    ctx["load"] = [tuple(round(x, 2) for x in os.getloadavg())]
    ctx["launcher"] = build_launcher(ctx["work"])
    engines = engine_names(ctx)
    build_artifacts(ctx, fixtures, options.build_rounds)
    warm(ctx, fixtures, engines)
    measure(ctx, fixtures, engines, options.rounds)
    startup(ctx, fixtures, options.startup_runs)
    ctx["load"].append(tuple(round(x, 2) for x in os.getloadavg()))
    cells_ = cells(ctx, fixtures, engines)
    text = render(ctx, fixtures, engines, cells_)
    report = os.path.abspath(options.out)
    os.makedirs(os.path.dirname(report), exist_ok=True)
    with open(report, "w") as out:
        out.write(text)
    sys.stdout.write(text)
    print("report: %s\nscratch: %s" % (report, ctx["work"]))
    return 0 if all(c["pass"] for c in cells_) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
