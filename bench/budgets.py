"""Check the two Jones projections. Each record describes one printed body."""
from collections import Counter
from pathlib import Path
import platform
import re
import struct
import subprocess
import sys

from goals import Gap, choices

# Apple M4 observations before headroom. Keep raw measurements reviewable.
# Each triple is peak, total, maximum per source row. Visits, ARM64 instructions, residual rows.
BASE = {
    "bounce": (103_221, 1_117_653, 1_304, 7_560, 115_047, 62, 6_223, 98_718, 77),
    "cd": (140_085, 2_388_073, 1_547, 9_239, 236_700, 62, 6_223, 183_445, 77),
    "deltablue": (103_221, 1_730_495, 891, 7_760, 208_051, 62, 6_223, 170_437, 77),
    "havlak": (239_411, 2_117_163, 2_631, 10_022, 205_926, 62, 8_093, 170_331, 77),
    "json": (103_221, 1_400_332, 891, 7_560, 176_357, 62, 6_223, 144_701, 77),
    "list": (24_406, 145_899, 589, 2_102, 15_467, 31, 1_706, 13_187, 25),
    "mandelbrot": (359_807, 798_808, 3_746, 4_052, 22_439, 52, 4_471, 22_880, 48),
    "nbody": (337_757, 1_293_212, 1_770, 14_724, 72_930, 78, 11_576, 59_075, 75),
    "permute": (26_550, 149_295, 589, 2_470, 16_852, 60, 1_955, 14_011, 41),
    "queens": (52_665, 268_739, 956, 2_754, 23_203, 52, 2_391, 19_099, 39),
    "richards": (60_514, 542_240, 765, 5_444, 72_284, 44, 3_708, 61_279, 43),
    "sieve": (82_791, 264_254, 2_332, 2_102, 14_122, 57, 1_933, 12_591, 56),
    "storage": (103_221, 989_251, 891, 7_560, 104_023, 62, 6_223, 88_710, 77),
    "towers": (24_406, 155_064, 589, 2_102, 18_466, 37, 1_706, 15_497, 31),
    "crypto-js": (681_582, 10_503_982, 2_381, 32_152, 841_479, 160, 22_858, 746_765, 120),
    "richards-js": (64_031, 848_179, 1_175, 11_247, 116_585, 67, 9_193, 113_339, 59),
    "deltablue-js": (307_560, 3_174_424, 1_440, 19_108, 263_205, 94, 16_403, 235_119, 89),
    "splay-js": (88_943, 1_052_850, 1_296, 7_525, 105_004, 73, 6_884, 98_938, 67),
    "raytrace-js": (978_714, 3_370_214, 1_741, 33_998, 313_468, 83, 19_582, 284_522, 73),
    "regexp-js": (1_466_243, 14_716_219, 1_189, 53_571, 681_295, 68, 18_510, 476_742, 59),
    "navier-stokes-js": (1_574_871, 9_954_854, 5_717, 38_034, 388_648, 197, 23_943, 284_002, 130),
}
BODY = struct.Struct("<6Q")


def ceiling(old):
    return old * 5 // 4


def overrun(metric, actual, old, contributions=(), definitions=None, prefix=""):
    """Hold all other work fixed. Can reducing the largest event suffice?"""
    gap = Gap(metric, actual, ceiling(old))
    if definitions is not None:
        gap.define(definitions, prefix)
    if not gap.excess:
        return None
    detail = f"{metric} {actual} exceeds {gap.limit} (was {old}) remove={gap.excess}"
    if contributions:
        # IDs can be reused between events. Never sum unrelated bodies by ID.
        ranked = sorted(contributions, key=lambda item: -item[0])
        largest, source = ranked[0]
        remaining = gap.excess
        for count, (amount, _) in enumerate(ranked, 1):
            remaining -= amount
            if remaining <= 0:
                break
        detail += f" largest={source}@{largest} min-events={count}"
        if definitions is not None:
            # If only these events change, how large can their replacements be?
            # Keep trace positions even when the compiler reuses a function ID.
            chosen = " ".join(label for _, label in ranked[:count])
            definitions.append(f";; {prefix}-{metric} largest {count}: {chosen}")
            definitions.append(f"(def ({prefix}-{metric}-replacement size) "
                               f"(max 0 (- size {-remaining})))")
        if count == 1:
            detail += f" largest-limit={largest - gap.excess}"
    return detail


def native_cost(command, timeout, expected=None):
    result = subprocess.run(["/usr/bin/time", "-l", *command], capture_output=True,
                            text=True, timeout=timeout)
    if result.returncode:
        raise ValueError(f"{command}: {result.stderr}")
    if expected is not None and result.stdout != expected:
        raise ValueError(f"{command}: expected {expected!r}, got {result.stdout!r}")
    counts = []
    for field in ("instructions retired", "maximum resident set size"):
        values = re.findall(r"^ *([0-9]+) +" + field + "$", result.stderr, re.M)
        if len(values) != 1 or int(values[0]) <= 0:
            raise ValueError(f"{command}: invalid {field} {values}")
        counts.append(int(values[0]))
    return counts


# Apple M4, maxima of three builds. Include work outside recorded phases.
BUILD = {
    # Whole traced AWFY builds at b39a308843, including parsing and image writing.
    "bounce-aot": (530_505_924, 6_668_288),
    "cd-aot": (29_721_028_988, 6_668_288),
    "deltablue-aot": (30_553_009_528, 6_717_440),
    "havlak-aot": (42_562_800_716, 6_668_288),
    "json-aot": (5_401_475_481, 6_635_520),
    "list-aot": (603_751_553, 6_668_288),
    "mandelbrot-aot": (1_277_071_523, 6_651_904),
    "nbody-aot": (777_413_756, 6_635_520),
    "permute-aot": (703_170_219, 6_668_288),
    "queens-aot": (2_293_439_284, 6_668_288),
    "richards-aot": (1_833_512_779, 6_635_520),
    "sieve-aot": (340_624_276, 6_684_672),
    "storage-aot": (686_016_876, 6_651_904),
    "towers-aot": (1_016_174_416, 6_635_520),
    "embedded-aot": (187_568_843, 6_717_440),
    "ops": (4_570_745_372, 6_635_520),
    "qx": (4_023_824_651, 11_026_432),
    "lua": (6_944_033_954, 18_186_240),
    "js": (7_719_570_839, 18_874_368),
}


def check_build(command, definitions):
    name = Path(command[2]).stem
    baseline = BUILD[name]
    errors = []
    for metric, actual, old in zip(("instructions", "peak-rss-bytes"), native_cost(command, 50), baseline):
        print(name, f"{metric}={actual} limit={ceiling(old)}")
        error = overrun(metric, actual, old, definitions=definitions, prefix="build-" + name)
        if error:
            errors.append(name + " " + error)
    return errors


def peak_events(definitions, prefix, metric, old, values):
    """The peak alone hides other events that still violate the same limit."""
    limit = ceiling(old)
    for event, value in enumerate(values, 1):
        if value > limit:
            Gap(metric, value, limit).define(definitions, f"{prefix}-event-{event}")


def check(name, data, definitions=None):
    if name not in BASE:
        raise ValueError(f"{name} has no reviewed projection budget")
    if not data or len(data) % BODY.size:
        raise ValueError(f"{name} missing or truncated projection records")
    bodies = list(BODY.iter_unpack(data))
    count = len(bodies) // 2
    if len(bodies) % 2 or any((i, b) != (j % count, 1 - j // count)
                              for j, (i, b, *_) in enumerate(bodies)):
        raise ValueError(f"{name} incomplete projection pair")
    if any(not r[2] or r[2] != bodies[i][2] for i, r in enumerate(bodies[count:])):
        raise ValueError(f"{name} missing or inconsistent source rows")
    arm = platform.machine() in ("arm64", "aarch64")
    if arm and any(r[5] % 4 for r in bodies):
        raise ValueError(f"{name} unaligned ARM64 instruction block")
    errors = []
    for field, label, divisor, baseline in [
        (3, "row visits", 1, BASE[name][:3]),
        (4, "residual rows", 1, BASE[name][6:]),
        (5, "ARM64 instructions", 4, BASE[name][3:6]) if arm else
        (5, "instruction bytes", 1, None),
    ]:
        largest = max(bodies, key=lambda r: r[field])
        i, budget, source, visits, rows, size = largest
        peak = largest[field] // divisor
        total = sum(r[field] for r in bodies) // divisor
        detail = (f"{name} {label} peak {peak}, total {total}, largest function #{i} "
                  f"UNHURRIED={budget}, {source} source rows, {visits} visits, "
                  f"{rows} residual rows, {size} instruction bytes")
        print(detail)
        if baseline:
            prefix = name + "-projection-" + label.lower().replace(" ", "-")
            # Price each body against its own input. A large neighbour cannot
            # hide runaway expansion of a small function under the peak.
            for j, body in enumerate(bodies, 1):
                index, mode, source = body[:3]
                value = body[field] // divisor
                old = source * baseline[2]
                if value > ceiling(old):
                    miss = overrun("per-source", value, old, definitions=definitions,
                                   prefix=f"{prefix}-event-{j}")
                    errors.append(f"{name} {label} #{index} UNHURRIED={mode} "
                                  f"{source} source rows, {miss}")
            # Both projections consume the same source. Savings on one cannot
            # buy expansion on the other. Split the reviewed total before headroom.
            for side in (bodies[:count], bodies[count:]):
                mode = side[0][1]
                miss = overrun(f"unhurried-{mode}", sum(r[field] for r in side) // divisor,
                               baseline[1] // 2,
                               ((r[field] // divisor, f"#{r[0]}") for r in side), definitions, prefix)
                if miss:
                    errors.append(f"{name} {label} {miss}")
            for scope, actual, old in zip(("peak", "total"), (peak, total), baseline[:2]):
                error = overrun(scope, actual, old,
                                ((r[field] // divisor, f"#{r[0]}/UNHURRIED={r[1]}") for r in bodies)
                                if scope == "total" else (), definitions, prefix)
                if error:
                    errors.append(f"{detail}, {error}")
                    if definitions is not None and scope == "peak":
                        peak_events(definitions, prefix, scope, old, (r[field] // divisor for r in bodies))
    if errors:
        raise ValueError("\n".join(errors))


# One event at a boundary the compiler already visits. A fact walk has
# no output rows. A reached block may have been printed in an earlier build.
EVENT = struct.Struct("<5Q")
NONE = 65535    # no operation made the value: event 11 says WHY it is unknown, as fresh-register in qc/mix/mix.qc has them
WHY = ("", "memory", "form", "test", "join", "system", "loop", "call", "caller", "kept word")
PHASE = ("", "initial", "open", "bind", "facts", "print", "reach")


def costs(path, missing):
    data = path.read_bytes()
    if not data or len(data) % EVENT.size:
        raise ValueError(f"{path} missing or truncated costs")
    groups = {}
    layout = None
    pending = None
    asked = Counter()
    for kind, n, a, b, c in EVENT.iter_unpack(data):
        if kind == 11:
            if n == NONE and not 0 < b < len(WHY):
                raise ValueError(f"{path} an open question names no missing fact")
            asked[WHY[b] if n == NONE else "memory" if a or n in (16, 17, 18, 19, 39, 64, 65) else "operation"] += 1
            continue
        # visit-now immediately consumes the block it asked MAKE to emit.
        # Temporary function numbers may change. Compare all three costs.
        if kind == 9:
            if pending != (a, b, c):
                raise ValueError(f"{path} unmatched new block at #{n}")
            missing.pop()
            kind = 6
        pending = (a, b, c) if kind == 5 else None
        if pending:
            missing.append(pending)
        if kind == 8:
            sites = groups.setdefault("compact", [])
            if n != len(sites) + 1 or not c <= b <= a - 8 or (a | b | c) % 8:
                raise ValueError(f"{path} invalid compact layout #{n}")
            sites.append((a, b, c, n))
            continue
        if kind == 7:
            if layout is not None:
                raise ValueError(f"{path} duplicate layout record")
            layout = n, a, b, c
            continue
        if not 0 < kind < len(PHASE) or (kind >= 5 and a > b):
            raise ValueError(f"{path} invalid event {kind} at #{n}")
        groups.setdefault(PHASE[kind], []).append((a, b, c, n))
    if len(groups.get("compact", ())) != (layout[2] if layout else 0):
        raise ValueError(f"{path} incomplete compact layouts")
    print(path.stem, "open questions lack", *(f"{why}={n}" for why, n in asked.most_common()))
    if layout is not None:
        scanner, blocks, compact, methods = layout
        if "reach" not in groups:
            raise ValueError(f"{path} layout without reach records")
        size = sum(a for a, _, _, n in groups["reach"] if n == scanner)
        print(path.stem, "layout", f"blocks={blocks:#x}", f"compact={compact}",
              f"method-names={methods}")
        yield "scan", ([("text-bytes", size, scanner)], (), ())
    for phase, rows in groups.items():
        names = ("visits", "rows", "registers")
        if phase in ("print", "reach"):
            names = ("text-bytes", "block-bytes", "relocations")
        elif phase == "compact":
            names = ("reserved-bytes", "cleared-bytes", "scanned-bytes")
        elif phase == "facts":
            names = ("visits", "facts", "readers")
        metrics = [("count", len(rows), None),
                   ("total-" + names[0], sum(r[0] for r in rows), None)]
        if phase == "facts":
            # Only here are repeated IDs stable source functions. Other
            # phases reuse temporary slots. Facts and readers are gauges.
            work = {}
            repeats = 0
            for visits, _, _, n in rows:
                total, walks = work.get(n, (0, 0))
                if walks:
                    repeats += visits
                work[n] = total + visits, walks + 1
            print(path.stem, "convergence", f"functions={len(work)}",
                  f"repeat-walks={len(rows) - len(work)}", f"repeat-visits={repeats}")
            heavy = max(work, key=lambda n: work[n][0])
            metrics.append(("per-function-visits", work[heavy][0], heavy))
            metrics.append(("repeat-visits", repeats, None))
        else:
            for i in (1, 2):
                metrics.append(("total-" + names[i], sum(r[i] for r in rows), None))
        if phase in ("print", "reach"):
            # Padding and literal words can grow even when instructions shrink.
            metrics.append(("total-data-bytes", metrics[2][1] - metrics[1][1], None))
        for i, name in enumerate(names):
            peak = max(rows, key=lambda r: r[i])
            metrics.append(("peak-" + name, peak[i], peak[3]))
        if phase in ("print", "reach"):
            # The largest block and the longest instruction stream can differ.
            data, n = max((b - a, n) for a, b, _, n in rows)
            metrics.append(("peak-data-bytes", data, n))
        if phase == "facts":
            # Many short walks of one function can hide under both visit limits.
            frequent = max(work, key=lambda n: work[n][1])
            metrics.append(("per-function-walks", work[frequent][1], frequent))
        yield phase, (metrics, rows, names)


# What `quench aot` writes is somebody's product; quench and qx may be as large as they pay for.
AOT_BINARY_LIMIT = 352_256


class BudgetMiss(ValueError):
    """A complete measurement can miss a budget and still guide a choice."""


def check_binary(path, limit=AOT_BINARY_LIMIT, definitions=None):
    path = Path(path)
    size = path.stat().st_size
    gap = Gap("binary-bytes", size, limit)
    if definitions is not None:
        gap.define(definitions, path.stem)
    if gap.excess:
        raise BudgetMiss(
            f"{path} binary-bytes {size} exceeds {limit} remove={gap.excess}"
        )
    print(f"{path.name} binary-bytes={size} limit={limit}")


def check_costs(path, report=False, definitions=None, observed=None):
    missing = []
    measured = dict(costs(path, missing))
    expected = {}
    if not report:
        for line in Path(__file__).with_name("costs.txt").read_text().splitlines():
            label, phase, *values = line.split()
            if label == path.stem:
                if phase in expected:
                    raise ValueError(f"{path} duplicate {phase} budget")
                expected[phase] = list(map(int, values))
        if measured.keys() != expected.keys():
            raise ValueError(f"{path} unexpected or missing phases {measured.keys() ^ expected.keys()}")
    errors = []
    for phase, (metrics, rows, names) in measured.items():
        print(path.stem, phase, *(f"{key}={value}" + ("" if n is None else f"@#{n}")
                                 for key, value, n in metrics))
        if report or (platform.system(), platform.machine()) != ("Darwin", "arm64"):
            continue
        baseline = expected[phase]
        if phase in ("print", "reach") and len(baseline) >= 3:
            baseline.insert(4, baseline[2] - baseline[1])
        if len(baseline) != len(metrics):
            raise ValueError(f"{path} incomplete {phase} budget")
        prefix = f"{path.stem}-{phase}"
        for (key, value, n), old in zip(metrics, baseline):
            if observed is not None:
                observed[prefix, key] = Gap(key, value, ceiling(old))
            where = "" if n is None else f" at #{n}"
            scope, _, metric = key.partition("-")
            parts = ()
            if key == "total-data-bytes":
                parts = ((r[1] - r[0], f"#{r[3]}/event={j}") for j, r in enumerate(rows, 1))
            elif scope == "total":
                field = names.index(metric)
                parts = ((r[field], f"#{r[3]}/event={j}") for j, r in enumerate(rows, 1))
            error = overrun(key, value, old, parts, definitions, prefix)
            if error:
                errors.append(f"{path} {phase} {error}{where}")
                # Facts and readers are cumulative gauges, not individual bodies.
                if (definitions is not None and scope == "peak"
                        and key not in ("peak-facts", "peak-readers")):
                    if metric == "data-bytes":
                        values = (b - a for a, b, _, _ in rows)
                    else:
                        field = names.index(metric)
                        values = (r[field] for r in rows)
                    peak_events(definitions, prefix, key, old, values)
    if not report and "print" in measured and "reach" in measured:
        prefix = f"{path.stem}-reach"
        for i, metric in enumerate(("text-bytes", "block-bytes", "relocations")):
            value = sum(row[i] for row in missing)
            gap = Gap("unreached-" + metric, value, 0)
            if observed is not None:
                observed[prefix, gap.metric] = gap
            if definitions is not None:
                gap.define(definitions, prefix)
            if gap.excess:
                errors.append(f"{path} {prefix} {gap.describe()}")
    if errors:
        raise BudgetMiss("\n".join(errors))


def compare_costs(paths, candidates, definitions):
    # Event positions are local to a build. Compare the complete phase metrics.
    if not paths or len({p.stem for p in paths}) != len(paths):
        raise ValueError("expected distinct trace names")
    samples = []
    misses = []
    for directory in [None, *candidates]:
        measured = {}
        for path in paths:
            try:
                check_costs(directory / path.name if directory else path,
                            definitions=None if directory else definitions, observed=measured)
            except BudgetMiss as error:
                misses.append(str(error))
        if not measured or (samples and measured.keys() != samples[0].keys()):
            raise ValueError("missing or incomparable phase measurements")
        samples.append(measured)
    choices(definitions, "compiler", ["original", *candidates],
            [(prefix, [s[prefix, key] for s in samples]) for prefix, key in samples[0]])
    return misses


if __name__ == "__main__":
    args = sys.argv[1:]
    output = None
    if args[:1] == ["--gaps"]:
        output = Path(args[1])
        args = args[2:]
    definitions = [] if output else None
    errors = []
    candidates = []
    while args[:1] == ["--candidate"] and len(args) >= 2:
        candidates.append(Path(args[1]))
        args = args[2:]
    if not args or (args[0] in ("--costs", "--binary", "--report") and len(args) == 1):
        sys.exit("missing budget input")
    if candidates:
        if not output or args[:1] != ["--costs"]:
            sys.exit("use --gaps FILE --candidate DIR --costs TRACE ...")
        try:
            errors = compare_costs([Path(p) for p in args[1:]], candidates, definitions)
        except (OSError, ValueError) as error:
            definitions.clear()
            errors.append(str(error))
    elif args[0] == "--build":
        errors = check_build(args[1:], definitions)
    elif args[0] == "--binary":
        for path in args[1:]:
            try:
                check_binary(Path(path), definitions=definitions)
            except ValueError as error:
                errors.append(str(error))
    elif args[0] in ("--costs", "--report"):
        for path in args[1:]:
            try:
                check_costs(Path(path), args[0] == "--report", definitions)
            except ValueError as error:
                errors.append(str(error))
    else:
        try:
            check(args[0], sys.stdin.buffer.read(), definitions)
        except ValueError as error:
            errors.append(str(error))
    if output:
        output.write_text("\n".join(definitions) + "\n")
    if errors:
        sys.exit("\n".join(errors))
