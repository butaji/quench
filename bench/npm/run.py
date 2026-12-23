#!/usr/bin/env python3
"""Top npm packages and web frameworks: Quench against Bun and Node, every case on its own.

python3 bench/npm/run.py [--quench PATH] [--no-jit] [--json FILE] [CASE...]

First: npm ci --prefix bench/npm --ignore-scripts. A case wins when its result matches and, against the better peer:
startup (whole process, loading only) < 0.75x, peak RSS (whole process, same fixed work) < 0.25x and
time per pass < 0.5x (2x as fast). Startup and memory are kernel numbers (wait4). Two cases run at once, so leave the
machine otherwise idle; --alone runs one at a time for numbers to publish.
Every engine gets about SECONDS of passes, so slow engines do fewer passes; memory uses FIXED passes in all.
"""
import argparse, json, os, statistics, subprocess, tempfile, time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
SECONDS, FIXED, STARTS, LIMIT, AT_ONCE = 0.4, 5, 3, 20, 2


def run(cmd):
    """(ms, peak KB, last line) of one fresh process."""
    with tempfile.TemporaryFile() as out:
        start = time.monotonic()
        p = subprocess.Popen(cmd, stdout=out, stderr=out, cwd=HERE.parent.parent)
        while True:
            pid, status, use = os.wait4(p.pid, os.WNOHANG)
            if pid: break
            if time.monotonic() - start > LIMIT:
                p.kill(); os.wait4(p.pid, 0); p.returncode = -9
                raise ValueError(f"over {LIMIT} s")
            time.sleep(.0002)
        ms = (time.monotonic() - start) * 1e3
        p.returncode = os.waitstatus_to_exitcode(status)
        out.seek(0)
        text = out.read().decode(errors="replace").strip()
    if p.returncode: raise ValueError((text.splitlines() or ["exit %d" % p.returncode])[-1][:90])
    return ms, use.ru_maxrss, text.splitlines()[-1]


def measure(engine, bundle, tmp):
    def passes(n):
        f = Path(tmp) / f"{bundle.stem}.{n}.js"
        if not f.exists(): f.write_text(f"globalThis.PASSES = {n};\n" + bundle.read_text())
        return [*engine, str(f)]
    startup = statistics.median(run(passes(0))[0] for _ in range(STARTS))
    _, rss, line = run(passes(FIXED))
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
    p.add_argument("--no-jit", action="store_true")
    p.add_argument("--json")
    p.add_argument("--alone", action="store_true")
    p.add_argument("case", nargs="*")
    a = p.parse_args()
    engines = dict(quench=[a.quench] + ["--no-jit"] * a.no_jit, bun=["bun"], node=["node"])
    won = total = 0
    rows = []
    with tempfile.TemporaryDirectory() as tmp:
        subprocess.run(["node", HERE / "build.mjs", tmp], check=True, stdout=subprocess.DEVNULL)
        print(f"{'case':14}{'startup ms':>24}{'x':>6}{'peak MB':>20}{'x':>6}{'ms per pass':>26}{'speed':>9}   (quench / bun / node)")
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
                total += 3
                if isinstance(got, str): print(f"{case:14}{got}", flush=True); rows.append(dict(case=case, error=got)); continue
                q, b, n = (got[k] for k in engines)
                ratio = lambda k: q[k] / min(b[k], n[k])
                start, rss, speed = ratio("startup_ms"), ratio("rss_mb"), 1 / ratio("pass_ms")
                wins = [start < .75, rss < .25, speed > 2]
                won += sum(wins)
                three = lambda k, f: " / ".join(format(g[k], f) for g in (q, b, n))
                mark = lambda ok: "+" if ok else " "
                print(f"{case:14}{three('startup_ms', '.1f'):>24}{start:>5.2f}{mark(wins[0])}{three('rss_mb', '.0f'):>20}{rss:>5.2f}{mark(wins[1])}{three('pass_ms', '.3f'):>26}{speed:>8.4f}{mark(wins[2])}", flush=True)
                rows.append(dict(case=case, kind=kind, startup_x=start, rss_x=rss, speed_x=speed, **got))
    print(f"targets met: {won} of {total}")
    if a.json: Path(a.json).write_text(json.dumps(rows, indent=1))


if __name__ == "__main__": main()
