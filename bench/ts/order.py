#!/usr/bin/env python3
"""Writes the link orders qc/kernel/image.order (compiled QC) and src/quench.order (Rust and libc), so that a run touches few pages:
first the functions of a run of an empty program, in the order they start, then those the TypeScript apps and the AWFY Lua
programs execute, most widely used first, if at least three do. Run after `qx build` and bench/awfy/bundle: python3 bench/ts/order.py"""
import bisect, collections, glob, os, re, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), "../.."))
def compiled(lang): return [(int(at, 16), name) for at, name in (line.split()[:2] for line in open(max(glob.glob(f"target/qx-image/{lang}-main.*.map"), key=os.path.getmtime)))]
rust = [(int(f[0], 16), f[2]) for f in map(str.split, subprocess.run(["nm", "target/quench"], capture_output=True, text=True, check=True).stdout.splitlines()) if len(f) == 3 and f[1] in "tTwWiI"]
funcs = {lang: sorted(set(compiled(lang) + rust)) for lang in ("js", "lua")}
def name_at(lang, a): return funcs[lang][bisect.bisect_right(funcs[lang], (a, "\x7f")) - 1][1]

def traced(lang):
    with tempfile.NamedTemporaryFile("r") as out:
        subprocess.run(["valgrind", "--tool=lackey", "--trace-mem=yes", f"--log-file={out.name}", "target/quench", f"qc/qx/check/jones/00-empty.{lang}"], stdout=subprocess.DEVNULL, check=True)
        return list(dict.fromkeys(name_at(lang, int(l[3:].split(",")[0], 16)) for l in out if l.startswith("I  ")))

def executed(job):
    lang, cmd, extra = job
    with tempfile.NamedTemporaryFile() as out:
        subprocess.run(["valgrind", "--tool=callgrind", "--dump-instr=yes", "--compress-pos=no", f"--callgrind-out-file={out.name}", os.path.abspath("target/quench"), *cmd, *extra],
                       cwd="bench/ts" if lang == "js" else ".", stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=lang == "js")  # cd.lua finds no known answer at this size
        found = {int(x, 16) for x in re.findall(r"^0x([0-9a-f]+) ", open(out.name).read(), re.M)}
    return {name_at(lang, a) for a in found if rust_from <= a}

rust_from = min(rust)[0]
jobs = [("js", [os.path.relpath(a, "bench/ts")], extra) for a in sorted(glob.glob("bench/ts/apps/*.ts")) for extra in (["--help"], open(a).readline().split("| ")[1].split())] + [("lua", [a], ["1", "1", "1"]) for a in sorted(glob.glob("target/awfy/*.lua"))]
with ThreadPoolExecutor(4) as pool: empty, runs = list(pool.map(traced, ("js", "lua"))), list(pool.map(executed, jobs))
uses = collections.Counter(n for r in runs for n in r); first = {n: at for lang in funcs for at, n in reversed(funcs[lang])}
order = list(dict.fromkeys([n for r in empty for n in r] + sorted((n for n in uses if uses[n] > 2), key=lambda n: (-uses[n], first[n]))))
qc = {n for lang in funcs for n in dict(map(reversed, funcs[lang]))} - {n for _, n in rust}
for path, mine in ("qc/kernel/image.order", True), ("src/quench.order", False):
    chosen = [n for n in order if (n in qc) == mine]
    open(path, "w").write("".join(n + "\n" for n in chosen))
    print(path, len(chosen), "functions")
