#!/usr/bin/env python3
"""Writes the link orders src/image.order (compiled QC) and src/quench.order (Rust and libc): the functions the TypeScript apps
execute, most widely used first, so that a run touches few pages. Run after `qx build`: python3 bench/ts/order.py"""
import bisect, collections, glob, os, re, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
image = max(glob.glob("target/qx-image/js-main.*.map"), key=os.path.getmtime)
qc = [(int(at, 16), name) for at, name in (line.split()[:2] for line in open(image))]
rust = [(int(f[0], 16), f[2]) for f in map(str.split, subprocess.run(["nm", "target/quench"], capture_output=True, text=True, check=True).stdout.splitlines()) if len(f) == 3 and f[1] in "tTwWiI"]
funcs = sorted(set(qc + rust)); starts = [at for at, _ in funcs]; ends = max(qc)[0] + (1 << 16)
compiled = {name for _, name in qc}

def executed(job):
    cmd, extra = job
    with tempfile.NamedTemporaryFile() as out:
        subprocess.run(["valgrind", "--tool=callgrind", "--dump-instr=yes", "--compress-pos=no", f"--callgrind-out-file={out.name}", "../../target/quench", *cmd, *extra],
                       cwd="bench/ts", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
        found = {int(x, 16) for x in re.findall(r"^0x([0-9a-f]+) ", open(out.name).read(), re.M)}
    return {funcs[bisect.bisect_right(starts, a) - 1] for a in found if starts[0] <= a < (ends if a >> 40 else max(rust)[0])}

jobs = [([os.path.relpath(a, "bench/ts")], extra) for a in sorted(glob.glob("bench/ts/apps/*.ts")) for extra in (["--help"], open(a).readline().split("| ")[1].split())]
with ThreadPoolExecutor(4) as pool: runs = list(pool.map(executed, jobs))
uses = collections.Counter(name for r in runs for name in {n for _, n in r}); first = {n: at for at, n in reversed(funcs)}
order = sorted(uses, key=lambda n: (-uses[n], first[n]))
for path, mine in ("src/image.order", True), ("src/quench.order", False):
    chosen = [n for n in order if (n in compiled) == mine]
    open(path, "w").write("".join(n + "\n" for n in chosen))
    print(path, len(chosen), "functions; in every run:", sum(uses[n] == len(jobs) for n in chosen))
