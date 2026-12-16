#!/usr/bin/env python3
"""Measure no-JIT primitive twins with one shared Quench image and checked outputs."""
import argparse
import hashlib
import json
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
import proc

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


def commands(opts, source, work):
    lua, js, wat = (source.with_suffix("." + ext) for ext in ("lua", "js", "wat"))
    shim = work / "guest.js"
    shim.write_text(QJS_ARGS + js.read_text())
    yield "q.lua", [opts.probe, str(lua)]
    yield "lua5.4", ["lua5.4", str(lua)]
    yield "lj-joff", ["luajit", "-joff", str(lua)]
    yield "q.js", [opts.probe, str(js)]
    yield "qjs", [opts.qjs, str(shim)]
    if wat.exists():
        yield "q.wasm", [opts.probe, str(wat)]
    elif source.name in EXPORTS:
        yield "q.wasm", [opts.probe, str(CONTROLS), "--export=" + source.name]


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


def measure_case(opts, name, source, tail, work):
    inputs = []
    # Keep nested cases within the standard runner's work budget.
    count = min(opts.n, int(CASES[name][1][0])) if source.name == "kernel" else opts.n
    for n in (0, count):
        args = [str(n+1), "1"] if name == "counted_step" else [str(n), *tail]
        expected = subprocess.check_output(["lua5.4", str(source.with_suffix(".lua")), *args], text=True)
        inputs.append((args, expected))
    for runtime, cmd in commands(opts, source, work):
        try:
            runs = inputs
            if runtime == "q.wasm" and tail:
                runs = [(["--export=" + tail[0], args[0]], expected) for args, expected in inputs]
            yield runtime, measure(cmd, runs, opts, count)
        except (ValueError, OSError, subprocess.SubprocessError, callgrind.CallgrindError) as exc:
            print(name, runtime, str(exc)[:210], file=sys.stderr, flush=True)
            yield runtime, {"error": str(exc)[:240]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("probe", type=Path)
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
    if min(opts.n, opts.runs) < 1:
        parser.error("positive work and run counts required")
    fixtures = {name: (source, args) for name, source, args in cases()}
    names = opts.benches.split(",") if opts.benches else list(fixtures)
    if missing := set(names) - fixtures.keys():
        parser.error(f"unknown fixtures {missing}")
    opts.probe = str(opts.probe.resolve())
    report = dict(probe=opts.probe, sha256=hashlib.sha256(Path(opts.probe).read_bytes()).hexdigest(),
                  n=opts.n, runs=opts.runs, primitives={})
    with tempfile.TemporaryDirectory() as temp:
        proc.launcher(temp)
        for name in names:
            row = dict(measure_case(opts, name, *fixtures[name], Path(temp)))
            report["primitives"][name] = row
            opts.out.write_text(json.dumps(report, indent=2, allow_nan=False) + "\n")
            print(name, *(f"{k} {v.get('ir', '-')}" for k, v in row.items()), flush=True)


if __name__ == "__main__":
    main()
