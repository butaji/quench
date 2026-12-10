#!/usr/bin/env python3
"""npm-matrix.py [--quench BIN] [--modes default,no-jit] [--workloads a,b] [--runs N] [--out FILE]

Popular npm packages and web frameworks (tests/npm-perf/workloads) on Quench, Node and Bun,
in each engine's default mode and with its JIT off. Each cell has three metrics:

  startup  wall ms of the workload at QUENCH_BENCH_ROUNDS=1 QUENCH_BENCH_WARMUPS=0 (load the
           packages, build the app, do one operation, exit), median of RUNS after one unmeasured run
  perf     operations per second the workload reports at its default rounds (or --rounds), kept
           operating for at least --min-ms so the clock resolves the span, median of RUNS
  rss      peak resident set (ru_maxrss from wait4) of those perf runs, median

Every engine runs cold: Quench with an unusable cache home and no startup snapshot (as
tests/npm-perf/run-workload.mjs does), Bun without its transpiler cache, Node without a compile
cache (NODE_COMPILE_CACHE is never set). Quench's score against a
peer is the weighted geometric mean over workloads of
  (peer startup / quench startup)^1.0 * (quench perf / peer perf)^1.5 * (peer rss / quench rss)^0.5,
taken to the 1/3 power (the weights' sum), so 1.0 is parity and above 1.0 Quench wins.
"""
import argparse, json, math, os, statistics, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SUITE = os.path.join(ROOT, "tests", "npm-perf")
WEIGHTS = {"startup": 1.0, "perf": 1.5, "rss": 0.5}
HIGHER_IS_BETTER = {"startup": False, "perf": True, "rss": False}
WORKLOADS = [
    "lodash-collections", "semver-ranges", "minimatch-glob", "marked-render", "ajv-validate",
    "uuid-generate", "markdown-it-readme", "zod-parse", "react-ssr", "pino-json-logger",
    "express-json-http", "fastify-json-route", "koa-json-http", "hono-json-http",
]
BASE_ENV = {k: v for k, v in os.environ.items()
            if k not in ("NODE_OPTIONS", "NODE_COMPILE_CACHE", "BUN_OPTIONS", "BUN_JSC_useJIT") and not k.startswith("QUENCH_")}
BASE_ENV["NODE_ENV"] = "production"


COLD = {
    "quench": {"XDG_CACHE_HOME": "/dev/null", "QUENCH_STARTUP_SNAPSHOT": "off"},
    "bun": {"BUN_RUNTIME_TRANSPILER_CACHE_PATH": "0"},
}


NO_JIT = {
    "quench": (["--no-jit"], {}),
    "node": (["--jitless"], {}),
    "bun": ([], {"BUN_JSC_useJIT": "0"}),
}


def engines(quench, mode):
    binaries = {"quench": quench, "node": "node", "bun": "bun"}
    flags = NO_JIT if mode == "no-jit" else {}
    return {name: ([binary, *flags.get(name, ([], {}))[0]],
                   {**COLD.get(name, {}), **flags.get(name, ([], {}))[1]})
            for name, binary in binaries.items()}


def run_rusage(command, env):
    start = time.perf_counter()
    read_fd, write_fd = os.pipe()
    pid = os.fork()
    if pid == 0:
        os.chdir(SUITE)
        os.dup2(write_fd, 1)
        os.close(read_fd)
        devnull = os.open(os.devnull, os.O_WRONLY)
        os.dup2(devnull, 2)
        os.execvpe(command[0], command, {**BASE_ENV, **env})
    os.close(write_fd)
    with os.fdopen(read_fd) as pipe:
        stdout = pipe.read()
    _, status, usage = os.wait4(pid, 0)
    wall_ms = (time.perf_counter() - start) * 1000
    return os.waitstatus_to_exitcode(status), stdout, usage.ru_maxrss * 1024, wall_ms


def record(stdout, workload, label):
    lines = [line for line in stdout.splitlines() if line.startswith("{")]
    if not lines:
        raise RuntimeError(f"{label}: no benchmark record")
    measured = json.loads(lines[-1])
    if measured.get("workload") != workload:
        raise RuntimeError(f"{label}: record names {measured.get('workload')}")
    return measured


def measure(command, env, workload, runs, label, rounds):
    startup_env = {**env, "QUENCH_BENCH_ROUNDS": "1", "QUENCH_BENCH_WARMUPS": "0"}
    path = f"workloads/{workload}.cjs"
    startups, perfs, rsses, checksum = [], [], [], None
    run_rusage(command + [path], startup_env)
    for _ in range(runs):
        status, stdout, _rss, wall = run_rusage(command + [path], startup_env)
        if status != 0:
            raise RuntimeError(f"{label}: startup run exited {status}")
        record(stdout, workload, label)
        startups.append(wall)
    for _ in range(runs):
        status, stdout, rss, _wall = run_rusage(command + [path], {**env, **rounds})
        if status != 0:
            raise RuntimeError(f"{label}: perf run exited {status}")
        measured = record(stdout, workload, label)
        perfs.append(measured["operationsPerSecond"])
        rsses.append(rss)
        checksum = measured.get("checksum")
    return {"startup": statistics.median(startups), "perf": statistics.median(perfs),
            "rss": statistics.median(rsses), "checksum": checksum}


def advantage(quench, peer):
    log = 0.0
    for metric, weight in WEIGHTS.items():
        ratio = quench[metric] / peer[metric]
        log += weight * math.log(ratio if HIGHER_IS_BETTER[metric] else 1 / ratio)
    return log / sum(WEIGHTS.values())


def summarize(mode, cells):
    lines = [f"\n## {mode}\n",
             "| workload | metric | quench | node | bun |", "|---|---|---:|---:|---:|"]
    scores = {"node": [], "bun": []}
    for workload, row in cells.items():
        for metric in WEIGHTS:
            unit = {"startup": "ms", "perf": "op/s", "rss": "MB"}[metric]
            scale = 1 / 2**20 if metric == "rss" else 1
            values = [f"{row[e][metric] * scale:,.1f}" if e in row else "fail" for e in ("quench", "node", "bun")]
            lines.append(f"| {workload} | {metric} ({unit}) | " + " | ".join(values) + " |")
        for peer in scores:
            if "quench" in row and peer in row:
                scores[peer].append(advantage(row["quench"], row[peer]))
    for peer, logs in scores.items():
        if logs:
            lines.append(f"\nQuench vs {peer} ({mode}): {math.exp(sum(logs) / len(logs)):.3f}x over {len(logs)} workloads")
    return "\n".join(lines), {p: math.exp(sum(l) / len(l)) for p, l in scores.items() if l}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--quench", default=os.path.join(ROOT, "target", "experiment", "quench"))
    parser.add_argument("--modes", default="default,no-jit")
    parser.add_argument("--workloads", default=",".join(WORKLOADS))
    parser.add_argument("--engines", default="quench,node,bun")
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--rounds", help="QUENCH_BENCH_ROUNDS of the perf runs, the same for every engine")
    parser.add_argument("--min-ms", default="300", help="QUENCH_BENCH_MIN_MS of the perf runs")
    parser.add_argument("--out")
    args = parser.parse_args()
    report, totals = [], {}
    for mode in args.modes.split(","):
        cells = {}
        for workload in args.workloads.split(","):
            cells[workload] = {}
            for name, (command, env) in engines(args.quench, mode).items():
                if name not in args.engines.split(","):
                    continue
                try:
                    rounds = {"QUENCH_BENCH_MIN_MS": args.min_ms}
                    if args.rounds:
                        rounds["QUENCH_BENCH_ROUNDS"] = args.rounds
                    cells[workload][name] = measure(command, env, workload, args.runs, f"{name}/{mode}/{workload}", rounds)
                except RuntimeError as error:
                    print(f"FAIL {error}", file=sys.stderr)
                print(f"{mode} {workload} {name} {cells[workload].get(name)}", file=sys.stderr, flush=True)
        text, totals[mode] = summarize(mode, cells)
        print(text, flush=True)
        report.append({"mode": mode, "cells": cells, "scores": totals[mode]})
    if args.out:
        with open(args.out, "w") as handle:
            json.dump(report, handle, indent=2)


if __name__ == "__main__":
    main()
