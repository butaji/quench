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
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import time

from aot import OUT, ROOT, sh
from sieve_trace import parse_counters

EXE = ROOT / "target/quench-aot"
QX = ROOT / "target/release/qx"


def capture(src, dest):
    # Hard links in this private build directory survive driver cleanup.
    scratch = None
    start = time.monotonic_ns()
    with subprocess.Popen([EXE, "aot", src, dest / "app"], cwd=ROOT,
                          env=dict(os.environ, TMPDIR=str(dest))) as child:
        while child.poll() is None:
            if time.monotonic_ns() - start > 50_000_000_000:
                child.kill()
                raise TimeoutError("AOT compilation exceeded 50 seconds")
            for folder in dest.glob(f"quench-aot.{child.pid}.*"):
                scratch = folder
                for f in folder.glob("*"):
                    try:
                        os.link(f, dest / f.name)
                    except (FileNotFoundError, FileExistsError):
                        pass
            time.sleep(.002)
        if child.returncode:
            raise RuntimeError(f"AOT failed with status {child.returncode}")
    required = ["in", "out", "lower.img"]
    if (dest / "program.img.in").exists():
        required.extend(["program.img", "program.img.map", "texts"])
        # The linker embeds the path to its own string table in the printer input.
        scratch.mkdir(exist_ok=True)
        os.link(dest / "texts", scratch / "texts")
    else:
        required.extend(["run.img", "asked", "made", "whole.in", "whole.raw", "whole.raw.map", "keep"])
    missing = [f for f in required if not (dest / f).is_file()]
    if missing:
        raise RuntimeError(f"Missing stage files {missing} in {dest}")
    return (time.monotonic_ns() - start) // 1000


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


def inventory(term):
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
    return dict(operations=dict(ops), recursive_functions=loops,
                bindings=len(binders), repeated_top_names=collisions)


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


def capture_image(dest):
    app = (dest / "app").read_bytes()
    n, magic = struct.unpack_from("<Q8s", app, len(app) - 16)
    if magic != b"QNCHI3\0\0":
        raise ValueError("Unknown executable format")
    start, size = next((int(i), int(j)) for key, i, j in
                       (r.split() for r in app[-16-n:-16].splitlines()) if key == b"*")
    packed = app[start:start + size]
    page = os.sysconf("SC_PAGE_SIZE")
    offset = start % page
    if offset:
        # The header can share the page before code. Restore the original
        # image layout for byte-for-byte comparison and stage replay.
        header = struct.calcsize("<11Q")
        if offset + header != page or len(packed) < header:
            raise ValueError("Misaligned native image")
        packed = packed[:header] + bytes(offset) + packed[header:]
        if len(packed) % page:
            _, _, code, statics, _, _, _, _, heap, lines, _ = struct.unpack_from("<11Q", packed)
            end = page + code + (-code % page) + statics
            if heap or lines or len(packed) != end or start + size != len(app) - 16 - n:
                raise ValueError("Unexpected short native image")
            packed += bytes(-end % page)
    image = dest / "whole.img"
    if image.exists() and image.read_bytes() != packed:
        raise RuntimeError("Prepared image changed during executable assembly")
    if not image.exists():
        image.write_bytes(packed)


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
    wall = capture(src, dest)
    reference = sh([ROOT / "target/quench-dev", "--no-jit", src, *args.args], cwd=ROOT)
    if sh([dest / "app", *args.args], cwd=ROOT) != reference:
        raise RuntimeError("AOT result differs from interpreter")
    early = parse((dest / "out").read_text())[1][1]
    lang = src.suffix[1:]
    jobs = [("specialize", [EXE, ".aot-compiler-" + lang, "in"], "out")]
    if (dest / "program.img.in").exists():
        mode = "linked"
        made = parse((dest / "program.img.in").read_text())[3]
        jobs.append(("lower", [EXE, "lower.img", "program.img.in"], "program.img"))
    else:
        mode = "whole"
        made = parse((dest / "made").read_text())[1][1]
        closed = parse((dest / "whole.in").read_text())
        if closed[0] != "closed" or closed[3] != made:
            raise RuntimeError("Changed residual at native printer boundary")
        capture_image(dest)
        jobs.extend([
            ("whole", [EXE, "run.img", "asked"], "made"),
            ("lower", [EXE, "lower.img", "whole.in"], "whole.raw"),
            ("prepare", ["./keep", "as", "ready.img", "whole.raw"], "whole.img"),
        ])
    stages = [replay(dest, *job) for job in jobs]

    c = sh([QX, "show", "c", src], cwd=ROOT)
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
                  mode=mode, executable_bytes=(dest / "app").stat().st_size, stages=stages, language=inventory(early),
                  printer=inventory(made), c_diagnostics=rejected)
    (dest / "trace.json").write_text(json.dumps(report, indent=2) + "\n")
    for key in ("language", "printer"):
        counts = report[key]["operations"]
        print(key, {op: counts.get(op, 0) for op in ("fn", "if", "%slot!", "%store", "%alloc")})
    if report["printer"]["repeated_top_names"]:
        raise RuntimeError(f"Repeated printer bindings: {report['printer']['repeated_top_names'][:10]}")


if __name__ == "__main__":
    main()
