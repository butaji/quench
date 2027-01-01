#!/usr/bin/env python3
"""Normalize AWFY board logs into the Linux gates TSV used by RICE."""

import argparse
import csv
import re
from pathlib import Path
import sys
from goals import performance_shares

MODES = ("no-jit", "default", "aot")
METRICS = ("startup", "runtime", "rss")
FIELDS = {
    "startup": "start",
    "runtime": "run",
    "rss": "rss",
}
# These are the references the Linux gates compare against. Keep the mode
# distinction explicit: Node with --jitless is a separate no-JIT reference.
EXPECTED = {
    "lua": {
        "no-jit": {"lua-5.5", "luajit-no-jit"},
        "default": {"luajit"},
        "aot": {"c++"},
    },
    "js": {
        "no-jit": {"node-no-jit", "quickjs", "bun-no-jit"},
        "default": {"node", "bun"},
        "aot": {"native-c", "bun-aot"},
    },
}
MEASURE = re.compile(
    r"^(?P<label>\S+) ref(?P<index>\d+) (?P<command>.*?) "
    r"start-ns=(?P<start>[\d.]+) limit=(?P<start_limit>[\d.]+)"
    r".*?run-ns=(?P<run>[\d.]+) limit=(?P<run_limit>[\d.]+)"
    r".*?rss-bytes=(?P<rss>[\d.]+) limit=(?P<rss_limit>[\d.]+)"
)
def engine(command):
    command = command.lower()
    if "node" in command and "--jitless" in command:
        return "node-no-jit"
    if "bun" in command and "bun_jsc_usejit=0" in command:
        return "bun-no-jit"
    if "luajit" in command and "-joff" in command:
        return "luajit-no-jit"
    for pattern, name in ((r"(?:^|[/\\])[^/\\\s]+-dynamic(?:-[^/\\\s]+)?(?:$|\s)", "native-c-dynamic"),
                         (r"(?:^|[/\\])[^/\\\s]+-static(?:-[^/\\\s]+)?(?:$|\s)", "native-c-static"),
                         ("quickjs", "quickjs"), ("/qjs", "quickjs"),
                         ("luajit", "luajit"), ("lua-5.5", "lua-5.5"),
                         ("/src/lua", "lua-5.5"), ("bun-aot", "bun-aot"),
                         ("/bun", "bun"), ("node", "node"),
                         ("awfy-cpp", "c++")):
        if re.search(pattern, command):
            return name
    return "unknown"


def has_reference(expected, labels):
    if expected in ("native-c", "c++"):
        return bool(labels & {"native-c-dynamic", "native-c-static", "c++"})
    return expected in labels


def expected_reference(suite, mode, command):
    found = engine(command)
    return any(has_reference(item, {found}) for item in EXPECTED[suite][mode])


def failed_engines(path, workload, mode):
    found = []
    for number, line in enumerate(path.read_text(errors="replace").splitlines(), 1):
        if (line.startswith(f"{workload} {mode} ")
                and "status 256, verification failed" in line):
            found.append((engine(line), number))
    return found


def matching_refs(path, suite, workload, mode, js=False):
    lines = path.read_text(errors="replace").splitlines()
    refs = []
    for number, line in enumerate(lines, 1):
        match = MEASURE.match(line)
        if not match:
            continue
        suffix = "-js-" if js else "-"
        expected = workload + suffix + mode
        if match["label"] == expected and expected_reference(suite, mode, match["command"]):
            refs.append((number, line, match))
    return refs


def rows_from_log(path, suite, workload, mode, baseline, js=False,
                  missing_refs=()):
    refs = matching_refs(path, suite, workload, mode, js)
    if not refs:
        missing = sorted(item for item in EXPECTED[suite][mode] if not has_reference(item, set()))
        missing.extend(name for name, _ in missing_refs)
        source = f"{path.name};missing_ref=" + ",".join(dict.fromkeys(missing or ["all references"]))
        source += ";failure-lines=" + ",".join(str(number) for _, number in missing_refs)
        return [(suite, workload, mode, metric, "", "", "", "ratio",
                 baseline, "missing", source) for metric in METRICS]

    shares = performance_shares(suite, mode)
    out = []
    for metric in METRICS:
        field = FIELDS[metric]
        share = shares[metric]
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
        present = {engine(row[2]["command"]) for row in refs}
        missing_labels = {item for item in EXPECTED[suite][mode] if not has_reference(item, present)}
        missing_labels.update(name for name, _ in missing_refs)
        if missing_refs:
            failure_file = path.name.replace("-valid-refs.log", ".log")
            locations = {name: f"{name}@{failure_file}:{missing_line}" for name, missing_line in missing_refs}
            source += ";missing_ref=" + ",".join(locations.get(name, name) for name in sorted(missing_labels))
        elif missing_labels:
            source += ";missing_ref=" + ",".join(sorted(missing_labels))
        out.append((suite, workload, mode, metric, ratio, 1, limit_ratio,
                    "ratio", baseline, "measured", source))
    return out


def validate_js_aot_override(path, workload, refs, strict_refs=True):
    lines = path.read_text(errors="replace").splitlines()
    if not any(line.startswith(f"{workload} aot ok ") for line in lines):
        raise ValueError(f"{path}: missing successful {workload} AOT verification")
    failed_aot = [line for line in lines if line.startswith(f"{workload} aot ") and
                  ("verification failed" in line or "status 256" in line)]
    if strict_refs and failed_aot:
        raise ValueError(f"{path}: contains a failed reference or candidate check")
    labels = {engine(match["command"]) for _, _, match in refs}
    if (strict_refs or "bun-aot" in labels) and not any(
            "bun-aot" in line and "compile" in line for line in lines):
        raise ValueError(f"{path}: missing successful Bun AOT compile record")
    missing = {item for item in EXPECTED["js"]["aot"] if not has_reference(item, labels)}
    if strict_refs and missing:
        raise ValueError(f"{path}: missing references: {', '.join(sorted(missing))}")
    candidates = {(match["start"], match["run"], match["rss"])
                  for _, _, match in refs}
    if len(candidates) > 1 or (strict_refs and len(candidates) != 1):
        raise ValueError(f"{path}: reference rows contain mismatched candidate measurements")


def js_aot_refs(path, workload):
    refs = []
    for number, line in enumerate(path.read_text(errors="replace").splitlines(), 1):
        match = MEASURE.match(line)
        if match and match["label"] == workload + "-js-aot":
            refs.append((number, line, match))
    return refs


def js_mode_engines(path, workload, mode):
    return {engine(row[2]["command"])
            for row in matching_refs(path, "js", workload, mode, js=True)}


def preferred_js_mode_path(primary, valid, workload, mode):
    if not valid.exists():
        return primary
    primary_engines = js_mode_engines(primary, workload, mode)
    valid_engines = js_mode_engines(valid, workload, mode)
    # Keep the established valid-ref log on ties; prefer the primary only when
    # it contains every valid-ref engine plus at least one more.
    return primary if valid_engines < primary_engines else valid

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
        for mode in ("no-jit", "default"):
            mode_path = preferred_js_mode_path(path, valid, workload, mode)
            rows.extend(rows_from_log(mode_path, "js", workload, mode,
                                      js_baseline, js=True, missing_refs=failures[mode]))
        if workload in aot_overrides:
            override = aot_overrides[workload]
            override_refs = js_aot_refs(override, workload)
            validate_js_aot_override(override, workload, override_refs)
            rows.extend(rows_from_log(override, "js", workload, "aot",
                                      args.js_aot_baseline or js_baseline, js=True))
        else:
            aot_path = path
            aot_refs = js_aot_refs(aot_path, workload)
            if not aot_refs and valid.exists():
                fallback_refs = js_aot_refs(valid, workload)
                if fallback_refs:
                    aot_path, aot_refs = valid, fallback_refs
            validate_js_aot_override(aot_path, workload, aot_refs, strict_refs=False)
            rows.extend(rows_from_log(aot_path, "js", workload, "aot", js_baseline,
                                      js=True, missing_refs=failures["aot"]))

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
