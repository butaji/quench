#!/usr/bin/env python3
"""Generate a reproducible, evidence-weighted RICE queue for primitive work."""

import argparse
import csv
from collections import Counter, defaultdict
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
PRIMITIVES = ROOT / "benches/primitives.tsv"
GATES = ROOT / "benches/numbers/linux-gates.tsv"
NUMBERS = ROOT / "benches/numbers/linux-x86_64.tsv"
OUTPUT = ROOT / "benches/RICE.md"

ALIASES = {
    "nbody": "nbody", "navierstokes": "navier-stokes", "earleyboyer": "earley-boyer",
    "deltablue": "deltablue", "raytrace": "raytrace", "richards": "richards",
    "havlak": "havlak", "mandelbrot": "mandelbrot", "queens": "queens",
    "permute": "permute", "storage": "storage", "towers": "towers", "bounce": "bounce",
    "sieve": "sieve", "json": "json", "regexp": "regexp", "splay": "splay",
    "list": "list", "cd": "cd",
}

# These are deliberately ordinal estimates. A proxy weight discounts the fact that
# a full-workload gate does not identify how much time this algorithm consumes.
DIRECT = {"confidence": 0.55, "effort": 2, "proxy": 0.50, "metrics": {"runtime"}}
UNPROBED = {"confidence": 0.30, "effort": 4, "proxy": 0.25, "metrics": {"runtime"}}
PROFILES = {
    "vector-alloc": {"confidence": 0.50, "effort": 3, "proxy": 0.45, "metrics": {"runtime", "rss"}},
    "list-build": {"confidence": 0.50, "effort": 3, "proxy": 0.45, "metrics": {"runtime", "rss"}},
    "tree-arrays": {"confidence": 0.50, "effort": 3, "proxy": 0.45, "metrics": {"runtime", "rss"}},
    "vector-append": {"confidence": 0.50, "effort": 3, "proxy": 0.45, "metrics": {"runtime", "rss"}},
    "pair-lists": {"confidence": 0.50, "effort": 3, "proxy": 0.45, "metrics": {"runtime", "rss"}},
    "ball-step": {"confidence": 0.50, "effort": 3, "proxy": 0.45, "metrics": {"runtime", "rss"}},
    "tree-splay": {"confidence": 0.50, "effort": 3, "proxy": 0.45, "metrics": {"runtime", "rss"}},
    "heap-ring": {"confidence": 0.30, "effort": 4, "proxy": 0.25, "metrics": {"rss"}},
}
SYSTEM_PROBES = [
    {"name": "startup and entry", "category": "missing probe", "workloads": "all", "metrics": {"startup"},
     "confidence": 0.35, "effort": 3, "proxy": 0.35},
]


def cost_gap(actual, limit):
    """Fraction of measured cost above a lower-is-better gate."""
    if actual <= 0 or limit <= 0:
        raise ValueError("cost ratios and limits must be positive")
    return max(0.0, 1.0 - limit / actual)


def gate_status(row):
    if row["status"].lower() == "missing" or not row["actual"] or not row["limit"]:
        return "unavailable"
    measured = "miss" if float(row["actual"]) > float(row["limit"]) else "pass"
    partial = "missing_ref=" in row["source"].lower() or "partial_ref=" in row["source"].lower()
    return ("partial-" + measured) if partial else measured


def gate_ratio_text(row):
    status = gate_status(row)
    if status == "unavailable":
        return "—"
    ratio = float(row["actual"])
    if status in ("miss", "partial-miss"):
        marker = r"\*" if status == "partial-miss" else ""
        return f"**{ratio:.3f}×**{marker}"
    marker = "†" if status == "partial-pass" else ""
    return f"{ratio:.3f}×{marker}"


def slug(label):
    key = re.sub(r"[^a-z0-9]", "", label.lower())
    return ALIASES.get(key, re.sub(r"[^a-z0-9]+", "-", label.lower()).strip("-"))


def md_code(value):
    runs = [len(match.group()) for match in re.finditer(r"`+", value)]
    fence = "`" * (max(runs, default=0) + 1)
    pad = " " if value.startswith("`") or value.endswith("`") else ""
    return f"{fence}{pad}{value}{pad}{fence}"


def page_algorithms(page):
    text = page.read_text()
    section = re.search(r"^## Algorithms\s*\n(.*?)(?=^## |\Z)", text, re.M | re.S)
    if not section:
        return []
    rows = []
    for line in section.group(1).splitlines():
        if not line.startswith("|") or line.startswith("|---") or "Algorithm" in line:
            continue
        cells = [cell.strip().strip("`") for cell in line.strip("| ").split("|")]
        if len(cells) >= 3:
            rows.append((cells[0], cells[1], cells[2]))
    return rows


def primitive_rows():
    with PRIMITIVES.open(newline="") as f:
        return list(csv.DictReader(f, delimiter="\t"))


def mapped_workloads(row):
    token = row["name"]
    found = set()
    source_languages = set()
    for base in (ROOT / "benches/primitives" / token,):
        if base.with_suffix(".lua").exists():
            source_languages.add("lua")
        if base.with_suffix(".js").exists():
            source_languages.add("js")
    for label in (x.strip() for x in row["benches"].split(",")):
        work = slug(label)
        for language in source_languages:
            if (ROOT / f"benches/{language}/{work}.md").exists():
                found.add((language, work))
    # Union source-language links with page algorithms named across languages.
    for language in ("lua", "js"):
        for page in (ROOT / f"benches/{language}").glob("*.md"):
            if page.name in ("README.md", "linux.md"):
                continue
            if any(token in [p.strip().strip("`") for p in prim.split(",")] for _, _, prim in page_algorithms(page)):
                found.add((language, page.stem))
    return sorted(found)


def load_gates(path=GATES):
    if not path.exists():
        label = path.relative_to(ROOT) if path.is_relative_to(ROOT) else path
        raise FileNotFoundError(f"missing {label}; generate Linux gates first")
    with path.open(newline="") as f:
        rows = list(csv.DictReader(f, delimiter="\t"))
    required = {"suite", "workload", "mode", "metric", "actual", "reference", "limit", "unit", "baseline", "status", "source"}
    if not rows or not required.issubset(rows[0]):
        raise ValueError(f"{GATES.relative_to(ROOT)} must have columns {', '.join(sorted(required))}")
    result = defaultdict(list)
    for row in rows:
        if row["status"].lower() == "missing" or not row["actual"] or not row["limit"]:
            continue
        metric = row["metric"].lower()
        if metric in ("run", "time", "elapsed"):
            metric = "runtime"
        elif metric in ("start", "startup"):
            metric = "startup"
        elif metric in ("rss", "memory", "peak-rss"):
            metric = "rss"
        if metric not in ("runtime", "startup", "rss"):
            continue
        try:
            actual, limit = float(row["actual"]), float(row["limit"])
        except ValueError:
            continue
        partial = ("missing_ref=" in row["source"].lower() or "partial_ref=" in row["source"].lower())
        result[(row["suite"].lower(), slug(row["workload"]))].append(
            {**row, "metric_norm": metric, "actual_f": actual, "limit_f": limit,
             "gap": cost_gap(actual, limit), "partial": partial})
    return rows, result


def historical_probe():
    if not NUMBERS.exists():
        return {}
    with NUMBERS.open(newline="") as f:
        rows = csv.DictReader(f, delimiter="\t")
        out = {}
        for row in rows:
            name = row["name"].rsplit(".", 1)[0]
            try:
                language = row["name"].rsplit(".", 1)[1].upper()
                out[name] = (language, float(row["aot"]) / float(row["C"]), row["commit"])
            except (ValueError, ZeroDivisionError):
                pass
        return out


def missing_probes():
    probes = []
    for language in ("lua", "js"):
        for page in sorted((ROOT / f"benches/{language}").glob("*.md")):
            if page.name in ("README.md", "linux.md"):
                continue
            for algorithm, where, prim in page_algorithms(page):
                if ("no primitive yet" in prim.lower() or "no probe yet" in prim.lower()
                        or prim.strip().lower() == "none yet"):
                    work = page.stem
                    key = f"missing {language}:{work} {algorithm}"
                    probes.append({"name": key, "category": "missing algorithm probe", "workloads": [(language, work)],
                                   "metrics": {"runtime"}, "confidence": 0.25, "effort": 5, "proxy": 0.25,
                                   "algorithm": algorithm, "where": where})
    all_workloads = sorted({(lang, page.stem) for lang in ("lua", "js")
                            for page in (ROOT / f"benches/{lang}").glob("*.md")
                            if page.name not in ("README.md", "linux.md")})
    for probe in SYSTEM_PROBES:
        probes.append({**probe, "workloads": all_workloads})
    return probes


def score_item(item, evidence):
    gaps, picks = [], []
    for language, work in item["workloads"]:
        candidates = [r for r in evidence.get((language, work), []) if r["metric_norm"] in item["metrics"]
                      and not (r["partial"] and r["gap"] == 0)]
        if candidates:
            best = max(candidates, key=lambda r: r["gap"])
            gaps.append(best["gap"])
            picks.append((language, work, best))
    mapped = len(item["workloads"])
    coverage = len(gaps) / mapped if mapped else 0.0
    avg_gap = sum(gaps) / len(gaps) if gaps else None  # Passing workloads are present with a zero gap.
    impact = avg_gap * item["proxy"] * coverage if avg_gap is not None else None
    score = mapped * impact * item["confidence"] / item["effort"] if impact is not None else None
    return {**item, "reach": mapped, "covered": len(gaps), "coverage": coverage,
            "avg_gap": avg_gap, "impact": impact, "score": score, "picks": picks}


def render(gate_rows, evidence):
    primitives = primitive_rows()
    items = []
    workload_labels = {"lua": "Lua", "js": "JS"}
    for row in primitives:
        item = {"name": row["name"], "category": "primitive", "workloads": mapped_workloads(row),
                **DIRECT, "steps": row["steps"], "step": row["step"], "inventory_benches": row["benches"]}
        item.update(PROFILES.get(row["name"], {}))
        item["workloads_text"] = ", ".join(f"{workload_labels[l]}:{w}" for l, w in item["workloads"])
        items.append(score_item(item, evidence))
    for item in missing_probes():
        item = dict(item)
        item["workloads_text"] = ", ".join(f"{workload_labels[l]}:{w}" for l, w in item["workloads"])
        items.append(score_item(item, evidence))
    scored = sorted((x for x in items if x["score"] is not None), key=lambda x: (-x["score"], x["name"]))
    unscored = sorted((x for x in items if x["score"] is None), key=lambda x: x["name"])
    base_historical = historical_probe()

    mode_counts = Counter()
    workload_modes = defaultdict(dict)
    for row in gate_rows:
        workload_modes[(row["suite"], row["workload"], row["mode"])][row["metric"].lower()] = row
        key = (row["suite"], row["mode"], row["metric"])
        status = gate_status(row)
        status = {"partial-pass": "partial-pass-not-credited"}.get(status, status)
        mode_counts[(*key, status)] += 1

    lines = [
        "# RICE queue for algorithm work", "",
        "Generated by [`rice.py`](rice.py) from [`primitives.tsv`](primitives.tsv), benchmark algorithm tables, and `numbers/linux-gates.tsv`.",
        "The queue ranks experiments. It does not claim a measured speedup.", "",
        "## Method", "",
        "For each algorithm, **Reach** is the count of distinct language-qualified full workloads mapped to it. For each reached workload with comparable Linux gate data, take its strongest relevant measured mode and metric. A passing gate contributes zero. Missing comparisons are omitted from the measured average and reported in coverage, never treated as zero.", "",
        "For lower-is-better cost ratio `actual = Quench / reference`, per-gate gap is `max(0, 1 - limit / actual)`. The reported impact is `mean(gap over measured reached workloads) × proxy weight × coverage`. RICE is `Reach × Impact × Confidence / Effort`. Primitive rows use runtime gaps; allocation and collection probes may also use RSS; startup is scored only by the startup probe. Thus an unrelated CPU optimization receives no startup/RSS credit.", "",
        "Confidence, proxy weight, and effort are ordinal estimates, not probabilities or hours. Existing primitive probes use a 0.50 proxy weight and 0.55 confidence by default; missing algorithm probes use 0.25 and 0.25. Effort 2 means a focused existing-loop experiment, 3 a broader or allocation-sensitive change, 4 a new probe/system loop, and 5 an algorithm probe with semantics to establish. Explicit overrides appear in `rice.py`. Scores are shown to two significant digits only to order candidates; close values are ties for practical purposes.", "",
        "Linux gate rows are fresh measurements against their recorded baseline and retain no-JIT, default, and AOT as separate modes. A positive gap against a partial reference set is retained as an observed lower bound; a partial pass is not credited as zero. Bun's JS AOT misses are lower bounds because their native C/C++ comparison is unavailable. Missing comparisons are never treated as zero-gap observations. The separate per-step `numbers/linux-x86_64.tsv` values are historical snapshots from their listed commits; the AOT/C ratios below are context only and never count as current wins.", "",
        "## Ranked inventory", "",
        "| Rank | Algorithm or probe | Reach | Mapped workloads | Avg strongest gap / coverage | Proxy | Confidence | Effort | RICE | Historical AOT/C per step | Evidence mode / metric |",
        "| ---: | --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | --- | --- |",
    ]
    for rank, item in enumerate(scored, 1):
        historical = base_historical.get(item["name"])
        hist = f"{historical[0]} {historical[1]:.2f}x ({historical[2]})" if historical else "—"
        if item["picks"]:
            top = max(item["picks"], key=lambda p: p[2]["gap"])
            evidence_text = f"{top[0]}:{top[1]} {top[2]['mode']}/{top[2]['metric_norm']}"
        else:
            evidence_text = "measured pass only"
        avg = f"{item['avg_gap']:.1%} / {item['covered']}/{item['reach']}"
        rice_value = format(item["score"], ".2g")
        lines.append(f"| {rank} | {md_code(item['name'])} | {item['reach']} | {item['workloads_text']} | {avg} | {item['proxy']:.2f} | {item['confidence']:.2f} | {item['effort']} | {rice_value} | {hist} | {evidence_text} |")
    if unscored:
        lines += ["", "### Awaiting comparable Linux evidence", "", "These inputs are present in the benchmark inventory, but none of their mapped workloads has a valid matching gate row for the relevant metric. They are pending, not zero-gap candidates.", "",
                  "| Algorithm or probe | Reach | Mapped workloads | Relevant metrics |", "| --- | ---: | --- | --- |"]
        for item in unscored:
            lines.append(f"| {md_code(item['name'])} | {item['reach']} | {item['workloads_text']} | {', '.join(sorted(item['metrics']))} |")

    lines += ["", "## Current gate observations", "", "Counts below are raw benchmark gate rows, not attributed primitive wins. Partial misses are observed against available references only; partial passes are not credited toward a pass total.", "", "| Suite | Mode | Metric | Pass, complete | Miss, complete | Partial miss | Partial pass, uncredited | Unavailable |", "| --- | --- | --- | ---: | ---: | ---: | ---: | ---: |"]
    groups = sorted({(suite, mode, metric) for suite, mode, metric, _ in mode_counts})
    for suite, mode, metric in groups:
        passed = mode_counts[(suite, mode, metric, "pass")]
        missed = mode_counts[(suite, mode, metric, "miss")]
        partial = mode_counts[(suite, mode, metric, "partial-miss")]
        partial_pass = mode_counts[(suite, mode, metric, "partial-pass-not-credited")]
        unavailable = mode_counts[(suite, mode, metric, "unavailable")]
        lines.append(f"| {suite} | {mode} | {metric} | {passed} | {missed} | {partial} | {partial_pass} | {unavailable} |")

    full_counts = Counter()
    for (suite, _, mode), metrics in workload_modes.items():
        rows = [metrics.get(metric) for metric in ("startup", "runtime", "rss")]
        statuses = [gate_status(row) if row is not None else "unavailable" for row in rows]
        if "unavailable" in statuses:
            full_counts[(suite, mode, "unavailable")] += 1
        elif any(status.startswith("partial-") for status in statuses):
            full_counts[(suite, mode, "partial")] += 1
        elif "miss" in statuses:
            full_counts[(suite, mode, "fail")] += 1
        else:
            full_counts[(suite, mode, "pass")] += 1
    lines += ["", "### Full workload mode checks", "", "A pass requires startup, runtime, and RSS to pass against complete reference sets.", "",
              "| Suite | Mode | Complete pass | Complete fail | Partial reference | Unavailable |", "| --- | --- | ---: | ---: | ---: | ---: |"]
    for suite, mode in sorted({(suite, mode) for suite, mode, _ in full_counts}):
        lines.append(f"| {suite} | {mode} | " + " | ".join(
            str(full_counts[(suite, mode, status)]) for status in ("pass", "fail", "partial", "unavailable")) + " |")

    raw_modes = ("no-jit", "default", "aot")
    raw_metrics = ("startup", "runtime", "rss")
    gate_lookup = {(row["suite"].lower(), slug(row["workload"]), row["mode"], row["metric"].lower()): row
                   for row in gate_rows}
    lines += ["", "## Per-workload gate cost ratios", "",
              "Each cell reports `Quench / reference` against the gate row’s recorded reference; lower is better. Bold ratios miss that row’s gate limit. `*` marks a partial-reference miss (a lower bound), `†` a partial-reference pass (uncredited), and `—` an unavailable comparison.", ""]
    for suite, title in (("js", "JavaScript"), ("lua", "Lua")):
        workloads = sorted({slug(row["workload"]) for row in gate_rows if row["suite"].lower() == suite})
        if not workloads:
            continue
        columns = [f"{mode} {metric}" for mode in raw_modes for metric in raw_metrics]
        lines += ["", f"### {title} per-workload gate cost ratios", "",
                  "| Workload | " + " | ".join(columns) + " |",
                  "| --- | " + " | ".join("---:" for _ in columns) + " |"]
        for work in workloads:
            cells = []
            for mode in raw_modes:
                for metric in raw_metrics:
                    row = gate_lookup.get((suite, work, mode, metric))
                    cells.append(gate_ratio_text(row) if row else "—")
            lines.append("| " + work + " | " + " | ".join(cells) + " |")

    leaders = scored[:3]
    lines += ["", "## Leader evidence and next experiments", ""]
    if not leaders:
        lines.append("No comparable Linux gate rows are available yet.")
    for item in leaders:
        lines.append(f"### {md_code(item['name'])}")
        lines.append("")
        lines.append(f"Mapped to {item['workloads_text']}. The score uses {item['covered']} of {item['reach']} mapped workloads; its strongest selected evidence is:")
        lines.append("")
        for lang, work, row in sorted(item["picks"], key=lambda p: -p[2]["gap"])[:3]:
            partial_note = " (partial-reference lower bound)" if row["partial"] else ""
            lines.append(f"- {lang}:{work}, {row['mode']} {row['metric_norm']}: cost ratio {row['actual_f']:.2f} against limit {row['limit_f']:.2f}, gap {row['gap']:.0%}{partial_note}. Source: `{row['source']}`.")
        lines.append("")
        next_step = {
            "virtual-calls": "Build a short dispatch probe with one stable receiver class and method target, then an alternating-class case. Keep call count equal and inspect whether the projection removes lookup and type work without increasing guards.",
            "chain": "Relink one existing node while preserving identity and head/tail invariants. Compare repeated transfers with a no-allocation C probe to see whether a generalized relink path removes extra node allocation or copy work.",
            "vector-append": "Separate logical length from capacity in an append probe. Establish the growth rule, then test whether the capacity bound can be hoisted while preserving growth and allocation behavior.",
        }.get(item["name"], "Isolate this mapped operation in its existing C and language probe, verify equal work, then measure a 100/300-step slope and inspect generated cost before proposing a general QC change.")
        lines.append("Next experiment: " + next_step)
        lines.append("")

    if len(scored) > 1:
        # Sensitivity: halve direct-probe proxy weights; leave missing probes fixed.
        alternate = []
        for item in scored:
            scale = 0.5 if item["category"] == "primitive" else 1.0
            alternate.append((item["score"] * scale, item["name"]))
        alternate.sort(reverse=True)
        if alternate[0][1] != scored[0]["name"]:
            sensitivity = f"Halving all existing-probe proxy weights to 0.25 changes the leader from `{scored[0]['name']}` to `{alternate[0][1]}`."
        else:
            sensitivity = f"Halving all existing-probe proxy weights to 0.25 leaves `{scored[0]['name']}` first in this run; close ranks remain sensitive to effort and attribution assumptions."
        lines += ["## Sensitivity", "", sensitivity, "", "This is a prioritization sensitivity check, not new performance evidence.", ""]
    lines += ["## Reproduce", "", "From the repository root, regenerate and run the built-in score and coverage checks with:", "", "```sh", "python3 benches/rice.py --check", "```", "", "The generator reads the current inventory and Linux gate TSV; it does not execute benchmarks or rewrite algorithm notes.", ""]
    return "\n".join(lines), items, scored


def check_inputs(items, scored):
    rows = primitive_rows()
    names = [item["name"] for item in items if item["category"] == "primitive"]
    assert len(names) == len(rows), "primitive input rows were dropped or duplicated"
    assert len(set(names)) == len(names), "primitive names must be unique"
    assert all(item["reach"] > 0 for item in items if item["category"] == "primitive"), "every primitive needs a mapped workload"
    assert all(item["score"] is not None and item["reach"] >= item["covered"] for item in scored)
    coverage = {item["name"]: item["reach"] for item in items}
    assert coverage["chain"] == 4, "chain must include its three Lua workloads and JS Richards"
    assert coverage["vector-append"] == 5, "vector-append must include four Lua mappings and JS DeltaBlue"
    assert cost_gap(0.5, 0.5) == 0.0
    assert abs(cost_gap(1.0, 0.5) - 0.5) < 1e-12
    assert cost_gap(0.25, 0.5) == 0.0
    pass_case = score_item({"name": "score-test", "workloads": [("lua", "probe")],
                            "metrics": {"runtime"}, "proxy": 1.0, "confidence": 1.0,
                            "effort": 1, "category": "test"},
                           {("lua", "probe"): [{"metric_norm": "runtime", "gap": 0.0,
                                                   "partial": False}]})
    assert pass_case["covered"] == 1 and pass_case["avg_gap"] == 0 and pass_case["score"] == 0
    partial_pass = score_item({"name": "partial-test", "workloads": [("js", "probe")],
                               "metrics": {"runtime"}, "proxy": 1.0, "confidence": 1.0,
                               "effort": 1, "category": "test"},
                              {("js", "probe"): [{"metric_norm": "runtime", "gap": 0.0,
                                                    "partial": True}]})
    assert partial_pass["covered"] == 0 and partial_pass["score"] is None
    assert len({(lang, name) for item in items for lang, name in item["workloads"]}) >= 22


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="validate scoring and complete inventory coverage")
    parser.add_argument("--gates", type=Path, default=GATES, help="Linux gates TSV (default: benches/numbers/linux-gates.tsv)")
    args = parser.parse_args()
    try:
        gate_rows, evidence = load_gates(args.gates)
        rendered, items, scored = render(gate_rows, evidence)
        if args.check:
            check_inputs(items, scored)
        OUTPUT.write_text(rendered)
        print(f"wrote {OUTPUT.relative_to(ROOT)} ({len(items)} rows, {len(scored)} scored)")
    except (AssertionError, FileNotFoundError, ValueError) as error:
        print(f"rice: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
