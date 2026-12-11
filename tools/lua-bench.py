#!/usr/bin/env python3
"""Measure Lua engines in --no-jit mode on tests/lua-bench/*.lua (startup, memrss, performance)."""
import argparse
import json
import math
import os
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BENCH_DIR = os.path.join(ROOT, "tests", "lua-bench")
DEFAULT_QUENCH_LUA = os.path.join(ROOT, "target", "release", "quench-lua")

WORKLOADS = [
    "empty.lua",
    "binary_trees.lua",
    "spectral_norm.lua",
    "fannkuch_redux.lua",
    "nbody.lua",
    "fasta.lua",
    "mandelbrot.lua",
    "table_ops.lua",
    "richards.lua",
]


def run_timed(command, env=None):
    merged_env = os.environ.copy()
    if env:
        merged_env.update(env)
    start = time.perf_counter()
    proc = subprocess.run(command, env=merged_env, capture_output=True, text=True)
    elapsed_ms = (time.perf_counter() - start) * 1000.0
    return proc.returncode, proc.stdout, proc.stderr, elapsed_ms


def run_rss_kb(command, env=None):
    merged_env = os.environ.copy()
    if env:
        merged_env.update(env)
    with tempfile.NamedTemporaryFile(mode="w+", delete=True) as rss_file:
        proc = subprocess.run(
            ["/usr/bin/time", "-f", "%M", "-o", rss_file.name] + command,
            env=merged_env,
            capture_output=True,
            text=True,
        )
        rss_file.seek(0)
        rss_text = rss_file.read().strip().splitlines()
        rss_kb = int(rss_text[-1]) if rss_text else 0
    return proc.returncode, proc.stdout, proc.stderr, rss_kb


def engine_commands(quench_bin):
    return {
        "lua5.4": (["lua5.4"], {}),
        "luajit": (["luajit", "-joff"], {}),
        "quench-lua": ([quench_bin, "--no-jit"], {}),
    }


def verify_oracle(workloads, engines):
    outputs = {}
    for w in workloads:
        path = os.path.join(BENCH_DIR, w)
        cmd, env = engines["lua5.4"]
        code, out, err, _ = run_timed(cmd + [path], env)
        if code != 0:
            raise RuntimeError(f"lua5.4 failed on {w} with exit {code}: {err}")
        outputs[w] = out
        for name, (ecmd, eenv) in engines.items():
            if name == "lua5.4":
                continue
            ecode, eout, eerr, _ = run_timed(ecmd + [path], eenv)
            if ecode != 0 or eout != out:
                raise RuntimeError(
                    f"Oracle mismatch for {name} on {w}: exit={ecode} err={eerr!r}\n"
                    f"expected:\n{out!r}\ngot:\n{eout!r}"
                )
    return outputs


def measure_workloads(workloads, selected_engines, runs, warmup):
    results = {w: {e: {"ms": [], "rss": []} for e in selected_engines} for w in workloads}
    engine_names = list(selected_engines.keys())
    for _ in range(warmup):
        for w in workloads:
            path = os.path.join(BENCH_DIR, w)
            for name in engine_names:
                cmd, env = selected_engines[name]
                run_timed(cmd + [path], env)
    for r in range(runs):
        order = engine_names[r % len(engine_names):] + engine_names[:r % len(engine_names)]
        for w in workloads:
            path = os.path.join(BENCH_DIR, w)
            for name in order:
                cmd, env = selected_engines[name]
                code, _, err, ms = run_timed(cmd + [path], env)
                if code != 0:
                    raise RuntimeError(f"{name} failed on {w} with exit {code}: {err}")
                results[w][name]["ms"].append(ms)
                if r < min(runs, 3):
                    rcode, _, rerr, rss_kb = run_rss_kb(cmd + [path], env)
                    if rcode != 0:
                        raise RuntimeError(f"{name} rss run failed on {w} with exit {rcode}: {rerr}")
                    results[w][name]["rss"].append(rss_kb)
    summary = {}
    for w in workloads:
        summary[w] = {}
        for name in engine_names:
            summary[w][name] = {
                "ms": statistics.median(results[w][name]["ms"]),
                "rss_kb": statistics.median(results[w][name]["rss"]),
            }
    return summary


def print_report(summary, workloads, rivals):
    cols = ["quench-lua"] if "quench-lua" in summary[workloads[0]] else []
    cols += rivals
    print("\n| workload | metric | " + " | ".join(cols) + " |")
    print("|---|---|" + "|".join("---:" for _ in cols) + "|")
    for w in workloads:
        ms_vals = [f"{summary[w][c]['ms']:.2f}" for c in cols]
        rss_vals = [f"{summary[w][c]['rss_kb']:.0f}" for c in cols]
        print(f"| {w} | time (ms) | " + " | ".join(ms_vals) + " |")
        print(f"| {w} | rss (KiB) | " + " | ".join(rss_vals) + " |")

    if "quench-lua" in summary[workloads[0]]:
        compute = [w for w in workloads if w != "empty.lua"]
        print("\n## Ratios vs Target (no-jit)")
        for rival in rivals:
            startup_ratio = summary["empty.lua"]["quench-lua"]["ms"] / summary["empty.lua"][rival]["ms"]
            rss_ratios = [
                summary[w]["quench-lua"]["rss_kb"] / summary[w][rival]["rss_kb"]
                for w in workloads
            ]
            peak_w = max(workloads, key=lambda w: summary[w][rival]["rss_kb"])
            max_rss_ratio = summary[peak_w]["quench-lua"]["rss_kb"] / summary[peak_w][rival]["rss_kb"]
            geomean_rss_ratio = math.exp(sum(math.log(r) for r in rss_ratios) / len(rss_ratios))
            speedups = [
                summary[w][rival]["ms"] / summary[w]["quench-lua"]["ms"]
                for w in compute
            ]
            geomean_speedup = math.exp(sum(math.log(s) for s in speedups) / len(speedups))
            print(
                f"vs {rival}: startup={startup_ratio:.3f}x (target<=1.0x), "
                f"rss_geo={geomean_rss_ratio:.3f}x rss_peak={max_rss_ratio:.3f}x (target<=0.5x), "
                f"perf_geomean={geomean_speedup:.3f}x (target>=1.5x)"
            )


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--quench-lua", default=DEFAULT_QUENCH_LUA)
    parser.add_argument("--rivals-only", action="store_true")
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--warmup", type=int, default=1)
    parser.add_argument("--workloads", default=",".join(WORKLOADS))
    parser.add_argument("--out")
    args = parser.parse_args()

    workloads = args.workloads.split(",")
    all_engines = engine_commands(args.quench_lua)
    if args.rivals_only:
        selected = {k: v for k, v in all_engines.items() if k != "quench-lua"}
    else:
        selected = all_engines

    verify_oracle(workloads, selected)
    summary = measure_workloads(workloads, selected, args.runs, args.warmup)
    rivals = [r for r in ("lua5.4", "luajit") if r in selected]
    print_report(summary, workloads, rivals)
    if args.out:
        with open(args.out, "w") as f:
            json.dump(summary, f, indent=2)


if __name__ == "__main__":
    main()
