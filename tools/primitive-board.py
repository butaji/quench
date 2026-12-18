#!/usr/bin/env python3
"""Measure checked primitive twins through the unified quench CLI."""
import argparse
import csv
import json
from math import comb
from pathlib import Path
from statistics import median
import re
import runpy
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/lib"))
import callgrind
import jit_rows
import proc
from board import BenchmarkImage, fresh_environment, timing_ratios
from tiers import interpreted, interpreter_flag

FIXTURES = ROOT / "quench-bench/lua/primitives"
LUA = runpy.run_path(str(ROOT / "tools/lua-board.py"))
CASES = LUA["PRIMITIVES"]
CONTROLS = FIXTURES / "controls.wat"
EXPORTS = set(re.findall(r'\(export "([^"]+)"\)', CONTROLS.read_text()))
QJS_ARGS = "globalThis.process = {argv:['qjs', ...scriptArgs]};\n"


def cases():
    for script in sorted(FIXTURES.glob("*.lua")):
        yield script.stem, script.with_suffix(""), []
    for name, (fixture, args, _) in CASES.items():
        if "/" in fixture:
            yield name, FIXTURES / fixture, args[1:]


def commands(opts, source, work, tail):
    lua, js, wat = (source.with_suffix("." + ext) for ext in ("lua", "js", "wat"))
    shim = work / "guest.js"
    shim.write_text(QJS_ARGS + js.read_text())
    yield "q.lua", interpreted(opts.quench, lua)
    yield "lua5.4", ["lua5.4", str(lua)]
    yield "lj-joff", ["luajit", "-joff", str(lua)]
    yield "q.js", interpreted(opts.quench, js)
    yield "qjs", [opts.qjs, str(shim)]
    if wat.exists():
        yield "q.wasm", interpreted(opts.quench, wat, tail[0] if tail else "run")
    elif source.name in EXPORTS:
        yield "q.wasm", interpreted(opts.quench, CONTROLS, source.name)


def check(output, expected):
    # The null result of an empty loop prints in the guest's own spelling.
    if output != expected and (output, expected) != ("undefined\n", "nil\n"):
        raise ValueError(f"expected {expected!r}, got {output[:100]!r}")


def verify(cmd, out, expected):
    if "--invoke=float_mul" in cmd:
        out = "true\n" if float(out) > 0 else "false\n"
    check(out, expected)


def measure(cmd, inputs, opts, n):
    def run(i, peak=False):
        args, expected = inputs[i]
        with fresh_environment() as env:
            done = proc.run(cmd + args, peak=peak, timeout=60, env=env)
        if done.status:
            raise ValueError(f"exit {done.status}: {done.err[:180]}")
        verify(cmd, done.out, expected)
        return done

    cold = median(run(0).seconds for _ in range(opts.runs))
    peak = median(run(1, True).peak for _ in range(opts.runs))
    totals = instruction_totals(cmd, inputs, no_jit=True)
    return dict(ir=callgrind.per_iter(totals[1], totals[0], n), n=n, startup=1000*cold,
                rss=peak, totals=totals)


def instruction_totals(cmd, inputs, *, no_jit):
    totals = []
    for args, expected in inputs:
        with fresh_environment(no_jit) as env:
            trace = callgrind.profile(cmd + args, check=True, aslr_off=False, env=env)
        verify(cmd, trace.stdout, expected)
        totals.append(trace.ir)
    return totals


def workload(opts, name, source, tail):
    # Keep nested cases within the standard runner's work budget.
    budget = "list_paired_walk" if name.startswith("list_paired_walk_") else name
    count = min(opts.n, int(CASES[budget][1][0])) if source.name == "kernel" else opts.n
    return count, checked_inputs(name, source, tail, (0, count))


def checked_inputs(name, source, tail, sizes):
    inputs = []
    for n in sizes:
        args = [str(n+1), "1"] if name == "counted_step" else [str(n), *tail]
        expected = subprocess.check_output(["lua5.4", str(source.with_suffix(".lua")), *args], text=True)
        inputs.append((args, expected))
    return inputs


def guest_inputs(runtime, tail, inputs):
    if runtime == "q.wasm" and tail:
        return [([args[0]], expected) for args, expected in inputs]
    return inputs


def measure_case(opts, name, source, tail, work):
    count, inputs = workload(opts, name, source, tail)
    for runtime, cmd in commands(opts, source, work, tail):
        try:
            runs = guest_inputs(runtime, tail, inputs)
            yield runtime, measure(cmd, runs, opts, count)
        except (ValueError, OSError, subprocess.SubprocessError, callgrind.CallgrindError) as exc:
            print(name, runtime, str(exc)[:210], file=sys.stderr, flush=True)
            yield runtime, {"error": str(exc)[:240]}


def default_guests(opts, source, work, inputs):
    """Run each guest through the normal CLI, including Wasm via a shared JS host."""
    lua, js = (str(source.with_suffix(ext)) for ext in (".lua", ".js"))
    shim = work / "argv.js"
    shim.write_text(QJS_ARGS)
    yield "lua", [[opts.quench, lua], ["lua5.4", lua], ["luajit", lua]], inputs
    yield "js", [[opts.quench, js], ["node", js], ["bun", js], [opts.qjs, "-I", str(shim), js]], inputs
    host = source.with_suffix(".wasm.js")
    if not host.exists():
        wat = CONTROLS if source.name in EXPORTS else source.with_suffix(".wat")
        if not wat.exists():
            return
        module = work / (wat.stem + ".wasm")
        if not module.exists():
            subprocess.run(["wat2wasm", str(wat), "-o", str(module)], check=True)
        host = FIXTURES / "controls.wasm.cjs"
        inputs = [([args[0], source.name, str(module)], expected) for args, expected in inputs]
    yield "wasm", [[engine, str(host)] for engine in (opts.quench, "node", "bun")], inputs


def interpreted_guests(opts, source, work, inputs, tail):
    """The same no-JIT guests and arguments as the instruction-count screen."""
    engines = dict(commands(opts, source, work, tail))
    yield "lua", [engines[key] for key in ("q.lua", "lua5.4", "lj-joff")], inputs
    js = str(source.with_suffix(".js"))
    yield "js", [engines["q.js"], ["node", "--jitless", js], ["bun", js], engines["qjs"]], inputs
    if "q.wasm" in engines:
        yield "wasm", [engines["q.wasm"]], guest_inputs("q.wasm", tail, inputs)


def timing_guests(opts, source, work, inputs, tail):
    """Use the same guest commands and inputs for paired builds and rival comparisons."""
    if opts.no_jit_timing:
        return interpreted_guests(opts, source, work, inputs, tail)
    return default_guests(opts, source, work, inputs)


def timed_series(commands, inputs, runs, no_jit):
    """Rotate the first engine and measure memory outside the timed runs."""
    samples = [[[], [], []] for _ in commands]
    for rep in range(runs):
        for metric, (args, expected) in enumerate([inputs[0], inputs[1], inputs[1]]):
            for pos in range(len(commands)):
                i = (pos + rep) % len(commands)
                with fresh_environment(no_jit) as env:
                    result = proc.run(commands[i] + args, peak=metric == 2, timeout=60, env=env)
                if result.status:
                    raise ValueError(f"{commands[i]} exited {result.status}: {result.err[:180]}")
                verify(commands[i], result.out, expected)
                value = result.peak if metric == 2 else result.seconds * 1000
                if not value or value <= 0:
                    raise ValueError(f"{commands[i]} missing measurement")
                samples[i][metric].append(value)
    return samples


def paired_median(before, after):
    """Median of paired ratios with a two-sided sign interval of at least 95%.

    Each tail can discard at most 1/40 of the fair binomial mass. This
    assumes independent pairs and gives conservative bounds with ties.
    """
    ratios = sorted(b / a for a, b in zip(before, after, strict=True))
    n = len(ratios)
    if n < 6:
        raise ValueError("at least six pairs required for a finite 95% interval")
    trim, tail = 0, 1
    while 40 * (tail + comb(n, trim + 1)) <= 2 ** n:
        trim += 1
        tail += comb(n, trim)
    return median(ratios), ratios[trim], ratios[-trim - 1]


def paired_board(opts, names, fixtures, work, image):
    """Compare exactly two combined CLIs, alternating order within each guest."""
    baseline = BenchmarkImage(opts.baseline)
    baseline.require_combined_cli(no_jit=opts.no_jit_timing)
    if opts.no_jit_timing:
        flag = interpreter_flag(baseline.path)
        if not flag or flag != interpreter_flag(image.path):
            raise ValueError("paired builds must advertise the same explicit no-JIT flag")
    regressions = []
    with opts.out.open("w", newline="") as out:
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(["primitive", "guest", "metric", "n", "pairs", "baseline", "candidate",
                         "candidate_over_baseline", "lower95", "upper95", "baseline_sha256", "sha256"])
        for name in names:
            source, tail = fixtures[name]
            count, inputs = workload(opts, name, source, tail)
            for guest, (cmd, *_), cases in timing_guests(opts, source, work, inputs, tail):
                commands = [[baseline.path, *cmd[1:]], cmd]
                before, after = timed_series(commands, cases, opts.runs, opts.no_jit_timing)
                baseline.check()
                image.check()
                metrics = ("startup_ms", "elapsed_ms", "peak_kib")
                for metric, a, b in zip(metrics, before, after, strict=True):
                    interval = paired_median(a, b)
                    if interval[1] > 1:
                        regressions.append(f"{name}/{guest}/{metric} {interval[0]:.4f}x")
                    writer.writerow([name, guest, metric, 0 if metric == "startup_ms" else count,
                                     opts.runs, median(a), median(b), *interval,
                                     baseline.sha256, image.sha256])
                out.flush()
    if opts.require_no_regression and regressions:
        sys.exit("Paired regressions (individual lower 95% bounds above 1): " + ", ".join(regressions))


def instruction_rows(command, cases, by_row):
    if not by_row:
        return [((), *instruction_totals(command, cases, no_jit=False))]
    profiles = []
    for args, expected in cases:
        stdout, costs = jit_rows.profile(command + args)
        verify(command, stdout, expected)
        profiles.append(costs)
    before, after = profiles
    return [(key, before[key], after[key]) for key in sorted(before.keys() | after.keys())]


def instruction_board(opts, names, fixtures, work, image):
    """A diagnostic slope over explicit sizes. Check tier stability before interpreting it."""
    low, high = opts.ir_window
    with opts.out.open("w", newline="") as out:
        writer = csv.writer(out, lineterminator="\n")
        fields = jit_rows.FIELDS if opts.ir_rows else []
        writer.writerow(["primitive", "guest", *fields, "low", "high", "ir_low", "ir_high",
                         "ir_per_round", "sha256"])
        for name in names:
            source, tail = fixtures[name]
            inputs = checked_inputs(name, source, tail, opts.ir_window)
            for guest, cmds, cases in default_guests(opts, source, work, inputs):
                rows = instruction_rows(cmds[0], cases, opts.ir_rows)
                image.check()
                for key, before, after in rows:
                    writer.writerow([name, guest, *key, low, high, before, after,
                                     callgrind.per_iter(after, before, high - low), image.sha256])
                out.flush()


def timing_board(opts, names, fixtures, work, image):
    """One row per guest and rival. A missing measurement cannot pass a gate."""
    with opts.out.open("w", newline="") as out:
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(["primitive", "guest", "rival", "n", "runs", "q_ms", "rival_ms", "speed_x",
                         "q_start_ms", "rival_start_ms", "startup_x", "q_kib", "rival_kib", "rss_x",
                         "screen", "sha256"])
        for name in names:
            source, tail = fixtures[name]
            count, inputs = workload(opts, name, source, tail)
            for guest, cmds, cases in timing_guests(opts, source, work, inputs, tail):
                series = timed_series(cmds, cases, opts.runs, opts.no_jit_timing)
                (cold, elapsed, peak), *others = [tuple(map(median, engine)) for engine in series]
                image.check()
                if not others:
                    writer.writerow([name, guest, "", count, opts.runs, elapsed, "", "",
                                     cold, "", "", peak, "", "", "CHECKED", image.sha256])
                for cmd, (start, full, rss) in zip(cmds[1:], others, strict=True):
                    speed, startup, memory = timing_ratios(elapsed, full, cold, start, peak, rss)
                    limit = LUA["NO_JIT_RSS"][guest] if opts.no_jit_timing else LUA["RSS_GOALS"]["default"]
                    met = (speed >= LUA["SPEED_GOAL"] and startup <= LUA["STARTUP_GOAL"]
                           and memory <= limit)
                    writer.writerow([name, guest, Path(cmd[0]).name, count, opts.runs, elapsed, full, speed,
                                     cold, start, startup, peak, rss, memory, "MET" if met else "MISS", image.sha256])
                out.flush()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("quench", type=Path)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--no-jit-timing", action="store_true",
                      help="time quench --no-jit against no-JIT rivals and write CSV")
    mode.add_argument("--default-cli", action="store_true",
                      help="use a default-mode quench CLI and write a CSV of fresh-process ratios")
    parser.add_argument("--baseline", type=Path, metavar="QUENCH",
                        help="with --default-cli or --no-jit-timing, compare two builds in alternating pairs "
                             "(even --runs >= 6). Ratios below one favor the candidate")
    parser.add_argument("--require-no-regression", action="store_true",
                        help="with --baseline, fail after writing all rows if any metric's "
                             "individual paired 95%% interval lies entirely above 1")
    parser.add_argument("--ir-rows", action="store_true",
                        help="split --ir-window by JIT row and interpreter frame symbol, including unmapped Ir and dump overhead")
    parser.add_argument("--ir-window", nargs=2, type=int, metavar=("LOW", "HIGH"),
                        help="with --default-cli, report checked Quench Callgrind slopes instead of timings")
    parser.add_argument("--qjs", default="qjs")
    parser.add_argument("--n", type=int, default=20000)
    parser.add_argument("--runs", type=int, default=5)
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--benches", help="comma-separated primitive names")
    selection.add_argument("--sieve-step", action="store_true", help="profile only the active Sieve primitive")
    parser.add_argument("--out", type=Path, required=True)
    opts = parser.parse_args()
    if opts.require_no_regression and not opts.baseline:
        parser.error("--require-no-regression requires --baseline")
    if opts.baseline:
        if not (opts.default_cli or opts.no_jit_timing) or opts.ir_window:
            parser.error("--baseline requires --default-cli or --no-jit-timing without --ir-window")
        if opts.runs < 6 or opts.runs % 2:
            parser.error("--baseline requires even --runs >= 6")
    if opts.ir_rows and not opts.ir_window:
        parser.error("--ir-rows requires --ir-window")
    if opts.ir_window:
        if not opts.default_cli or not 0 <= opts.ir_window[0] < opts.ir_window[1]:
            parser.error("--ir-window requires --default-cli and 0 <= LOW < HIGH")
    if opts.sieve_step:
        opts.benches = LUA["active_sieve_step"]()
        if not opts.benches:
            parser.error("all Sieve primitives passed")
    if min(opts.n, opts.runs) < 1:
        parser.error("positive work and run counts required")
    fixtures = {name: (source, args) for name, source, args in cases()}
    names = opts.benches.split(",") if opts.benches else list(fixtures)
    # Register controls after choosing the default list. All replay variants
    # share the scored case's work budget and are opt-in for timing and Ir.
    if opts.default_cli and "list_paired_walk" in fixtures:
        source, tail = fixtures["list_paired_walk"]
        for variant in ("terminal", "single", "extended", "by_exit", "by_depth", "by_both"):
            fixtures[f"list_paired_walk_{variant}"] = source, [*tail, variant]
    # Equal work and visit order, one dependent chain or two independent chains.
    if opts.default_cli:
        for variant in ("serial", "parallel"):
            fixtures[f"list_links_{variant}"] = FIXTURES / "list/links", [variant]
            fixtures[f"list_links_{variant}_wide"] = FIXTURES / "list/links", [variant, "wide"]
            # Wasm has no named keys and repeats the same memory loads as a control.
            for width in ("regular", "wide"):
                suffix = "_wide" if width == "wide" else ""
                fixtures[f"list_links_{variant}{suffix}_mixed"] = (
                    FIXTURES / "list/links", [variant, width, "mixed"]
                )
    if missing := set(names) - fixtures.keys():
        parser.error(f"unknown fixtures {missing}")
    image = BenchmarkImage(opts.quench)
    opts.quench = image.path
    image.require_combined_cli(no_jit=not opts.default_cli)
    with tempfile.TemporaryDirectory() as temp:
        proc.launcher(temp)
        if opts.baseline:
            return paired_board(opts, names, fixtures, Path(temp), image)
        if opts.ir_window:
            return instruction_board(opts, names, fixtures, Path(temp), image)
        if opts.default_cli or opts.no_jit_timing:
            return timing_board(opts, names, fixtures, Path(temp), image)
        report = dict(binary=image.path, mode="no-jit", sha256=image.sha256, n=opts.n, runs=opts.runs, primitives={})
        for name in names:
            row = dict(measure_case(opts, name, *fixtures[name], Path(temp)))
            image.check()
            report["primitives"][name] = row
            opts.out.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
            print(name, *(f"{k} {v.get('ir', '-')}" for k, v in row.items()), flush=True)


if __name__ == "__main__":
    main()
