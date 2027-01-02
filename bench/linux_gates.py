#!/usr/bin/env python3
"""Normalize AWFY board logs into the Linux gates TSV used by RICE."""

import argparse
import csv
from decimal import Decimal
import hashlib
import re
import subprocess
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


def raw_candidate(path, workload, mode, js=False):
    """Return one consistent raw candidate measurement, or None if absent."""
    suffix = "-js-" if js else "-"
    expected = workload + suffix + mode
    rows = []
    for number, line in enumerate(path.read_text(errors="replace").splitlines(), 1):
        match = MEASURE.match(line)
        if match and match["label"] == expected:
            rows.append((number, tuple(match[field] for field in ("start", "run", "rss"))))
    if not rows:
        return None
    values = {row[1] for row in rows}
    if len(values) != 1:
        locations = ",".join(str(number) for number, _ in rows)
        raise ValueError(f"{path}: conflicting {workload} {mode} candidate rows at lines {locations}")
    return next(iter(values))


def logged_input_hashes(path, suite, workload):
    """Read exact input hashes emitted by newer board runs; old logs have none."""
    if not path or not path.exists():
        return {}
    lines = path.read_text(errors="replace").splitlines()
    prefix = f"input-sha256 {workload} "
    metadata = [line for line in lines if line.startswith(prefix)]
    if suite == "lua":
        pattern = re.compile(rf"^input-sha256 {re.escape(workload)} ([0-9a-f]{{64}})$")
        found = {m.group(1) for line in metadata if (m := pattern.match(line))}
        if metadata and not found:
            raise ValueError(f"{path}: malformed input hash for {workload}")
        if len(found) > 1:
            raise ValueError(f"{path}: conflicting input hashes for {workload}")
        return {"startup": next(iter(found)), "full": next(iter(found))} if found else {}
    pattern = re.compile(
        rf"^input-sha256 {re.escape(workload)} full=([0-9a-f]{{64}}) "
        rf"startup=([0-9a-f]{{64}}) aot=([0-9a-f]{{64}})$")
    found = {(m.group(1), m.group(2), m.group(3)) for line in metadata if (m := pattern.match(line))}
    if metadata and not found:
        raise ValueError(f"{path}: malformed input hash for {workload}")
    if len(found) > 1:
        raise ValueError(f"{path}: conflicting input hashes for {workload}")
    if not found:
        return {}
    full, startup, aot = next(iter(found))
    return {"startup": startup, "full": full, "aot": aot}


def strict_mode_order(suite, workload, measurements, work_signatures, input_hashes=None):
    """Return independent raw-cost AOT < default and default < no-JIT checks."""
    out = []
    input_hashes = input_hashes or {}
    transitions = (("aot", "default"), ("default", "no-jit"))
    for metric, index, unit in (("startup", 0, "ns"), ("runtime", 1, "ns"), ("rss", 2, "bytes")):
        values = {mode: measurements.get(mode) for mode in MODES}
        works = {mode: work_signatures.get(mode, {}).get(metric) for mode in MODES}
        results = []
        deltas = []
        for left, right in transitions:
            if values[left] is None or values[right] is None or not works[left] or not works[right]:
                results.append("missing")
                deltas.append("")
            elif works[left] != works[right]:
                results.append("unequal-work")
                deltas.append("")
            else:
                left_n = Decimal(values[left][index])
                right_n = Decimal(values[right][index])
                if left_n <= 0 or right_n <= 0:
                    results.append("invalid")
                    deltas.append("")
                else:
                    results.append("pass" if left_n < right_n else "fail")
                    deltas.append((right_n / left_n - 1) * 100)
        if all(result == "pass" for result in results):
            overall = "pass"
        elif "fail" in results:
            overall = "fail"
        elif "invalid" in results:
            overall = "invalid"
        elif "unequal-work" in results:
            overall = "unequal-work"
        else:
            overall = "missing"
        values_out = [values[m][index] if values[m] is not None else "" for m in ("aot", "default", "no-jit")]
        work_out = [works[m] or "" for m in ("aot", "default", "no-jit")]
        file_out = []
        for mode in ("aot", "default", "no-jit"):
            key = "aot" if mode == "aot" else "startup" if metric == "startup" else "full"
            hashes = input_hashes.get(mode, {})
            file_out.append(hashes.get(key) or (hashes.get("full", "") if mode == "aot" else ""))
        out.append((suite, workload, metric, *values_out, *deltas, *results,
                    unit, *work_out, *file_out, overall))
    return out


def _git_file(root, revision, relative):
    try:
        return subprocess.check_output(
            ["git", "-C", str(root), "show", f"{revision}:{relative}"],
            stderr=subprocess.DEVNULL)
    except subprocess.CalledProcessError as error:
        raise ValueError(f"cannot identify workload input {revision}:{relative}") from error


def work_signatures(root, suite, workload, revisions, input_hashes=None):
    """Pin each measured mode to its source revision and exact driver work shape."""
    root = Path(root)
    input_hashes = input_hashes or {}
    out = {mode: {} for mode in MODES}
    for mode in MODES:
        revision = revisions.get(mode, "")
        if not revision:
            continue
        if suite == "lua":
            manifest = _git_file(root, revision, "bench/awfy/programs.txt")
            line = next((line for line in manifest.decode().splitlines()
                         if line.split() and line.split()[0] == workload), None)
            if line is None:
                raise ValueError(f"{revision}: no Lua AWFY work definition for {workload}")
            driver = b"".join(_git_file(root, revision, path) for path in
                               ("bench/awfy/board.py", "bench/goals.py", "bench/awfy/bundle"))
            protocol = hashlib.sha256(manifest + b"\0" + line.encode() + b"\0" + driver).hexdigest()
            source = input_hashes.get(mode, {}).get("full")
            source = "sha256:" + source if source else "protocol-only:" + protocol
            startup_source = input_hashes.get(mode, {}).get("startup") or source
            startup_shape = "candidate-arg=0;" + line
            full_shape = "candidate-arg=1;" + line
        else:
            driver = _git_file(root, revision, "bench/v8v7.py")
            protocol = f"v8v7-protocol-only:{workload}:one-run-per-case"
            source = input_hashes.get(mode, {}).get("full")
            source = "sha256:" + source if source else (
                "protocol-only:" + hashlib.sha256(driver).hexdigest())
            startup_source = input_hashes.get(mode, {}).get("startup") or source
            startup_shape = "start-source;zero-v7-cases"
            full_shape = protocol
        out[mode]["startup"] = f"{revision}:{startup_source}:start:{startup_shape}"
        out[mode]["runtime"] = f"{revision}:{source}:full:{full_shape}"
        out[mode]["rss"] = f"{revision}:{source}:full:{full_shape}"
    return out



def _lua_mode_log(root, workload, mode, aot_logs):
    mode_dir = root / mode
    if mode_dir.is_dir():
        path = mode_dir / f"{workload}.log"
    elif mode == "aot":
        path = aot_logs / f"{workload}.log"
    else:
        path = root / f"{workload}.log"
    return path if path.exists() else None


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
    parser.add_argument("--mode-order-output", type=Path,
                        help="optional raw AOT < default < no-JIT transition report")
    parser.add_argument("--mode-order-summary", type=Path,
                        help="optional per-workload combined external/mode-order summary")
    args = parser.parse_args()
    rows = []
    mode_order_requested = bool(args.mode_order_output or args.mode_order_summary)
    order_measurements = {"lua": {}, "js": {}}
    order_revisions = {"lua": {}, "js": {}}
    order_paths = {"lua": {}, "js": {}}
    order_workloads = {"lua": set(), "js": set()}
    aot_overrides = {}
    if args.js_aot_logs:
        for path in sorted(args.js_aot_logs.glob("board-*.log")):
            if path.stem.endswith("-valid-refs"):
                continue
            workload = path.stem.removeprefix("board-")
            if workload in aot_overrides:
                parser.error(f"multiple JS AOT override logs for {workload}")
            aot_overrides[workload] = path

    lua_workloads = {path.stem for path in args.lua_logs.glob("*.log")}
    for mode in MODES:
        mode_dir = args.lua_logs / mode
        if mode_dir.is_dir():
            lua_workloads.update(path.stem for path in mode_dir.glob("*.log"))
    lua_workloads.update(path.stem for path in args.lua_aot_logs.glob("*.log"))
    for workload in sorted(lua_workloads):
        if mode_order_requested:
            order_workloads["lua"].add(workload)
        for mode in MODES:
            path = _lua_mode_log(args.lua_logs, workload, mode, args.lua_aot_logs)
            if path is None:
                continue
            rows.extend(rows_from_log(path, "lua", workload, mode, args.baseline))
            if mode_order_requested:
                raw = raw_candidate(path, workload, mode)
                if raw is not None:
                    order_measurements["lua"].setdefault(workload, {})[mode] = raw
                    order_revisions["lua"].setdefault(workload, {})[mode] = args.baseline
                    order_paths["lua"].setdefault(workload, {})[mode] = path

    seen_js_workloads = set()
    js_baseline = args.js_baseline or args.baseline
    for source_path in sorted(args.js_logs.glob("board-*.log")):
        if source_path.stem.endswith("-valid-refs"):
            continue
        path = source_path
        workload = path.stem.removeprefix("board-").removesuffix("-valid-refs")
        seen_js_workloads.add(workload)
        if mode_order_requested:
            order_workloads["js"].add(workload)
        failures = {mode: failed_engines(source_path, workload, mode) for mode in MODES}
        valid = path.with_name(path.stem + "-valid-refs.log")
        for mode in ("no-jit", "default"):
            mode_path = preferred_js_mode_path(path, valid, workload, mode)
            rows.extend(rows_from_log(mode_path, "js", workload, mode,
                                      js_baseline, js=True, missing_refs=failures[mode]))
            if mode_order_requested:
                raw = raw_candidate(mode_path, workload, mode, js=True)
                if raw is not None:
                    order_measurements["js"].setdefault(workload, {})[mode] = raw
                    order_revisions["js"].setdefault(workload, {})[mode] = js_baseline
                    order_paths["js"].setdefault(workload, {})[mode] = mode_path
        if workload in aot_overrides:
            override = aot_overrides[workload]
            override_refs = js_aot_refs(override, workload)
            validate_js_aot_override(override, workload, override_refs)
            rows.extend(rows_from_log(override, "js", workload, "aot",
                                      args.js_aot_baseline or js_baseline, js=True))
            if mode_order_requested:
                raw = raw_candidate(override, workload, "aot", js=True)
                if raw is not None:
                    order_measurements["js"].setdefault(workload, {})["aot"] = raw
                    order_revisions["js"].setdefault(workload, {})["aot"] = args.js_aot_baseline or js_baseline
                    order_paths["js"].setdefault(workload, {})["aot"] = override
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
            if mode_order_requested:
                raw = raw_candidate(aot_path, workload, "aot", js=True)
                if raw is not None:
                    order_measurements["js"].setdefault(workload, {})["aot"] = raw
                    order_revisions["js"].setdefault(workload, {})["aot"] = js_baseline
                    order_paths["js"].setdefault(workload, {})["aot"] = aot_path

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

    order_rows = []
    if args.mode_order_output or args.mode_order_summary:
        for suite in ("lua", "js"):
            for workload in sorted(order_workloads[suite]):
                revisions = order_revisions[suite].get(workload, {})
                paths = order_paths[suite].get(workload, {})
                input_hashes = {mode: logged_input_hashes(path, suite, workload)
                                for mode, path in paths.items()}
                try:
                    signatures = work_signatures(Path.cwd(), suite, workload,
                                                 revisions, input_hashes) if revisions else {}
                except ValueError:
                    signatures = {}
                order_rows.extend(strict_mode_order(
                    suite, workload, order_measurements[suite].get(workload, {}), signatures, input_hashes))
    order_header = ("suite", "workload", "metric", "aot_raw", "default_raw", "no_jit_raw",
                    "default_vs_aot_percent", "no_jit_vs_default_percent",
                    "aot_lt_default", "default_lt_no_jit", "unit",
                    "aot_work", "default_work", "no_jit_work",
                    "aot_input_sha256", "default_input_sha256", "no_jit_input_sha256", "overall")
    if args.mode_order_output:
        with args.mode_order_output.open("w") as stream:
            writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
            writer.writerow(order_header)
            writer.writerows(order_rows)
    if args.mode_order_summary:
        with args.mode_order_summary.open("w") as stream:
            writer = csv.writer(stream, delimiter="\t", lineterminator="\n")
            writer.writerow(("suite", "workload", "mode_order", "external_gates", "overall"))
            for suite in ("lua", "js"):
                for workload in sorted(order_workloads[suite]):
                    measured = [row for row in order_rows if row[0] == suite and row[1] == workload]
                    statuses = [row[-1] for row in measured]
                    mode_status = ("pass" if len(statuses) == 3 and all(s == "pass" for s in statuses)
                                   else "fail" if "fail" in statuses or "invalid" in statuses
                                   else "unequal-work" if "unequal-work" in statuses
                                   else "missing")
                    ext = [row for row in rows if row[0] == suite and row[1] == workload]
                    if len(ext) != len(MODES) * len(METRICS) or any(row[9] != "measured" for row in ext):
                        external = "missing"
                    elif any("missing_ref=" in row[10] for row in ext):
                        external = "incomplete"
                    elif any(float(row[4]) > float(row[6]) for row in ext):
                        external = "fail"
                    else:
                        external = "pass"
                    overall = "pass" if mode_status == external == "pass" else (
                        "fail" if "fail" in (mode_status, external) else "missing")
                    writer.writerow((suite, workload, mode_status, external, overall))

    for transition, index in (("aot_lt_default", 8), ("default_lt_no_jit", 9)):
        counts = {status: sum(row[index] == status for row in order_rows)
                  for status in ("pass", "fail", "missing", "unequal-work", "invalid")}
        if order_rows:
            print(f"{transition}: " + " ".join(f"{key}={value}" for key, value in counts.items()), file=sys.stderr)
    if order_rows:
        overall = {status: sum(row[-1] == status for row in order_rows)
                   for status in ("pass", "fail", "missing", "unequal-work", "invalid")}
        print("mode-order rows: " + " ".join(f"{key}={value}" for key, value in overall.items()), file=sys.stderr)


if __name__ == "__main__":
    main()
