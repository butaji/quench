#!/usr/bin/env python3
"""AOT binaries of the AWFY Lua programs against the C++ versions of are-we-fast-yet, on startup, peak RSS and run time.

    python3 bench/aot.py [--runs N] [--seconds S] [BENCH ...]

Builds run in parallel, timed runs one at a time, alternating. Both sides do the same inner iterations and check their own
result; a wrong or missing result is a failure, not a row. Startup is a run of zero iterations. On macOS a single
workload with a native wrapper also compares executable bytes and estimates incremental execution
time from paired runs of one and two batches. Build target/quench-aot with qx build-dev aot lua first.
"""
import argparse, concurrent.futures as cf, hashlib, json, pathlib, platform, re, shutil, statistics, subprocess, sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
OUT = ROOT / "target/aot"
AWFY = ROOT / "target/awfy"
CXX = {"cd": "CD", "deltablue": "DeltaBlue", "json": "Json", "nbody": "NBody"}


def sh(cmd, **kw):
    kw.setdefault("timeout", 55)
    r = subprocess.run([str(c) for c in cmd], capture_output=True, text=True, **kw)
    if r.returncode:
        raise RuntimeError(f"{' '.join(map(str, cmd))}: exit {r.returncode}\n{(r.stdout + r.stderr)[-600:]}")
    return r.stdout


def build_c():
    c = OUT / "c-src"
    shutil.copytree(ROOT / "bench/are-we-fast-yet/benchmarks/C++/src", c, dirs_exist_ok=True)
    run = (c / "run.h").read_text()  # its report divides by the iterations; a startup run has none
    (c / "run.h").write_text(run.replace("  void report_benchmark() {\n", "  void report_benchmark() {\n    if (num_iterations == 0) { return; }\n", 1))
    sh(["clang++", "-O3", "-march=native", "-flto", "-std=c++17", "-I.", *sorted(c.glob("*.cpp")), *sorted(c.glob("memory/*.cpp")), "-o", OUT / "c-awfy"], cwd=c)
    build_launcher()


def build_launcher():
    if sys.platform == "darwin":
        sh(["clang", "-O2", ROOT / "bench/aot-run.c", "-o", OUT / "run"])
    else:
        sh(["gcc", "-O2", "-static", ROOT / "bench/aot-run.c", "-o", OUT / "run"])


def build_q(name):
    try:
        sh([ROOT / "target/quench", "aot", AWFY / f"{name}.lua", OUT / name], cwd=ROOT, timeout=55)
    except (RuntimeError, subprocess.TimeoutExpired) as e:
        return str(e).strip().splitlines()[-1][:110]


def measure(cmd):
    """(wall us, peak KB) of one run."""
    sample = measure_one(cmd)
    return sample["wall_us"], sample["peak_rss_kib"]


def measure_one(cmd):
    """One fresh child: wall us and peak RSS KiB, plus raw child CPU and wait status."""
    line = sh([OUT / "run", 1, *cmd], timeout=55).strip()
    m = re.fullmatch(r"min +([0-9]+) us  med +([0-9]+) us  cpu +([0-9]+) us  rss +([0-9]+) KB  st ([0-9]+)", line)
    if not m or m[5] != "0":
        raise RuntimeError(f"{cmd}: launcher result: {line}")
    return {"wall_us": int(m[1]), "cpu_us": int(m[3]), "peak_rss_kib": int(m[4]), "wait_status": int(m[5])}


NATIVE_FLAGS = ["-O3", "-flto", "-march=native", "-std=c++17", "-Wl,-S", "-Wl,-x"]


def paired_samples(apps, runs, batch, *args, startup=False):
    """Alternate both executables and batch counts to balance time drift."""
    raw = {key: [] for key in apps}
    for i in range(runs):
        order = (2 * batch, batch) if i % 2 else (batch, 2 * batch)
        if startup:
            order = (0, *order)
        for key in (reversed(apps) if i % 2 else apps):
            raw[key].append({n: measure_one([apps[key], n, *args]) for n in order})
    return raw


def compare_native(name, runs):
    sh([ROOT / "bench/awfy/bundle", name], cwd=ROOT)
    source = AWFY / f"{name}.lua"
    programs = (ROOT / "bench/awfy/programs.txt").read_text().splitlines()
    _, title, inner, *_ = next(row.split() for row in programs if row.startswith(name + " "))
    OUT.mkdir(parents=True, exist_ok=True)
    apps = {"Quench": OUT / name, "Clang": OUT / f"c-{name}"}
    flags = NATIVE_FLAGS
    sh(["clang++", *flags, ROOT / f"bench/awfy/{name}.cpp", "-o", apps["Clang"]])
    sh([ROOT / "target/quench-aot", "aot", source, apps["Quench"]], cwd=ROOT)
    build_launcher()
    for app in apps.values():
        for n in range(3):
            if sh([app, n, inner]) != f"{title} ok {n}\n":
                raise RuntimeError(f"{app} failed validation for {n} batches")
        # Size is comparable only for standalone binaries with system dependencies.
        for entry in sh(["otool", "-L", app]).splitlines()[1:]:
            if not entry.strip().startswith(("/usr/lib/", "/System/Library/")):
                raise RuntimeError(f"unaccounted dependency in {app}: {entry}")

    raw = paired_samples(apps, runs, 1, inner, startup=True)
    median = statistics.median
    metrics = {}
    for key, samples in raw.items():
        metrics[key] = {
            "binary bytes": apps[key].stat().st_size,
            "startup us": median(r[0]["wall_us"] for r in samples),
            "peak RSS KiB": median(r[1]["peak_rss_kib"] for r in samples),
            "batch us": median(r[2]["wall_us"] - r[1]["wall_us"] for r in samples),
        }
        if min(metrics[key].values()) <= 0:
            raise RuntimeError(f"{key} measurements inconclusive, repeat with more samples")

    ratios = {}
    print(f"{title} ({runs} alternating samples, {inner} inner iterations)")
    print(f"{'metric':<16}{'Quench':>12}{'Clang':>12}{'Q/Clang':>10}  win")
    for metric, q in metrics["Quench"].items():
        c = metrics["Clang"][metric]
        ratios[metric] = q / c
        print(f"{metric:<16}{q:>12g}{c:>12g}{q/c:>10.3f}  {'WIN' if q < c else '-'}")
    report = dict(bench=name, host=platform.platform(), inner=int(inner), samples=runs,
                  clang=sh(["clang++", "--version"]).splitlines()[0], flags=flags,
                  sha256={k: hashlib.sha256(p.read_bytes()).hexdigest() for k, p in apps.items()},
                  metrics=metrics, ratios=ratios, raw=raw)
    path = OUT / f"{name}-measurements.json"
    path.write_text(json.dumps(report, indent=2) + "\n")
    print(path.relative_to(ROOT))
    return int(any(r >= 1 for r in ratios.values()))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--runs", type=int, default=7)
    p.add_argument("--seconds", type=float, default=4, help="the most seconds one bench's timed runs take")
    p.add_argument("names", nargs="*")
    a = p.parse_args()
    if a.runs < 1:
        p.error("--runs must be positive")
    if (sys.platform == "darwin" and len(a.names) == 1 and a.names[0].isalnum()
            and (ROOT / f"bench/awfy/{a.names[0]}.cpp").is_file()):
        try:
            return compare_native(a.names[0], a.runs)
        except (RuntimeError, subprocess.TimeoutExpired) as e:
            print(f"{a.names[0]} failed: {str(e).strip().splitlines()[-1]}", file=sys.stderr)
            return 1
    sh([ROOT / "bench/awfy/bundle"])
    names = a.names or sorted(f.stem for f in AWFY.glob("*.lua"))
    OUT.mkdir(parents=True, exist_ok=True)
    with cf.ThreadPoolExecutor(3) as ex:
        c, qs = ex.submit(build_c), {n: ex.submit(build_q, n) for n in names}
        c.result()
        failed = {n: f.result() for n, f in qs.items()}
    print(f"{'bench':<11}{'start us':>10}{'C++':>8}{'peak KB':>10}{'C++':>8}{'run ms':>10}{'C++':>9}{'speed':>8}  wins")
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
        wins = [w for w, (x, y) in {"startup": s, "memory": m, "speed": t}.items() if x < y]
        won += len(wins) == 3
        print(f"{n:<11}{s[0]:>10.0f}{s[1]:>8.0f}{m[0]:>10.0f}{m[1]:>8.0f}{t[0]:>10.1f}{t[1]:>9.1f}{t[1] / t[0]:>7.2f}x  {' '.join(wins) or '-'}", flush=True)
    print(f"{won} of {len(names)} benches win on all three")
    return won != len(names)


if __name__ == "__main__":
    sys.exit(main())
