#!/usr/bin/env python3
"""Trace a macOS AOT compilation and replay its child stages.

python3 bench/aot_stages.py bench/awfy/primitives/mark.lua 4802 2
python3 bench/aot_stages.py target/awfy/sieve.lua 1 3000

Compare verified stdout with the interpreter. Store the inputs, residual programs,
raw machine image, address map, C diagnostics and JSON under target/aot.
The child counters exclude parsing, orchestration, I/O between stages and final
executable assembly. Linked builds replay specialization and lowering only. The C printer separately consumes the language residual.
"""
import argparse
import collections
import json
import os
import platform
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import time

import aot_parts
from aot import OUT, ROOT, sh
from sieve_trace import parse_counters

EXE = ROOT / "target/quench-aot"
QX = ROOT / "target/release/qx"


def driver_timeline(dest, start_ns, finish_ns):
    """Estimate driver intervals from the original stage files' mtimes."""
    steps = [("driver setup, parse and input preparation", "in"),
             ("language specialization and concurrent setup", "out")]
    if (dest / "program.img.in").is_file():
        steps.extend([("linked graph construction", "program.img.in"),
                      ("lowering", "program.img"),
                      ("runtime assembly and packing", "app")])
    else:
        steps.extend([("whole graph construction", "asked"),
                      ("whole specialization", "made"),
                      ("native printer input construction", "whole.in"),
                      ("lowering", "whole.raw")])
        if (dest / "whole.img").is_file():
            steps.extend([("image preparation", "whole.img"), ("executable assembly", "app")])
        else:
            steps.append(("image preparation and executable assembly", "app"))
    steps.append(("driver cleanup and polling", "driver_finish"))
    rows = []
    previous, left = "driver_start", start_ns
    for label, name in steps:
        artifact = None if name == "driver_finish" else (dest / name).stat()
        right = artifact.st_mtime_ns if artifact else finish_ns
        rows.append(dict(stage=label, from_artifact=previous, to_artifact=name,
                         output_bytes=artifact.st_size if artifact else None,
                         wall_us=(right - left) // 1000 if right >= left else None))
        previous, left = name, right
    return rows


def capture(src, dest, timeline=None):
    # Hard links in this private build directory survive driver cleanup.
    scratch = None
    start = time.monotonic_ns()
    start_wall = time.time_ns()
    with subprocess.Popen([EXE, "aot", src, dest / "app"], cwd=ROOT,
                          env=dict(os.environ, TMPDIR=str(dest))) as child:
        while child.poll() is None:
            if time.monotonic_ns() - start > 50_000_000_000:
                child.kill()
                raise TimeoutError("AOT compilation exceeded 50 seconds")
            for folder in dest.glob(f"quench-aot.{child.pid}.*"):
                scratch = folder
                try:
                    files = list(folder.iterdir())
                except FileNotFoundError:
                    # The driver may finish cleanup between discovery and enumeration.
                    continue
                for f in files:
                    try:
                        os.link(f, dest / f.name)
                    except (FileNotFoundError, FileExistsError):
                        pass
            time.sleep(.002)
        if child.returncode:
            raise RuntimeError(f"AOT failed with status {child.returncode}")
    finish_wall = time.time_ns()
    elapsed = (time.monotonic_ns() - start) // 1000
    required = ["in", "out", "lower.img"]
    if (dest / "program.img.in").exists():
        required.extend(["program.img", "program.img.map", "texts"])
        # The linker embeds the path to its own string table in the printer input.
        scratch.mkdir(exist_ok=True)
        os.link(dest / "texts", scratch / "texts")
    else:
        required.extend(["run.img", "asked", "made", "whole.in", "whole.raw", "whole.raw.map", "whole.raw.parts", "cut"])
    missing = [f for f in required if not (dest / f).is_file()]
    if missing:
        raise RuntimeError(f"Missing stage files {missing} in {dest}")
    if timeline is not None:
        timeline.extend(driver_timeline(dest, start_wall, finish_wall))
    return elapsed


def parse(text):
    stack = [[]]
    for token in re.findall(r'"(?:[^"\\]|\\.)*"|[()]|[^\s()"]+', text):
        if token == "(":
            child = []
            stack[-1].append(child)
            stack.append(child)
        elif token == ")":
            stack.pop()
        else:
            stack[-1].append(token)
    if len(stack) != 1 or len(stack[0]) != 1:
        raise ValueError("Malformed residual")
    return stack[0][0]


def printer_input(residual, closed):
    tag, term, _, kinds = residual
    if tag != "residual" or closed[0] != "closed":
        raise RuntimeError("Expected a closed program and its residual")
    if closed[3] != ["%typed", ["quote", kinds], term]:
        raise RuntimeError("Changed residual or kind facts at native printer boundary")
    return term, kinds


def forms(term):
    # Skip quoted data, even when it contains something resembling an operation.
    todo = [term]
    while todo:
        node = todo.pop()
        if isinstance(node, list) and node and node[0] != "quote":
            if isinstance(node[0], str):
                yield node
            if node[0] == "let":
                todo.append(node[2])
                todo.extend(rhs for _, rhs in node[1])
            elif node[0] in ("fn", "shift"):
                todo.append(node[2])
            else:
                todo.extend(node)


def system_inventory(path):
    """Check that QX has resolved the system namespace and rewritten its stores before Mix."""
    system, user, policy = parse(path.read_text())
    if system[0] != "let" or policy not in ("named", "whole"):
        raise ValueError("Expected the prepared system graph, program and retention policy")
    names = {name for name, _ in system[1]}
    if len(names) != len(system[1]) or "start%u%main" not in names:
        raise ValueError("Duplicate system bindings or missing entry")
    ops = collections.Counter(n[0] for n in forms(system))
    if ops["%store"]:
        raise ValueError("Unprepared system stores reached user specialization")
    user_names = set()
    while user[0] == "let":
        user_names.update(name for name, _ in user[1])
        user = user[2]
    return dict(system_rows=len(names), system_slot_writes=ops["%slot!"],
                user_rows=len(user_names), shared_names=len(names & user_names), policy=policy)


def inventory(term, kinds=None):
    ops = collections.Counter()
    loops = {}
    binders = collections.Counter()
    for node in forms(term):
        head = node[0]
        if head.startswith("%") or head in ("fn", "if", "shift", "reset"):
            ops[head] += 1
        if head == "fn":
            binders.update(node[1])
        elif head == "shift":
            binders[node[1]] += 1
        if head != "let":
            continue
        for name, value in node[1]:
            binders[name] += 1
            if isinstance(value, list) and value and value[0] == "fn":
                calls = collections.Counter(n[0] for n in forms(value[2]))
                if calls[name]:
                    loops[name] = dict(calls)
    top = {name for name, _ in term[1]} if term[0] == "let" else set()
    collisions = sorted(x for x in top if binders[x] > 1 and x != "_")
    result = dict(operations=dict(ops), recursive_functions=loops,
                  bindings=len(binders), repeated_top_names=collisions)
    if kinds is not None:
        rows = collections.Counter(name for name, _, _, _, _ in kinds)
        result.update(kind_records=len(kinds), names_without_rows=sorted(binders.keys() - rows.keys()),
                      rows_without_names=sorted(rows.keys() - binders.keys()))
    return result


def replay(dest, title, command, output):
    start = time.monotonic_ns()
    result = subprocess.run(["/usr/bin/time", "-l", *command, "again." + output], cwd=dest,
                            capture_output=True, text=True, timeout=50, check=True)
    elapsed = (time.monotonic_ns() - start) // 1000
    data = (dest / ("again." + output)).read_bytes()
    same = data == (dest / output).read_bytes()
    if not same:
        raise RuntimeError(f"{title} replay differs from captured {output}")
    row = dict(stage=title, wall_us=elapsed, output_bytes=len(data), identical=same,
               **parse_counters(result.stderr))
    print(title, elapsed, "us", row["instructions"], "instructions", row["rss_bytes"], "peak RSS bytes")
    return row


def launcher_end(app):
    # The packer keeps the Mach-O load commands and appends the image after
    # the launcher's embedded signature. The next code page must be aligned.
    if struct.unpack_from("<I", app)[0] != 0xfeedfacf:
        raise ValueError("Expected a 64-bit Mach-O launcher")
    offset = 32
    for _ in range(struct.unpack_from("<I", app, 16)[0]):
        cmd, size = struct.unpack_from("<II", app, offset)
        if cmd == 0x1d:  # LC_CODE_SIGNATURE
            return sum(struct.unpack_from("<II", app, offset + 8))
        offset += size
    raise ValueError("Missing Mach-O launcher boundary")


def code_spans(path, base, size):
    # Static ranges include alignment and local tails up to the next label.
    # Preserve repeated labels independently. They aren't execution counts.
    labels = [(0, "<prefix>")]
    for line in path.read_text().splitlines():
        fields = line.split()
        if len(fields) == 2:
            labels.append((int(fields[0], 16) - base, fields[1]))
    spans = []
    for (at, label), (end, _) in zip(labels, labels[1:] + [(size, None)]):
        if not 0 <= at <= end <= size:
            raise ValueError(f"Invalid code range for {label} at {at}")
        spans.append(dict(label=label, offset=at, bytes=end - at))
    return spans


def operation_bytes(path, base, size):
    """Partition raw code at map labels. Padding follows the prior label, and the last alias wins."""
    totals = collections.Counter()
    start, op = 0, "<prefix>"
    for line in path.read_text().splitlines():
        address, _, *detail = line.split()
        end = int(address, 16) - base
        if not start <= end <= size:
            raise ValueError(f"Invalid operation range at {address}")
        totals[op] += end - start
        start, op = end, detail[0] if detail else "<entry>"
    totals[op] += size - start
    return totals


def capture_image(dest):
    app = (dest / "app").read_bytes()
    n, magic = struct.unpack_from("<Q8s", app, len(app) - 16)
    if magic != b"QNCHI3\0\0":
        raise ValueError("Unknown executable format")
    start, size = next((int(i), int(j)) for key, i, j in
                       (r.split(b"\t") for r in app[-16-n:-16].splitlines()) if b"*" in key.split())
    packed = app[start:start + size]
    page = os.sysconf("SC_PAGE_SIZE")
    offset = start % page
    header = struct.calcsize("<11Q")
    _, _, code, statics, _, _, _, _, heap, lines, _ = struct.unpack_from("<11Q", packed)
    code_pad = -code % page
    front = page - offset - header if offset else 0
    if front:
        # A small final static region can precede the page-aligned code.
        if (front != statics or heap or lines or len(packed) != header + front + code
                or start + size != len(app) - 16 - n):
            raise ValueError("Unexpected native image prefix")
        data = packed[header:header + front]
        packed = (packed[:header] + bytes(page - header) + packed[header + front:]
                  + bytes(code_pad) + data + bytes(-statics % page))
        code_pad = 0
    elif offset:
        packed = packed[:header] + bytes(offset) + packed[header:]
        if len(packed) % page:
            end = page + code + code_pad + statics
            if heap or lines or len(packed) != end or start + size != len(app) - 16 - n:
                raise ValueError("Unexpected short native image")
            packed += bytes(-end % page)
    image = dest / "whole.img"
    if image.exists() and image.read_bytes() != packed:
        raise RuntimeError("Prepared image changed during executable assembly")
    if not image.exists():
        image.write_bytes(packed)
    launcher = launcher_end(app)
    header_pad = 0 if offset else page - header
    tail = size - header - header_pad - code - code_pad - statics
    parts = dict(launcher=launcher, alignment=start - launcher, header=header,
                 header_padding=header_pad, code=code, code_padding=code_pad,
                 statics=statics, image_tail=tail, index_and_footer=n + 16)
    if min(parts.values()) < 0 or sum(parts.values()) != len(app):
        raise ValueError("Native byte counts do not cover the executable")
    return parts


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("args", nargs="*")
    args = parser.parse_args()
    if sys.platform != "darwin" or args.source.suffix not in (".lua", ".js"):
        parser.error("requires macOS and a Lua or JS source")
    src = args.source.resolve()
    OUT.mkdir(parents=True, exist_ok=True)
    dest = Path(tempfile.mkdtemp(prefix=src.stem + "-stages-", dir=OUT))
    print(dest)
    timeline = []
    wall = capture(src, dest, timeline)
    reference = sh([ROOT / "target/quench-dev", "--no-jit", src, *args.args], cwd=ROOT)
    if sh([dest / "app", *args.args], cwd=ROOT) != reference:
        raise RuntimeError("AOT result differs from interpreter")
    _, early, _, early_kinds = parse((dest / "out").read_text())[1]
    lang = src.suffix[1:]
    jobs = [("specialize", [EXE, ".aot-compiler-" + lang, "in"], "out")]
    kinds = None
    if (dest / "program.img.in").exists():
        mode = "linked"
        made = parse((dest / "program.img.in").read_text())[3]
        jobs.append(("lower", [EXE, "lower.img", "program.img.in"], "program.img"))
    else:
        mode = "whole"
        residual = parse((dest / "made").read_text())[1]
        made, kinds = printer_input(residual, parse((dest / "whole.in").read_text()))
        print(len(kinds), "kind records verified at native printer boundary")
        parts = capture_image(dest)
        jobs.extend([
            ("whole", [EXE, "run.img", "asked"], "made"),
            ("lower", [EXE, "lower.img", "whole.in"], "whole.raw"),
            ("prepare", ["./cut", "sealed", "whole.raw"], "whole.img"),
        ])
    stages = [replay(dest, *job) for job in jobs]
    if mode == "whole":
        for suffix in ("parts", "map"):
            name = "whole.raw." + suffix
            if (dest / name).read_bytes() != (dest / ("again." + name)).read_bytes():
                raise RuntimeError(f"Lowering changed {name}")

    start = time.monotonic_ns()
    c = sh([QX, "show", "c", src], cwd=ROOT)
    c_us = (time.monotonic_ns() - start) // 1000
    (dest / "printed.c").write_text(c)
    rejected = [line for line in c.splitlines() if line.startswith("// not C")]
    print(len(rejected), "C printer diagnostics")
    if not rejected:
        flags = ["clang", "-O3", "-march=native", dest / "printed.c"]
        sh([*flags, "-S", "-o", dest / "printed.s"])
        sh([*flags, "-o", dest / "printed"])
        if sh([dest / "printed", *args.args], cwd=ROOT) != reference:
            raise RuntimeError("Printed C result differs from interpreter")
    report = dict(source=str(src), args=args.args, stdout=reference, c_verified=not rejected, capture_us=wall,
                  mode=mode, executable_bytes=(dest / "app").stat().st_size,
                  driver_timeline_basis="original artifact mtime differences; approximate wall intervals",
                  driver_timeline=timeline,
                  stages=stages, language=inventory(early, early_kinds),
                  printer=inventory(made, kinds), c_diagnostics=rejected, c_printer_us=c_us)
    if mode == "whole":
        report["system_graph"] = system_inventory(dest / "asked")
        print("QX system graph", report["system_graph"])
        page = os.sysconf("SC_PAGE_SIZE")
        _, _, raw_code, raw_statics, _, base = struct.unpack_from("<6Q", (dest / "whole.raw").read_bytes())
        code, statics = parts["code"], parts["statics"]
        report["printer_layout"] = dict(code_bytes=raw_code, static_bytes=raw_statics,
                                        code_removed=raw_code - code, static_removed=raw_statics - statics)
        print("before compaction", report["printer_layout"])
        # With statics in the prefix every byte removed from code shrinks the file.
        layout = dict(code_bytes=code, static_bytes=statics, page_bytes=page,
                      code_padding_bytes=parts["code_padding"],
                      code_cut_for_page_bytes=(code - 1) % page + 1)
        report["executable_parts_bytes"] = parts
        if platform.machine() == "arm64" and raw_code != code:
            functions = aot_parts.inventory(dest)
            report["native_functions"] = functions
            for label, group in (("kept", [f for f in functions if not f["may_be_removed"]]),
                                 ("removed", [f for f in functions if not f["sealed_offsets"]]),
                                 ("ambiguous", [f for f in functions if f["may_be_removed"] and f["sealed_offsets"]])):
                print(label, len(group), "parts,", sum(f["size"] for f in group), "raw bytes")
        report["printer_code_spans"] = code_spans(dest / "whole.raw.map", base, raw_code)
        operations = operation_bytes(dest / "whole.raw.map", base, raw_code)
        report["printer_operation_bytes"] = operations
        print("raw bytes by nearest operation label", operations.most_common(8))
        report["native_layout"] = layout
        print("native", layout)
    (dest / "trace.json").write_text(json.dumps(report, indent=2) + "\n")
    for key in ("language", "printer"):
        stage = report[key]
        if "kind_records" in stage:
            print(key, stage["kind_records"], "kind records,", len(stage["names_without_rows"]),
                  "names without rows,", len(stage["rows_without_names"]), "rows without names")
        counts = stage["operations"]
        print(key, {op: counts.get(op, 0) for op in ("fn", "if", "%slot!", "%store", "%alloc", "%grown", "%filled")})
    if report["printer"]["repeated_top_names"]:
        raise RuntimeError(f"Repeated printer bindings: {report['printer']['repeated_top_names'][:10]}")


if __name__ == "__main__":
    main()
