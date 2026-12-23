#!/usr/bin/env python3
"""Top npm packages and web frameworks: Quench against Bun and Node, every case on its own.

python3 bench/npm/run.py [--quench PATH] [--json FILE] [CASE...]

Quench is scored in both modes: default and --no-jit. First: npm ci --prefix bench/npm --ignore-scripts. A case wins when its result matches and, against the better peer:
startup (whole process, loading only) < 0.75x, peak RSS (whole process, same fixed work) < 0.25x and
time per pass < 0.5x (2x as fast). Memory is VmHWM, read as the process exits, with the processes it started. Two cases run at once, so leave the
machine otherwise idle; --alone runs one at a time for numbers to publish.
Every engine gets about SECONDS of passes, so slow engines do fewer passes; memory uses FIXED passes in all.
"""
import argparse, ctypes, json, os, signal, statistics, subprocess, tempfile, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
SECONDS, FIXED, STARTS, LIMIT, AT_ONCE = 0.4, 5, 3, 20, 2


def ptrace(request, pid, data=0):
    libc = ctypes.CDLL(None, use_errno=True)
    libc.ptrace.argtypes = [ctypes.c_long, ctypes.c_long, ctypes.c_void_p, ctypes.c_void_p]
    if libc.ptrace(request, pid, None, data) < 0: raise OSError(ctypes.get_errno(), "ptrace")


def peak_of(pid):
    """VmHWM of a process and of every process it started that is still there (Quench compiles in a second one)."""
    try: kids = open(f"/proc/{pid}/task/{pid}/children").read().split()
    except OSError: kids = []
    try: own = next((int(l.split()[1]) for l in open(f"/proc/{pid}/status") if l.startswith("VmHWM")), 0)
    except OSError: own = 0
    return own + sum(peak_of(k) for k in kids)


def run(cmd, memory=False):
    """(ms, peak KB or None, last line) of one fresh process.

    wait4's ru_maxrss is no use here: it starts at the size of this Python, from which the process was forked.
    So a memory run stops the process as it exits (PTRACE_O_TRACEEXIT) and reads VmHWM of its own image."""
    SEIZE, CONT, TRACEEXIT = 0x4206, 7, 0x40
    peak = None
    with tempfile.TemporaryFile() as out:
        start = time.monotonic()
        p = subprocess.Popen(cmd, stdout=out, stderr=out, cwd=HERE.parent.parent)
        if memory: ptrace(SEIZE, p.pid, TRACEEXIT)
        while True:
            pid, status = os.waitpid(p.pid, os.WNOHANG)
            if pid and os.WIFSTOPPED(status):
                if status >> 8 == signal.SIGTRAP | 6 << 8:
                    peak = peak_of(pid)
                    ptrace(CONT, pid)
                else: ptrace(CONT, pid, os.WSTOPSIG(status))
                continue
            if pid: break
            if time.monotonic() - start > LIMIT:
                p.kill()
                p.wait()
                raise ValueError(f"over {LIMIT} s")
            time.sleep(.0002)
        ms = (time.monotonic() - start) * 1e3
        p.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        text = out.read().decode(errors="replace").strip()
    if p.returncode: raise ValueError((text.splitlines() or ["exit %d" % p.returncode])[-1][:90])
    if memory and peak is None: raise ValueError("no memory reading")
    return ms, peak, text.splitlines()[-1]


def measure(engine, bundle, tmp):
    def passes(n):
        f = Path(tmp) / f"{bundle.stem}.{n}.js"
        if not f.exists(): f.write_text(f"globalThis.PASSES = {n};\n" + bundle.read_text())
        return [*engine, str(f)]
    startup = statistics.median(run(passes(0))[0] for _ in range(STARTS))
    _, rss, line = run(passes(FIXED), memory=True)
    got = json.loads(line)
    n = FIXED
    # Grow the pass count until the measured part is long enough for a millisecond clock.
    while got["ms"] < SECONDS * 1e3 / 2:
        n = min(n * 20, max(n * 2, int(n * SECONDS * 1e3 / max(got["ms"], 1))))
        got = json.loads(run(passes(n))[2])
    return dict(startup_ms=startup, rss_mb=rss / 1024, pass_ms=got["ms"] / got["passes"], result=got["result"])


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--quench", default=str(HERE.parent.parent / "target/quench"))
    p.add_argument("--json")
    p.add_argument("--alone", action="store_true")
    p.add_argument("case", nargs="*")
    a = p.parse_args()
    engines = {"quench": [a.quench], "no-jit": [a.quench, "--no-jit"], "bun": ["bun"], "node": ["node"]}
    won = total = 0
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run(["node", HERE / "build.mjs", tmp], check=True, stdout=subprocess.DEVNULL)
        print(f"{'case':14}{'mode':7}{'startup ms':>24}{'x':>6} {'peak MB':>18}{'x':>6} {'ms per pass':>26}{'speed':>8}   (quench / bun / node)")
        cases = [(kind, f.stem) for kind in ("packages", "frameworks") for f in sorted((HERE / kind).glob("*.mjs")) if not a.case or f.stem in a.case]

        def one(at):
            got = {}
            try:
                for name, cmd in engines.items(): got[name] = measure(cmd, Path(tmp) / f"{at[1]}.js", tmp)
                if len({g["result"] for g in got.values()}) != 1: raise ValueError("results differ")
                return got
            except ValueError as e: return f"{name}: {e}"

        with ThreadPoolExecutor(1 if a.alone else AT_ONCE) as pool:
            for (kind, case), got in zip(cases, pool.map(one, cases)):
                if isinstance(got, str): total += 6; print(f"{case:14}{got}", flush=True); rows.append(dict(case=case, error=got)); continue
                b, n = got["bun"], got["node"]
                for mode in ("quench", "no-jit"):
                    q = got[mode]
                    ratio = lambda k: q[k] / min(b[k], n[k])
                    start, rss, speed = ratio("startup_ms"), ratio("rss_mb"), 1 / ratio("pass_ms")
                    wins = [start < .75, rss < .25, speed > 2]
                    won += sum(wins)
                    total += 3
                    three = lambda k, f: " / ".join(format(g[k], f) for g in (q, b, n))
                    mark = lambda ok: "+" if ok else " "
                    print(f"{case:14}{mode:7}{three('startup_ms', '.1f'):>24}{start:>6.2f}{mark(wins[0])}{three('rss_mb', '.0f'):>18}{rss:>6.2f}{mark(wins[1])}{three('pass_ms', '.3f'):>26}{speed:>8.4f}{mark(wins[2])}", flush=True)
                    rows.append(dict(case=case, kind=kind, mode=mode, startup_x=start, rss_x=rss, speed_x=speed, quench=q, bun=b, node=n))
    print(f"targets met: {won} of {total}")
    if a.json: Path(a.json).write_text(json.dumps(rows, indent=1))


if __name__ == "__main__": main()
