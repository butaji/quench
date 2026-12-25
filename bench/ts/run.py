#!/usr/bin/env python3
"""Quench against Bun and Node on the TypeScript apps: python3 run.py [--aot] [-n RUNS] [APP...]

startup      wall time of `APP --help`: start, load and compile the app, print one line
memory       peak resident memory while the app does its job, added up over every process it starts
performance  wall time of the whole job, from exec to exit
Each cell is the median over RUNS; the runtimes take turns, so a slow moment of the machine hits all of them.
--aot measures what `quench aot` makes of each app, compiled before the clock starts, in place of quench.
Goal, against the better of Bun and Node on each row: startup x0.75, memory x0.25, performance x2.0 (half the time).
"""
import atexit, glob, os, shutil, statistics, subprocess, sys, tempfile
os.chdir(os.path.dirname(os.path.abspath(__file__)))
args = sys.argv[1:]; aot = args[:1] == ["--aot"]; args = args[aot:]; runs = int(args[1]) if args[:1] == ["-n"] else 15; want = args[2:] if args[:1] == ["-n"] else args
quench = os.path.abspath(os.environ.get("QUENCH", "../../target/quench")); tmp = tempfile.mkdtemp(); launch = f"{tmp}/launch"; atexit.register(shutil.rmtree, tmp)
subprocess.run(["cc", "-O2", "-static", "-o", launch, "launch.c"], check=True)
real = lambda n: os.path.realpath(subprocess.run(["which", n], capture_output=True, text=True).stdout.strip())
bun, node = real("bun"), real("node")
apps = [a for a in sorted(glob.glob("apps/*.ts")) if not want or any(w in a for w in want)]
GOALS = dict(startup=0.75, memory=0.25, performance=0.5)

def compiled(app):
    out = f"{tmp}/app"; subprocess.run([quench, "aot", app, out], check=True); return out

def commands(app):
    src = open(app).read()
    # Node strips types only; enums and parameter properties need its transform flag, and only those apps get it.
    transform = "enum " in src or any(f"{w} readonly " in src or f"({w} " in src or f", {w} " in src for w in ("private", "public", "protected", "(readonly")) or "(readonly " in src
    return dict(quench=[compiled(app)] if aot else [quench, app], bun=[bun, app], node=[node] + (["--experimental-transform-types"] if transform else []) + [app])

def once(cmd, tag, n=1):
    out = f"{tmp}/{tag}"
    rows = subprocess.run([launch, str(n), out] + cmd, capture_output=True, text=True, check=True).stdout.split("\n")[:-1]
    return [tuple(map(int, r.split())) for r in rows], open(out).read()

table, wins = [], dict(startup=0, memory=0, performance=0, all=0)
print(f"{'app':22}|{'startup ms':^24}|{'memory MB':^24}|{'job ms':^24}| ratio to the better of the two\n" + f"{'':22}|" + f"{'quench':>8}{'bun':>8}{'node':>8}|" * 3 + " startup  memory     job")
for app in apps:
    data = open(app).readline().split("| ")[1].split(); cmds = commands(app); help_, job, outs = {k: [] for k in cmds}, {k: [] for k in cmds}, {}
    for _ in range(runs):
        for k, c in cmds.items():
            help_[k] += once(c + ["--help"], "h")[0]; r, outs[k] = once(c + data, "j"); job[k] += r
    if len(set(outs.values())) != 1 or any(r[3] for k in cmds for r in job[k] + help_[k]): print(f"{app}: outputs differ or a run failed"); table.append(None); continue
    med = lambda rows, i: statistics.median(r[i] for r in rows)
    cell = {k: dict(startup=med(help_[k], 0) / 1000, memory=med(job[k], 2) / 1024, performance=med(job[k], 0) / 1000) for k in cmds}
    ratio = {m: cell["quench"][m] / min(cell["bun"][m], cell["node"][m]) for m in GOALS}; met = {m: ratio[m] <= g for m, g in GOALS.items()}
    for m in GOALS: wins[m] += met[m]
    wins["all"] += all(met.values()); table.append(ratio)
    print(f"{os.path.basename(app)[:-3]:22}|" + "|".join("".join(f"{cell[k][m]:8.1f}" for k in cmds) for m in GOALS) + "|" + "".join(f"{ratio[m]:7.2f}{'+' if met[m] else ' '}" for m in GOALS), flush=True)
ok = [t for t in table if t]; geo = lambda m: statistics.geometric_mean(t[m] for t in ok)
print(f"\n{len(ok)} of {len(apps)} apps ran the same on all three. Goals met: " + ", ".join(f"{m} {wins[m]}" for m in wins) + f"\ngeometric mean: startup {geo('startup'):.2f}, memory {geo('memory'):.2f}, job {geo('performance'):.2f}")
