#!/usr/bin/env python3
"""Linux fresh-process comparisons. Emit one JSON record per sample.

python3 bench/compare.py BEFORE AFTER --lua sieve --inner 90
python3 bench/compare.py BEFORE AFTER --primitive index_set --inner 1000000
python3 bench/compare.py BEFORE AFTER --jetstream REPO --js navier-stokes
python3 bench/compare.py BEFORE AFTER --lua sieve --mode both

Compare Quench default and/or --no-jit modes against both sets of peers.
Startup is AWFY with zero outer iterations or JS construction.
Lua elapsed includes startup. JS measures one validated iteration, never a
suite score. Sampled VmHWM is a lower bound. Use taskset for CPU affinity.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent


def run(command):
    start = time.monotonic_ns()
    epoch = time.time_ns() / 1e6
    peak = 0
    with subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE) as p:
        status = Path(f"/proc/{p.pid}/status")
        while p.poll() is None:
            if time.monotonic_ns() - start > 50_000_000_000:
                p.kill()
                raise TimeoutError("50 second deadline")
            try:
                for line in status.read_text().splitlines():
                    if line.startswith("VmHWM:"):
                        peak = max(peak, int(line.split()[1]))
            except (FileNotFoundError, ProcessLookupError):
                pass
            time.sleep(.0005)
        out, err = p.communicate()
        if p.returncode:
            raise ValueError(err[:200] or out[:200])
    return out.decode().strip(), epoch, peak or None


def measure(cmd, script, args, reference):
    if args.primitive:
        start = time.monotonic_ns()
        result = subprocess.check_output([*cmd, script, args.inner], timeout=50)
        elapsed = (time.monotonic_ns() - start) / 1e6
        if result != reference:
            raise ValueError("primitive differs from Lua 5.4")
        return dict(process_ms=elapsed, inner=args.inner)
    if args.lua:
        expected = script.with_suffix(".expected").read_text().strip()
        if not expected.endswith(" 1"):
            raise ValueError("expected AWFY single-iteration output")
        start = time.monotonic_ns()
        zero = subprocess.check_output([*cmd, script, "0", args.inner, "1"], timeout=50)
        startup = (time.monotonic_ns() - start) / 1e6
        if zero.decode().strip() != expected[:-1] + "0":
            raise ValueError("unexpected zero-iteration output")
        full = [*cmd, script, "1", args.inner, "1"]
        start = time.monotonic_ns()
        result = subprocess.check_output(full, timeout=50)
        elapsed = (time.monotonic_ns() - start) / 1e6
        if result.decode().strip() != expected:
            raise ValueError("incorrect AWFY output")
        out, _, peak = run(full)
        if out != expected:
            raise ValueError("incorrect memory run")
        return dict(startup_ms=startup, sampled_peak_KiB=peak, process_ms=elapsed, inner=args.inner)
    out, epoch, peak = run([*cmd, script])
    ready, times = out.splitlines()
    samples = json.loads(times)
    if not ready.startswith("READY ") or not isinstance(samples, list) or len(samples) != 1 or not isinstance(samples[0], int) or samples[0] < 1:
        raise ValueError("incomplete JetStream probe")
    return dict(startup_ms=int(ready[6:]) - epoch, sampled_peak_KiB=peak, iteration_ms=samples[0])


def quench_engines(before, after, mode):
    """Build Quench commands; mode flags precede workload arguments."""
    modes = ("default", "no-jit") if mode == "both" else (mode,)
    engines = {}
    for version, binary in (("Before", before), ("After", after)):
        for selected in modes:
            label = version if mode == "default" else f"{version} ({selected})"
            engines[label] = [binary] + (["--no-jit"] if selected == "no-jit" else [])
    return engines


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    choice = parser.add_mutually_exclusive_group(required=True)
    choice.add_argument("--lua")
    choice.add_argument("--js")
    choice.add_argument("--primitive")
    parser.add_argument("--inner", default="90")
    parser.add_argument("--jetstream", type=Path)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--mode", choices=("default", "no-jit", "both"), default="default")
    parser.add_argument("--quench-only", action="store_true")
    args = parser.parse_args()
    if args.runs < 1 or not args.inner.isdecimal() or int(args.inner) < 1:
        parser.error("positive run counts required")
    if args.js and not args.jetstream:
        parser.error("--js requires --jetstream")
    for name in [args.lua, args.js, args.primitive]:
        if name is not None and (not name or Path(name).name != name):
            parser.error("expected a workload name")
    engines = quench_engines(args.before.resolve(), args.after.resolve(), args.mode)
    with tempfile.TemporaryDirectory() as tmp:
        reference = None
        if args.lua or args.primitive:
            if args.primitive:
                script = HERE / "prims" / (args.primitive + ".lua")
                reference = subprocess.check_output(["lua5.4", script, args.inner], timeout=50)
            else:
                script = HERE / "awfy" / (args.lua + ".lua")
            peers = {"Lua 5.4": ["lua5.4"], "LuaJIT off": ["luajit", "-joff"], "LuaJIT": ["luajit"]}
        else:
            script = Path(tmp) / "probe.js"
            script.write_bytes(subprocess.check_output([
                "node", HERE / "jetstream-sample.mjs", args.jetstream, args.js, "probe"], timeout=15))
            bun = os.getenv("BUN", "bun")
            peers = {"Node off": ["node", "--jitless"], "Node": ["node"],
                     "Bun off": ["env", "BUN_JSC_useLLInt=1", "BUN_JSC_useJIT=0", bun],
                     "Bun": [bun], "QuickJS": [os.getenv("QJS", "qjs")]}
        if not args.quench_only:
            engines.update(peers)
        failed = False
        for i in range(args.runs):
            for engine in list(engines)[::(-1 if i % 2 else 1)]:
                row = dict(bench=args.lua or args.js or args.primitive, engine=engine, sample=i + 1)
                try:
                    row.update(measure(engines[engine], script, args, reference))
                except (ValueError, OSError, subprocess.SubprocessError) as error:
                    row["error"] = str(error)
                    failed = True
                print(json.dumps(row), flush=True)
        return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
