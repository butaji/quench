#!/usr/bin/env python3
"""Frameworks on Quench against Node and Bun: python3 bench/frameworks/run.py [APP...]

Install the packages once: bun install --frozen-lockfile, in this folder.
Each app is one bundle, the same bytes for every runtime (see build.mjs). Per app:
  startup  least ms from process start to its line "ready" (all scenarios answered right once), 5 runs in turn
  memory   least peak RSS in MB of those runs
  speed    us per request or render for each scenario, the best of 3 runs of 0.4 s each
The targets are the table in bench/jetstream-goal.md; an app is a file in apps/.
"""
import glob, os, re, subprocess, sys, time
HERE = os.path.dirname(os.path.abspath(__file__)); ROOT = os.path.dirname(os.path.dirname(HERE))
START, PEAK, SPEED = ((sign, float(n)) for sign, n in re.findall(r"^\|[^|]*\| ([<>]) ([\d.]+) ×", open(ROOT + "/bench/jetstream-goal.md").read(), re.M))
RUNTIMES = {"quench": os.environ.get("QUENCH", ROOT + "/target/quench"), "node": "node", "bun": "bun"}
MS = 400

def run(exe, app, ms):
    t = time.perf_counter(); p = subprocess.Popen([exe, f"{HERE}/out/{app}-{ms}.js"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, cwd=ROOT)
    ready, said = None, []
    for line in p.stdout:
        said.append(line.decode(errors="replace").strip())
        if said[-1] == "ready": ready = (time.perf_counter() - t) * 1e3
    _, status, used = os.wait4(p.pid, 0)
    speeds = {m[1]: float(m[2]) for m in (re.fullmatch(r"(\w+) ([\d.]+)", l) for l in said) if m}
    if status or ready is None: print("  %s %s: %s" % (os.path.basename(exe), app, " / ".join(said)[-200:]))
    else: return {"start ms": ready, "peak MB": used.ru_maxrss / 1024, **{k + " us": v for k, v in speeds.items()}}

def row(what, got, target):
    sign, limit = target; q, peers = got["quench"], [v for k, v in got.items() if k != "quench" and v]
    ratio = None if not q or not peers else min(peers) / q if sign == ">" else q / min(peers)
    win = ratio is not None and (ratio > limit if sign == ">" else ratio < limit)
    say = lambda v: "fail" if v is None else "%.1f" % v if v < 1000 else "%.0f" % v
    print("%-16s %9s %9s %9s   %6s  %s %.2f  %s" % (what, *map(say, got.values()), "-" if ratio is None else "%.3f" % ratio, sign, limit, "WIN" if win else "no"), flush=True)
    return win

def main():
    files = {os.path.splitext(os.path.basename(f))[0]: os.path.relpath(f, HERE) for f in sorted(glob.glob(HERE + "/apps/*"))}
    apps = sys.argv[1:] or list(files); wins = []
    for ms in (0, MS): subprocess.run(["node", "build.mjs", str(ms), *(files[a] for a in apps)], cwd=HERE, check=True)
    print("%-16s %9s %9s %9s   %6s  target" % ("", *RUNTIMES, "ratio"))
    for a in apps:
        runs = {ms: {k: [] for k in RUNTIMES} for ms in (0, MS)}
        for ms, times in ((0, 5), (MS, 3)):
            for _ in range(times):
                for k, exe in RUNTIMES.items(): runs[ms][k].append(run(exe, a, ms))
        for ms, wanted in ((0, lambda m: not m.endswith(" us")), (MS, lambda m: m.endswith(" us"))):
            for m in dict.fromkeys(m for v in runs[ms].values() for r in v if r for m in r if wanted(m)):
                got = {k: min(r[m] for r in v) if all(v) else None for k, v in runs[ms].items()}
                wins.append(row(f"{a} {m}", got, {"start ms": START, "peak MB": PEAK}.get(m, SPEED)))
    print("wins %d of %d" % (sum(wins), len(wins))); sys.exit(0 if all(wins) else 1)
main()
