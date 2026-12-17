#!/usr/bin/env python3
"""Peer costs in machine-independent units, for comparing Quench with lua5.4 and luajit -joff.

    peer-costs.py [STEP ...]

STEP is one of startup, prims, benches, calibrate, check (default: all, in that order). Results go to
quench-bench/lua/primitives/peer-costs.json; entries already there are skipped, so an interrupted run resumes.

- startup: Ir, Dr, Dw, branches and peak RSS of an empty program, per peer.
- prims: each awfy-map.json primitive, under callgrind (cache and branch simulation) at size//20 and size//10
  (size = argv[1] of its fixture). The per-unit cost is the difference over the size difference, so startup cancels.
  Units are per unit of argv[1], not per Lua-level operation: the mapping to Quench's op counts is not made here.
  Peak RSS is from a native run at size//10.
- benches: each AWFY bench at `1 1 1` and `1 20 1` under callgrind (Ir only), with peak RSS from a native run.
- calibrate: wall time / Ir on three primitives per peer (the host's ns per Ir). Only this step reads wall time.
- check: predicted wall (Ir x ns per Ir) against the median native wall of three benches.

Decisions must not read the calibration; it only converts units to time for reports.
"""
import argparse
import json
import os
import re
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PRIMS = ROOT / "quench-bench/lua/primitives"
AWFY = ROOT / "quench-bench/lua/awfy"
OUT = PRIMS / "peer-costs.json"
PEERS = {"lua5.4": ["/home/user/peers/lua5.4"], "luajit": ["/home/user/peers/luajit", "-joff"]}
EVENTS = ("Ir", "Dr", "Dw", "Bc", "Bcm", "Bi", "Bim")
SIM_FLAGS = ["--cache-sim=yes", "--branch-sim=yes"]
BENCH_CONFIGS = ("1 1 1", "1 20 1")
CALIBRATION_PRIMS = ("field_rw", "call", "float_mul")
PREDICTION_BENCHES = (("richards", "1 20 1"), ("json", "1 20 1"), ("havlak", "1 1 1"))
RUN_TIMEOUT = 900
VERSION_TIMEOUT = 60
NS_PER_S = 10**9
NS_PER_MS = 10**6
MS_PER_S = 10**3
PCT = 100
SIZE_DIVISOR_LO = 20
SIZE_DIVISOR_HI = 10
MIN_SIZE = 2
CHECK_REPS = 5
CALIBRATION_REPS = 3
ABOUT = ("Measured by tools/peer-costs.py. primitives: callgrind per unit of argv[1], differenced over two sizes "
         "so startup cancels. benches: whole-run Ir. calibration: this host only, for reports, never for decisions.")
TMP = Path(tempfile.mkdtemp(prefix="peer-costs-"))


def load_data():
    if OUT.exists():
        return json.loads(OUT.read_text())
    return {"about": ABOUT, "peers": {p: {"argv": argv, "version": version(p)} for p, argv in PEERS.items()},
            "startup": {}, "primitives": {}, "benches": {}, "calibration": {}}


def save(data):
    OUT.write_text(json.dumps(data, indent=2, sort_keys=True) + "\n")


def version(peer):
    done = subprocess.run([*PEERS[peer], "-v"], capture_output=True, text=True, timeout=VERSION_TIMEOUT)
    return (done.stdout + done.stderr).strip().splitlines()[0]


def parse_totals(text):
    """Event totals from a callgrind output file: the `events:` names and the `totals:` row."""
    events, totals = None, None
    for line in text.splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("totals:"):
            totals = line.split()[1:]
    if events is None or totals is None:
        raise RuntimeError("callgrind output has no events/totals lines")
    row = dict(zip(events, (int(v) for v in totals)))
    return {k: row[k] for k in EVENTS if k in row}


def callgrind(peer, script, args, sim):
    """Event totals of one run under callgrind, and its exit code."""
    out = TMP / "cg.out"
    flags = SIM_FLAGS if sim else []
    cmd = ["setarch", "-R", "valgrind", "--tool=callgrind", "--dump-instr=no", *flags,
           f"--callgrind-out-file={out}", *PEERS[peer], str(script), *args]
    done = subprocess.run(cmd, capture_output=True, text=True, timeout=RUN_TIMEOUT)
    return parse_totals(out.read_text()), done.returncode


def native(peer, script, args, cwd=None):
    """One native run: wall seconds, peak RSS in KB, exit code and stdout."""
    cmd = [*PEERS[peer], str(script), *args]
    with tempfile.TemporaryFile() as stdout:
        start = time.perf_counter()
        proc = subprocess.Popen(cmd, stdout=stdout, stderr=subprocess.DEVNULL, cwd=cwd)
        _, status, usage = os.wait4(proc.pid, 0)
        wall = time.perf_counter() - start
        stdout.seek(0)
        text = stdout.read().decode(errors="replace")
    return wall, usage.ru_maxrss, os.waitstatus_to_exitcode(status), text


def primitive_list():
    """One entry per distinct (fixture, args) in awfy-map.json, with its default size when it has no args."""
    mapping = json.loads((PRIMS / "awfy-map.json").read_text())
    found = {}
    for bench, entries in mapping.items():
        for entry in entries:
            args = [str(a) for a in entry.get("args", [])]
            key = (entry["fixture"], tuple(args))
            prim = found.setdefault(key, {"name": entry["primitive"], "fixture": entry["fixture"], "args": args,
                                          "benches": []})
            prim["benches"].append(bench)
    prims = sorted(found.values(), key=lambda p: p["name"])
    for prim in prims:
        prim["size"] = int(prim["args"][0]) if prim["args"] else default_size(prim["fixture"])
    names = [p["name"] for p in prims]
    assert len(names) == len(set(names)), "primitive names must be unique"
    return prims


def default_size(fixture):
    """The size a fixture runs at when no argument is given: its `tonumber(arg...) or N` default."""
    match = re.search(r"tonumber\(arg[^\n]*?\) or (\d+)", (PRIMS / fixture).read_text())
    if match is None:
        raise RuntimeError(f"{fixture}: no default size")
    return int(match.group(1))


def args_at(prim, size):
    return [str(size), *prim["args"][1:]]


def sizes(prim):
    """The two sizes of a primitive's differencing run: size/20 and size/10 (always at least 1 apart)."""
    hi = max(prim["size"] // SIZE_DIVISOR_HI, MIN_SIZE)
    return hi // 2, hi


def step_startup(data):
    empty = TMP / "empty.lua"
    empty.write_text("")
    for peer in PEERS:
        totals, _ = callgrind(peer, empty, [], sim=True)
        _, rss, rc, _ = native(peer, empty, [])
        data["startup"][peer] = {**totals, "rss_kb": rss, "rc": rc}
        save(data)
        print(f"startup {peer}: Ir {totals['Ir']}", flush=True)


def measure_prim(data, prim, peer):
    lo, hi = sizes(prim)
    fixture = PRIMS / prim["fixture"]
    t_hi, rc_hi = callgrind(peer, fixture, args_at(prim, hi), sim=True)
    t_lo, rc_lo = callgrind(peer, fixture, args_at(prim, lo), sim=True)
    _, rss, rc_native, _ = native(peer, fixture, args_at(prim, hi))
    if max(rc_hi, rc_lo, rc_native) != 0:
        raise RuntimeError(f"{prim['name']} on {peer} exited nonzero")
    per_unit = {k: round((t_hi[k] - t_lo[k]) / (hi - lo), 3) for k in t_hi}
    return {**per_unit, "rss_kb": rss, "hi_run_Ir": t_hi["Ir"]}


def step_prims(data):
    for prim in primitive_list():
        lo, hi = sizes(prim)
        entry = data["primitives"].setdefault(prim["name"], {
            "fixture": prim["fixture"], "args": prim["args"], "size": prim["size"], "sizes": [lo, hi],
            "benches": prim["benches"], "unit": "per unit of argv[1]", "peers": {}})
        for peer in PEERS:
            if peer not in entry["peers"]:
                entry["peers"][peer] = measure_prim(data, prim, peer)
                save(data)
                print(f"prim {prim['name']} {peer}: Ir/unit {entry['peers'][peer]['Ir']}", flush=True)


def step_benches(data):
    for bench in sorted(p.stem for p in AWFY.glob("*.lua")):
        for config in BENCH_CONFIGS:
            entry = data["benches"].setdefault(bench, {}).setdefault(config, {"peers": {}})
            for peer in PEERS:
                if peer in entry["peers"]:
                    continue
                entry["peers"][peer] = measure_bench(bench, config, peer)
                save(data)
                print(f"bench {bench} [{config}] {peer}: Ir {entry['peers'][peer]['Ir']}", flush=True)


def measure_bench(bench, config, peer):
    script = AWFY / f"{bench}.lua"
    totals, rc = callgrind(peer, script, config.split(), sim=False)
    _, rss, rc_native, stdout = native(peer, script, config.split(), cwd=AWFY)
    expected = AWFY / f"{bench}.expected"
    matches = (stdout == expected.read_text()) if config == "1 1 1" else None
    return {"Ir": totals["Ir"], "rss_kb": rss, "rc": rc_native, "output_matches_expected": matches,
            "ok": rc == 0 and rc_native == 0}


def cpu_model():
    for line in Path("/proc/cpuinfo").read_text().splitlines():
        if line.startswith("model name"):
            return line.split(":", 1)[1].strip()
    return "unknown"


def median_wall(peer, script, args, reps, cwd=None):
    return statistics.median(native(peer, script, args, cwd=cwd)[0] for _ in range(reps))


def step_calibrate(data):
    samples, per_peer = [], {p: [] for p in PEERS}
    for name in CALIBRATION_PRIMS:
        prim = data["primitives"][name]
        hi = prim["sizes"][1]
        for peer in PEERS:
            wall = median_wall(peer, PRIMS / prim["fixture"], args_at(prim, hi), CALIBRATION_REPS)
            ratio = wall * NS_PER_S / prim["peers"][peer]["hi_run_Ir"]
            per_peer[peer].append(ratio)
            samples.append({"peer": peer, "primitive": name, "hi_run_Ir": prim["peers"][peer]["hi_run_Ir"],
                            "wall_ns": round(wall * NS_PER_S), "ns_per_Ir": round(ratio, 6)})
    data["calibration"] = {"host": {"cpu_model": cpu_model(), "nproc": os.cpu_count()},
                           "ns_per_Ir": {p: round(statistics.median(r), 6) for p, r in per_peer.items()},
                           "samples": samples, "check": data["calibration"].get("check", [])}
    save(data)


def step_check(data):
    ns_per_ir = data["calibration"]["ns_per_Ir"]
    rows = []
    for bench, config in PREDICTION_BENCHES:
        for peer in PEERS:
            ir = data["benches"][bench][config]["peers"][peer]["Ir"]
            predicted = ir * ns_per_ir[peer] / NS_PER_MS
            actual = median_wall(peer, AWFY / f"{bench}.lua", config.split(), CHECK_REPS, cwd=AWFY) * MS_PER_S
            rows.append({"bench": bench, "config": config, "peer": peer, "Ir": ir,
                         "predicted_ms": round(predicted, 3), "actual_ms": round(actual, 3),
                         "error_pct": round((predicted - actual) / actual * PCT, 1)})
            print(f"check {bench} [{config}] {peer}: predicted {predicted:.2f} ms actual {actual:.2f} ms", flush=True)
    data["calibration"]["check"] = rows
    save(data)


STEPS = {"startup": step_startup, "prims": step_prims, "benches": step_benches,
         "calibrate": step_calibrate, "check": step_check}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("steps", nargs="*", choices=list(STEPS), metavar="STEP")
    steps = parser.parse_args().steps or list(STEPS)
    data = load_data()
    try:
        for step in STEPS:
            if step in steps:
                STEPS[step](data)
    finally:
        shutil.rmtree(TMP, ignore_errors=True)


if __name__ == "__main__":
    main()
