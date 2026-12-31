#!/usr/bin/env python3
"""Normalize AWFY board logs into the Linux gates TSV used by RICE."""

import argparse
import csv
import re
from pathlib import Path
import sys

MODES = ("no-jit", "default", "aot")
METRICS = ("startup", "runtime", "rss")
FIELDS = {
    "startup": ("start", 0.75),
    "runtime": ("run", 0.5),
    "rss": ("rss", None),
}
MEASURE = re.compile(
    r"^(?P<label>\S+) ref(?P<index>\d+) (?P<command>.*?) "
    r"start-ns=(?P<start>[\d.]+) limit=(?P<start_limit>[\d.]+)"
    r".*?run-ns=(?P<run>[\d.]+) limit=(?P<run_limit>[\d.]+)"
    r".*?rss-bytes=(?P<rss>[\d.]+) limit=(?P<rss_limit>[\d.]+)"
)
def engine(command):
    command = command.lower()
    for pattern, name in ((r"(?:^|[/\\])[^/\\\s]+-dynamic(?:$|\s)", "native-c-dynamic"),
                         (r"(?:^|[/\\])[^/\\\s]+-static(?:$|\s)", "native-c-static"),
                         ("quickjs", "quickjs"), ("/qjs", "quickjs"),
                         ("luajit", "luajit"), ("lua-5.5", "lua-5.5"),
                         ("/src/lua", "lua-5.5"), ("bun-aot", "bun-aot"),
                         ("/bun", "bun"), ("node", "node"),
                         ("awfy-cpp", "c++")):
        if re.search(pattern, command):
            return name
    return "unknown"


def failed_engines(path, workload, mode):
    found = []
    for number, line in enumerate(path.read_text(errors="replace").splitlines(), 1):
        if (line.startswith(f"{workload} {mode} ")
                and "status 256, verification failed" in line):
            found.append((engine(line), number))
    return found


def rows_from_log(path, suite, workload, mode, baseline, js=False,
                  missing_refs=(), native_missing=False):
    lines = path.read_text(errors="replace").splitlines()
    refs = []
    for number, line in enumerate(lines, 1):
        match = MEASURE.match(line)
        if not match:
            continue
        suffix = "-js-" if js else "-"
        expected = workload + suffix + mode
        if match["label"] == expected:
            refs.append((number, line, match))
    if not refs:
        if js and mode == "aot":
            missing = "native C/C++"
            if missing_refs:
                missing += "," + ",".join(name for name, _ in missing_refs)
            source = f"{path.name};missing_ref={missing};failure-lines=" + ",".join(
                str(number) for _, number in missing_refs)
            return [(suite, workload, mode, metric, "", "", "", "ratio",
                     baseline, "missing", source) for metric in METRICS]
        return []

    rss_share = 0.25 if suite == "js" and mode != "aot" else 0.75
    out = []
    for metric in METRICS:
        field, share = FIELDS[metric]
        if metric == "rss":
            share = rss_share
        candidates = []
        for number, line, match in refs:
            actual = float(match[field])
            limit = float(match[field + "_limit"])
            candidates.append((actual * share / limit, limit, actual, number, line))
        ratio, raw_limit, raw_actual, number, limiting_line = max(candidates)
        limit_ratio = share
        ref_actual = raw_limit / share
        ref_numbers = ",".join(str(row[0]) for row in refs)
        limiting_ref = next(row for row in refs if row[0] == number)
        limiting_engine = engine(limiting_ref[2]["command"])
        source = (f"{path.name}:{number};ref-lines={ref_numbers};"
                  f"limiter={limiting_engine};reference={ref_actual:g}")
        if missing_refs:
            failure_file = path.name.replace("-valid-refs.log", ".log")
            source += ";missing_ref=" + ",".join(
                f"{name}@{failure_file}:{missing_line}" for name, missing_line in missing_refs)
        if native_missing:
            source += ";missing_ref=native C/C++"
        out.append((suite, workload, mode, metric, ratio, 1, limit_ratio,
                    "ratio", baseline, "measured", source))
    return out


def validate_js_aot_override(path, workload, refs):
    lines = path.read_text(errors="replace").splitlines()
    if not any(line.startswith(f"{workload} aot ok ") for line in lines):
        raise ValueError(f"{path}: missing successful {workload} AOT verification")
    if any("verification failed" in line or "status 256" in line for line in lines):
        raise ValueError(f"{path}: contains a failed reference or candidate check")
    if not any("bun-aot" in line and "compile" in line for line in lines):
        raise ValueError(f"{path}: missing successful Bun AOT compile record")
    labels = {engine(match["command"]) for _, _, match in refs}
    native = labels & {"native-c-dynamic", "native-c-static", "c++"}
    if not native:
        raise ValueError(f"{path}: missing a recognized native C/C++ reference")
    if "bun-aot" not in labels:
        raise ValueError(f"{path}: missing Bun AOT reference")
    candidates = {(match["start"], match["run"], match["rss"])
                  for _, _, match in refs}
    if len(candidates) != 1:
        raise ValueError(f"{path}: reference rows contain mismatched candidate measurements")

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("lua_logs", type=Path)
    parser.add_argument("lua_aot_logs", type=Path)
    parser.add_argument("js_logs", type=Path)
    parser.add_argument("--baseline", required=True)
    parser.add_argument("--js-baseline",
                        help="source commit for JavaScript suite rows (defaults to --baseline)")
    parser.add_argument("--js-aot-logs", type=Path,
                        help="optional newer board-*.log inputs that replace JS AOT rows")
    parser.add_argument("--js-aot-baseline",
                        help="source commit for the optional JS AOT inputs (defaults to --baseline)")
    parser.add_argument("-o", "--output", type=Path, default=Path("-"))
    args = parser.parse_args()
    rows = []
    aot_overrides = {}
    if args.js_aot_logs:
        for path in sorted(args.js_aot_logs.glob("board-*.log")):
            if path.stem.endswith("-valid-refs"):
                continue
            workload = path.stem.removeprefix("board-")
            if workload in aot_overrides:
                parser.error(f"multiple JS AOT override logs for {workload}")
            aot_overrides[workload] = path

    for path in sorted(args.lua_logs.glob("*.log")):
        workload = path.stem
        for mode in ("no-jit", "default"):
            rows.extend(rows_from_log(path, "lua", workload, mode, args.baseline))
    for path in sorted(args.lua_aot_logs.glob("*.log")):
        rows.extend(rows_from_log(path, "lua", path.stem, "aot", args.baseline))

    seen_js_workloads = set()
    js_baseline = args.js_baseline or args.baseline
    for source_path in sorted(args.js_logs.glob("board-*.log")):
        if source_path.stem.endswith("-valid-refs"):
            continue
        path = source_path
        workload = path.stem.removeprefix("board-").removesuffix("-valid-refs")
        seen_js_workloads.add(workload)
        failures = {mode: failed_engines(source_path, workload, mode) for mode in MODES}
        valid = path.with_name(path.stem + "-valid-refs.log")
        no_jit_default = valid if valid.exists() else path
        for mode in ("no-jit", "default"):
            rows.extend(rows_from_log(no_jit_default, "js", workload, mode,
                                      js_baseline, js=True, missing_refs=failures[mode]))
        if workload in aot_overrides:
            override = aot_overrides[workload]
            override_refs = []
            for number, line in enumerate(override.read_text(errors="replace").splitlines(), 1):
                match = MEASURE.match(line)
                if match and match["label"] == workload + "-js-aot":
                    override_refs.append((number, line, match))
            validate_js_aot_override(override, workload, override_refs)
            rows.extend(rows_from_log(override, "js", workload, "aot",
                                      args.js_aot_baseline or js_baseline, js=True))
        else:
            rows.extend(rows_from_log(path, "js", workload, "aot", js_baseline,
                                      js=True, missing_refs=failures["aot"], native_missing=True))

    missing_overrides = set(aot_overrides) - seen_js_workloads
    if missing_overrides:
        parser.error("JS AOT overrides without baseline workloads: " + ", ".join(sorted(missing_overrides)))

    header = ("suite", "workload", "mode", "metric", "actual", "reference",
              "limit", "unit", "baseline", "status", "source")
    dest = None if str(args.output) == "-" else args.output.open("w")
    try:
        writer = csv.writer(dest or sys.stdout, delimiter="\t", lineterminator="\n")
        writer.writerow(header)
        for row in rows:
            writer.writerow([format(x, ".12g") if isinstance(x, float) else x for x in row])
    finally:
        if dest:
            dest.close()


if __name__ == "__main__":
    main()
