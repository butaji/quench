#!/usr/bin/env python3
"""Writes the link order src/quench.order (Rust and libc), so that a run touches few pages: first the functions of a run of an
empty program, in the order they start, then those the TypeScript apps and the AWFY Lua programs execute, most widely used first,
if at least three do. The build orders compiled QC by itself. Run after `qx build` and bench/awfy/bundle: python3 bench/ts/order.py"""
import bisect, collections, glob, os, re, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
rust = sorted((int(f[0], 16), int(f[1], 16), f[3]) for f in map(str.split, subprocess.run(["nm", "-S", "target/quench"], capture_output=True, text=True, check=True).stdout.splitlines()) if len(f) == 4 and f[2] in "tTwWiI")
def name_at(a): at, size, name = rust[max(bisect.bisect_right(rust, (a, 1 << 60)) - 1, 0)]; return name if at <= a < at + size else None

def traced(lang):
    with tempfile.NamedTemporaryFile("r") as out:
        subprocess.run(["valgrind", "--tool=lackey", "--trace-mem=yes", f"--log-file={out.name}", "target/quench", f"qc/qx/check/jones/00-empty.{lang}"], stdout=subprocess.DEVNULL, check=True)
        return list(dict.fromkeys(name_at(int(l[3:].split(",")[0], 16)) for l in out if l.startswith("I  ")))

def executed(job):
    lang, cmd, extra = job
    with tempfile.NamedTemporaryFile() as out:
        subprocess.run(["valgrind", "--tool=callgrind", "--dump-instr=yes", "--compress-pos=no", f"--callgrind-out-file={out.name}", os.path.abspath("target/quench"), *cmd, *extra],
                       cwd="bench/ts" if lang == "js" else ".", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=lang == "js")  # cd.lua finds no known answer at this size
        found = {int(x, 16) for x in re.findall(r"^0x([0-9a-f]+) ", open(out.name).read(), re.M)}
    return {name_at(a) for a in found}

jobs = [("js", [os.path.relpath(a, "bench/ts")], extra) for a in sorted(glob.glob("bench/ts/apps/*.ts")) for extra in (["--help"], open(a).readline().split("| ")[1].split())] + [("lua", [a], ["1", "1", "1"]) for a in sorted(glob.glob("target/awfy/*.lua"))]
with ThreadPoolExecutor(4) as pool: empty, runs = list(pool.map(traced, ("js", "lua"))), list(pool.map(executed, jobs))
uses = collections.Counter(n for r in runs for n in r); first = {n: at for at, _, n in reversed(rust)}
order = [n for n in dict.fromkeys([n for r in empty for n in r] + sorted((n for n in uses if n and uses[n] > 2), key=lambda n: (-uses[n], first[n]))) if n]
open("src/quench.order", "w").write("".join(n + "\n" for n in order))
print("src/quench.order", len(order), "functions")
