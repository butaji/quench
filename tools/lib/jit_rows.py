"""Join one process's absolute Callgrind instruction addresses to its published hot rows.

Outside published ranges, identify interpreter handlers by symbol. Other costs stay unmapped.
Never subtract absolute addresses across processes. Align by guest origin and row.
"""
from bisect import bisect_right
from collections import Counter
from pathlib import Path
import re
import tempfile

import callgrind
from board import fresh_environment

PUBLICATION = re.compile(r"^QUENCH_JS_JIT_DUMP (code-\d+) (.+?) address=(0x[\da-f]+) bytes=(\d+)$", re.M)
HANDLER = "fn=quench_runtime_engine::dispatch_fast::lane_frame::"
UNMAPPED = ("-", "-", "-", "-", "unmapped")
FIELDS = ["site", "function", "frame", "pc", "row"]


def ranges(directory, log):
    """Reject recycled mappings. A process-wide counter cannot separate their lifetimes."""
    blocks = []
    for code, site, address, size in PUBLICATION.findall(log):
        base = int(address, 16)
        blocks.append((base, base + int(size), code, site))
    previous = 0
    rows = []
    for base, limit, code, site in sorted(blocks):
        if base < previous:
            raise ValueError("overlapping JIT publications in one profile")
        previous = limit
        path = directory / (code + ".rows")
        if not path.exists():
            continue
        for line in path.read_text().splitlines():
            start, end, function, frame, pc, label = line.split("\t", 5)
            lo, hi = base + int(start), base + int(end)
            if not base <= lo <= hi <= limit:
                raise ValueError(f"{path}: out-of-bounds row")
            if lo < hi:
                rows.append((lo, hi, (site, function, frame, pc, label)))
    return sorted(rows)


def costs(lines, rows, total):
    # Linking removes fall-through jumps. A successor can start inside the
    # original stencil's hot_len, and owns the bytes from its start onward.
    starts = [lo for lo, _, _ in rows]
    result = Counter()
    fallback = UNMAPPED
    skip = False
    for line in lines:
        if line.startswith("fn="):
            fallback = UNMAPPED
            if line.startswith(HANDLER):
                name = re.sub(r"'[0-9]+$", "", line[len(HANDLER):].strip())
                fallback = ("lane_frame", "-", "-", "-", name)
        elif line.startswith("calls="):
            skip = True
        elif line.startswith("0x"):
            if skip:
                skip = False
                continue
            address, _, count = line.split()
            ip = int(address, 16)
            i = bisect_right(starts, ip) - 1
            key = rows[i][2] if i >= 0 and ip < rows[i][1] else fallback
            result[key] += int(count)
    if result.total() != total:
        raise ValueError(f"row profile accounts for {result.total()} of {total} Ir")
    return result


def profile(command):
    with tempfile.TemporaryDirectory() as tmp, fresh_environment(False) as env:
        env["QUENCH_TRACE"] = f"jit-dump={tmp}"
        dump = Path(tmp) / "profile.cg"
        trace = callgrind.profile(command, cg_out=dump, check=True, aslr_off=False, env=env,
                                  extra=("--dump-instr=yes", "--compress-pos=no", "--compress-strings=no"))
        rows = ranges(Path(tmp), trace.stderr)
        with dump.open(errors="replace") as lines:
            return trace.stdout, costs(lines, rows, trace.ir)
