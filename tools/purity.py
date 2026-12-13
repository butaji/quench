#!/usr/bin/env python3
"""Purity table for Quench: counts each kind of remaining debt and holds it to tools/purity.baseline.

Usage: tools/purity.py [--ir-log FILE] [--record]
Every row targets 0 and only shrinks. Exit 0: no row above its baseline. Exit 1: a RISE. Exit 2: an input
cannot be read. Exit 4: --record refused, because a recorded row would go up.
"""
import argparse
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BASELINE = ROOT / "tools" / "purity.baseline"
IR_BASELINE = ROOT / "tools" / "ir-gate.baseline"
STAGED = ROOT / "crates" / "quench-runtime" / "src" / "staged"
OTHER_DEBT = ["core_check_debt", "fixpoint_debt", "meaning_debt", "semantics_debt", "stage_debt"]
GATE_CRATES = ["quench-runtime", "quench-runtime-engine", "quench-compiled"]
MODE_RE = re.compile(r"\btiers_run\b|\btier_may_run\(|\bruns_native\(\)|\bNARROW_RUNS\b|\bset_narrow_runs\b"
                     r"|\btier_runs\(|\btiers_allowed\(|\bmode\.compiles\(\)|\bspeculation_allowed\(\)")
HAND_RE = re.compile("HAND-WRITTEN")
EMIT_RE = re.compile(re.escape(".ins()."))
OP_RE = re.compile(r"\bOp::[A-Z]")
IGNORED_FIXTURES = {"jones", "checks", "bjit-exits"}
MODES = ("no-jit", "b-jit", "u-jit", "default", "aot")
TOP = 10


def rel(path):
    return path.relative_to(ROOT).as_posix()


def total_of(path):
    """The integer on a debt file's `# total` line, or None when the file has none."""
    match = re.search(r"^# total (\d+)", path.read_text(), re.M)
    return int(match.group(1)) if match else None


def derivation_debt():
    total = total_of(STAGED / "derivation_debt.txt")
    if total is None:
        raise ValueError("derivation_debt.txt has no # total line")
    return total, []


def other_debt():
    details, total = [], 0
    for name in OTHER_DEBT:
        count = total_of(STAGED / f"{name}.txt")
        shown = "no # total line" if count is None else count
        details.append(f"other_debt {name}.txt: {shown}")
        total += count or 0
    return total, details


def rs_files(dirs):
    for directory in dirs:
        yield from sorted(directory.rglob("*.rs"))


def is_test(path):
    name = rel(path)
    return "/tests/" in name or "core_tests" in name or name.endswith("tests.rs")


def is_closed(path):
    return path.name == "closed_code.rs" or "closed_code" in rel(path).split("/")


def count_lines(paths, regex, skip_comments=True):
    """Lines matching regex across paths: (total, {relative path: count}). Comment lines are skipped on request."""
    total, per_file = 0, {}
    for path in paths:
        count = 0
        for line in path.read_text(errors="replace").splitlines():
            if skip_comments and line.lstrip().startswith("//"):
                continue
            count += bool(regex.search(line))
        if count:
            per_file[rel(path)] = count
            total += count
    return total, per_file


def top_lines(per_file, row):
    ranked = sorted(per_file.items(), key=lambda item: (-item[1], item[0]))[:TOP]
    return [f"{row} {name}: {count}" for name, count in ranked]


def mode_gates():
    dirs = [ROOT / "crates" / crate / "src" for crate in GATE_CRATES]
    total, per_file = count_lines([p for p in rs_files(dirs) if not is_test(p)], MODE_RE)
    return total, top_lines(per_file, "mode_gates")


def hand_written():
    dirs = [ROOT / "crates" / crate / "src" for crate in GATE_CRATES]
    total, _ = count_lines(rs_files(dirs), HAND_RE, skip_comments=False)
    return total, []


def direct_emitters():
    dirs = sorted((ROOT / "crates").glob("*/src"))
    total, per_file = count_lines([p for p in rs_files(dirs) if not is_closed(p)], EMIT_RE)
    return total, top_lines(per_file, "direct_emitters")


def aot_hand_ops():
    total, _ = count_lines(rs_files([ROOT / "crates" / "quench" / "src" / "aot"]), OP_RE)
    return total, []


def read_ir(path):
    """Values of `name mode value` lines in an ir-gate baseline or log: {(name, mode): value}."""
    values = {}
    for line in path.read_text().splitlines():
        parts = line.split()
        if len(parts) == 3 and parts[2].isdigit():
            values[(parts[0], parts[1])] = int(parts[2])
    return values


def order_violations(values, name):
    """Broken tier-order links of one fixture (the ir-gate ORDER rule)."""
    v = {mode: values[(name, mode)] for mode in MODES if (name, mode) in values}
    bad = int("b-jit" in v and "no-jit" in v and v["b-jit"] > v["no-jit"])
    bad += int("u-jit" in v and "b-jit" in v and v["u-jit"] > v["b-jit"])
    bad += int("aot" in v and "u-jit" in v and v["aot"] > v["u-jit"])
    tiers = [v[mode] for mode in ("no-jit", "b-jit", "u-jit") if mode in v]
    bad += int("default" in v and bool(tiers) and v["default"] > min(tiers))
    return bad


def tier_order(ir_log):
    if ir_log:
        lines = ir_log.read_text().splitlines()
        return sum(line.startswith("ORDER ") for line in lines), []
    values = {key: val for key, val in read_ir(IR_BASELINE).items()
              if key[0] not in IGNORED_FIXTURES and ":" not in key[1]}
    return sum(order_violations(values, name) for name in {name for name, _ in values}), []


def jones_residual(ir_log):
    values = read_ir(ir_log or IR_BASELINE)
    jones = values.get(("jones", "total"), 0)
    checks = values.get(("checks", "total"), 0)
    details = [f"jones_residual jones total {jones}", f"jones_residual checks total {checks}"]
    return jones + checks, details


def measure(ir_log):
    """Every row as (name, now, detail lines), in table order."""
    return [
        ("derivation_debt", *derivation_debt()),
        ("other_debt", *other_debt()),
        ("mode_gates", *mode_gates()),
        ("hand_written", *hand_written()),
        ("direct_emitters", *direct_emitters()),
        ("aot_hand_ops", *aot_hand_ops()),
        ("tier_order", *tier_order(ir_log)),
        ("jones_residual", *jones_residual(ir_log)),
    ]


def read_baseline():
    """The recorded `name value` lines, or None when tools/purity.baseline does not exist."""
    if not BASELINE.exists():
        return None
    recorded = {}
    for line in BASELINE.read_text().splitlines():
        parts = line.split()
        if len(parts) == 2 and parts[1].isdigit():
            recorded[parts[0]] = int(parts[1])
    return recorded


def status(now, base):
    if now > base:
        return "RISE"
    return "PASS" if now == 0 else "GAP"


def report(rows, shown):
    print("| row | now | baseline | status |")
    print("|---|---|---|---|")
    for name, now, _ in rows:
        base = shown.get(name, 0)
        print(f"| {name} | {now} | {base} | {status(now, base)} |")
    for _, _, details in rows:
        for line in details:
            print(f"  {line}")


def record(rows, base):
    """Write the baseline from the current rows; refuse (exit 4) when a recorded row would rise."""
    raised = [name for name, now, _ in rows if name in base and now > base[name]]
    if raised:
        print("refused: --record would raise " + ", ".join(raised))
        return 4
    BASELINE.write_text("".join(f"{name} {now}\n" for name, now, _ in rows))
    print(f"baseline recorded: {rel(BASELINE)}")
    return 0


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description="Purity table, shrink-only against tools/purity.baseline.")
    parser.add_argument("--ir-log", type=Path, help="ir-gate log to read tier order and jones counts from")
    parser.add_argument("--record", action="store_true", help="write tools/purity.baseline")
    return parser.parse_args(argv)


def main(argv=None):
    args = parse_args(argv)
    try:
        rows = measure(args.ir_log)
    except (OSError, ValueError) as err:
        print(f"purity: {err}")
        return 2
    base = read_baseline()
    shown = base if base is not None else {name: now for name, now, _ in rows}
    report(rows, shown)
    if args.record or base is None:
        return record(rows, base or {})
    return 1 if any(status(now, base.get(name, 0)) == "RISE" for name, now, _ in rows) else 0


if __name__ == "__main__":
    raise SystemExit(main())
