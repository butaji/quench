#!/usr/bin/env python3
"""Render a primitive-board.py JSON report as a markdown table, one row per primitive.

    primitive-board-md.py REPORT.json [--foundations FILE.tsv]

Ir is per iteration, rounded to an integer. Ratios are Quench / rival, so below 1.00 Quench wins. The Lua and JS
ratios compare the no-jit or default Quench row with the best rival of its column. RSS and startup ratios use the
default Quench row against the best JIT-on rival (lua5.4 or luajit for Lua, qjs or node for JS). A report from the
no-JIT quench CLI has only q.lua, q.js and q.wasm rows, which are read as no-jit. "-" marks a missing or failed row.
"""
import argparse
import csv
import json
from pathlib import Path

LUA_RIVALS = ("lua5.4", "lj-joff")       # interpreter rivals (no JIT) and the JIT-on rival
LUA_JIT_RIVALS = ("lua5.4", "luajit")
JS_RIVALS = ("qjs", "node")
HEADER = ["primitive", "foundation", "q.lua no-jit", "q.lua default", "lua5.4", "lj-joff", "luajit",
          "Lua x", "Lua x default", "q.js no-jit", "q.js default", "qjs", "node", "JS x", "JS x default",
          "q.wasm", "Lua RSS x", "JS RSS x", "Lua start x", "JS start x"]


def entry(prim, *keys):
    """The first usable measurement among the keys: no error, and an Ir figure that is not negative.
    A negative per-iteration Ir is differencing noise, not a cost."""
    for key in keys:
        row = prim.get(key)
        if row and "error" not in row and row.get("ir", -1) >= 0:
            return row
    return None


def ratio(num, den):
    if num is None or den is None or den["ir"] <= 0:
        return None
    return num["ir"] / den["ir"]


def best(prim, keys, field="ir"):
    rows = [entry(prim, k) for k in keys]
    rows = [r for r in rows if r and r.get(field, 0) > 0]
    return min(rows, key=lambda r: r[field]) if rows else None


def fixed(value, digits=2):
    return "-" if value is None else f"{value:.{digits}f}"


def ir_cell(row):
    return "-" if row is None else str(round(row["ir"]))


def metric_ratio(num, den, field):
    if num is None or den is None or not den.get(field) or num.get(field) is None:
        return None
    return num[field] / den[field]


def cells(name, prim, foundation):
    lua_nojit = entry(prim, "q.lua/no-jit", "q.lua")
    lua_default = entry(prim, "q.lua/default")
    js_nojit = entry(prim, "q.js/no-jit", "q.js")
    js_default = entry(prim, "q.js/default")
    lua_best_nojit, lua_best_jit = best(prim, LUA_RIVALS), best(prim, LUA_JIT_RIVALS)
    js_best = best(prim, JS_RIVALS)
    lua_rival_best = best(prim, LUA_JIT_RIVALS, "rss")
    js_rival_best_rss = best(prim, JS_RIVALS, "rss")
    lua_rival_best_start = best(prim, LUA_JIT_RIVALS, "startup")
    js_rival_best_start = best(prim, JS_RIVALS, "startup")
    lua_default_rss = entry(prim, "q.lua/default")
    js_default_rss = entry(prim, "q.js/default")
    wasm = entry(prim, "q.wasm/default", "q.wasm/no-jit", "q.wasm")
    return [
        name, foundation,
        ir_cell(lua_nojit), ir_cell(lua_default), ir_cell(entry(prim, "lua5.4")),
        ir_cell(entry(prim, "lj-joff")), ir_cell(entry(prim, "luajit")),
        fixed(ratio(lua_nojit, lua_best_nojit)), fixed(ratio(lua_default, lua_best_jit)),
        ir_cell(js_nojit), ir_cell(js_default), ir_cell(entry(prim, "qjs")), ir_cell(entry(prim, "node")),
        fixed(ratio(js_nojit, entry(prim, "qjs"))), fixed(ratio(js_default, js_best)),
        ir_cell(wasm),
        fixed(metric_ratio(lua_default_rss, lua_rival_best, "rss")),
        fixed(metric_ratio(js_default_rss, js_rival_best_rss, "rss")),
        fixed(metric_ratio(lua_default, lua_rival_best_start, "startup")),
        fixed(metric_ratio(js_default, js_rival_best_start, "startup")),
    ]


def sort_key(prim):
    """Worst no-jit Lua ratio first; rows without one sink to the bottom."""
    lua = ratio(entry(prim, "q.lua/no-jit", "q.lua"), best(prim, LUA_RIVALS))
    return (lua is None, -(lua or 0.0))


def load_foundations(path):
    if path is None:
        return {}
    with open(path, newline="") as tsv:
        rows = [r for r in csv.reader(tsv, delimiter="\t") if r and r[0] != "primitive"]
    return {r[0]: r[1] for r in rows if len(r) >= 2}


def render(report, foundations):
    prims = report["primitives"]
    lines = [f"Ir/iter by callgrind, n={report['n']}, runs={report['runs']}.", "",
             "| " + " | ".join(HEADER) + " |", "|" + "---|" * len(HEADER)]
    for name in sorted(prims, key=lambda n: sort_key(prims[n])):
        lines.append("| " + " | ".join(cells(name, prims[name], foundations.get(name, "-"))) + " |")
    return "\n".join(lines)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("report", type=Path)
    parser.add_argument("--foundations", type=Path, help="TSV of primitive<TAB>foundation")
    opts = parser.parse_args()
    report = json.loads(opts.report.read_text())
    print(render(report, load_foundations(opts.foundations)))


if __name__ == "__main__":
    main()
