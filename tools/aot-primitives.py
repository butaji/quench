#!/usr/bin/env python3
"""AOT vs C on every primitive pair of quench-bench/primitives (a `pN_*.js` with its `pN_*.c` twin), cell by cell:

- pure: the AOT build is a pure residual image (`bench-board.compile_image`), else the decline reason.
- Ir/op: (Ir(N=HI) - Ir(N=LO)) / (HI - LO) / OPS_PER_ITER under callgrind (ASLR off), so startup cancels; a fixture
  with OPS_PER_ITER=0 (startup) reads total Ir at N=LO.
- RSS: peak resident KB at N=HI (`bench-board.run`'s launcher).
- size: bytes of the image against the C twin built `cc -O2` and stripped of its symbols, as the image is.
- compile: wall seconds of `quench compile` against `cc -O2`.
- checksum: the last stdout line at N=HI is the C twin's.

A cell passes where AOT <= C. A fixture wins where every cell passes; each V8 v7 bench (primitives/v8v7.tsv) wins
where every primitive it exercises wins. Prints a Markdown table and writes it to WORK/primitives.md.

Usage: tools/aot-primitives.py QUENCH_BINARY [fixture ...] [--work DIR] [--jobs N]"""
import argparse, importlib.util, os, re, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

sys.dont_write_bytecode = True
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PRIMS = os.path.join(ROOT, "quench-bench", "primitives")
spec = importlib.util.spec_from_file_location("bench_board", os.path.join(ROOT, "tools", "bench-board.py"))
board = importlib.util.module_from_spec(spec)
spec.loader.exec_module(board)
LO, HI = 2, 6
CELLS = ("Ir/op", "RSS KB", "size B", "compile s")


def fixtures(names):
    """The fixtures with a C twin, in their numeric order, or `names` where given."""
    found = [f[:-3] for f in os.listdir(PRIMS) if re.match(r"p\d+_\w+\.js$", f) and os.path.exists(os.path.join(PRIMS, f[:-3] + ".c"))]
    found.sort(key=lambda name: int(re.match(r"p(\d+)", name).group(1)))
    return [name for name in found if not names or name in names]


def ops_per_iter(name):
    m = re.search(r"OPS_PER_ITER=(\d+)", open(os.path.join(PRIMS, name + ".js")).read())
    return int(m.group(1)) if m else 1


def callgrind_ir(argv, work):
    """Total Ir and last stdout line of one run under callgrind, or None where the run is not clean."""
    out = os.path.join(tempfile.mkdtemp(dir=work), "cg")
    env = {"PATH": "/usr/bin:/bin", "HOME": os.environ.get("HOME", "/"), "QUENCH_STARTUP_SNAPSHOT": "off",
           "XDG_CACHE_HOME": tempfile.mkdtemp(dir=work)}
    done = subprocess.run(["setarch", "-R", "valgrind", "--tool=callgrind", "--dump-instr=no", f"--callgrind-out-file={out}"]
                          + argv, env=env, capture_output=True, text=True, timeout=1800)
    m = re.search(r"Collected : (\d+)", done.stderr)
    return (int(m.group(1)), done.stdout.strip().splitlines()[-1:]) if m and done.returncode == 0 else None


def ir_per_op(exe, ops, work):
    lo, hi = callgrind_ir([exe, str(LO)], work), callgrind_ir([exe, str(HI)], work)
    if not lo or not hi:
        return None
    return lo[0] if ops == 0 else (hi[0] - lo[0]) / (HI - LO) / ops


def last_line_and_rss(exe, work):
    """The last stdout line at N=HI and its peak RSS in KB, read by the board's launcher into this run's own file."""
    peak = os.path.join(tempfile.mkdtemp(dir=work), "peak")
    env = dict(board.CLEAN_ENV, QUENCH_STARTUP_SNAPSHOT="off", XDG_CACHE_HOME=tempfile.mkdtemp(dir=work))
    done = subprocess.run([board.LAUNCHER, peak, exe, str(HI)], capture_output=True, text=True, env=env, timeout=1800)
    lines = done.stdout.strip().splitlines()
    return (lines[-1] if lines and done.returncode == 0 else f"exit {done.returncode}"), int(open(peak).read())


def build_c(name, work):
    exe = os.path.join(work, name + ".c.exe")
    began = time.perf_counter()
    subprocess.run(["cc", "-O2", "-s", "-o", exe, os.path.join(PRIMS, name + ".c"), "-lm"], check=True, capture_output=True)
    return exe, time.perf_counter() - began


def build_aot(name, quench, work):
    image = os.path.join(work, name + ".aot")
    env = dict(board.CLEAN_ENV, QUENCH_STARTUP_SNAPSHOT="off", XDG_CACHE_HOME=tempfile.mkdtemp(dir=work))
    compiled, seconds, _, reason = board.compile_image(quench, os.path.join(PRIMS, name + ".js"), image, env)
    return (image if compiled else None), seconds, reason


def measure(name, quench, work):
    """The fixture's row: purity, the AOT and C value of each cell, and whether the checksums agree."""
    work = tempfile.mkdtemp(dir=work, prefix=name + "-")
    ops = ops_per_iter(name)
    c_exe, c_seconds = build_c(name, work)
    image, q_seconds, reason = build_aot(name, quench, work)
    c_line, c_rss = last_line_and_rss(c_exe, work)
    row = {"name": name, "pure": reason or "pure", "C": (ir_per_op(c_exe, ops, work), c_rss, os.path.getsize(c_exe), c_seconds)}
    if not image:
        return dict(row, AOT=(None,) * len(CELLS), checksum=False)
    q_line, q_rss = last_line_and_rss(image, work)
    row["AOT"] = (ir_per_op(image, ops, work), q_rss, os.path.getsize(image), q_seconds)
    return dict(row, checksum=q_line == c_line)


def cell(mine, theirs):
    if mine is None or theirs is None:
        return "-", False
    ratio = mine / theirs if theirs else float("inf") if mine else 1.0
    return f"{ratio:.2f}x", ratio <= 1.0


def wins(row):
    return row["pure"] == "pure" and row["checksum"] and all(cell(m, t)[1] for m, t in zip(row["AOT"], row["C"]))


def render(rows):
    out = ["| fixture | pure | " + " | ".join(f"{c} AOT/C" for c in CELLS) + " | checksum | wins |",
           "|---|---|" + "---:|" * len(CELLS) + "---|---|"]
    for row in rows:
        cells = [cell(m, t) for m, t in zip(row["AOT"], row["C"])]
        shown = [f"{text}" if ok else f"**{text}**" for text, ok in cells]
        out.append(f"| {row['name']} | {row['pure'][:60]} | " + " | ".join(shown)
                   + f" | {'ok' if row['checksum'] else '**MISMATCH**'} | {'yes' if wins(row) else '**no**'} |")
    return out


def rollup(rows):
    won = {row["name"]: wins(row) for row in rows}
    out = ["", "| V8 v7 bench | primitives won | losing |", "|---|---:|---|"]
    for line in open(os.path.join(PRIMS, "v8v7.tsv")):
        if line.startswith("#") or not line.strip():
            continue
        bench, prims = line.split("\t", 1)
        mine = [p for p in prims.split() if p in won]
        losing = [p for p in mine if not won[p]]
        out.append(f"| {bench} | {len(mine) - len(losing)}/{len(mine)} | {' '.join(losing)} |")
    return out


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("quench")
    ap.add_argument("fixture", nargs="*")
    ap.add_argument("--work", default=None)
    ap.add_argument("--jobs", type=int, default=2)
    a = ap.parse_args()
    work = os.path.abspath(a.work or tempfile.mkdtemp(prefix="aot-primitives-"))
    os.makedirs(work, exist_ok=True)
    board.WORK = work
    board.launcher(work)
    quench = os.path.abspath(a.quench)
    with ThreadPoolExecutor(max_workers=a.jobs) as pool:
        rows = list(pool.map(lambda name: measure(name, quench, work), fixtures(a.fixture)))
    text = "\n".join(render(rows) + rollup(rows))
    print(text)
    open(os.path.join(work, "primitives.md"), "w").write(text + "\n")


if __name__ == "__main__":
    main()
