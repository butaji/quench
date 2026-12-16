#!/usr/bin/env python3
"""Write no-JIT CSVs. Feed matching primitive-board JSON shards and separate CLI reports.

python3 tools/no-jit-board.py --out work --twins work/twins.json \
    --report work/sieve/board.json --report work/primitives/board.json
"""
import argparse
import csv
import json
from collections import defaultdict
from pathlib import Path
import runpy
import sys

TOOLS = Path(__file__).resolve().parent
BENCH = TOOLS.parent / "quench-bench"
sys.path.insert(0, str(TOOLS / "lib"))
import jetstream_board

LUA = runpy.run_path(str(TOOLS / "lua-board.py"))
CASES = LUA["PRIMITIVES"]
GATES = {"Lua": LUA["RSS_GOALS"]["no-jit"], "LuaJIT": LUA["RSS_GOALS"]["no-jit"],
         "Node": .25, "Bun": .25, "QuickJS": .25}


def family(name):
    if name.startswith("list_"):
        return "List", "Compare traversal, allocation and dispatch independently"
    if name not in CASES:
        return "Shared", ""
    if name == "counted_step":
        return "Sieve", "Prove independent induction at install and verify UnitPrefix::sum on all three frontends"
    if name in ("boolean_fill", "strided_store"):
        return "Sieve", "Derive the write range from induction and element facts"
    return "Sieve", "Separate counter, indexing and conditional flag reads"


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


def twins(paths):
    rows = {}
    settings = None
    for path in paths:
        doc = json.loads(path.read_text())
        current = doc["sha256"], doc["runs"], doc["n"]
        if settings and current != settings:
            raise ValueError("probe image, run counts and N must match across shards")
        settings = current
        if rows.keys() & doc["primitives"].keys():
            raise ValueError("duplicate primitive result")
        rows.update(doc["primitives"])
    return rows, settings


def collect(paths):
    results = {}
    for path in paths:
        doc = json.loads(path.read_text())
        suite = doc["suite"]
        if suite == "jet-stream3":
            rows = jetstream_board.results(doc)
            build, runs = doc["source_revision"], doc["rounds_requested"]
        elif suite in ("awfy", "primitives") and doc["mode"] == "no-jit":
            rows = doc["results"]
            build, runs = Path(doc["binary"]).name, doc["runs"]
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
        failed = (ok is False or speed is not None and speed < LUA["SPEED_GOAL"]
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


def board(rows, reports, checkout, digest):
    # Reuse only the shared inventory. AOT status and measurements never enter no-JIT results.
    with (BENCH / "aot-board.csv").open() as stream:
        catalog = {(r["suite"], r["name"]): r for r in csv.DictReader(stream) if r["suite"] != "AOT"}
    jet = jetstream_board.inventory(BENCH, checkout)
    for suite, names in [("Twins", rows), ("AWFY", (p.stem for p in (BENCH / "lua/awfy").glob("*.lua"))),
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
        groups["twins" if measured else level].append([
            level, suite, name, *values, result, detail, build, runs, scope, meta.get("principle", ""),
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


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--twins", type=Path, nargs="+", required=True)
    parser.add_argument("--report", type=Path, action="append", default=[])
    parser.add_argument("--jetstream-dir", type=Path, default=BENCH / "jetstream")
    parser.add_argument("--out", type=Path, required=True)
    opts = parser.parse_args()
    rows, (digest, runs, _) = twins(opts.twins)
    raw = ([name, runtime, d.get("ir"), d.get("startup"), d.get("rss"), d.get("n"),
            *d.get("totals", [None, None]), " ".join(d.get("error", "OK").split()), runs, digest]
           for name, row in sorted(rows.items()) for runtime, d in row.items())
    work = list(board(rows, collect(opts.report), opts.jetstream_dir, digest))
    opts.out.mkdir(parents=True, exist_ok=True)
    write(opts.out / "no-jit-board.csv",
          "level|suite|name|q.lua Ir/iter|best Lua Ir/iter|Lua x|q.js Ir/iter|qjs Ir/iter|JS x|q.wasm Ir/iter|"
          "Lua RSS x|JS RSS x|Lua startup x|JS startup x|N|output|CLI status|rival speed/startup/RSS x|"
          "CLI build|CLI runs|scope|principle|check|steps|probe SHA256 prefix", work)
    write(opts.out / "raw.csv",
          "primitive|runtime|Ir/iter|startup ms|peak KiB|N|Ir at 0|Ir at N|output|median runs|probe SHA256", raw)


if __name__ == "__main__":
    main()
