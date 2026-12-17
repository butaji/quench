#!/usr/bin/env python3
"""Fits the cost model's weights to callgrind instruction counts (Ir), and checks the fit.

    fit-cost.py QUENCH_BINARY [--out quench-bench/lua/primitives/cost-fit.json]

Each point is one program run under QUENCH_TRACE=cost: the counts the run executed (per printed
function: its entries from the call profile times its cost per entry, `cost-counted` in
crates/quench-core/src/pipeline/cost_report.rs) against the Ir callgrind counts inside the run
(`pipeline::execute`; specialization and printing are not counted, they are compile time). Points are the
13 AWFY benches at `1 1 1` and the micro primitives of `awfy-map.json` at a reduced size. The run Ir of an
empty program is subtracted from every point. Each point's error is weighted by
1/Ir, so every bench counts alike in the fit. Weights are non-negative (active-set least squares).

Output: the table of predicted vs measured Ir per point (ratio = predicted / measured), and the
weights in Ir per count, written to --out. The weights are then copied into `cost.rs`; the
calibration (this host only, for reports) is never read by decisions.
"""
import argparse
import json
import math
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
PRIMS = ROOT / "quench-bench/lua/primitives"
AWFY = ROOT / "quench-bench/lua/awfy"
EVENTS = ("Ir",)
FEATURES = ("ops", "loads", "stores", "branches", "calls", "allocs")
# Bytes are counted but not weighted (the units ignore them), so they are not fitted.
# The prior weight, in Ir, of a count the points do not separate: one ALU operation (the ops weight
# this fit gives; cost.rs OPS_WEIGHT).
ONE_OP_IR = 232
PRIOR = {"loads": ONE_OP_IR, "stores": ONE_OP_IR, "branches": ONE_OP_IR}
RIDGE = 10.0
COUNTED = re.compile(r"^cost-counted (worst|best|expected) (.*) units=\d+$", re.M)
BENCHES = ("bounce", "deltablue", "json", "list", "mandelbrot", "nbody", "permute", "queens",
           "richards", "sieve", "storage", "towers")
# havlak (38G Ir for lua5.4 at `1 1 1`) takes hours under callgrind: it is measured apart, with --bench havlak.
BENCH_ARGS = ["1", "1", "1"]
MICRO = ("field_rw", "method_call", "array_rw", "make_table", "float_mul", "native_call", "make_closure",
         "poly_method", "self_store")
MICRO_DIVISOR = 50
RUN_TIMEOUT = 1800
# The run phase: everything under `pipeline::execute` (the printed program's run, the result's
# conversion). Specialization and printing are compile time, which the counts do not describe.
RUN_SYMBOL = "*pipeline*execute*"
PATH_NAME = "expected"
ABOUT = ("tools/fit-cost.py: weights in Ir per count (cost.rs OPS_WEIGHT ... ALLOCS_WEIGHT), fitted to the "
         "run-phase Ir of the points in `table` (predicted = weights x expected counts).")


def ir_of(cg_out: Path) -> int:
    """The Ir total of a callgrind output file."""
    events, totals = None, None
    for line in cg_out.read_text().splitlines():
        if line.startswith("events:"):
            events = line.split()[1:]
        elif line.startswith("totals:"):
            totals = line.split()[1:]
    if events is None or totals is None:
        raise RuntimeError(f"{cg_out}: no events/totals lines")
    return int(dict(zip(events, totals))[EVENTS[0]])


def run(binary: Path, script: Path, args: list[str], cwd: Path) -> tuple[int, dict[str, dict[str, int]], int]:
    """Ir of one run under callgrind, the counted features per path, and the exit code."""
    with tempfile.TemporaryDirectory(prefix="fit-cost-") as tmp:
        out = Path(tmp) / "cg.out"
        env = {"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/root"), "QUENCH_TRACE": "cost", "QUENCH_CORE_WORDS": "1"}
        cmd = ["setarch", "-R", "valgrind", "--tool=callgrind", "--dump-instr=no", "--collect-atstart=no",
               f"--toggle-collect={RUN_SYMBOL}", f"--callgrind-out-file={out}", str(binary), str(script), *args]
        done = subprocess.run(cmd, capture_output=True, text=True, cwd=cwd, env=env, timeout=RUN_TIMEOUT)
        ir = ir_of(out)
    counted = {}
    for path, body in COUNTED.findall(done.stderr):
        counted[path] = {k: int(v) for k, v in (kv.split("=") for kv in body.split())}
    return ir, counted, done.returncode


def expected(counted: dict) -> dict[str, int]:
    """The expected counts: the midpoint of the dearest and the cheapest path (`cost::Entry`)."""
    return {k: (counted["worst"][k] + counted["best"][k]) // 2 for k in FEATURES + ("alloc_bytes",)}


def points(binary: Path, extra: list[str]) -> list[dict]:
    empty = Path(tempfile.mkdtemp(prefix="fit-cost-empty-")) / "empty.lua"
    empty.write_text("return 0\n")
    base_ir, _, rc = run(binary, empty, [], AWFY)
    if rc != 0:
        raise RuntimeError("the empty program failed")
    rows = []
    for bench in (*BENCHES, *extra):
        rows.append(point(binary, bench, AWFY / f"{bench}.lua", BENCH_ARGS, AWFY, base_ir))
    awfy_map = json.loads((PRIMS / "awfy-map.json").read_text())
    micros = {entry["primitive"]: entry for benches in awfy_map.values() for entry in benches}
    for name in MICRO:
        entry = micros[name]
        args = [str(max(1, int(entry["args"][0]) // MICRO_DIVISOR)), *entry["args"][1:]] if "args" in entry else []
        rows.append(point(binary, name, PRIMS / entry["fixture"], args, PRIMS, base_ir))
    return rows


def point(binary: Path, name: str, script: Path, args: list[str], cwd: Path, base_ir: int) -> dict:
    ir, counted, rc = run(binary, script, args, cwd)
    if rc != 0 or "worst" not in counted:
        raise RuntimeError(f"{name}: rc={rc}, counts {sorted(counted)}")
    return {"name": name, "args": args, "ir": ir - base_ir, "expected": expected(counted), "counts": counted}


def fit(rows: list[dict], path: str) -> np.ndarray:
    """Weights by least squares on the relative error, non-negative. A count the points do not
    separate (loads, stores, branches: they move with the operations) is held near PRIOR by a small
    ridge term, so it keeps the operation's weight instead of falling to zero."""
    x = np.array([[r[path][k] for k in FEATURES] for r in rows], dtype=float)
    y = np.array([r["ir"] for r in rows], dtype=float)
    w_row = 1.0 / np.maximum(y, 1.0)
    scale = np.linalg.norm(x * w_row[:, None], axis=0)
    scale[scale == 0] = 1.0
    a = x * w_row[:, None] / scale
    b = y * w_row
    prior_cols = [FEATURES.index(k) for k in PRIOR]
    prior = np.zeros(len(FEATURES))
    for k, v in PRIOR.items():
        prior[FEATURES.index(k)] = v * scale[FEATURES.index(k)]
    eye = np.zeros((len(prior_cols), len(FEATURES)))
    for row, col in enumerate(prior_cols):
        eye[row, col] = math.sqrt(RIDGE)
    a_aug = np.vstack([a, eye])
    b_aug = np.concatenate([b, np.sqrt(RIDGE) * prior[prior_cols]])
    active = list(range(len(FEATURES)))
    while True:
        u = np.zeros(len(FEATURES))
        sol, *_ = np.linalg.lstsq(a_aug[:, active], b_aug, rcond=None)
        u[active] = sol
        negative = [i for i in active if u[i] < 0 and i not in prior_cols]
        if not negative:
            return u / scale
        active = [i for i in active if i not in negative]


def report(rows: list[dict], coef: np.ndarray, path: str) -> float:
    print(f"{'point':<22} {'measured Ir':>14} {'predicted Ir':>14} {'ratio':>7}")
    worst = 0.0
    for r in rows:
        pred = float(sum(c * r[path][k] for c, k in zip(coef, FEATURES)))
        ratio = pred / r["ir"] if r["ir"] else float("nan")
        worst = max(worst, abs(ratio - 1.0))
        print(f"{r['name'] + ' ' + ' '.join(r['args']):<22} {r['ir']:>14} {pred:>14.0f} {ratio:>7.2f}")
    print(f"worst |ratio - 1| = {worst:.3f} (target <= 0.25)")
    return worst


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("binary", type=Path)
    ap.add_argument("--out", type=Path, default=PRIMS / "cost-fit.json")
    ap.add_argument("--from", dest="cache", type=Path, help="reuse points saved by an earlier run")
    ap.add_argument("--bench", action="append", default=[], help="add one AWFY bench to the points")
    ns = ap.parse_args()
    rows = json.loads(ns.cache.read_text()) if ns.cache else points(ns.binary, ns.bench)
    for r in rows:
        r.setdefault("expected", expected(r["counts"]) if "counts" in r else None)
    if ns.cache is None:
        ns.out.with_suffix(".points.json").write_text(json.dumps(rows, indent=1) + "\n")
    coef = fit(rows, PATH_NAME)
    worst = report(rows, coef, PATH_NAME)
    weights = {k: round(float(c), 3) for k, c in zip(FEATURES, coef)}
    print("weights (Ir per count):", json.dumps(weights))
    table = [{"point": r["name"], "args": r["args"], "measured_ir": r["ir"],
              "predicted_ir": round(sum(c * r[PATH_NAME][k] for c, k in zip(coef, FEATURES)))} for r in rows]
    ns.out.write_text(json.dumps({"about": ABOUT, "path": PATH_NAME, "weights": weights,
                                  "worst_abs_ratio_error": round(worst, 3), "table": table}, indent=2) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
