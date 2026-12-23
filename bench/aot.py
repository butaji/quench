#!/usr/bin/env python3
"""AOT binaries of the AWFY Lua programs against the C++ versions of are-we-fast-yet, on startup, peak RSS, run time and binary size.

    python3 bench/aot.py [--runs N] [--seconds S] [BENCH ...]

Builds run in parallel, timed runs one at a time, alternating. Both sides do the same inner iterations and check their own
result; a wrong or missing result is a failure, not a row. Startup is a run of zero iterations. A static launcher starts
every process, because a child's peak RSS counts the image it was forked from. Size is the whole file, both sides stripped; the C++ file holds
every benchmark, so its size for one is at most this.
"""
import argparse, concurrent.futures as cf, pathlib, re, shutil, statistics, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "target/aot"
AWFY = ROOT / "target/awfy"
CXX = {"cd": "CD", "deltablue": "DeltaBlue", "json": "Json", "nbody": "NBody"}


def sh(cmd, **kw):
    r = subprocess.run([str(c) for c in cmd], capture_output=True, text=True, **kw)
    if r.returncode:
        raise RuntimeError(f"{' '.join(map(str, cmd))}: exit {r.returncode}\n{(r.stdout + r.stderr)[-600:]}")
    return r.stdout


def build_c():
    c = OUT / "c-src"
    shutil.copytree(ROOT / "bench/are-we-fast-yet/benchmarks/C++/src", c, dirs_exist_ok=True)
    run = (c / "run.h").read_text()  # its report divides by the iterations; a startup run has none
    (c / "run.h").write_text(run.replace("  void report_benchmark() {\n", "  void report_benchmark() {\n    if (num_iterations == 0) { return; }\n", 1))
    sh(["clang++", "-O3", "-march=native", "-flto", "-std=c++17", "-I.", *sorted(c.glob("*.cpp")), *sorted(c.glob("memory/*.cpp")), "-o", OUT / "c-awfy", "-s"], cwd=c)
    sh(["gcc", "-O2", "-static", ROOT / "bench/aot-run.c", "-o", OUT / "run"])


def build_q(name):
    try:
        sh([ROOT / "target/quench", "aot", AWFY / f"{name}.lua", OUT / name], cwd=ROOT, timeout=300)
    except (RuntimeError, subprocess.TimeoutExpired) as e:
        return str(e).strip().splitlines()[-1][:110]


def measure(cmd):
    """(wall us, peak KB) of one run."""
    m = re.match(r"min +(\d+) us .* rss +(\d+) KB  st (\d+)", sh([OUT / "run", 1, *cmd]))
    if m[3] != "0":
        raise RuntimeError(f"{cmd}: status {m[3]}")
    return int(m[1]), int(m[2])


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--runs", type=int, default=7)
    p.add_argument("--seconds", type=float, default=4, help="the most seconds one bench's timed runs take")
    p.add_argument("names", nargs="*")
    a = p.parse_args()
    sh([ROOT / "bench/awfy/bundle"])
    names = a.names or sorted(f.stem for f in AWFY.glob("*.lua"))
    OUT.mkdir(parents=True, exist_ok=True)
    with cf.ThreadPoolExecutor(3) as ex:
        c, qs = ex.submit(build_c), {n: ex.submit(build_q, n) for n in names}
        c.result()
        failed = {n: f.result() for n, f in qs.items()}
    print(f"{'bench':<11}{'start us':>10}{'C++':>8}{'peak KB':>10}{'C++':>8}{'run ms':>10}{'C++':>9}{'speed':>8}{'size KB':>9}{'C++':>7}  wins")
    won = 0
    for n in names:
        if failed[n]:
            print(f"{n:<11}build failed: {failed[n]}")
            continue
        src = (AWFY / f"{n}.lua").read_text()
        inner = re.search(r"arg\[2\]\) or (\d+)", src)[1]
        q = [OUT / n]
        cpp = [OUT / "c-awfy", CXX.get(n, n.capitalize())]
        scale = (AWFY / f"{n}.args")
        inner = scale.read_text().split()[1] if scale.exists() and len(scale.read_text().split()) > 1 else inner
        try:
            start = [[measure(cmd + z)[0] for cmd, z in ((q, ["0", "1"]), (cpp, ["0", "1"]))] for _ in range(15)]
            first = [measure(cmd + ["1", inner]) for cmd in (q, cpp)]
            runs = max(3, min(a.runs, int(a.seconds * 1e6 / sum(f[0] for f in first))))
            pairs = [first] + [[measure(cmd + ["1", inner]) for cmd in (q, cpp)] for _ in range(runs - 1)]
        except RuntimeError as e:
            print(f"{n:<11}failed: {str(e).splitlines()[-1][:120]}")
            continue
        s = [statistics.median(x[i] for x in start) for i in (0, 1)]
        t = [statistics.median(x[i][0] for x in pairs) / 1e3 for i in (0, 1)]
        m = [statistics.median(x[i][1] for x in pairs) for i in (0, 1)]
        z = [cmd[0].stat().st_size / 1024 for cmd in (q, cpp)]
        wins = [w for w, (x, y) in {"startup": s, "memory": m, "speed": t, "size": z}.items() if x < y]
        won += len(wins) == 4
        print(f"{n:<11}{s[0]:>10.0f}{s[1]:>8.0f}{m[0]:>10.0f}{m[1]:>8.0f}{t[0]:>10.1f}{t[1]:>9.1f}{t[1] / t[0]:>7.2f}x{z[0]:>9.0f}{z[1]:>7.0f}  {' '.join(wins) or '-'}", flush=True)
    print(f"{won} of {len(names)} benches win on all four")
    return won != len(names)


if __name__ == "__main__":
    sys.exit(main())
