#!/usr/bin/env python3
"""Measure checked primitive twins with a no-JIT probe or the default Quench CLI."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
from statistics import median
import re
import runpy
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor, as_completed

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools/lib"))
import callgrind
import proc
from board import CLEAN_ENV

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


MODE_FLAGS = {"no-jit": ["--no-jit"], "default": []}


def wasm_command(opts, source):
    wat = source.with_suffix(".wat")
    if wat.exists():
        return [opts.probe, str(wat)]
    if source.name in EXPORTS:
        return [opts.probe, str(CONTROLS), "--export=" + source.name]
    return None


def quench_rows(opts, lua, js):
    """Without --cli: the probe's q.lua and q.js. With --cli: one q.lua/<mode> and q.js/<mode> per mode."""
    if opts.cli is None:
        return [("q.lua", [opts.probe, str(lua)]), ("q.js", [opts.probe, str(js)])]
    return [(f"{side}/{mode}", [opts.cli, *MODE_FLAGS[mode], str(src)])
            for mode in opts.modes for side, src in (("q.lua", lua), ("q.js", js))]


def commands(opts, source, work):
    lua, js = (source.with_suffix("." + ext) for ext in ("lua", "js"))
    shim = work / "guest.js"
    shim.write_text(QJS_ARGS + js.read_text())
    yield from quench_rows(opts, lua, js)
    yield "lua5.4", ["lua5.4", str(lua)]
    yield "lj-joff", ["luajit", "-joff", str(lua)]
    yield "luajit", ["luajit", str(lua)]
    yield "qjs", [opts.qjs, str(shim)]
    yield "node", ["node", str(js)]
    wasm = wasm_command(opts, source)
    if wasm is None:
        return
    if opts.cli is None:
        yield "q.wasm", wasm
    else:
        for mode in opts.modes:
            yield f"q.wasm/{mode}", wasm


def check(output, expected):
    # The null result of an empty loop prints in the guest's own spelling.
    if output != expected and (output, expected) != ("undefined\n", "nil\n"):
        raise ValueError(f"expected {expected!r}, got {output[:100]!r}")


def measure(cmd, inputs, opts, n):
    def verify(out, expected):
        if cmd[-1] == "--export=float_mul":
            out = "true\n" if float(out) > 0 else "false\n"
        check(out, expected)

    def run(i, peak=False):
        args, expected = inputs[i]
        done = proc.run(cmd + args, peak=peak, timeout=60)
        if done.status:
            raise ValueError(f"exit {done.status}: {done.err[:180]}")
        verify(done.out, expected)
        return done

    cold = median(run(0).seconds for _ in range(opts.runs))
    peak = median(run(1, True).peak for _ in range(opts.runs))
    totals = []
    for args, expected in inputs:
        trace = callgrind.profile(cmd + args, check=True, aslr_off=False)
        verify(trace.stdout, expected)
        totals.append(trace.ir)
    return dict(ir=callgrind.per_iter(totals[1], totals[0], n), n=n, startup=1000*cold,
                rss=peak, totals=totals)


def workload(opts, name, source, tail):
    inputs = []
    # Keep nested cases within the standard runner's work budget.
    count = min(opts.n, int(CASES[name][1][0])) if source.name == "kernel" else opts.n
    for n in (0, count):
        args = [str(n+1), "1"] if name == "counted_step" else [str(n), *tail]
        expected = subprocess.check_output(["lua5.4", str(source.with_suffix(".lua")), *args], text=True)
        inputs.append((args, expected))
    return count, inputs


def measure_case(opts, name, source, tail, work):
    count, inputs = workload(opts, name, source, tail)
    for runtime, cmd in commands(opts, source, work):
        try:
            runs = inputs
            if runtime.startswith("q.wasm") and tail:
                runs = [(["--export=" + tail[0], args[0]], expected) for args, expected in inputs]
            yield runtime, measure(cmd, runs, opts, count)
        except (ValueError, OSError, subprocess.SubprocessError, callgrind.CallgrindError) as exc:
            print(name, runtime, str(exc)[:210], file=sys.stderr, flush=True)
            yield runtime, {"error": str(exc)[:240]}


def run_case(opts, name, fixture, temp):
    """One case on one worker. Its own work directory keeps the shims of parallel cases apart."""
    work = Path(tempfile.mkdtemp(dir=temp))
    try:
        return name, dict(measure_case(opts, name, *fixture, work))
    except (ValueError, OSError, subprocess.SubprocessError, callgrind.CallgrindError) as exc:
        return name, {"error": str(exc)[:240]}


def default_guests(opts, source, work, inputs):
    """Run each guest through the normal CLI, including Wasm via a shared JS host."""
    lua, js = (str(source.with_suffix(ext)) for ext in (".lua", ".js"))
    shim = work / "argv.js"
    shim.write_text(QJS_ARGS)
    yield "lua", [[opts.probe, lua], ["lua5.4", lua], ["luajit", lua]], inputs
    yield "js", [[opts.probe, js], ["node", js], ["bun", js], [opts.qjs, "-I", str(shim), js]], inputs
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
    yield "wasm", [[engine, str(host)] for engine in (opts.probe, "node", "bun")], inputs


def default_samples(commands, inputs, runs):
    """Rotate the first engine and measure memory outside the timed runs."""
    samples = [[[], [], []] for _ in commands]
    for rep in range(runs):
        for metric, (args, expected) in enumerate([inputs[0], inputs[1], inputs[1]]):
            for pos in range(len(commands)):
                i = (pos + rep) % len(commands)
                with tempfile.TemporaryDirectory() as cache:
                    result = proc.run(commands[i] + args, peak=metric == 2, timeout=60,
                                      env=dict(CLEAN_ENV, XDG_CACHE_HOME=cache))
                if result.status:
                    raise ValueError(f"{commands[i]} exited {result.status}: {result.err[:180]}")
                check(result.out, expected)
                value = result.peak if metric == 2 else result.seconds * 1000
                if not value or value <= 0:
                    raise ValueError(f"{commands[i]} missing measurement")
                samples[i][metric].append(value)
    return [tuple(map(median, engine)) for engine in samples]


def default_board(opts, names, fixtures, work, digest):
    """One row per guest and rival. A missing measurement cannot pass a gate."""
    with opts.out.open("w", newline="") as out:
        writer = csv.writer(out)
        writer.writerow(["primitive", "guest", "rival", "n", "runs", "q_ms", "rival_ms", "speed_x",
                         "q_start_ms", "rival_start_ms", "startup_x", "q_kib", "rival_kib", "rss_x",
                         "screen", "sha256"])
        for name in names:
            source, tail = fixtures[name]
            count, inputs = workload(opts, name, source, tail)
            for guest, cmds, cases in default_guests(opts, source, work, inputs):
                (cold, elapsed, peak), *others = default_samples(cmds, cases, opts.runs)
                for cmd, (start, full, rss) in zip(cmds[1:], others, strict=True):
                    speed, startup, memory = full / elapsed, cold / start, peak / rss
                    met = (speed >= LUA["SPEED_GOAL"] and startup <= LUA["STARTUP_GOAL"]
                           and memory <= LUA["RSS_GOALS"]["default"])
                    writer.writerow([name, guest, Path(cmd[0]).name, count, opts.runs, elapsed, full, speed,
                                     cold, start, startup, peak, rss, memory, "MET" if met else "MISS", digest])
                out.flush()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("probe", type=Path)
    parser.add_argument("--default-cli", action="store_true",
                        help="use a default-mode quench CLI and write a CSV of fresh-process ratios")
    parser.add_argument("--cli", type=Path, help="Quench CLI binary: q.lua/<mode> and q.js/<mode> rows")
    parser.add_argument("--modes", default="no-jit,default", help="comma-separated: no-jit, default")
    parser.add_argument("--jobs", type=int, default=3, help="cases measured in parallel (callgrind processes)")
    parser.add_argument("--qjs", default="qjs")
    parser.add_argument("--n", type=int, default=20000)
    parser.add_argument("--runs", type=int, default=5)
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--benches", help="comma-separated primitive names")
    selection.add_argument("--sieve-step", action="store_true", help="profile only the active Sieve primitive")
    parser.add_argument("--out", type=Path, required=True)
    opts = parser.parse_args()
    if opts.sieve_step:
        opts.benches = LUA["active_sieve_step"]()
        if not opts.benches:
            parser.error("all Sieve primitives passed")
    if min(opts.n, opts.runs, opts.jobs) < 1:
        parser.error("positive work, run and job counts required")
    opts.modes = opts.modes.split(",")
    if not set(opts.modes) <= MODE_FLAGS.keys():
        parser.error(f"--modes must be drawn from {sorted(MODE_FLAGS)}")
    fixtures = {name: (source, args) for name, source, args in cases()}
    names = opts.benches.split(",") if opts.benches else list(fixtures)
    if missing := set(names) - fixtures.keys():
        parser.error(f"unknown fixtures {missing}")
    opts.probe = str(opts.probe.resolve())
    opts.cli = str(opts.cli.resolve()) if opts.cli else None
    report = dict(probe=opts.probe, sha256=hashlib.sha256(Path(opts.probe).read_bytes()).hexdigest(),
                  cli=opts.cli, modes=opts.modes, n=opts.n, runs=opts.runs, primitives={})
    with tempfile.TemporaryDirectory() as temp:
        proc.launcher(temp)
        if opts.default_cli:
            return default_board(opts, names, fixtures, Path(temp), report["sha256"])
        with ThreadPoolExecutor(max_workers=opts.jobs) as pool:
            futures = [pool.submit(run_case, opts, name, fixtures[name], temp) for name in names]
            for future in as_completed(futures):
                name, row = future.result()
                report["primitives"][name] = row
                opts.out.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
                print(name, *(f"{k} {v.get('ir', '-')}" for k, v in row.items()), flush=True)


if __name__ == "__main__":
    main()
