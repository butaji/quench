#!/usr/bin/python3 -I
"""Build cost per crate: wall time, peak RSS, and the engine's machine code by family.

Two uses:

  RUSTC_WRAPPER=tools/build-cost.py BUILD_COST_LOG=/tmp/cost.log cargo build ...
      Wraps each rustc: appends `crate seconds peak_kb exit` to BUILD_COST_LOG. rustc keeps
      cargo's jobserver (close_fds=False): a wrapper that closes inherited descriptors leaves
      rustc's LLVM unbounded and overstates memory.

  tools/build-cost.py report [--log FILE] [--profile smoke] [--baseline tools/build-cost.baseline]
      Prints each crate's time and peak from the log, and the text bytes of the engine rlib
      grouped by family (the module path up to the generic function). With --baseline, fails
      when the engine's total text or any family listed there grew: the baseline only shrinks.
"""

import collections
import os
import re
import resource
import subprocess
import sys
import tempfile
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def wrap(args):
    crate = args[args.index("--crate-name") + 1] if "--crate-name" in args else None
    start = time.time()
    code = subprocess.call(args, close_fds=False)
    log = os.environ.get("BUILD_COST_LOG")
    if crate and log:
        peak = resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss
        with open(log, "a") as out:
            out.write(f"{crate} {time.time() - start:.0f} {peak} {code}\n")
    return code


def family(symbol):
    """The symbol's family: generic arguments and hashes dropped, digits folded, five segments."""
    for _ in range(4):
        symbol = re.sub(r"<[^<>]*>", "", symbol)
    symbol = re.sub(r"::h[0-9a-f]{16}$", "", symbol)
    symbol = re.sub(r"[0-9]+", "#", symbol)
    return "::".join(symbol.split("::")[:5])


def engine_text(profile):
    deps = os.path.join(os.environ.get("CARGO_TARGET_DIR", os.path.join(ROOT, "target")), profile, "deps")
    rlibs = [f for f in os.listdir(deps) if f.startswith("libquench_runtime_engine-") and f.endswith(".rlib")]
    rlib = max((os.path.join(deps, f) for f in rlibs), key=os.path.getmtime)
    sizes = collections.Counter()
    with tempfile.TemporaryDirectory() as scratch:
        subprocess.run(["ar", "x", rlib], cwd=scratch, check=True)
        objects = [f for f in os.listdir(scratch) if f.endswith(".o")]
        listing = subprocess.run(["nm", "-S", "-C", *objects], cwd=scratch, capture_output=True, text=True).stdout
    for line in listing.splitlines():
        parts = line.split(None, 3)
        if len(parts) == 4 and parts[2] in ("t", "T"):
            sizes[family(parts[3])] += int(parts[1], 16)
    return sizes


def report(argv):
    options = dict(zip(argv[::2], argv[1::2]))
    log = options.get("--log", os.environ.get("BUILD_COST_LOG", ""))
    if log and os.path.exists(log):
        for line in open(log):
            crate, seconds, peak, code = line.split()
            print(f"crate {crate:32} {seconds:>6} s {int(peak) / 1e6:6.1f} GB exit {code}")
    sizes = engine_text(options.get("--profile", "smoke"))
    total = sum(sizes.values())
    print(f"engine text total {total}")
    for name, size in sizes.most_common(20):
        print(f"engine text {size:>9} {name}")
    baseline = options.get("--baseline")
    if not baseline:
        return 0
    grew = []
    for line in open(baseline):
        if not line.strip() or line.startswith("#"):
            continue
        limit, name = line.split(None, 1)
        name = name.strip()
        now = total if name == "total" else sizes.get(name, 0)
        if now > int(limit):
            grew.append(f"{name}: {now} > {limit}")
    for item in grew:
        print(f"RISE engine text {item}")
    return 1 if grew else 0


if __name__ == "__main__":
    if len(sys.argv) > 1 and sys.argv[1] == "report":
        sys.exit(report(sys.argv[2:]))
    sys.exit(wrap(sys.argv[1:]))
