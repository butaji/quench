#!/usr/bin/env python3
"""awfy-lua-prims.py [--quench BIN] [--lua BIN] [--luajit BIN] [--runs 3] [--startup-runs 5]
                    [--only NAME,...] [--out DIR] [--map FILE]

Measures each primitive in quench-bench/lua/primitives/awfy-map.json (one row per primitive name, shared by every
bench that lists it) on five engines: lua5.4, luajit -joff, luajit (JIT), quench default and quench --no-jit.
Each run's wall time and peak RSS come from the same peak-RSS launcher as tools/lua-board.py (tools/lib/proc.py); the
reported time and RSS are medians over --runs. Startup is an empty script: median wall over --startup-runs plain runs,
and one peak run for RSS; quench startup uses a fresh cache directory and QUENCH_STARTUP_SNAPSHOT=off.
Every engine's stdout must match the reference (the fixture's .expected when present, else lua5.4's output).

Writes DIR/results.json (raw numbers) and DIR/ranking.txt (primitives sorted by quench no-jit time over the best
of lua5.4 and luajit -joff, worst first).
"""
import argparse, datetime, json, os, statistics, subprocess, sys, tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, os.path.join(ROOT, "tools", "lib"))
from board import CLEAN_ENV  # noqa: E402
from proc import launcher, run  # noqa: E402

PRIM_DIR = os.path.join(ROOT, "quench-bench", "lua", "primitives")
DEFAULT_OUT = "/mnt/project-files/research/awfy-lua-prims"
LUA_LABEL, JOFF, JIT, QDEF, QNOJIT = "lua5.4", "luajit -joff", "luajit (JIT)", "quench default", "quench no-jit"
ENGINE_ORDER = [LUA_LABEL, JOFF, JIT, QDEF, QNOJIT]
PEERS = [LUA_LABEL, JOFF, JIT]


def median(values):
    return statistics.median(values) if values else None


def cold_env(work):
    """The clean environment with a new, empty cache and no startup snapshot, as tools/lua-board.py's cold run."""
    return dict(CLEAN_ENV, XDG_CACHE_HOME=tempfile.mkdtemp(dir=work), QUENCH_STARTUP_SNAPSHOT="off")


def timed(argv, env, runs):
    """Median wall ms and peak RSS MB over `runs` peak runs; every run must print the same stdout."""
    walls, sizes, outs = [], [], []
    for _ in range(runs):
        done = run(argv, env=env, peak=True)
        if done.status != 0:
            return {"ok": False, "fail": f"exit {done.status}: {done.err.strip()[-160:]}"}
        walls.append(done.seconds * 1000.0)
        sizes.append(done.peak / 1024.0)
        outs.append(done.out)
    if len(set(outs)) != 1:
        return {"ok": False, "fail": "output changed between runs", "out": outs[0]}
    return {"ok": True, "ms": median(walls), "mb": median(sizes), "out": outs[0], "ms_runs": walls}


def startup(argv, env_for, runs):
    """Median wall ms of `runs` plain runs of an empty script, then one peak run for RSS."""
    walls = []
    for _ in range(runs):
        done = run(argv, env=env_for(), peak=False)
        if done.status != 0:
            return {"ok": False, "fail": f"exit {done.status}"}
        walls.append(done.seconds * 1000.0)
    peak = run(argv, env=env_for(), peak=True)
    return {"ok": True, "ms": median(walls), "mb": peak.peak / 1024.0, "ms_runs": walls}


def engines_for(quench, lua, luajit):
    """argv builder per engine: (script, extra arguments) -> argv."""
    return {
        LUA_LABEL: lambda script, extra: [lua, script, *extra],
        JOFF: lambda script, extra: [luajit, "-joff", script, *extra],
        JIT: lambda script, extra: [luajit, script, *extra],
        QDEF: lambda script, extra: [quench, script, *extra],
        QNOJIT: lambda script, extra: [quench, "--no-jit", script, *extra],
    }


def expected_for(fixture_path, args):
    """The fixture's .expected when it has one and no arguments change the run; else None."""
    base = os.path.splitext(fixture_path)[0] + ".expected"
    if args or not os.path.isfile(base):
        return None
    with open(base) as f:
        return f.read()


def load_primitives(map_path, only):
    with open(map_path) as f:
        mapping = json.load(f)
    rows = {}
    for bench, entries in mapping.items():
        for entry in entries:
            name = entry["primitive"]
            row = rows.setdefault(name, {"primitive": name, "fixture": entry["fixture"],
                                         "args": entry.get("args", []), "benches": [], "why": {}})
            if (row["fixture"], row["args"]) != (entry["fixture"], entry.get("args", [])):
                raise SystemExit(f"primitive {name} maps to two different fixtures or arguments")
            row["benches"].append(bench)
            row["why"][bench] = entry["why"]
    names = sorted(rows)
    if only:
        unknown = set(only) - set(rows)
        if unknown:
            raise SystemExit("unknown primitives: " + ", ".join(sorted(unknown)))
        names = [n for n in names if n in only]
    return [rows[n] for n in names]


def measure_primitive(row, engines, runs):
    script = os.path.join(PRIM_DIR, row["fixture"])
    if not os.path.isfile(script):
        raise SystemExit(f"missing fixture {script}")
    expected = expected_for(script, row["args"])
    result = {}
    for label in ENGINE_ORDER:
        argv = engines[label](script, [str(x) for x in row["args"]])
        result[label] = timed(argv, CLEAN_ENV, runs)
    reference = expected
    if reference is None and result[LUA_LABEL]["ok"]:
        reference = result[LUA_LABEL]["out"]
    for label in ENGINE_ORDER:
        r = result[label]
        if r["ok"] and reference is not None and r["out"] != reference:
            r.update(ok=False, fail="output differs from reference")
    return result


def ratio(a, b):
    return None if a is None or b is None or b == 0 else a / b


def score_row(res):
    """Quench no-jit over the best interpreter peer, plus the default tier over the best of all three peers."""
    q = res[QNOJIT]
    interp = [res[p] for p in (LUA_LABEL, JOFF) if res[p]["ok"]]
    all_peers = [res[p] for p in PEERS if res[p]["ok"]]
    best_interp = min((p["ms"] for p in interp), default=None)
    best_all = min((p["ms"] for p in all_peers), default=None)
    return {
        "ratio_interp": ratio(q["ms"], best_interp) if q["ok"] else None,
        "ratio_lua": ratio(q["ms"], res[LUA_LABEL]["ms"]) if q["ok"] and res[LUA_LABEL]["ok"] else None,
        "ratio_joff": ratio(q["ms"], res[JOFF]["ms"]) if q["ok"] and res[JOFF]["ok"] else None,
        "ratio_default": ratio(res[QDEF]["ms"], best_all) if res[QDEF]["ok"] else None,
        "ratio_default_jit": ratio(res[QDEF]["ms"], res[JIT]["ms"]) if res[QDEF]["ok"] and res[JIT]["ok"] else None,
        "rss_ratio_interp": ratio(q["mb"], min((p["mb"] for p in interp), default=None)) if q["ok"] else None,
    }


def fmt(x, width=8):
    return f"{x:{width}.1f}" if isinstance(x, float) else f"{str(x):>{width}}"


def ranking_lines(rows, scores, results):
    head = ["rank", "primitive", "ratio vs best interp", "ratio vs lua5.4", "ratio vs luajit -joff",
            "quench no-jit ms", "lua5.4 ms", "luajit -joff ms", "luajit JIT ms", "quench default ms",
            "default / best peer", "benches"]
    lines = ["Quench no-jit time / best of (lua5.4, luajit -joff), worst first. Median of wall ms and peak RSS.",
             "Benches: AWFY Lua benches whose hot loop contains the primitive.", ""]
    lines.append(" | ".join(head))
    ordered = sorted(rows, key=lambda r: (scores[r["primitive"]]["ratio_interp"] is None,
                                          -(scores[r["primitive"]]["ratio_interp"] or 0)))
    for i, row in enumerate(ordered, 1):
        name = row["primitive"]
        res, sc = results[name], scores[name]
        def cell(v):
            return "FAIL" if v is None else f"{v:.2f}x"
        def ms(label):
            return f"{res[label]['ms']:.1f}" if res[label]["ok"] else "FAIL"
        lines.append(" | ".join([
            str(i), name, cell(sc["ratio_interp"]), cell(sc["ratio_lua"]), cell(sc["ratio_joff"]),
            ms(QNOJIT), ms(LUA_LABEL), ms(JOFF), ms(JIT), ms(QDEF), cell(sc["ratio_default"]),
            ",".join(row["benches"]),
        ]))
    return lines


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--quench", default="/home/user/quench/target/experiment/quench-lua")
    ap.add_argument("--lua", default="/home/user/peers/lua5.4")
    ap.add_argument("--luajit", default="/home/user/peers/luajit")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--startup-runs", type=int, default=5)
    ap.add_argument("--only", default="", help="comma-separated primitive names")
    ap.add_argument("--out", default=DEFAULT_OUT)
    ap.add_argument("--map", default=os.path.join(PRIM_DIR, "awfy-map.json"))
    a = ap.parse_args()
    quench = os.path.abspath(a.quench)
    work = tempfile.mkdtemp(prefix="awfy-lua-prims-")
    launcher(work)
    engines_builder = engines_for(quench, a.lua, a.luajit)
    only = [n for n in a.only.split(",") if n] if a.only else None
    rows = load_primitives(a.map, only)

    empty = os.path.join(work, "empty.lua")
    open(empty, "w").close()
    startup_argv = {
        LUA_LABEL: [a.lua, empty],
        JOFF: [a.luajit, "-joff", empty],
        JIT: [a.luajit, empty],
        QDEF: [quench, empty],
        QNOJIT: [quench, "--no-jit", empty],
    }
    startup_res = {}
    for label in ENGINE_ORDER:
        env_for = (lambda: cold_env(work)) if label in (QDEF, QNOJIT) else (lambda: CLEAN_ENV)
        startup_res[label] = startup(startup_argv[label], env_for, a.startup_runs)
        print(f"startup {label}: {startup_res[label].get('ms', 0):.1f} ms", flush=True)

    results, scores = {}, {}
    for row in rows:
        res = measure_primitive(row, engines_builder, a.runs)
        results[row["primitive"]] = res
        scores[row["primitive"]] = score_row(res)
        sc = scores[row["primitive"]]
        print(f"{row['primitive']}: quench-nojit/interp {sc['ratio_interp']} lua {sc['ratio_lua']} "
              f"joff {sc['ratio_joff']}", flush=True)

    commit = subprocess.run(["git", "-C", ROOT, "rev-parse", "--short", "HEAD"], capture_output=True,
                            text=True).stdout.strip()
    versions = {LUA_LABEL: "5.4.7", JOFF: "LuaJIT 2.1 (git main)", JIT: "LuaJIT 2.1 (git main)"}
    uname = os.uname()
    meta = {
        "generated": datetime.datetime.now(datetime.timezone.utc).isoformat(timespec="seconds"),
        "checkout": commit or "unknown",
        "quench_binary": quench,
        "peers": {"lua5.4": a.lua, "luajit": a.luajit, "versions": versions},
        "runs": a.runs, "startup_runs": a.startup_runs,
        "machine": f"{uname.sysname} {uname.release} {uname.machine}, nproc {os.cpu_count()}",
    }
    os.makedirs(a.out, exist_ok=True)
    with open(os.path.join(a.out, "results.json"), "w") as f:
        json.dump({"meta": meta, "startup": startup_res,
                   "primitives": {r["primitive"]: {"fixture": r["fixture"], "args": r["args"],
                                                   "benches": r["benches"], "why": r["why"],
                                                   "engines": results[r["primitive"]],
                                                   "scores": scores[r["primitive"]]} for r in rows}},
                  f, indent=2, sort_keys=True)
        f.write("\n")
    with open(os.path.join(a.out, "ranking.txt"), "w") as f:
        f.write("\n".join(ranking_lines(rows, scores, results)) + "\n")
    print(f"written: {a.out}/results.json, {a.out}/ranking.txt")


if __name__ == "__main__":
    main()
