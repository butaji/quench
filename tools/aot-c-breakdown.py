#!/usr/bin/env python3
"""aot-c-breakdown.py QUENCH BENCH [--lo 2] [--hi 6] [--work DIR] [--top 30] [--strict]

Per benchmark run (one Benchmark.run() call = one unit of the C analogue's inner loop): callgrind Ir of the
Quench AOT image against the C analogue (quench-bench/c-analogues/BENCH.c), split by function into buckets.
Ir per run = (Ir(hi) - Ir(lo)) / (hi - lo) for the image (K runs), and / ((hi - lo) * inner) for the C analogue
(iterations, each with its inner loop), so setup and startup cancel. Writes WORK/BENCH-breakdown.md and prints it.
It ends with the typed Jones verdict; --strict exits 3 when that verdict fails (the exit is 0 otherwise).
"""
import argparse, os, re, shutil, subprocess, sys, tempfile, time
from collections import namedtuple
from concurrent.futures import ThreadPoolExecutor

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
SUITE = os.path.join(ROOT, "quench-bench", "js-engine-benchmark", "v8-v7")
C_DIR = os.path.join(ROOT, "quench-bench", "c-analogues")
CLEAN_ENV = {k: v for k, v in os.environ.items() if k not in ("BUN_OPTIONS", "NODE_OPTIONS", "QUENCH_TRACE")}
PROFILE_JOBS = 2
OTHER = "other"
Profile = namedtuple("Profile", "collected cg")
Verdict = namedtuple("Verdict", "residue typing j failures")
JONES_BUCKETS = ("residue", "typing")  # the buckets that must be specialized away

# Runs every benchmark of every suite K times; K is the last argv element (as the primitives fixtures read N), 1 if absent.
RUNNER = """
var __quenchK = +process.argv[process.argv.length - 1];
if (!(__quenchK >= 1)) __quenchK = 1;
var __quenchSuites = BenchmarkSuite.suites;
for (var __quenchS = 0; __quenchS < __quenchSuites.length; __quenchS++) {
  var __quenchBenches = __quenchSuites[__quenchS].benchmarks;
  for (var __quenchB = 0; __quenchB < __quenchBenches.length; __quenchB++) {
    var __quenchBench = __quenchBenches[__quenchB];
    __quenchBench.Setup();
    for (var __quenchI = 0; __quenchI < __quenchK; __quenchI++) __quenchBench.run();
    __quenchBench.TearDown();
  }
}
console.log("done " + __quenchK);
"""

# Ordered: the first matching bucket wins (case-insensitive).
BUCKETS = [
    ("residue", r"dispatch_fast|interpret|lane_|bjit|base_region|osr_|stencil|run_nested|enter_published|bytecode"),
    ("typing", r"box|unbox|tag|nan_box|to_number|to_numeric|to_int32|to_uint32|to_primitive|to_string|to_boolean|is_number|is_int|is_double|is_smi|is_object|is_string|typeof|coerce|value_kind|kind_of|untag|check_type|guard"),
    ("gc", r"collect|mark|sweep|gc|barrier|remember|card|evacuat"),
    ("alloc", r"alloc|malloc|free|realloc|bump|slab|arena"),
    ("property/shape", r"shape|field|property|prototype|inline_cache|ic_|atom|lookup"),
    ("call/frame", r"call|frame|activation|invoke|apply|closure|return"),
    ("array/elements", r"array|element|dense|holes|typed"),
    ("string", r"string|str_|utf|rope|concat|char"),
    ("regexp", r"regex|regexp|matcher"),
    ("number/math", r"number|double|f64|int32|math|fmod|sqrt|pow|to_int|to_number"),
    ("libc", r"memcpy|memmove|memset|__libc|_dl_|strlen"),
    ("program", r"aot_|jsfn|js_fn|residual|image_fn|unit_"),
]
BUCKET_RES = [(bucket, re.compile(rx, re.I)) for bucket, rx in BUCKETS]
NAME_FILE = re.compile(r"^[^\s:]*:(?!:)")  # the "file:" before a function name, not a C++ "::"
NAME_BINARY = re.compile(r"\s+\[[^\]]*\]$")
ANNOTATE_ROW = re.compile(r"^\s*([0-9][0-9,]*)\s+(?:\([^)]*\)\s+)?(\S.*?)\s*$")
CALL_LOOP = re.compile(r"for \(int j = 0; j < ([0-9]+); j\+\+\)")


def fail(message, tail=""):
    sys.exit(f"aot-c-breakdown: {message}" + (f"\n{tail[-2000:]}" if tail else ""))


def read(path):
    if not os.path.exists(path):
        fail(f"missing {path}")
    with open(path) as f:
        return f.read()


def parse_args():
    ap = argparse.ArgumentParser(description="Per-run callgrind Ir of a Quench AOT image vs its C analogue, by bucket.")
    ap.add_argument("quench")
    ap.add_argument("bench")
    ap.add_argument("--lo", type=int, default=2)
    ap.add_argument("--hi", type=int, default=6)
    ap.add_argument("--work", default=None)
    ap.add_argument("--top", type=int, default=30)
    ap.add_argument("--strict", action="store_true", help="exit 3 when the typed Jones verdict fails")
    a = ap.parse_args()
    if not 0 < a.lo < a.hi:
        ap.error("need 0 < --lo < --hi")
    return a


def bucket_of(name):
    return next((bucket for bucket, rx in BUCKET_RES if rx.search(name)), OTHER)


def js_program(bench):
    return read(os.path.join(SUITE, "base.js")) + read(os.path.join(SUITE, bench + ".js")) + RUNNER


def c_inner(text):
    """Inner-loop count of the analogue's main, 1 when there is none."""
    main = text[max(text.find("int main"), 0):]
    m = CALL_LOOP.search(main)
    return int(m.group(1)) if m else 1


def timed(cmd, env, what):
    """Wall seconds of one build step; exits with its output when it fails."""
    began = time.perf_counter()
    done = subprocess.run(cmd, env=env, capture_output=True, text=True)
    if done.returncode:
        fail(f"{what} failed (exit {done.returncode})", done.stdout + done.stderr)
    return time.perf_counter() - began


def compile_quench(quench, prog, image, work):
    env = dict(CLEAN_ENV, QUENCH_KEEP_SYMBOLS="1", QUENCH_STARTUP_SNAPSHOT="off", XDG_CACHE_HOME=tempfile.mkdtemp(dir=work))
    return timed([quench, "compile", prog, "-o", image, "--engine-fallback", "--profile", "experiment"], env, "quench compile")


def build_c(source, exe):
    return timed(["cc", "-O2", "-g", "-o", exe, source, "-lm"], CLEAN_ENV, "cc -O2")


def fresh_copy(work, image):
    """A copy of the image in its own new directory, so no other run's files sit beside it."""
    copy = os.path.join(tempfile.mkdtemp(dir=work), os.path.basename(image))
    shutil.copy2(image, copy)
    return copy


def profile_jobs(work, image, exe, lo, hi):
    """(label, argv, callgrind file, stdout line a clean run prints or None) for the four runs."""
    jobs = []
    for k in (lo, hi):
        jobs.append((f"aot-{k}", [fresh_copy(work, image), str(k)], os.path.join(work, f"aot-{k}.cg"), f"done {k}"))
        jobs.append((f"c-{k}", [exe, str(k)], os.path.join(work, f"c-{k}.cg"), None))
    return jobs


def profile_one(work, job):
    label, argv, cg, expect = job
    env = {"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/"), "QUENCH_STARTUP_SNAPSHOT": "off",
           "XDG_CACHE_HOME": tempfile.mkdtemp(dir=work)}
    cmd = ["setarch", "-R", "valgrind", "--tool=callgrind", "--dump-instr=no", f"--callgrind-out-file={cg}"] + argv
    done = subprocess.run(cmd, env=env, capture_output=True, text=True)
    m = re.search(r"Collected : (\d+)", done.stderr)
    if done.returncode or not m or (expect and expect not in done.stdout.splitlines()):
        fail(f"{label} run not clean (exit {done.returncode})", done.stdout + done.stderr)
    return label, Profile(int(m.group(1)), cg)


def run_profiles(work, jobs):
    with ThreadPoolExecutor(max_workers=PROFILE_JOBS) as pool:
        return dict(pool.map(lambda job: profile_one(work, job), jobs))


def function_ir(cg):
    """Self Ir per function name of one callgrind profile: the function table, every function."""
    text = subprocess.run(["callgrind_annotate", "--auto=no", "--inclusive=no", "--threshold=100", cg],
                          capture_output=True, text=True).stdout
    counts = {}
    table = text.split("file:function", 1)[-1].splitlines()[1:]  # after the header and its rule
    for line in table:
        m = ANNOTATE_ROW.match(line)
        if not m:
            if counts:
                break
            continue
        name = NAME_FILE.sub("", NAME_BINARY.sub("", m.group(2)))
        counts[name] = counts.get(name, 0) + int(m.group(1).replace(",", ""))
    return counts


def per_run(hi, lo, runs):
    """(self Ir per function, total Ir) per run: the difference of two profiles over `runs` runs."""
    fn_hi, fn_lo = function_ir(hi.cg), function_ir(lo.cg)
    funcs = {n: (fn_hi.get(n, 0) - fn_lo.get(n, 0)) / runs for n in fn_hi.keys() | fn_lo.keys()}
    return funcs, (hi.collected - lo.collected) / runs


def bucket_totals(funcs):
    totals = {bucket: 0.0 for bucket, _ in BUCKETS}
    totals[OTHER] = 0.0
    for name, ir in funcs.items():
        totals[bucket_of(name)] += ir
    return sorted(totals.items(), key=lambda kv: -kv[1])


def pct(ir, total):
    return f"{100 * ir / total:.1f}" if total else "-"


def top_rows(funcs, total, n, bucketed):
    head = "| # | Ir/run | share % | " + ("bucket | " if bucketed else "") + "function |"
    rule = "|---:|---:|---:|" + ("---|" if bucketed else "") + "---|"
    rows = [head, rule]
    for i, (name, ir) in enumerate(sorted(funcs.items(), key=lambda kv: -kv[1])[:n], 1):
        bucket = f"{bucket_of(name)} | " if bucketed else ""
        rows.append(f"| {i} | {ir:,.0f} | {pct(ir, total)} | {bucket}`{name}` |")
    return rows


def verdict_of(aot_funcs, aot_total, c_total):
    """The typed Jones verdict: residue and typing Ir per run, J, and every failing condition."""
    buckets = dict(bucket_totals(aot_funcs))
    residue, typing = buckets["residue"], buckets["typing"]
    failures = []
    if residue != 0:
        failures.append(f"interpretive residue {residue:,.0f} Ir/run is not 0")
    if typing != 0:
        failures.append(f"typing residue {typing:,.0f} Ir/run is not 0")
    if aot_total > c_total:
        failures.append(f"AOT {aot_total:,.0f} Ir/run is above C {c_total:,.0f} Ir/run")
    j = min(100.0, c_total / aot_total * 100) if aot_total > 0 else 100.0
    return Verdict(residue, typing, j, failures)


def verdict_lines(v, aot_funcs, aot_total):
    hot = {name: ir for name, ir in aot_funcs.items() if bucket_of(name) in JONES_BUCKETS}
    lines = ["", "## Typed Jones verdict", "", "| | Ir/run |", "|---|---:|",
             f"| interpretive residue (residue bucket) | {v.residue:,.0f} |",
             f"| typing residue (typing bucket) | {v.typing:,.0f} |",
             f"| J = min(100, C Ir/run / AOT Ir/run x 100) | {v.j:.1f}% |", ""]
    if v.failures:
        lines += ["Verdict: **FAIL**", ""] + [f"- {failure}" for failure in v.failures] + [""]
    else:
        lines += ["Verdict: **PASS**", ""]
    lines += ["### Top 10 residue and typing functions", ""] + top_rows(hot, aot_total, 10, True)
    return lines


def render(a, meta, aot, c, verdict):
    (aot_funcs, aot_total), (c_funcs, c_total) = aot, c
    ratio = f"{aot_total / c_total:.2f}x" if c_total else "-"
    lines = [f"# {a.bench}: Quench AOT vs C, Ir per run", "",
             f"- Build: `{meta['build']}`",
             f"- Runs: JS K = {a.lo} and {a.hi} (image runs of run()); C iterations = {a.lo} and {a.hi}, "
             f"inner loop {meta['inner']}; per run = difference over (hi - lo) x inner for C",
             f"- Compile: `quench compile` {meta['quench_s']:.2f} s; `cc -O2 -g` {meta['cc_s']:.2f} s",
             "- Profiler: callgrind, fixed env, ASLR off, fresh cache per run", "",
             "## Totals", "", "| | Ir/run |", "|---|---:|",
             f"| Quench AOT | {aot_total:,.0f} |", f"| C (cc -O2) | {c_total:,.0f} |", f"| ratio AOT/C | {ratio} |", "",
             "## AOT buckets", "", "| bucket | Ir/run | share % |", "|---|---:|---:|"]
    lines += [f"| {bucket} | {ir:,.0f} | {pct(ir, aot_total)} |" for bucket, ir in bucket_totals(aot_funcs)]
    lines += ["", f"## Top {a.top} AOT functions", ""] + top_rows(aot_funcs, aot_total, a.top, True)
    lines += ["", "## Top 10 C functions", ""] + top_rows(c_funcs, c_total, 10, False)
    lines += verdict_lines(verdict, aot_funcs, aot_total)
    return "\n".join(lines) + "\n"


def build_id():
    try:
        return subprocess.run(["git", "-C", ROOT, "log", "-1", "--format=%h"], capture_output=True, text=True).stdout.strip() or "unknown"
    except OSError:
        return "unknown"


def main():
    a = parse_args()
    work = os.path.abspath(a.work or tempfile.mkdtemp(prefix="breakdown-"))
    os.makedirs(work, exist_ok=True)
    source = os.path.join(C_DIR, a.bench + ".c")
    prog, image = os.path.join(work, a.bench + ".js"), os.path.join(work, a.bench + ".aot")
    exe = os.path.join(work, a.bench + ".c.exe")
    inner = c_inner(read(source))
    program = js_program(a.bench)
    with open(prog, "w") as f:
        f.write(program)
    quench_s = compile_quench(os.path.abspath(a.quench), prog, image, work)
    cc_s = build_c(source, exe)
    profiles = run_profiles(work, profile_jobs(work, image, exe, a.lo, a.hi))
    aot = per_run(profiles[f"aot-{a.hi}"], profiles[f"aot-{a.lo}"], a.hi - a.lo)
    c = per_run(profiles[f"c-{a.hi}"], profiles[f"c-{a.lo}"], (a.hi - a.lo) * inner)
    verdict = verdict_of(aot[0], aot[1], c[1])
    meta = {"build": build_id(), "inner": inner, "quench_s": quench_s, "cc_s": cc_s}
    text = render(a, meta, aot, c, verdict)
    out = os.path.join(work, f"{a.bench}-breakdown.md")
    with open(out, "w") as f:
        f.write(text)
    print(text, end="")
    print(f"written: {out}")
    if a.strict and verdict.failures:
        print("aot-c-breakdown: typed Jones verdict FAIL (--strict)", file=sys.stderr)
        sys.exit(3)


if __name__ == "__main__":
    main()
