#!/usr/bin/env python3
import argparse
import os
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent.parent
BENCHMARKS = [
    ("empty", True),
    ("hello", True),
    ("nbody", False),
    ("spectralnorm", False),
    ("fannkuch", False),
    ("binarytrees", False),
    ("mandelbrot", False),
    ("sieve", False),
    ("fib", False),
    ("richards", False),
    ("scimark_sor", False),
    ("table_hash", False),
]


def run_once(cmd, extra_env=None):
    env = None
    if extra_env:
        env = dict(os.environ)
        env.update(extra_env)
    t0 = time.perf_counter_ns()
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env)
    _, status, rusage = os.wait4(proc.pid, 0)
    t1 = time.perf_counter_ns()
    out = proc.stdout.read().decode("utf-8", errors="replace")
    err = proc.stderr.read().decode("utf-8", errors="replace")
    proc.stdout.close()
    proc.stderr.close()
    code = os.waitstatus_to_exitcode(status)
    proc.returncode = code
    if code != 0:
        raise RuntimeError(f"{' '.join(cmd)} exited {code}:\n{err}")
    rss_kib = rusage.ru_maxrss / 1024.0 if sys.platform == "darwin" else float(rusage.ru_maxrss)
    ms = (t1 - t0) / 1e6
    return ms, rss_kib, out


def measure(cmd, is_startup, extra_env=None):
    runs = 15 if is_startup else 5
    # 1 warmup run
    _, _, expected_out = run_once(cmd, extra_env)
    times = []
    rss_list = []
    for _ in range(runs):
        ms, rss_kib, out = run_once(cmd, extra_env)
        if out != expected_out:
            raise RuntimeError(f"Non-deterministic stdout for {' '.join(cmd)}")
        times.append(ms)
        rss_list.append(rss_kib)
    return statistics.median(times), statistics.median(rss_list), expected_out


def format_table(suite, runners, results):
    headers = ["Benchmark"]
    for name in runners:
        headers.append(f"{name} (ms)")
        headers.append(f"{name} (RSS KiB)")
    lines = ["| " + " | ".join(headers) + " |", "| " + " | ".join(["---"] + ["---:"] * (len(headers) - 1)) + " |"]
    for bench, _ in BENCHMARKS:
        row = [bench]
        for name in runners:
            entry = results.get((bench, name))
            if entry is None:
                row.extend(["ERR", "ERR"])
            else:
                ms, rss = entry
                row.append(f"{ms:.2f}")
                row.append(f"{rss:.0f}")
        lines.append("| " + " | ".join(row) + " |")
    return f"### {suite.upper()} Baseline\n\n" + "\n".join(lines)


def run_lua_suite(quench_bin, quench_lua_bin):
    runners = {
        "lua-5.5": lambda path: ["lua", str(path)],
        "luajit-nojit": lambda path: ["luajit", "-joff", str(path)],
        "luau": lambda path: ["luau", str(path)],
    }
    lowered_dir = None
    if quench_bin.exists() and quench_lua_bin.exists():
        lowered_dir = tempfile.TemporaryDirectory(prefix="quench_lua_bench_")
        lowered_map = {}
        for bench, _ in BENCHMARKS:
            lua_path = ROOT / f"{bench}.lua"
            js_path = Path(lowered_dir.name) / f"{bench}.js"
            try:
                subprocess.run([str(quench_lua_bin), str(lua_path), str(js_path)], check=True, capture_output=True, text=True)
                lowered_map[bench] = js_path
            except subprocess.CalledProcessError:
                lowered_map[bench] = None

        def q_cmd(path):
            js_path = lowered_map.get(path.stem)
            if js_path is None:
                return None
            return [str(quench_bin), "--no-jit", str(js_path)]

        runners["quench-lua(pre)"] = q_cmd

    results = {}
    for bench, is_startup in BENCHMARKS:
        path = ROOT / f"{bench}.lua"
        ref_out = None
        for name, make_cmd in runners.items():
            cmd = make_cmd(path)
            if cmd is None:
                continue
            try:
                ms, rss, out = measure(cmd, is_startup)
                if ref_out is None:
                    ref_out = out
                elif out != ref_out:
                    print(f"[WARN] stdout mismatch on {bench} for {name}:\nexpected={ref_out!r}\ngot={out!r}", file=sys.stderr)
                results[(bench, name)] = (ms, rss)
            except Exception as exc:
                print(f"[ERR] {bench} on {name}: {exc}", file=sys.stderr)
    if lowered_dir is not None:
        lowered_dir.cleanup()
    print(format_table("lua", list(runners.keys()), results))


def run_js_suite(quench_bin):
    runners = {
        "node-nojit": (lambda path: ["node", "--jitless", str(path)], None),
        "bun-nojit": (lambda path: ["bun", str(path)], {"BUN_JSC_useJIT": "0"}),
        "qjs": (lambda path: ["qjs", str(path)], None),
    }
    if quench_bin.exists():
        runners["quench-nojit"] = (lambda path: [str(quench_bin), "--no-jit", str(path)], None)

    results = {}
    for bench, is_startup in BENCHMARKS:
        path = ROOT / "js" / f"{bench}.js"
        ref_out = None
        for name, (make_cmd, extra_env) in runners.items():
            cmd = make_cmd(path)
            try:
                ms, rss, out = measure(cmd, is_startup, extra_env)
                if ref_out is None:
                    ref_out = out
                elif out != ref_out:
                    print(f"[WARN] stdout mismatch on {bench}.js for {name}:\nexpected={ref_out!r}\ngot={out!r}", file=sys.stderr)
                results[(bench, name)] = (ms, rss)
            except Exception as exc:
                print(f"[ERR] {bench}.js on {name}: {exc}", file=sys.stderr)
    print(format_table("js", list(runners.keys()), results))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--suite", choices=["lua", "js", "all"], default="all")
    ap.add_argument("--quench", default=str(REPO / "target/experiment/quench"))
    ap.add_argument("--quench-lua", default=str(REPO / "target/experiment/quench-lua"))
    args = ap.parse_args()
    quench_bin = Path(args.quench)
    quench_lua_bin = Path(args.quench_lua)
    if args.suite in ("lua", "all"):
        run_lua_suite(quench_bin, quench_lua_bin)
    if args.suite in ("js", "all"):
        run_js_suite(quench_bin)


if __name__ == "__main__":
    main()
