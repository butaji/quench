#!/usr/bin/env python3
"""Write no-JIT CSVs. Feed matching primitive-board JSON shards and CLI reports from one quench executable.

python3 tools/no-jit-board.py --out work --twins work/twins.json \
    --report work/sieve/board.json --report work/primitives/board.json

Run just the active Sieve step with the same CLI for every measurement.
python3 tools/no-jit-board.py --quench target/measure/quench --runs 51 \
    --update-sieve PREVIOUS_DIR --out work
"""
import argparse
import csv
import json
from collections import defaultdict
from pathlib import Path
import runpy
import subprocess
import sys

TOOLS = Path(__file__).resolve().parent
BENCH = TOOLS.parent / "quench-bench"
sys.path.insert(0, str(TOOLS / "lib"))
import jetstream_board
from board import BenchmarkImage, timing_ratios

LUA = runpy.run_path(str(TOOLS / "lua-board.py"))
SIEVE = LUA["SIEVE_STEPS"]
EVIDENCE = ("q.lua Ir/iter|best Lua Ir/iter|Lua x|q.js Ir/iter|qjs Ir/iter|JS x|q.wasm Ir/iter|"
            "Lua RSS x|JS RSS x|Lua startup x|JS startup x|N|output|CLI status|rival speed/startup/RSS x|"
            "CLI build|CLI runs")
BASE = f"level|suite|name|{EVIDENCE}|scope|principle|check|steps|twins SHA256 prefix"
HEADER = BASE + "|twins status|twins speed/startup/RSS x"
RIVALS = {("lua", "lua5.4"): "Lua", ("lua", "luajit"): "LuaJIT",
          ("js", "node"): "Node", ("js", "bun"): "Bun", ("js", "qjs"): "QuickJS"}
GATES = {rival: LUA["NO_JIT_RSS"][guest] for (guest, _), rival in RIVALS.items()}


def family(name):
    if name.startswith("list_"):
        return "List", "Compare traversal, allocation and dispatch independently"
    if name in SIEVE:
        return "Sieve", SIEVE[name][1][0]
    return "Shared", ""


def ratio(a, b):
    return a / b if a is not None and b and b > 0 else None


def summary(name, row):
    def value(key, field="ir"):
        return row.get(key, {}).get(field)

    def best(field):
        rivals = [value(k, field) for k in ("lua5.4", "lj-joff")]
        return min(rivals) if None not in rivals else None

    def ratios(field):
        return [ratio(value("q.lua", field), best(field)), ratio(value("q.js", field), value("qjs", field))]

    n = next((r["n"] for r in row.values() if "n" in r), None)
    errors = [runtime for runtime, data in row.items() if "error" in data]
    return [value("q.lua"), best("ir"), ratios("ir")[0], value("q.js"), value("qjs"),
            ratios("ir")[1], value("q.wasm"), *ratios("rss"), *ratios("startup"),
            n, "ERROR " + " ".join(errors) if errors else "OK"]


def check_image(binary, fingerprint, digest):
    if (Path(binary).name != "quench" or fingerprint != digest or len(digest) != 64
            or any(c not in "0123456789abcdef" for c in digest)):
        raise ValueError("all measurements must use the same quench CLI SHA256")


def twins(paths):
    rows = {}
    settings = None
    for path in paths:
        doc = json.loads(path.read_text())
        if doc.get("mode") != "no-jit":
            raise ValueError("expected no-jit quench CLI twins")
        check_image(doc["binary"], doc["sha256"], doc["sha256"])
        current = doc["sha256"], doc["runs"], doc["n"]
        if settings and current != settings:
            raise ValueError("CLI image, run counts and N must match across shards")
        settings = current
        if rows.keys() & doc["primitives"].keys():
            raise ValueError("duplicate primitive result")
        rows.update(doc["primitives"])
    return rows, settings


def collect(paths, digest):
    results = {}
    for path in paths:
        doc = json.loads(path.read_text())
        suite = doc["suite"]
        if suite == "jet-stream3":
            engine, = [row for row in doc["engines"] if row["name"] == "quench"]
            check_image(engine["executable"], engine["executable_sha256"], digest)
            rows = jetstream_board.results(doc)
            build, runs = doc["source_revision"], doc["rounds_requested"]
        elif suite in ("awfy", "primitives") and doc["mode"] == "no-jit":
            check_image(doc["binary"], doc.get("sha256"), digest)
            rows = doc["results"]
            build, runs = "quench@" + digest[:12], doc["runs"]
        else:
            raise ValueError(f"unsupported report {path}")
        for name, row in rows.items():
            if (suite, name) in results:
                raise ValueError(f"duplicate result {suite} {name}")
            results[suite, name] = row, build, runs
    return results


def standard(data, rivals):
    """An overall pass requires every measurement for every required rival."""
    status = "UNTESTED"
    detail = []
    for rival in rivals:
        d = data.get(rival, {})
        ok, speed, start, rss = map(d.get, ("correct", "speed", "startup", "rss"))
        invalid = any(v is not None and not 0 < v < float("inf") for v in (speed, start, rss))
        failed = (ok is False or invalid or speed is not None and speed < LUA["SPEED_GOAL"]
                  or start is not None and start > LUA["STARTUP_GOAL"]
                  or rss is not None and rss > GATES[rival])
        complete = ok is True and None not in (speed, start, rss)
        result = "MISS" if failed else "PASS" if complete else "INCOMPLETE"
        if status != "MISS" and (status != "INCOMPLETE" or failed):
            status = result
        numbers = "/".join("—" if v is None else f"{v:.4f}" for v in (speed, start, rss))
        detail.append(f"{rival} {result} {numbers}")
    return status, " | ".join(detail)


PRINCIPLES = {
    "Edge": "Validate guest inputs and zero-work outputs at entry.",
    "Facts": "Prove numeric ranges, aliasing and dependencies before installation.",
    "Rows": "Compose effect-typed rows. Verify both live outputs and the fuel budget.",
    "Projections": "Trace the same concrete symbol in Lua, JS and Wasm. Compare costs separately.",
    "Runtime": "Measure fresh process startup and peak resident memory against every rival.",
}


def score_cells(suite, level, report, measured, values):
    result, detail, build, runs = "UNTESTED", "", "", None
    if report:
        data, build, runs = report
        rivals = ("Node", "Bun", "QuickJS") if suite == "JetStream 3.0" else ("Lua", "LuaJIT")
        result, detail = standard(data, rivals)
    elif level == "principle" or suite == "Training":
        result = "EXCLUDED"
    elif measured:
        result = "DIAGNOSTIC"
    if measured and values[-1] != "OK":
        result = "ERROR"
    return result, detail, build, runs


def timing_scores(path, name, digest, n, runs):
    """Require all five rivals and the Wasm output from the same CLI run settings."""
    if not path:
        return "UNTESTED", ""
    required = {**RIVALS, ("wasm", ""): "Wasm"}
    results = {}
    samples = {}
    with path.open(newline="") as stream:
        for row in csv.DictReader(stream):
            match = row["primitive"], row["sha256"], int(row["n"]), int(row["runs"])
            key = row["guest"], row["rival"]
            if match != (name, digest, n, runs) or key not in required:
                raise ValueError(f"unexpected or duplicate timing for {key}")
            rival = required.pop(key)
            guest = row["guest"]
            sample = tuple(float(row[k]) for k in ("q_ms", "q_start_ms", "q_kib"))
            if samples.setdefault(guest, sample) != sample or not all(0 < v < float("inf") for v in sample):
                raise ValueError(f"inconsistent or invalid CLI measurements for {guest}")
            if rival == "Wasm":
                if row["screen"] != "CHECKED":
                    raise ValueError("missing Wasm output check")
                continue
            elapsed, cold, peak = sample
            speed, start, rss = timing_ratios(elapsed, float(row["rival_ms"]), cold,
                                              float(row["rival_start_ms"]), peak, float(row["rival_kib"]))
            if (speed, start, rss) != tuple(float(row[k]) for k in ("speed_x", "startup_x", "rss_x")):
                raise ValueError(f"ratios disagree with raw measurements for {key}")
            results[rival] = dict(correct=True, speed=speed, startup=start, rss=rss)
    if required:
        raise ValueError(f"missing timings for {list(required.values())}")
    return standard(results, GATES)


def update_step(previous, rows, reports, digest, raw):
    """Replace one scored primitive. Keep the original provenance of all other rows."""
    path = previous / "no-jit-board.csv"
    with path.open(newline="") as stream:
        reader = csv.DictReader(stream)
        # Earlier rows used separate CLI and embedding images. Keep both
        # identities. Only a newly checked quench@hash can advance the gate.
        reader.fieldnames = [key.replace("probe ", "twins ") for key in reader.fieldnames]
        if reader.fieldnames not in (BASE.split("|"), HEADER.split("|")):
            raise ValueError("incompatible board columns")
        work = list(reader)
    name = LUA["next_sieve_step"](work)
    if name is None or set(rows) != {name} or set(reports) != {("primitives", name)}:
        raise ValueError(f"expected only the first open Sieve primitive ({name})")
    with (previous / "raw.csv").open(newline="") as stream:
        prior = list(csv.reader(stream))[1:]
    target, = [r for r in work if r["suite"] == "Twins" and r["name"] == name]
    measured = rows[name]
    values = summary(name, measured)
    scores = score_cells("Twins", "primitive", reports["primitives", name], measured, values)
    target.update(zip(EVIDENCE.split("|"), [*values, *scores], strict=True))
    target["twins SHA256 prefix"] = digest[:12]
    return work, [r for r in prior if r[0] != name] + list(raw)


def order_sieve(work):
    """Put the active primitive and its dependencies ahead of historical results."""
    active = LUA["next_sieve_step"](work)
    steps = {row["name"]: row for row in work if row["suite"] == "Twins"}
    waiting = False
    for number, (name, (_, (check, operations))) in enumerate(SIEVE.items(), 1):
        state = "ACTIVE" if active == name else "WAIT" if waiting else "PASS"
        waiting |= name == active
        if name in steps:
            row = steps[name]
            row["check"], row["steps"] = f"{number} {state} — {check}", operations
            yield row
    for row in work:
        if row["suite"] == "AWFY" and row["name"] == "sieve":
            row["check"] = f"WAIT — finish {active} first" if active else "Ready for standard run"
        if row["suite"] != "Twins" or row["name"] not in SIEVE:
            yield row


def board(rows, reports, checkout, digest):
    # Reuse only the shared inventory. AOT status and measurements never enter no-JIT results.
    with (BENCH / "aot-board.csv").open() as stream:
        catalog = {(r["suite"], r["name"]): r for r in csv.DictReader(stream) if r["suite"] != "AOT"}
    jet = jetstream_board.inventory(BENCH, checkout)
    for suite, names in [("Twins", dict.fromkeys([*SIEVE, *rows])), ("AWFY", (p.stem for p in (BENCH / "lua/awfy").glob("*.lua"))),
                         ("JetStream 3.0", jet)]:
        for name in names:
            catalog.setdefault((suite, name), {"level": "primitive" if suite == "Twins" else "benchmark"})
    groups = defaultdict(list)
    for (suite, name), meta in catalog.items():
        level = meta["level"]
        measured = rows.get(name) if suite == "Twins" else None
        values = summary(name, measured) if measured else [None] * 13
        scope, action = family(name) if suite == "Twins" else (jet.get(name, "") if suite == "JetStream 3.0" else "", "")
        if level == "principle":
            action = PRINCIPLES[name]
        key = {"Twins": "primitives", "AWFY": "awfy", "JetStream 3.0": "jet-stream3"}.get(suite)
        report = reports.pop((key, name), None)
        scores = score_cells(suite, level, report, measured, values)
        groups["twins" if measured else level].append([
            level, suite, name, *values, *scores, scope, meta.get("principle", ""),
            action, meta.get("steps", ""), digest[:12] if measured else ""])
    if reports:
        raise ValueError(f"unknown fixtures: {list(reports)}")
    yield from sorted(groups.pop("twins", []), key=lambda row: (row[5] is None, -(row[5] or 0)))
    for level in ("benchmark", "principle", "primitive"):
        yield from groups.pop(level, [])
    if groups:
        raise ValueError(f"unknown levels {groups.keys()}")


def write(path, header, rows):
    with path.open("w", newline="") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(header.split("|"))
        for row in rows:
            writer.writerow(round(v, 6) if isinstance(v, float) else v for v in row)


def measure_step(opts):
    """Keep the executable fixed across the long Lua run and matched CLI twins."""
    image = BenchmarkImage(opts.quench)
    cli = image.path
    opts.out.mkdir(parents=True, exist_ok=True)
    lua = opts.out / "lua"
    opts.twins = [opts.out / "twins.json"]
    opts.timing = opts.out / "timing.csv"
    opts.report = [lua / "board.json"]
    args = [cli, "--sieve-step", "--runs", str(opts.runs)]
    subprocess.run([sys.executable, TOOLS / "lua-board.py", *args, "--work", lua], check=True)
    twins_cmd = [sys.executable, TOOLS / "primitive-board.py", *args]
    subprocess.run([*twins_cmd, "--out", opts.twins[0]], check=True)
    subprocess.run([*twins_cmd, "--no-jit-timing", "--out", opts.timing], check=True)
    image.check()
    check_image(cli, json.loads(opts.twins[0].read_text())["sha256"], image.sha256)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--twins", type=Path, nargs="+")
    inputs.add_argument("--quench", type=Path, help="measure the active Sieve step with one quench CLI")
    parser.add_argument("--runs", type=int, default=51)
    parser.add_argument("--report", type=Path, action="append", default=[])
    parser.add_argument("--jetstream-dir", type=Path, default=BENCH / "jetstream")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--timing", type=Path, help="matching --no-jit-timing CSV for one Sieve step")
    parser.add_argument("--update-sieve", type=Path, metavar="PREVIOUS_DIR",
                        help="update only the first open primitive in previous no-jit-board.csv and raw.csv")
    parser.add_argument("--require-pass", action="store_true",
                        help="exit unsuccessfully after writing the board if the measured Sieve step stays open")
    opts = parser.parse_args()
    if opts.require_pass and not (opts.quench or opts.update_sieve and opts.timing):
        parser.error("--require-pass needs a measured Sieve step")
    if opts.quench:
        if not opts.update_sieve or opts.report or opts.timing or opts.runs < 1:
            parser.error("--quench requires --update-sieve, positive runs and no external results")
        measure_step(opts)
    if opts.timing and not opts.update_sieve:
        parser.error("--timing requires --update-sieve")
    rows, (digest, runs, _) = twins(opts.twins)
    raw = ([name, runtime, d.get("ir"), d.get("startup"), d.get("rss"), d.get("n"),
            *d.get("totals", [None, None]), " ".join(d.get("error", "OK").split()), runs, digest]
           for name, row in sorted(rows.items()) for runtime, d in row.items())
    reports = collect(opts.report, digest)
    if opts.update_sieve:
        work, raw = update_step(opts.update_sieve, rows, reports, digest, raw)
    else:
        work = [dict(zip(BASE.split("|"), row, strict=True))
                for row in board(rows, reports, opts.jetstream_dir, digest)]
    for row in work:
        if row["suite"] == "Twins" and row["name"] in rows:
            status, detail = timing_scores(opts.timing, row["name"], digest, row["N"], runs)
            row.update({"twins status": status, "twins speed/startup/RSS x": detail})
    work = list(order_sieve(work))
    opts.out.mkdir(parents=True, exist_ok=True)
    write(opts.out / "no-jit-board.csv", HEADER, ([row.get(k) for k in HEADER.split("|")] for row in work))
    write(opts.out / "raw.csv",
          "primitive|runtime|Ir/iter|startup ms|peak KiB|N|Ir at 0|Ir at N|output|median runs|twins SHA256", raw)

    if opts.require_pass and LUA["next_sieve_step"](work) in rows:
        raise SystemExit(f"{next(iter(rows))} still misses the no-JIT gates")


if __name__ == "__main__":
    main()
